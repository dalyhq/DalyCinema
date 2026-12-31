//! Друзья. Список общий для всех приложений и живёт у провайдера входа, если тот его ведёт; здесь — его отражение
//! и то, о чём провайдер не знает: дружба людей, вошедших без него или до того, как он научился дружить.
//!
//! Главный — провайдер: строки с `shared` появляются и исчезают вслед за ним. Остальные отправляются ему при случае.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use chrono::Utc;
use serde::Serialize;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::{
    AppState,
    error::{AppError, AppResult, bad},
    notices::{self, Data, Event, Kind},
    oidc::{NoFriends, Oidc, Pal, Pals, Relation},
    routes::safety::{MEETS, strangers},
};

/// За тех, кто просто на связи, сервер спрашивает сам
const ROUND: Duration = Duration::from_secs(300);
/// Столько местных дружб и запросов отправляем за раз
const BATCH: i64 = 20;

/// Как дела с общим списком.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Shared {
    On,
    /// Нужно войти заново и разрешить доступ к друзьям
    Login,
    Down,
    Off,
}
impl From<&NoFriends> for Shared {
    fn from(e: &NoFriends) -> Self {
        match e {
            NoFriends::Off => Self::Off,
            NoFriends::Consent => Self::Login,
            NoFriends::Down(_) => Self::Down,
        }
    }
}

type Turn = Arc<tokio::sync::Mutex<Option<(Instant, Shared)>>>;
type Links = Mutex<HashMap<Uuid, (Instant, String)>>;
/// Когда чей список сверяли. Замок человека держится, пока идёт сверка или его собственная правка.
#[derive(Default)]
pub struct Circle {
    turns: Mutex<HashMap<Uuid, Turn>>,
    links: Links,
}
impl Circle {
    fn turn(&self, id: Uuid) -> Turn {
        self.turns.lock().unwrap_or_else(|e| e.into_inner()).entry(id).or_default().clone()
    }
    /// Сменился сам провайдер.
    pub fn forget_all(&self) {
        self.turns.lock().unwrap_or_else(|e| e.into_inner()).clear();
        self.links.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }
    pub fn forget(&self, people: &[Uuid]) {
        self.turns.lock().unwrap_or_else(|e| e.into_inner()).retain(|id, _| !people.contains(id));
        self.links.lock().unwrap_or_else(|e| e.into_inner()).retain(|id, _| !people.contains(id));
    }
}

/// Человек у провайдера. Нет — вошёл без него, и дружит только здесь.
async fn account(st: &AppState, id: Uuid) -> AppResult<Option<(Arc<Oidc>, String, String)>> {
    let Some(oidc) = st.oidc() else { return Ok(None) };
    let row: Option<(String, String)> =
        sqlx::query_as("SELECT issuer, subject FROM users WHERE id = $1 AND issuer IS NOT NULL AND subject IS NOT NULL")
            .bind(id)
            .fetch_optional(&st.db)
            .await?;
    Ok(row.filter(|(i, _)| i.trim_end_matches('/') == oidc.config.issuer).map(|(issuer, sub)| (oidc, issuer, sub)))
}
/// Обоих знает один и тот же провайдер.
async fn both(st: &AppState, me: Uuid, other: Uuid) -> AppResult<Option<(Arc<Oidc>, String, String)>> {
    let (a, b) = (account(st, me).await?, account(st, other).await?);
    Ok(a.zip(b).map(|((oidc, _, a), (_, _, b))| (oidc, a, b)))
}

async fn guard(tx: &mut PgConnection) -> sqlx::Result<()> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('friends'))").execute(tx).await.map(drop)
}
async fn link(tx: &mut PgConnection, a: Uuid, b: Uuid, shared: bool) -> sqlx::Result<()> {
    sqlx::query("DELETE FROM friend_requests WHERE (from_id, to_id) IN (($1, $2), ($2, $1))").bind(a).bind(b).execute(&mut *tx).await?;
    sqlx::query(
        "INSERT INTO friendships (user_id, friend_id, shared) VALUES ($1, $2, $3), ($2, $1, $3)
         ON CONFLICT (user_id, friend_id) DO UPDATE SET shared = friendships.shared OR excluded.shared",
    )
    .bind(a)
    .bind(b)
    .bind(shared)
    .execute(tx)
    .await
    .map(drop)
}
pub async fn are(db: &PgPool, me: Uuid, other: Uuid) -> sqlx::Result<bool> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM friendships WHERE user_id = $1 AND friend_id = $2)")
        .bind(me)
        .bind(other)
        .fetch_one(db)
        .await
}

