//! Сеть вкуса (`crates/taste`): собирает из базы, что люди досмотрели, оценили и бросили, учит по ночам и по кнопке и
//! хранит версии. Включена сеть, только пока на свежих данных она точнее правил; нет её — рекомендации работают без неё.

use std::{
    collections::{HashMap, HashSet},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use anyhow::Context;
use chrono::{DateTime, Local, NaiveTime, TimeDelta, Utc};
use dalycinema_taste::{
    ENOUGH, Item, Meanings, MediaKind, Model, Net, Past, Role, Scores, Shown, Signal, SignalKind, Verdict, Viewing, World,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgPool, types::Json};
use uuid::Uuid;

use super::taste::{OPINION, opinion};
use crate::{AppState, error::AppResult};

/// Дело в расписании
pub const TASK: &str = "taste";
/// Час, когда сервер скорее всего никому не нужен
const NIGHT: u32 = 4;
/// Одни и те же действия дают одну и ту же сеть
const SEED: u64 = 20_261_222;
/// Ночью учимся заново, если прибавилось столько исходов
const NEWS: i32 = 10;
/// …или прошло столько дней: старое весит меньше, а проверяется сеть на новом
const STALE_DAYS: i64 = 7;
/// Просмотр короче — случайное нажатие
const GLANCE_MS: i64 = 60_000;
/// Сколько версий храним кроме включённой
const KEEP: i64 = 5;
/// Подсчёт исходов для управления: страница спрашивает часто, а меняется он медленно
const COUNT_AGE: Duration = Duration::from_secs(60);

/// Включённая сеть в памяти.
#[derive(Default)]
pub struct Cache {
    state: Mutex<State>,
    learning: AtomicBool,
}
#[derive(Default)]
struct State {
    /// Прочитано ли из базы. Внутри: сети нет, веса не читаются или сеть
    net: Option<Option<Result<Arc<Net>, String>>>,
    rows: Option<(Instant, usize)>,
}
impl Cache {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Сеть, которая сейчас включена. Нет её или веса не читаются — `None`, и всё решают правила.
pub async fn current(st: &AppState) -> Option<Arc<Net>> {
    open(st).await.inspect_err(|e| tracing::error!(error = %e, "cannot read the taste network")).ok()??.ok()
}

async fn open(st: &AppState) -> sqlx::Result<Option<Result<Arc<Net>, String>>> {
    if let Some(known) = &st.network.state().net {
        return Ok(known.clone());
    }
    let saved: Option<(i32, Vec<u8>)> =
        sqlx::query_as("SELECT version, weights FROM taste_networks WHERE active").fetch_optional(&st.db).await?;
    let net = saved.map(|(version, weights)| {
        Net::from_bytes(&weights).map(Arc::new).inspect_err(|e| tracing::warn!(version, error = e, "the taste network does not open"))
    });
    st.network.state().net = Some(net.clone());
    Ok(net)
}

/// Что человек делал — для [`dalycinema_taste::Person`]: тем же путём, каким это видит обучение.
pub async fn past(db: &PgPool, user: Uuid) -> sqlx::Result<Past> {
    Ok(pasts(db, Some(user)).await?.pop().unwrap_or_default())
}

/// Номера тайтлов в `feedback` и `impressions` — в наши: свой тайтл важнее такого же из `universe`.
const KEYS: &str = "WITH keys AS (
    SELECT DISTINCT ON (source, kind, external_id) * FROM (
        SELECT 0 AS far, 'tmdb' AS source, kind, tmdb_id::text AS external_id, id FROM titles WHERE tmdb_id IS NOT NULL
        UNION ALL SELECT 0, 'anilist', kind, anilist_id::text, id FROM titles WHERE anilist_id IS NOT NULL
        UNION ALL SELECT 0, 'tvmaze', kind, tvmaze_id::text, id FROM titles WHERE tvmaze_id IS NOT NULL
        UNION ALL SELECT 0, 'library', kind, id::text, id FROM titles
        UNION ALL SELECT 1, source, kind, external_id::text, id FROM universe
    ) x ORDER BY source, kind, external_id, far) ";

/// Действия людей (или одного). Что было до «начать заново», не считается.
async fn pasts(db: &PgPool, user: Option<Uuid>) -> sqlx::Result<Vec<Past>> {
    let mut by: HashMap<Uuid, Past> = HashMap::new();
    // Гость завтра исчезнет, а оценки у него чужие: общую сеть он не учит
    let guests: HashSet<Uuid> =
        sqlx::query_scalar("SELECT id FROM users WHERE guest AND $1::uuid IS NULL").bind(user).fetch_all(db).await?.into_iter().collect();
    let since: HashMap<Uuid, i64> = sqlx::query_as::<_, (Uuid, DateTime<Utc>)>(
        "SELECT user_id, since FROM taste_state WHERE since IS NOT NULL AND ($1::uuid IS NULL OR user_id = $1)",
    )
    .bind(user)
    .fetch_all(db)
    .await?
    .into_iter()
    .map(|(u, at)| (u, at.timestamp()))
    .collect();
    let counts = |u: Uuid, at: i64| since.get(&u).is_none_or(|s| at >= *s);

    // (человек, тайтл, серия, начало, конец, просмотрено, вся длина, досмотрено, отмечено рукой)
    type Watch = (Uuid, Uuid, Option<Uuid>, DateTime<Utc>, DateTime<Utc>, i64, i64, bool, bool);
    let watched: Vec<Watch> = sqlx::query_as(
        "SELECT l.user_id, l.title_id, l.episode_id, l.started_at, l.ended_at, l.watched_ms, coalesce(nullif(w.duration_ms, 0), e.runtime_ms, t.runtime_ms, 0), l.completed, false
         FROM watch_log l JOIN titles t ON t.id = l.title_id LEFT JOIN episodes e ON e.id = l.episode_id
         LEFT JOIN watch_state w ON w.user_id = l.user_id AND w.title_id = l.title_id AND w.episode_id IS NOT DISTINCT FROM l.episode_id
         WHERE (l.completed OR l.watched_ms >= $2) AND coalesce(e.season, 1) > 0 AND ($1::uuid IS NULL OR l.user_id = $1)
         UNION ALL
         SELECT w.user_id, w.title_id, w.episode_id, w.updated_at, w.updated_at, w.position_ms, w.duration_ms, w.watched, true
         FROM watch_state w LEFT JOIN episodes e ON e.id = w.episode_id
         WHERE coalesce(e.season, 1) > 0 AND ($1::uuid IS NULL OR w.user_id = $1) AND NOT EXISTS (SELECT 1 FROM watch_log l
             WHERE l.user_id = w.user_id AND l.title_id = w.title_id AND l.episode_id IS NOT DISTINCT FROM w.episode_id AND (l.completed OR NOT w.watched))",
    )
    .bind(user)
    .bind(GLANCE_MS)
    .fetch_all(db)
    .await?;
    let episodes: HashMap<Uuid, i32> = sqlx::query_as(
        "SELECT t.id, greatest(count(e.id), 1)::int FROM titles t LEFT JOIN episodes e ON e.title_id = t.id AND e.season > 0 WHERE t.kind = 'series' GROUP BY t.id",
    )
    .fetch_all(db)
    .await?
    .into_iter()
    .collect();
    for (u, item, episode, from, to, ms, whole, done, by_hand) in watched {
        if !counts(u, from.timestamp()) {
            continue;
        }
        let past = by.entry(u).or_default();
        if let Some(n) = episodes.get(&item) {
            past.episodes.insert(item, n.unsigned_abs());
        }
        let share = if whole > 0 { (ms as f32 / whole as f32).clamp(0.0, 1.0) } else { 0.0 };
        past.viewings.push(Viewing { item, episode, from_unix: from.timestamp(), to_unix: to.timestamp(), share, done, by_hand });
    }

    type Mark = (Uuid, Uuid, bool, Option<DateTime<Utc>>, i16, Option<i16>, Option<DateTime<Utc>>);
    let marks: Vec<Mark> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT user_id, title_id, in_list, listed_at, {OPINION} FROM user_titles
         WHERE (in_list OR score IS NOT NULL OR opinion(liked, score, status) <> 0) AND ($1::uuid IS NULL OR user_id = $1)"
    )))
    .bind(user)
    .fetch_all(db)
    .await?;
    for (u, item, listed, listed_at, liked, exact, said_at) in marks {
        let list = [listed.then_some((listed_at, SignalKind::Listed)), opinion(liked, exact).map(|kind| (said_at, kind))];
        for (at, kind) in list.into_iter().flatten() {
            // Когда — неизвестно: во вкусе учтём, а учиться на этом нельзя
            let at_unix = at.map_or(0, |a| a.timestamp());
            if counts(u, at_unix) {
                let past = by.entry(u).or_default();
                let list = if at.is_some() { &mut past.marks } else { &mut past.answers };
                list.push(Signal { item, kind, at_unix });
            }
        }
    }

    let answers: Vec<(Uuid, Uuid, String, bool, DateTime<Utc>)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{KEYS} SELECT f.user_id, k.id, f.value, f.onboarding, f.at FROM feedback f JOIN keys k USING (source, kind, external_id) WHERE $1::uuid IS NULL OR f.user_id = $1"
    )))
    .bind(user)
    .fetch_all(db)
    .await?;
    for (u, item, value, onboarding, at) in answers {
        let kind = match value.as_str() {
            "more" | "liked" => SignalKind::Liked,
            "hide" => SignalKind::Hidden,
            _ => SignalKind::Disliked,
        };
        if counts(u, at.timestamp()) {
            let past = by.entry(u).or_default();
            let list = if onboarding { &mut past.answers } else { &mut past.marks };
            list.push(Signal { item, kind, at_unix: at.timestamp() });
        }
    }

    // (человек, тайтл, впервые, в последний раз, в скольких днях)
    type Seen = (Uuid, Uuid, DateTime<Utc>, DateTime<Utc>, i64);
    let shown: Vec<Seen> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{KEYS} SELECT i.user_id, k.id, min(i.shown_at), max(i.shown_at), count(DISTINCT i.shown_at::date) FROM impressions i JOIN keys k USING (source, kind, external_id)
         WHERE $1::uuid IS NULL OR i.user_id = $1 GROUP BY 1, 2 HAVING count(coalesce(i.opened_at, i.watched_at, i.hidden_at)) = 0"
    )))
    .bind(user)
    .fetch_all(db)
    .await?;
    for (u, item, first, last, days) in shown {
        if counts(u, first.timestamp()) {
            let days = u32::try_from(days).unwrap_or(0);
            by.entry(u).or_default().shown.push(Shown { item, first_unix: first.timestamp(), last_unix: last.timestamp(), days });
        }
    }
    let mut list: Vec<(Uuid, Past)> = by.into_iter().filter(|x| !guests.contains(&x.0)).collect();
    list.sort_unstable_by_key(|x| x.0);
    Ok(list.into_iter().map(|x| x.1).collect())
}

