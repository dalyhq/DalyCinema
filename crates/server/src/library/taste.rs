//! Вкус: модель каталога живёт в памяти и пересобирается, когда каталог изменился.

use std::{
    collections::{HashMap, HashSet},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use chrono::{DateTime, Utc};
use dalycinema_taste::{Item, MediaKind, Model, Role, Signal, SignalKind};
use sqlx::PgPool;
use uuid::Uuid;

/// Сброс во время разбора библиотеки приходит на каждый тайтл: чаще раза в минуту не пересобираем
const MIN_AGE: Duration = Duration::from_secs(60);

#[derive(Default)]
pub struct Cache(Mutex<State>, AtomicU64);
#[derive(Default)]
struct State {
    model: Option<(Instant, Arc<Model>)>,
    dirty: bool,
}

impl Cache {
    pub fn reset(&self) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).dirty = true;
        self.1.fetch_add(1, Ordering::Relaxed);
    }
    /// Сколько раз каталог менялся: по этому числу видно, что посчитанное раньше устарело.
    pub fn changes(&self) -> u64 {
        self.1.load(Ordering::Relaxed)
    }

    pub async fn model(&self, db: &PgPool) -> sqlx::Result<Arc<Model>> {
        {
            let s = self.0.lock().unwrap_or_else(|e| e.into_inner());
            if let Some((at, m)) = &s.model
                && (!s.dirty || (at.elapsed() < MIN_AGE && m.len() > 50))
            {
                return Ok(m.clone());
            }
        }
        let items = load(db, true).await?;
        let m = Arc::new(tokio::task::spawn_blocking(move || Model::build(items)).await.map_err(|e| sqlx::Error::Protocol(e.to_string()))?);
        let mut s = self.0.lock().unwrap_or_else(|e| e.into_inner());
        s.dirty = false;
        s.model = Some((Instant::now(), m.clone()));
        Ok(m)
    }
}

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
    added_at: DateTime<Utc>,
}

pub fn role(job: &str) -> Role {
    match job {
        "Режиссёр" | "Создатель" => Role::Director,
        "Сценарист" | "Автор оригинала" => Role::Writer,
        "Актёр" => Role::Actor,
        _ => Role::Other,
    }
}

/// Свои тайтлы. `here` — только те, что можно включить.
pub async fn load(db: &PgPool, here: bool) -> sqlx::Result<Vec<Item>> {
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT id, kind, anime, year, genres, keywords, studios, countries, runtime_ms, rating, votes, added_at FROM titles t
         WHERE NOT $1 OR EXISTS (SELECT 1 FROM files f WHERE f.title_id = t.id AND f.kind = 'video' AND f.state = 'matched' AND NOT f.missing) ORDER BY id",
    )
    .bind(here)
    .fetch_all(db)
    .await?;
    let credits: Vec<(Uuid, String, String)> =
        sqlx::query_as("SELECT c.title_id, p.name, c.job FROM credits c JOIN people p ON p.id = c.person_id ORDER BY c.title_id, c.ord")
            .fetch_all(db)
            .await?;
    let mut people: HashMap<Uuid, Vec<(String, Role)>> = HashMap::new();
    for (title, name, job) in credits {
        people.entry(title).or_default().push((name, role(&job)));
    }
    Ok(rows
        .into_iter()
        .map(|r| Item {
            people: people.remove(&r.id).unwrap_or_default(),
            id: r.id,
            kind: if r.kind == "movie" { MediaKind::Movie } else { MediaKind::Series },
            anime: r.anime,
            year: r.year,
            genres: r.genres,
            keywords: r.keywords,
            studios: r.studios,
            countries: r.countries,
            runtime_ms: r.runtime_ms,
            rating: r.rating,
            votes: r.votes.unwrap_or(0).max(0) as u32,
            added_at_unix: r.added_at.timestamp(),
        })
        .collect())
}

/// Что ответ значит для вкуса.
pub fn answer(value: &str) -> SignalKind {
    match value {
        "more" | "liked" => SignalKind::Liked,
        "hide" => SignalKind::Hidden,
        _ => SignalKind::Disliked,
    }
}

/// Мнение по отметкам (таблица user_titles), его оценка 1…10, если она есть, и когда оно сказано — см. миграции 0021 и 0029.
pub const OPINION: &str = "opinion(liked, score, status) AS opinion, exact(liked, score) AS exact,
    CASE WHEN exact(liked, score) IS NOT NULL THEN score_at ELSE opinion_at(liked, liked_at, score, score_at, status, status_at) END AS opinion_at";

/// Что отметки значат для вкуса. Оценка точнее: десять — не то же, что восемь.
pub fn opinion(liked: i16, exact: Option<i16>) -> Option<SignalKind> {
    match (exact.and_then(|n| u8::try_from(n).ok()), liked) {
        (Some(n), _) => Some(SignalKind::Scored(n)),
        (None, 0) => None,
        (None, 1..) => Some(SignalKind::Liked),
        (None, _) => Some(SignalKind::Disliked),
    }
}

