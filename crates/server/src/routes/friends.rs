//! Друзья: список, запросы, страница друга, «посоветовать» и «зовём смотреть вместе».

use std::{collections::HashMap, time::Duration};

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{get, post},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{
    catalog::{Card, cards},
    like,
    safety::MEETS,
};
use crate::{
    AppState, access,
    auth::{User, Viewer},
    error::{AppError, AppResult, Body, bad},
    friends::{self, Shared},
    notices::{self, Data, Event, Kind},
    oidc::Relation,
};

/// Столько слов уместится в уведомлении
const NOTE: usize = 200;
/// Открытая страница сверяет список не чаще
const FRESH: Duration = Duration::from_secs(20);

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/friends", get(list))
        .route("/api/friends/search", get(search))
        .route("/api/friends/{id}", get(one).put(add).delete(remove))
        .route("/api/friends/{id}/advice", post(advise))
        .route("/api/titles/{id}/friends", get(of_title))
        .route("/api/rooms/{id}/invite", post(invite))
}

/// Кому открыт сервер.
const ACTIVE: &str = "u.blocked_at IS NULL AND NOT u.hub_closed AND (u.access_until IS NULL OR u.access_until > now()) AND (cardinality(u.roles) > 0 OR u.idp_admin)";
const SEEN: &str = "coalesce((u.settings->>'friendsSee')::boolean, true)";
/// Приватная сессия: что он делает сейчас, не видно никому.
pub(super) const PRIVATE: &str = "coalesce((u.settings->>'privateSession')::boolean, false)";

#[derive(sqlx::FromRow)]
struct Row {
    id: Uuid,
    name: String,
    avatar_url: Option<String>,
    since: DateTime<Utc>,
    /// Есть ли у него доступ к этому серверу
    here: bool,
    /// Разрешил ли видеть, что делает
    open: bool,
    private: bool,
    last_seen_at: Option<DateTime<Utc>>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Watching {
    title: Card,
    episode: Option<String>,
    /// Комната, куда можно войти
    room_id: Option<Uuid>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Friend {
    id: Uuid,
    name: String,
    avatar_url: Option<String>,
    since: DateTime<Utc>,
    here: bool,
    online: bool,
    last_seen_at: Option<DateTime<Utc>>,
    watching: Option<Watching>,
}

/// Друзья этого человека на сервере. `$1` — чьи, `$2` — только этот.
async fn rows(st: &AppState, me: Uuid, only: Option<Uuid>) -> sqlx::Result<Vec<Row>> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT u.id, u.name, u.avatar_url, f.since, {ACTIVE} AS here, {SEEN} AS open, {PRIVATE} AS private, u.last_seen_at
         FROM friendships f JOIN users u ON u.id = f.friend_id WHERE f.user_id = $1 AND ($2::uuid IS NULL OR u.id = $2) ORDER BY lower(u.name), u.id"
    )))
    .bind(me)
    .bind(only)
    .fetch_all(&st.db)
    .await
}
/// Добавляет то, что видно прямо сейчас. Чего человеку не открыть, того он не увидит и у друга.
async fn alive(st: &AppState, u: &User, rows: Vec<Row>) -> AppResult<Vec<Friend>> {
    let open: Vec<Uuid> = rows.iter().filter(|r| r.open && r.here && !r.private).map(|r| r.id).collect();
    // Кто смотрит вместе, виден по комнате: туда можно войти
    let mut now: HashMap<Uuid, (Uuid, Option<String>, Option<Uuid>)> = HashMap::new();
    for s in st.sessions.live().into_iter().filter(|s| open.contains(&s.user_id) && !s.extra) {
        now.insert(s.user_id, (s.title_id, s.episode.clone(), None));
    }
    for room in st.rooms.all() {
        for p in room.view().people.iter().filter(|p| open.contains(&p.id)) {
            let episode = now.get(&p.id).filter(|n| n.0 == room.title_id).and_then(|n| n.1.clone());
            now.insert(p.id, (room.title_id, episode, Some(room.id)));
        }
    }
    let mut titles: Vec<Uuid> = now.values().map(|n| n.0).collect();
    titles.sort_unstable();
    titles.dedup();
    let titles: HashMap<Uuid, Card> = cards(&st.db, u, &titles).await?.into_iter().map(|c| (c.id, c)).collect();
    Ok(rows
        .into_iter()
        .map(|r| {
            let watching = now
                .remove(&r.id)
                .and_then(|(title, episode, room_id)| Some(Watching { title: titles.get(&title)?.clone(), episode, room_id }));
            let open = r.open && r.here && !r.private;
            Friend {
                online: open && (watching.is_some() || st.live.here(r.id)),
                last_seen_at: r.last_seen_at.filter(|_| open),
                id: r.id,
                name: r.name,
                avatar_url: r.avatar_url,
                since: r.since,
                here: r.here,
                watching,
            }
        })
        .collect())
}