async fn tell(st: &AppState, to: Uuid, by: Option<Uuid>, who: &str, agreed: bool) {
    let data = Data { who: Some(who.into()), by, agreed, ..Data::default() };
    notices::tell(st, &[to], Event { kind: Kind::Friend, title: None, data }).await;
}

// ─── Сверка ───

/// Сверяет список с провайдером, если давно не сверяли.
pub async fn sync(st: &AppState, me: Uuid, older: Duration) -> AppResult<Shared> {
    let turn = st.friends.turn(me);
    let mut last = turn.lock().await;
    if let Some((at, shared)) = *last
        && at.elapsed() < older
    {
        return Ok(shared);
    }
    let shared = match account(st, me).await? {
        None => Shared::Off,
        Some((oidc, issuer, sub)) => {
            let asked = Utc::now();
            match oidc.friends(&sub).await {
                Ok(all) => {
                    let news = apply(st, me, &issuer, &all, asked).await?;
                    for (by, who, agreed) in news {
                        tell(st, me, by, &who, agreed).await;
                    }
                    share(st, me).await?;
                    Shared::On
                }
                Err(e) => {
                    if let NoFriends::Down(e) = &e {
                        tracing::warn!(error = format!("{e:#}"), "cannot ask the provider about friends");
                    }
                    (&e).into()
                }
            }
        }
    };
    *last = Some((Instant::now(), shared));
    Ok(shared)
}