/// Сигналы человека и тайтлы, которые советовать не нужно: начатые, досмотренные, отвергнутые.
/// Что было до «начать заново», во вкус не идёт, но виденное виденным остаётся.
pub async fn signals(db: &PgPool, user: Uuid) -> sqlx::Result<(Vec<Signal>, HashSet<Uuid>)> {
    let mut out = Vec::new();
    let mut skip = HashSet::new();
    // (тайтл, в списке, когда добавлен, мнение, его оценка, когда сказано, статус, когда поставлен)
    type Mark = (Uuid, bool, Option<DateTime<Utc>>, i16, Option<i16>, Option<DateTime<Utc>>, Option<String>, Option<DateTime<Utc>>);
    let marks: Vec<Mark> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT title_id, in_list, listed_at, {OPINION}, status, status_at FROM user_titles WHERE user_id = $1"
    )))
    .bind(user)
    .fetch_all(db)
    .await?;
    let since: Option<DateTime<Utc>> =
        sqlx::query_scalar("SELECT since FROM taste_state WHERE user_id = $1").bind(user).fetch_optional(db).await?.flatten();
    let now = Utc::now();
    // Когда отметил — неизвестно: после «начать заново» такое не считается
    let unknown = if since.is_some() { DateTime::UNIX_EPOCH } else { now };
    // Просмотренное не здесь: о нём известно только со слов
    let mut told = HashMap::new();
    for (item, listed, listed_at, liked, exact, said_at, status, status_at) in marks {
        if listed {
            out.push(Signal { item, kind: SignalKind::Listed, at_unix: listed_at.unwrap_or(unknown).timestamp() });
        }
        let said = opinion(liked, exact);
        out.extend(said.map(|kind| Signal { item, kind, at_unix: said_at.unwrap_or(unknown).timestamp() }));
        match status.as_deref() {
            Some("completed") => drop(told.insert(item, status_at.unwrap_or(unknown))),
            Some("watching" | "paused" | "dropped") => {}
            _ if said.is_some() => {}
            _ => continue,
        }
        skip.insert(item);
    }
    // Доля просмотренного: у сериала — по сериям, у фильма — по месту остановки
    let seen: Vec<(Uuid, f64, i32, DateTime<Utc>)> = sqlx::query_as(
        "SELECT w.title_id,
                (CASE WHEN t.kind = 'movie' THEN max(CASE WHEN w.watched THEN 1.0 ELSE w.position_ms::float8 / greatest(w.duration_ms, 1) END)
                      ELSE count(*) FILTER (WHERE w.watched)::float8 / greatest((SELECT count(*) FROM episodes e WHERE e.title_id = w.title_id AND e.season > 0), 1) END)::float8,
                max(w.plays), max(w.updated_at)
         FROM watch_state w JOIN titles t ON t.id = w.title_id WHERE w.user_id = $1 GROUP BY w.title_id, t.kind",
    ).bind(user).fetch_all(db).await?;
    for (item, share, plays, at) in seen {
        told.remove(&item);
        let kind = if plays > 1 && share > 0.9 {
            SignalKind::Rewatched
        } else if share > 0.9 {
            SignalKind::Completed
        } else if share < 0.3 && now - at > chrono::Duration::days(30) {
            SignalKind::Abandoned
        } else {
            SignalKind::Partial(share as f32)
        };
        out.push(Signal { item, kind, at_unix: at.timestamp() });
        skip.insert(item);
    }
    out.extend(told.into_iter().map(|(item, at)| Signal { item, kind: SignalKind::Completed, at_unix: at.timestamp() }));
    // Ответы на карточках рекомендаций. «Больше такого» ещё не значит «видел»: сам тайтл советовать можно
    let answers = answers(db, user).await?;
    for (item, value, at) in answers {
        out.push(Signal { item, kind: answer(&value), at_unix: at.timestamp() });
        if value != "more" {
            skip.insert(item);
        }
    }
    out.retain(|s| since.is_none_or(|at| s.at_unix >= at.timestamp()));
    Ok((out, skip))
}

/// Ответы человека о тайтлах, которые есть на сервере.
async fn answers(db: &PgPool, user: Uuid) -> sqlx::Result<Vec<(Uuid, String, DateTime<Utc>)>> {
    sqlx::query_as(
        "WITH f AS (SELECT kind, value, at, CASE WHEN source <> 'library' AND external_id ~ '^[0-9]{1,18}$' THEN external_id::bigint END AS n,
                CASE WHEN source = 'library' THEN external_id::uuid END AS own, source FROM feedback WHERE user_id = $1)
         SELECT t.id, f.value, f.at FROM f JOIN titles t ON t.kind = f.kind AND t.tmdb_id = f.n AND f.source = 'tmdb'
         UNION ALL SELECT t.id, f.value, f.at FROM f JOIN titles t ON t.anilist_id = f.n AND f.source = 'anilist'
         UNION ALL SELECT t.id, f.value, f.at FROM f JOIN titles t ON t.tvmaze_id = f.n AND f.source = 'tvmaze'
         UNION ALL SELECT t.id, f.value, f.at FROM f JOIN titles t ON t.id = f.own",
    )
    .bind(user)
    .fetch_all(db)
    .await
}
/// Что человек просил не показывать. В каталоге и поиске оно остаётся.
pub async fn refused(db: &PgPool, user: Uuid) -> sqlx::Result<Vec<Uuid>> {
    Ok(answers(db, user).await?.into_iter().filter(|a| a.1 == "hide").map(|a| a.0).collect())
}