#[derive(Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
struct Brief {
    id: Uuid,
    name: String,
    avatar_url: Option<String>,
    since: DateTime<Utc>,
}
/// Люди в списке: и здешние, и те, кого знает только провайдер.
async fn briefs(st: &AppState, me: Uuid, relation: &str, here: &str) -> sqlx::Result<Vec<Brief>> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT * FROM ({here} UNION ALL SELECT id, name, avatar_url, since FROM outside_friends WHERE user_id = $1 AND relation = $2) x ORDER BY since DESC, id"
    )))
    .bind(me)
    .bind(relation)
    .fetch_all(&st.db)
    .await
}

async fn list(State(st): State<AppState>, Viewer(u): Viewer) -> AppResult<Json<Value>> {
    let shared = friends::sync(&st, u.id, FRESH).await?;
    let friends = alive(&st, &u, rows(&st, u.id, None).await?).await?;
    let away = briefs(&st, u.id, "friend", "SELECT id, name, avatar_url, created_at AS since FROM users WHERE false").await?;
    let ask = |mine: &str, theirs: &str, more: &str| {
        format!(
            "SELECT u.id, u.name, u.avatar_url, r.since FROM friend_requests r JOIN users u ON u.id = r.{theirs} WHERE r.{mine} = $1 {more}"
        )
    };
    let incoming = briefs(&st, u.id, "incoming", &ask("to_id", "from_id", "AND NOT r.declined")).await?;
    let outgoing = briefs(&st, u.id, "outgoing", &ask("from_id", "to_id", "")).await?;
    Ok(Json(json!({
        "shared": shared, "provider": st.oidc().map(|o| o.config.title.clone()),
        "link": if shared == Shared::On { friends::invite(&st, u.id).await? } else { None },
        "friends": friends, "away": away, "incoming": incoming, "outgoing": outgoing,
    })))
}

#[derive(Deserialize)]
struct Find {
    q: String,
}
/// Люди этого сервера по имени. Весь список не отдаём: для этого есть управление. Гостю не отдаём никого.
async fn search(State(st): State<AppState>, Viewer(u): Viewer, Query(f): Query<Find>) -> AppResult<Json<Vec<Value>>> {
    if u.guest || f.q.trim().chars().count() < 2 {
        return Ok(Json(vec![]));
    }
    st.limiter.person(u.id, "friends-search", 60)?;
    let rows: Vec<(Uuid, String, Option<String>, String)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT u.id, u.name, u.avatar_url, CASE WHEN EXISTS (SELECT 1 FROM friendships f WHERE f.user_id = $1 AND f.friend_id = u.id) THEN 'friend'
                WHEN EXISTS (SELECT 1 FROM friend_requests r WHERE r.from_id = u.id AND r.to_id = $1 AND NOT r.declined) THEN 'incoming'
                WHEN EXISTS (SELECT 1 FROM friend_requests r WHERE r.from_id = $1 AND r.to_id = u.id) THEN 'outgoing' ELSE 'none' END
         FROM users u WHERE u.id <> $1 AND {ACTIVE} AND {MEETS} AND u.name ILIKE $2 ORDER BY lower(u.name), u.id LIMIT 10"
    )))
    .bind(u.id)
    .bind(like(&f.q))
    .fetch_all(&st.db)
    .await?;
    Ok(Json(
        rows.into_iter()
            .map(|(id, name, avatar, relation)| json!({"id": id, "name": name, "avatarUrl": avatar, "relation": relation}))
            .collect(),
    ))
}