/// О ком сказать: кто он здесь, имя и согласился ли дружить.
type News = Vec<(Option<Uuid>, String, bool)>;
/// Приводит здешние строки к ответу провайдера.
async fn apply(st: &AppState, me: Uuid, issuer: &str, all: &Pals, asked: chrono::DateTime<Utc>) -> AppResult<News> {
    let mut tx = st.db.begin().await?;
    guard(&mut tx).await?;
    let subs: Vec<&str> = [&all.friends, &all.incoming, &all.outgoing].into_iter().flatten().map(|p| p.sub.as_str()).collect();
    let here: HashMap<String, Uuid> =
        sqlx::query_as::<_, (String, Uuid)>("SELECT subject, id FROM users WHERE issuer = $1 AND subject = ANY($2) AND id <> $3")
            .bind(issuer)
            .bind(&subs)
            .bind(me)
            .fetch_all(&mut *tx)
            .await?
            .into_iter()
            .collect();
    // Провайдер мог ещё не узнать о блокировке: здесь она сильнее
    let apart = strangers(&mut *tx, me).await?;
    let local = |list: &[Pal]| -> (Vec<Uuid>, Vec<chrono::DateTime<Utc>>) {
        list.iter().filter_map(|p| Some((*here.get(&p.sub).filter(|id| !apart.contains(id))?, p.since))).unzip()
    };
    let (friends, since) = local(&all.friends);
    let (incoming, incoming_at) = local(&all.incoming);
    let (outgoing, outgoing_at) = local(&all.outgoing);

    // Друзья. Мой запрос приняли — это новость
    let mut news: News = sqlx::query_as::<_, (Uuid, String)>(
        "WITH gone AS (DELETE FROM friend_requests WHERE from_id = $1 AND to_id = ANY($2) RETURNING to_id) SELECT id, name FROM users WHERE id IN (SELECT to_id FROM gone)",
    )
    .bind(me)
    .bind(&friends)
    .fetch_all(&mut *tx)
    .await?
    .into_iter()
    .map(|(id, name)| (Some(id), name, true))
    .collect();
    sqlx::query("DELETE FROM friend_requests WHERE to_id = $1 AND from_id = ANY($2)").bind(me).bind(&friends).execute(&mut *tx).await?;
    sqlx::query(
        "INSERT INTO friendships (user_id, friend_id, shared, since)
         SELECT x.a, x.b, true, f.since FROM unnest($2::uuid[], $3::timestamptz[]) f(id, since) CROSS JOIN LATERAL (VALUES ($1::uuid, f.id), (f.id, $1)) x(a, b)
         ON CONFLICT (user_id, friend_id) DO UPDATE SET shared = true, since = excluded.since",
    )
    .bind(me)
    .bind(&friends)
    .bind(&since)
    .execute(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM friendships WHERE shared AND added_at < $3 AND (user_id = $1 AND friend_id <> ALL($2) OR friend_id = $1 AND user_id <> ALL($2))")
        .bind(me)
        .bind(&friends)
        .bind(asked)
        .execute(&mut *tx)
        .await?;

    // Запросы ко мне. Пропавший провайдер мог и отклонить: у просившего он остаётся, а здесь его больше не видно
    let add = "INSERT INTO friend_requests (from_id, to_id, shared, told, since)
         SELECT CASE WHEN $4 THEN r.id ELSE $1 END, CASE WHEN $4 THEN $1 ELSE r.id END, true, false, r.since FROM unnest($2::uuid[], $3::timestamptz[]) r(id, since)
         WHERE NOT EXISTS (SELECT 1 FROM friendships f WHERE f.user_id = $1 AND f.friend_id = r.id)
         ON CONFLICT (from_id, to_id) DO UPDATE SET shared = true, declined = friend_requests.declined AND NOT $4";
    for (ids, at, to_me) in [(&incoming, &incoming_at, true), (&outgoing, &outgoing_at, false)] {
        sqlx::query(add).bind(me).bind(ids).bind(at).bind(to_me).execute(&mut *tx).await?;
    }
    sqlx::query("UPDATE friend_requests SET declined = true WHERE to_id = $1 AND shared AND added_at < $3 AND from_id <> ALL($2)")
        .bind(me)
        .bind(&incoming)
        .bind(asked)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM friend_requests WHERE from_id = $1 AND shared AND added_at < $3 AND to_id <> ALL($2)")
        .bind(me)
        .bind(&outgoing)
        .bind(asked)
        .execute(&mut *tx)
        .await?;
    let asking: Vec<(Uuid, String)> = sqlx::query_as(
        "WITH new AS (UPDATE friend_requests SET told = true WHERE to_id = $1 AND NOT told AND NOT declined RETURNING from_id) SELECT id, name FROM users WHERE id IN (SELECT from_id FROM new)",
    )
    .bind(me)
    .fetch_all(&mut *tx)
    .await?;
    news.extend(asking.into_iter().map(|(id, name)| (Some(id), name, false)));

    // Те, кого на этом сервере нет
    let away: Vec<(&Pal, &str)> = [(&all.friends, "friend"), (&all.incoming, "incoming"), (&all.outgoing, "outgoing")]
        .into_iter()
        .flat_map(|(list, relation)| list.iter().map(move |p| (p, relation)))
        .filter(|(p, _)| !here.contains_key(&p.sub))
        .collect();
    sqlx::query("DELETE FROM outside_friends WHERE user_id = $1 AND subject <> ALL($2)")
        .bind(me)
        .bind(away.iter().map(|(p, _)| p.sub.as_str()).collect::<Vec<_>>())
        .execute(&mut *tx)
        .await?;
    let before: HashMap<String, String> =
        sqlx::query_as::<_, (String, String)>("SELECT subject, relation FROM outside_friends WHERE user_id = $1")
            .bind(me)
            .fetch_all(&mut *tx)
            .await?
            .into_iter()
            .collect();
    for (p, relation) in away {
        match (before.get(&p.sub).map(String::as_str), relation) {
            (None, "incoming") => news.push((None, p.name.clone(), false)),
            (Some("outgoing"), "friend") => news.push((None, p.name.clone(), true)),
            _ => {}
        }
        sqlx::query(
            "INSERT INTO outside_friends (user_id, subject, name, avatar_url, relation, since) VALUES ($1,$2,$3,$4,$5,$6)
             ON CONFLICT (user_id, subject) DO UPDATE SET name = $3, avatar_url = $4, relation = $5, since = $6",
        )
        .bind(me)
        .bind(&p.sub)
        .bind(p.name.chars().take(200).collect::<String>())
        .bind(p.picture.as_deref().filter(|u| u.starts_with("https://") || u.starts_with("http://")))
        .bind(relation)
        .bind(p.since)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(news)
}

/// Отдаёт провайдеру дружбы и запросы, о которых знают только здесь.
async fn share(st: &AppState, me: Uuid) -> AppResult<()> {
    let rows: Vec<(Uuid, bool)> = sqlx::query_as(
        "SELECT * FROM (SELECT friend_id, true FROM friendships WHERE user_id = $1 AND NOT shared
            UNION ALL SELECT to_id, false FROM friend_requests WHERE from_id = $1 AND NOT shared AND NOT declined) x LIMIT $2",
    )
    .bind(me)
    .bind(BATCH)
    .fetch_all(&st.db)
    .await?;
    for (other, friends) in rows {
        let Some((oidc, a, b)) = both(st, me, other).await? else { continue };
        let mut now = oidc.befriend(&a, &b).await;
        // Здесь согласны оба, значит и там
        if friends && matches!(now, Ok(Relation::Outgoing)) {
            now = oidc.befriend(&b, &a).await;
        }
        match now {
            Ok(Relation::Friend) => {
                let mut tx = st.db.begin().await?;
                guard(&mut tx).await?;
                link(&mut tx, me, other, true).await?;
                tx.commit().await?;
            }
            Ok(Relation::Outgoing) => {
                sqlx::query("UPDATE friend_requests SET shared = true WHERE from_id = $1 AND to_id = $2")
                    .bind(me)
                    .bind(other)
                    .execute(&st.db)
                    .await?;
            }
            Err(NoFriends::Down(e)) => {
                tracing::warn!(error = format!("{e:#}"), "cannot share friends with the provider");
                break;
            }
            Err(_) => {}
        }
    }
    Ok(())
}

/// Сверяет списки тех, кто сейчас на связи: о запросе в друзья узнают, не открывая страницы.
pub async fn refresh(st: AppState) {
    if st.oidc().is_none() {
        return;
    }
    for id in st.live.people() {
        if let Err(e) = sync(&st, id, ROUND).await {
            tracing::error!(error = %e, "cannot refresh friends");
        }
    }
}

/// Ссылка, по которой человека добавляют в друзья. Меняют её на стороне провайдера, поэтому помним недолго.
pub async fn invite(st: &AppState, me: Uuid) -> AppResult<Option<String>> {
    let links = || st.friends.links.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, url)) = links().get(&me)
        && at.elapsed() < ROUND
    {
        return Ok(Some(url.clone()));
    }
    let Some((oidc, _, sub)) = account(st, me).await? else { return Ok(None) };
    let url = oidc.friend_link(&sub).await.ok();
    if let Some(url) = &url {
        links().insert(me, (Instant::now(), url.clone()));
    }
    Ok(url)
}