/// Все тайтлы, о которых люди могли что-то сказать: и свои, и из `universe`, даже если файлов уже нет.
async fn world(db: &PgPool) -> anyhow::Result<World> {
    #[derive(sqlx::FromRow)]
    struct Row {
        id: Uuid,
        kind: String,
        anime: bool,
        year: Option<i32>,
        genres: Vec<String>,
        keywords: Vec<String>,
        studios: Vec<String>,
        countries: Vec<String>,
        runtime_ms: Option<i64>,
        rating: Option<f32>,
        votes: Option<i32>,
        added_at: Option<DateTime<Utc>>,
        people: Json<Vec<Credit>>,
    }
    #[derive(Deserialize)]
    struct Credit {
        name: String,
        #[serde(default)]
        job: String,
    }
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT t.id, t.kind, t.anime, t.year, t.genres, t.keywords, t.studios, t.countries, t.runtime_ms, t.rating, t.votes, t.added_at,
             coalesce((SELECT jsonb_agg(jsonb_build_object('name', p.name, 'job', c.job) ORDER BY c.ord, p.id) FROM credits c JOIN people p ON p.id = c.person_id WHERE c.title_id = t.id), '[]') AS people
         FROM titles t
         UNION ALL
         SELECT id, kind, anime, year, genres, keywords, studios, countries, runtime_ms, rating, votes, NULL, people FROM universe
         ORDER BY id",
    )
    .fetch_all(db)
    .await?;
    let items: Vec<Item> = rows
        .into_iter()
        .map(|r| Item {
            id: r.id,
            kind: if r.kind == "movie" { MediaKind::Movie } else { MediaKind::Series },
            anime: r.anime,
            year: r.year,
            genres: r.genres,
            keywords: r.keywords,
            people: r.people.0.into_iter().map(|c| (c.name, role(&c.job))).collect(),
            studios: r.studios,
            countries: r.countries,
            runtime_ms: r.runtime_ms,
            rating: r.rating,
            votes: r.votes.unwrap_or(0).max(0) as u32,
            added_at_unix: r.added_at.map_or(0, |a| a.timestamp()),
        })
        .collect();
    let vectors: Vec<(Uuid, Vec<f32>)> =
        sqlx::query_as("SELECT coalesce(title_id, universe_id), vector::real[] FROM meanings").fetch_all(db).await?;
    let ready = tokio::task::spawn_blocking(move || World {
        model: Arc::new(Model::build(items)),
        meanings: Arc::new(Meanings::new(vectors.into_iter().collect())),
    });
    Ok(ready.await?)
}