async fn add(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>) -> AppResult<Json<Value>> {
    st.limiter.person(u.id, "friends-add", 20)?;
    let relation = match friends::add(&st, u.id, &u.name, id).await? {
        Relation::Friend => "friend",
        Relation::Outgoing => "outgoing",
    };
    Ok(Json(json!({"relation": relation})))
}
async fn remove(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    friends::remove(&st, u.id, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Страница друга: что смотрит, что посмотрел и что ему понравилось.
async fn one(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>) -> AppResult<Json<Value>> {
    let row = rows(&st, u.id, Some(id)).await?.pop().ok_or(AppError::NotFound)?;
    let open = row.open && row.here;
    let friend = alive(&st, &u, vec![row]).await?.pop().ok_or(AppError::NotFound)?;
    let pick = async |sql: &'static str| -> AppResult<Vec<Card>> {
        if !open {
            return Ok(vec![]);
        }
        let ids: Vec<Uuid> = sqlx::query_scalar(sql).bind(id).fetch_all(&st.db).await?;
        Ok(cards(&st.db, &u, &ids).await?)
    };
    // Открыл на минуту и передумал — не посмотрел
    let recent = pick("SELECT title_id FROM watch_state WHERE user_id = $1 AND (watched OR position_ms > 120000) AND NOT private GROUP BY title_id ORDER BY max(updated_at) DESC LIMIT 24").await?;
    let loved =
        pick("SELECT title_id FROM user_titles WHERE user_id = $1 AND thumb(liked, score) > 0 ORDER BY greatest(liked_at, score_at) DESC NULLS LAST LIMIT 24")
            .await?;
    Ok(Json(json!({"friend": friend, "open": open, "recent": recent, "loved": loved})))
}

/// Кто из друзей смотрел этот тайтл или собирается.
async fn of_title(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>) -> AppResult<Json<Vec<Value>>> {
    access::title(&st.db, &u, id).await?;
    #[derive(sqlx::FromRow)]
    struct Seen {
        id: Uuid,
        name: String,
        avatar_url: Option<String>,
        started: bool,
        finished: bool,
        season: Option<i32>,
        number: Option<i32>,
        in_list: bool,
        liked: i16,
        score: Option<i16>,
    }
    let all: Vec<Seen> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT u.id, u.name, u.avatar_url, w.started, coalesce(w.finished, false) AS finished, l.season, l.number,
                coalesce(x.in_list, false) AS in_list, thumb(coalesce(x.liked, 0::smallint), x.score) AS liked, x.score
         FROM friendships f JOIN users u ON u.id = f.friend_id LEFT JOIN user_titles x ON x.user_id = u.id AND x.title_id = $2
         CROSS JOIN LATERAL (SELECT count(*) > 0 AS started, bool_or(watched) FILTER (WHERE episode_id IS NULL) AS finished, max(updated_at) AS at
            FROM watch_state WHERE user_id = u.id AND title_id = $2 AND (watched OR position_ms > 120000) AND NOT private) w
         LEFT JOIN LATERAL (SELECT e.season, e.number FROM watch_state s JOIN episodes e ON e.id = s.episode_id
            WHERE s.user_id = u.id AND s.title_id = $2 AND (s.watched OR s.position_ms > 120000) AND NOT s.private ORDER BY e.season DESC, e.number DESC LIMIT 1) l ON true
         WHERE f.user_id = $1 AND {ACTIVE} AND {SEEN} AND (w.started OR x.in_list OR x.liked <> 0 OR x.score IS NOT NULL) ORDER BY w.at DESC NULLS LAST, u.id LIMIT 30"
    )))
    .bind(u.id)
    .bind(id)
    .fetch_all(&st.db)
    .await?;
    Ok(Json(
        all.into_iter()
            .map(|s| {
                let state = if s.finished {
                    "watched"
                } else if s.started {
                    "watching"
                } else if s.in_list {
                    "planned"
                } else {
                    "watched"
                };
                let last = s.season.zip(s.number).map(|(season, number)| json!({"season": season, "number": number}));
                json!({"id": s.id, "name": s.name, "avatarUrl": s.avatar_url, "state": state, "last": last, "liked": s.liked, "score": s.score})
            })
            .collect(),
    ))
}

/// Друг, который сможет открыть этот тайтл.
async fn able(st: &AppState, u: &User, friend: Uuid, title: Uuid) -> AppResult<User> {
    if !friends::are(&st.db, u.id, friend).await? {
        return Err(AppError::NotFound);
    }
    let closed = || AppError::Conflict {
        code: "friend_closed", message: "этому другу такое кино на сервере не открыто".into()
    };
    let f = User::load(&st.db, &[friend]).await?.pop().ok_or(AppError::NotFound)?;
    if f.barred().is_err() || !f.is_admin() && f.roles.is_empty() {
        return Err(closed());
    }
    match access::title(&st.db, &f, title).await {
        Err(AppError::NotFound) => Err(closed()),
        r => r.map(|()| f),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Advice {
    title_id: Uuid,
    note: Option<String>,
}
async fn advise(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>, Body(b): Body<Advice>) -> AppResult<StatusCode> {
    st.limiter.person(u.id, "advice", 30)?;
    access::title(&st.db, &u, b.title_id).await?;
    let f = able(&st, &u, id, b.title_id).await?;
    let note = b.note.map(|n| n.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|n| !n.is_empty());
    if note.as_ref().is_some_and(|n| n.chars().count() > NOTE) {
        return Err(bad(format!("не больше {NOTE} символов")));
    }
    let data = Data { who: Some(u.name), by: Some(u.id), note, ..Data::default() };
    notices::tell(&st, &[f.id], Event { kind: Kind::Advice, title: Some(b.title_id), data }).await;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Invite {
    user_id: Uuid,
}
async fn invite(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>, Body(b): Body<Invite>) -> AppResult<StatusCode> {
    st.limiter.person(u.id, "room-invite", 30)?;
    let room = st.rooms.get(id)?;
    access::title(&st.db, &u, room.title_id).await?;
    if !room.view().people.iter().any(|p| p.id == u.id) {
        return Err(AppError::Forbidden("звать может тот, кто сам в комнате"));
    }
    let f = able(&st, &u, b.user_id, room.title_id).await?;
    let data = Data { who: Some(u.name), by: Some(u.id), room: Some(id), ..Data::default() };
    notices::tell(&st, &[f.id], Event { kind: Kind::Invite, title: Some(room.title_id), data }).await;
    Ok(StatusCode::NO_CONTENT)
}