// ─── Правки ───

/// Тот, о ком речь: человек этого сервера или друг с провайдера, которого здесь нет.
enum Other {
    Here,
    Outside(String),
}
async fn other(st: &AppState, me: Uuid, id: Uuid) -> AppResult<Other> {
    if sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE id = $1)").bind(id).fetch_one(&st.db).await? {
        return Ok(Other::Here);
    }
    let sub: Option<String> = sqlx::query_scalar("SELECT subject FROM outside_friends WHERE id = $1 AND user_id = $2")
        .bind(id)
        .bind(me)
        .fetch_optional(&st.db)
        .await?;
    sub.map(Other::Outside).ok_or(AppError::NotFound)
}
fn unreachable(e: &NoFriends) -> AppError {
    match e {
        NoFriends::Down(e) => {
            tracing::warn!(error = format!("{e:#}"), "cannot change friends");
            AppError::Unavailable("общий список друзей не отвечает, попробуйте чуть позже".into())
        }
        _ => AppError::Conflict {
            code: "friends_login", message: "войдите заново, чтобы менять общий список друзей".into()
        },
    }
}

/// Заблокированный и гость для этого человека всё равно что не существуют.
async fn meet(st: &AppState, me: Uuid, id: Uuid) -> AppResult<()> {
    let meets: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT EXISTS (SELECT 1 FROM users u WHERE u.id = $2 AND {MEETS})")))
        .bind(me)
        .bind(id)
        .fetch_one(&st.db)
        .await?;
    if meets { Ok(()) } else { Err(AppError::NotFound) }
}