fn role(job: &str) -> Role {
    match job {
        "Режиссёр" | "Создатель" => Role::Director,
        "Сценарист" | "Автор оригинала" => Role::Writer,
        "Актёр" => Role::Actor,
        _ => Role::Other,
    }
}

/// Оценки версии в базе.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Metrics {
    network: Scores,
    rules: Scores,
    confidence: f64,
    /// Одна на всех и с поправкой для каждого; `personal` — включена ли поправка
    common: Scores,
    own: Scores,
    personal: bool,
}

/// Пока жив — «учится».
struct Learning<'a>(&'a AtomicBool);
impl Drop for Learning<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// По расписанию: учит, если с прошлого раза есть чему учиться.
pub async fn night(st: &AppState) -> anyhow::Result<()> {
    let last: Option<(DateTime<Utc>, i32)> =
        sqlx::query_as("SELECT trained_at, rows FROM taste_networks ORDER BY version DESC LIMIT 1").fetch_optional(&st.db).await?;
    if let Some((at, rows)) = last
        && Utc::now() - at < TimeDelta::days(STALE_DAYS)
        && (count(st).await? as i32 - rows).abs() < NEWS
    {
        return Ok(());
    }
    train(st).await
}

/// Учит новую версию и включает её, если она точнее правил. Уже идёт — ничего не делает.
pub async fn train(st: &AppState) -> anyhow::Result<()> {
    if st.network.learning.swap(true, Ordering::AcqRel) {
        return Ok(());
    }
    let _learning = Learning(&st.network.learning);
    let started = Instant::now();
    let people = pasts(&st.db, None).await?;
    let world = world(&st.db).await?;
    let old = current(st).await;
    let now = Utc::now().timestamp();
    let done = quietly(move || dalycinema_taste::study(&world, &people, now, old.as_deref(), SEED)).await?;
    st.network.state().rows = Some((Instant::now(), done.rows));

    let mut tx = st.db.begin().await?;
    if done.verdict != Verdict::Current {
        sqlx::query("UPDATE taste_networks SET active = false WHERE active").execute(&mut *tx).await?;
    }
    if let Some(net) = &done.net {
        let metrics = Metrics {
            network: done.network,
            rules: done.rules,
            confidence: done.confidence,
            common: done.common,
            own: done.own,
            personal: net.personal(),
        };
        sqlx::query("INSERT INTO taste_networks (active, rows, metrics, note, weights) VALUES ($1, $2, $3, $4, $5)")
            .bind(done.verdict == Verdict::New)
            .bind(done.rows as i32)
            .bind(Json(metrics))
            .bind(&done.note)
            .bind(net.to_bytes())
            .execute(&mut *tx)
            .await?;
        sqlx::query(
            "DELETE FROM taste_networks WHERE NOT active AND version NOT IN (SELECT version FROM taste_networks WHERE NOT active ORDER BY version DESC LIMIT $1)",
        )
        .bind(KEEP)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    // Прочтётся заново при первой же рекомендации
    st.network.state().net = None;
    tracing::info!(
        rows = done.rows,
        held = done.held,
        verdict = ?done.verdict,
        network = done.network.auc,
        rules = done.rules.auc,
        confidence = done.confidence,
        common = done.common.auc,
        own = done.own.auc,
        took_ms = started.elapsed().as_millis() as u64,
        "taste network trained"
    );
    Ok(())
}

/// Считает в отдельном потоке, который уступает всем остальным: просмотр важнее.
async fn quietly<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> anyhow::Result<T> {
    let (tell, told) = tokio::sync::oneshot::channel();
    std::thread::Builder::new().name("taste".into()).spawn(move || {
        // Только в Linux приоритет бывает у одного потока, а не у всего сервера
        #[cfg(target_os = "linux")]
        if let Err(e) = rustix::process::setpriority_process(None, 19) {
            tracing::debug!(error = %e, "cannot lower the priority of training");
        }
        let _ = tell.send(work());
    })?;
    told.await.context("training has crashed")
}

/// Сколько исходов известно.
async fn count(st: &AppState) -> sqlx::Result<usize> {
    if let Some((at, n)) = st.network.state().rows
        && at.elapsed() < COUNT_AGE
    {
        return Ok(n);
    }
    let n = dalycinema_taste::count(&pasts(&st.db, None).await?, Utc::now().timestamp());
    st.network.state().rows = Some((Instant::now(), n));
    Ok(n)
}

/// Часть `network` ответа `GET /api/admin/taste`.
pub async fn admin(st: &AppState) -> AppResult<Value> {
    type Saved = (i32, DateTime<Utc>, bool, i32, Json<Metrics>, Option<String>);
    let saved: Vec<Saved> =
        sqlx::query_as("SELECT version, trained_at, active, rows, metrics, note FROM taste_networks ORDER BY version DESC")
            .fetch_all(&st.db)
            .await?;
    let versions: Vec<Value> = saved
        .iter()
        .map(|(version, at, active, rows, Json(m), note)| {
            json!({ "version": version, "trainedAt": at, "active": active, "rows": rows, "network": m.network.auc, "rules": m.rules.auc,
                "confidence": m.confidence, "personal": m.personal, "note": note })
        })
        .collect();
    let rows = count(st).await?;
    let (state, note) = match open(st).await? {
        Some(Ok(_)) => ("on", None),
        Some(Err(e)) => ("rules", Some(format!("Сохранённая сеть не открылась ({e}). Обучите её заново"))),
        None if rows < ENOUGH => ("off", dalycinema_taste::shortage(rows)),
        None => match saved.first() {
            Some(last) => ("rules", last.5.clone()),
            None => ("off", Some("Данных достаточно. Сеть обучится ближайшей ночью или по кнопке".into())),
        },
    };
    let state = if st.network.learning.load(Ordering::Acquire) { "learning" } else { state };
    let active = saved.iter().position(|s| s.2).map(|i| versions[i].clone());
    Ok(
        json!({ "state": state, "active": active, "versions": versions, "rows": rows, "needed": ENOUGH, "note": note.map(crate::tell::say) }),
    )
}

/// Сколько ждать до ближайшей ночи по часам сервера.
pub fn until_night() -> Duration {
    let now = Local::now().naive_local();
    let at = NaiveTime::from_hms_opt(NIGHT, 0, 0).unwrap_or_default();
    let mut next = now.date().and_time(at);
    if next <= now {
        next += TimeDelta::days(1);
    }
    (next - now).to_std().unwrap_or(Duration::from_secs(24 * 3600))
}