/// Запрос в друзья или согласие на встречный.
pub async fn add(st: &AppState, me: Uuid, my_name: &str, id: Uuid) -> AppResult<Relation> {
    if me == id {
        return Err(bad("с собой дружить не нужно"));
    }
    let turn = st.friends.turn(me);
    let mut last = turn.lock().await;
    match other(st, me, id).await? {
        Other::Outside(sub) => {
            let (oidc, _, mine) = account(st, me).await?.ok_or(AppError::NotFound)?;
            let now = oidc.befriend(&mine, &sub).await.map_err(|e| unreachable(&e))?;
            if now == Relation::Friend {
                sqlx::query("UPDATE outside_friends SET relation = 'friend', since = now() WHERE id = $1").bind(id).execute(&st.db).await?;
            }
            *last = None;
            Ok(now)
        }
        Other::Here => {
            meet(st, me, id).await?;
            // Провайдер не ответил или человек не дал ему согласия — подружатся здесь, а туда уйдёт при сверке
            let there = match both(st, me, id).await? {
                Some((oidc, a, b)) => oidc.befriend(&a, &b).await.ok(),
                None => None,
            };
            let mut tx = st.db.begin().await?;
            guard(&mut tx).await?;
            let already = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM friendships WHERE user_id = $1 AND friend_id = $2)")
                .bind(me)
                .bind(id)
                .fetch_one(&mut *tx)
                .await?;
            let wanted: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM friend_requests WHERE from_id = $2 AND to_id = $1)")
                .bind(me)
                .bind(id)
                .fetch_one(&mut *tx)
                .await?;
            let friends = already || wanted || there == Some(Relation::Friend);
            let mut asked = 0;
            if friends {
                link(&mut tx, me, id, there == Some(Relation::Friend)).await?;
            } else {
                asked = sqlx::query(
                    "INSERT INTO friend_requests (from_id, to_id, shared, told) VALUES ($1, $2, $3, true) ON CONFLICT DO NOTHING",
                )
                .bind(me)
                .bind(id)
                .bind(there.is_some())
                .execute(&mut *tx)
                .await?
                .rows_affected();
            }
            tx.commit().await?;
            if friends && !already || asked > 0 {
                tell(st, id, Some(me), my_name, friends).await;
            }
            *last = None;
            Ok(if friends { Relation::Friend } else { Relation::Outgoing })
        }
    }
}

/// Перестать дружить, отклонить запрос или отозвать свой.
pub async fn remove(st: &AppState, me: Uuid, id: Uuid) -> AppResult<()> {
    let turn = st.friends.turn(me);
    let mut last = turn.lock().await;
    *last = None;
    if let Other::Outside(sub) = other(st, me, id).await? {
        let (oidc, _, mine) = account(st, me).await?.ok_or(AppError::NotFound)?;
        oidc.unfriend(&mine, &sub).await.map_err(|e| unreachable(&e))?;
        sqlx::query("DELETE FROM outside_friends WHERE id = $1 AND user_id = $2").bind(id).bind(me).execute(&st.db).await?;
        return Ok(());
    }
    if let Some((oidc, a, b)) = both(st, me, id).await?
        && let Err(e) = oidc.unfriend(&a, &b).await
    {
        let shared: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM friendships WHERE shared AND user_id = $1 AND friend_id = $2)
                OR EXISTS (SELECT 1 FROM friend_requests WHERE shared AND (from_id, to_id) IN (($1, $2), ($2, $1)))",
        )
        .bind(me)
        .bind(id)
        .fetch_one(&st.db)
        .await?;
        // Убрать только здесь нельзя: общий список вернул бы его при первой же сверке
        if shared && !matches!(e, NoFriends::Off) {
            return Err(unreachable(&e));
        }
    }
    drop_here(st, me, id).await?;
    Ok(())
}
/// Разрывает дружбу с тем, кого заблокировали. Молчание провайдера не помеха: сверка заблокированных пропускает.
pub async fn part(st: &AppState, me: Uuid, id: Uuid) -> AppResult<()> {
    match remove(st, me, id).await {
        Err(AppError::Unavailable(_) | AppError::Conflict { .. }) => Ok(drop_here(st, me, id).await?),
        r => r,
    }
}
async fn drop_here(st: &AppState, me: Uuid, id: Uuid) -> sqlx::Result<()> {
    let mut tx = st.db.begin().await?;
    guard(&mut tx).await?;
    sqlx::query("DELETE FROM friendships WHERE (user_id, friend_id) IN (($1, $2), ($2, $1))").bind(me).bind(id).execute(&mut *tx).await?;
    sqlx::query("DELETE FROM friend_requests WHERE from_id = $1 AND to_id = $2").bind(me).bind(id).execute(&mut *tx).await?;
    sqlx::query("UPDATE friend_requests SET declined = true WHERE from_id = $2 AND to_id = $1").bind(me).bind(id).execute(&mut *tx).await?;
    tx.commit().await
}
