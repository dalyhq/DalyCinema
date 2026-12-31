//! Каталог: карточки, страница тайтла, серии, поиск, оценки и «Мой список».

use std::{
    collections::{BTreeMap, HashMap},
    time::Duration,
};

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{delete, get, put},
};
use chrono::{DateTime, NaiveDate, Utc};
use dalycinema_naming::normalize;
use dalycinema_plugin::Ids;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, types::Json as Db};
use uuid::Uuid;

use super::{anime, files, films, filters, follow, like, marks, playback::PRIVATE, recall, requests, tracks};
use crate::{
    AppState, access,
    auth::{User, Viewer, merge},
    error::{AppResult, Body, bad},
    images::url,
    library::{anime::dubs, spelling, universe},
    metadata::Trailer,
    plugins::info::{self, Score},
};

/// Тайтл виден, пока на диске есть хотя бы один его видеофайл (`t` — таблица titles).
pub const VISIBLE: &str =
    "EXISTS (SELECT 1 FROM files vf WHERE vf.title_id = t.id AND vf.kind = 'video' AND vf.state = 'matched' AND NOT vf.missing)";
/// Есть что смотреть, и этому человеку это открыто.
pub fn visible(u: &User) -> String {
    format!("{VISIBLE} AND {}", u.sees())
}
/// Порядок серий: спецвыпуски — после обычных сезонов.
const ORDER: &str = "(e.season = 0), e.season, e.number";

#[derive(Clone, Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Card {
    pub id: Uuid,
    pub kind: String,
    pub anime: bool,
    pub title: String,
    pub original_title: Option<String>,
    pub year: Option<i32>,
    pub rating: Option<f64>,
    pub age_rating: Option<String>,
    pub runtime_ms: Option<i64>,
    pub genres: Vec<String>,
    pub overview: Option<String>,
    #[serde(skip)]
    pub poster_id: Option<Uuid>,
    #[serde(skip)]
    pub backdrop_id: Option<Uuid>,
    #[serde(skip)]
    pub logo_id: Option<Uuid>,
    /// Название картинкой, если она есть
    #[sqlx(skip)]
    pub logo: Option<String>,
    #[sqlx(skip)]
    pub poster: Option<String>,
    #[sqlx(skip)]
    pub backdrop: Option<String>,
    pub season_count: i32,
    pub episode_count: i32,
    pub has_dub: bool,
    pub has_subs: bool,
    pub height: Option<i32>,
    pub in_list: bool,
    pub liked: i16,
    pub watched: bool,
    /// «Смотрю», «В планах»… и оценка 1–10: см. `marks`
    pub my_status: Option<String>,
    pub my_score: Option<i16>,
    pub added_at: DateTime<Utc>,
    #[sqlx(skip)]
    pub reason: Option<String>,
    /// Есть ли озвучка его студии
    #[sqlx(skip)]
    pub dub: Option<dubs::Mark>,
}

/// Что человек `$1` видел у тайтла `t`: `ut` — его отметки, `e` — серии, `s` — просмотр.
/// Спешлы не мешают считать сериал просмотренным, если кроме них что-то есть; филлеры — если человек их пропускает.
pub const SEEN: &str = "LEFT JOIN user_titles ut ON ut.user_id = $1 AND ut.title_id = t.id
         CROSS JOIN LATERAL (
            SELECT count(DISTINCT ep.season) FILTER (WHERE ep.season > 0)::int AS seasons, count(DISTINCT ep.id)::int AS episodes,
                   coalesce(nullif(count(DISTINCT ep.id) FILTER (WHERE ep.season > 0 AND n.needed), 0), count(DISTINCT ep.id) FILTER (WHERE n.needed)) AS must,
                   CASE WHEN count(*) FILTER (WHERE ep.season > 0 AND n.needed) > 0 THEN count(DISTINCT ep.id) FILTER (WHERE w.watched AND ep.season > 0 AND n.needed)
                        ELSE count(DISTINCT ep.id) FILTER (WHERE w.watched AND n.needed) END AS seen
            FROM episodes ep JOIN file_episodes fe ON fe.episode_id = ep.id JOIN files f ON f.id = fe.file_id AND f.kind = 'video' AND NOT f.missing
            LEFT JOIN watch_state w ON w.user_id = $1 AND w.title_id = t.id AND w.episode_id = ep.id
            CROSS JOIN LATERAL (SELECT NOT ((ep.filler OR ep.recap) AND coalesce(ut.prefs->'skipFillers' = 'true', false)) AS needed) n
            WHERE ep.title_id = t.id) e
         CROSS JOIN LATERAL (
            SELECT max(w.updated_at) AS at, coalesce(bool_or(w.watched OR w.position_ms > 0), false) AS started, coalesce(bool_or(w.watched AND w.episode_id IS NULL), false) AS film
            FROM watch_state w WHERE w.user_id = $1 AND w.title_id = t.id) s";
/// Просмотрено целиком всё, что есть.
const DONE: &str = "CASE WHEN t.kind = 'movie' THEN s.film ELSE e.must > 0 AND e.seen >= e.must END";
/// Действующий статус; `status` — столбцы своего слова или пусто, если нужно знать, каким он был бы без него.
pub fn my_status(own: bool) -> String {
    let word = if own { "ut.status, ut.status_at, ut.status_by" } else { "NULL, NULL, NULL" };
    format!(
        "shelf_status({word}, coalesce(ut.in_list, false), s.started, s.at, {DONE}, title_going(t.kind, t.status) OR EXISTS (SELECT 1 FROM anime_seasons a WHERE a.title_id = t.id AND a.going))"
    )
}

/// Карточки в порядке `ids`. Скрытых от человека среди них нет, поэтому карточек бывает меньше, чем id.
pub async fn cards(db: &PgPool, u: &User, ids: &[Uuid]) -> sqlx::Result<Vec<Card>> {
    if ids.is_empty() {
        return Ok(vec![]);
    }
    let mut rows: Vec<Card> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT t.id, t.kind, t.anime, t.title, t.original_title, t.year, round(t.rating::numeric, 1)::float8 AS rating, t.age_rating,
                coalesce(t.runtime_ms, a.duration) AS runtime_ms, t.genres, t.overview, t.poster_id, t.backdrop_id, t.logo_id, t.added_at,
                e.seasons AS season_count, e.episodes AS episode_count, coalesce(a.dub, false) AS has_dub, coalesce(a.subs, false) AS has_subs, a.height,
                coalesce(ut.in_list, false) AS in_list, thumb(coalesce(ut.liked, 0::smallint), ut.score) AS liked,
                {DONE} AS watched, {} AS my_status, ut.score AS my_score
         FROM unnest($2::uuid[]) WITH ORDINALITY o(id, n) JOIN titles t ON t.id = o.id
         {SEEN}
         CROSS JOIN LATERAL (
            SELECT bool_or(tr.kind = 'audio' AND NOT tr.commentary AND (tr.studio_id IS NOT NULL OR tr.dub_type NOT IN ('original', 'unknown') OR tr.lang <> coalesce(t.original_lang, CASE WHEN t.anime THEN 'ja' END))) AS dub,
                   bool_or(tr.kind = 'subtitle') AS subs, max(coalesce((f.upscaled->>'from')::int, greatest(tr.height, tr.width * 9 / 16))) FILTER (WHERE tr.kind = 'video') AS height,
                   max(f.duration_ms) FILTER (WHERE f.kind = 'video') AS duration
            FROM files f JOIN tracks tr ON tr.file_id = f.id WHERE f.title_id = t.id AND f.kind <> 'extra' AND f.state = 'matched' AND NOT f.missing) a
         WHERE {} ORDER BY o.n",
        my_status(true),
        u.sees()
    ))).bind(u.id).bind(ids).fetch_all(db).await?;
    let anime: Vec<Uuid> = rows.iter().filter(|c| c.anime).map(|c| c.id).collect();
    let mut marks = if anime.is_empty() { HashMap::new() } else { dubs::marks(db, u, &anime).await? };
    for c in &mut rows {
        c.dub = marks.remove(&c.id);
        c.poster = url(c.poster_id);
        c.backdrop = url(c.backdrop_id);
        c.logo = url(c.logo_id);
    }
    Ok(rows)
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Target {
    pub title_id: Uuid,
    pub episode_id: Option<Uuid>,
    pub season: Option<i32>,
    pub episode: Option<i32>,
    pub episode_title: Option<String>,
    pub position_ms: i64,
    pub duration_ms: i64,
    pub state: &'static str,
    /// Когда смотрел в последний раз, если есть что вспомнить: см. `recall`
    pub recall: Option<DateTime<Utc>>,
}

#[derive(sqlx::FromRow)]
struct Ep {
    id: Uuid,
    season: i32,
    number: i32,
    title: Option<String>,
    duration_ms: Option<i64>,
    position_ms: Option<i64>,
    watched: Option<bool>,
    updated_at: Option<DateTime<Utc>>,
    /// Филлер, а человек их пропускает
    skip: bool,
}

/// Серия `e` не нужна тому, кто пропускает филлеры: `$1` — человек.
pub const SKIPPED: &str = "((e.filler OR e.recap) AND EXISTS (SELECT 1 FROM user_titles p WHERE p.user_id = $1 AND p.title_id = e.title_id AND p.prefs->'skipFillers' = 'true'))";

/// Что запустит главная кнопка: место остановки, следующая серия или начало.
pub async fn target(db: &PgPool, user: Uuid, title: Uuid) -> sqlx::Result<Option<Target>> {
    let kind: String = sqlx::query_scalar("SELECT kind FROM titles WHERE id = $1").bind(title).fetch_one(db).await?;
    if kind == "movie" {
        let duration: Option<Option<i64>> = sqlx::query_scalar("SELECT max(duration_ms) FROM files WHERE title_id = $1 AND kind = 'video' AND state = 'matched' AND NOT missing HAVING count(*) > 0").bind(title).fetch_optional(db).await?;
        let Some(duration) = duration else { return Ok(None) };
        let state: Option<(i64, bool)> =
            sqlx::query_as("SELECT position_ms, watched FROM watch_state WHERE user_id = $1 AND title_id = $2 AND episode_id IS NULL")
                .bind(user)
                .bind(title)
                .fetch_optional(db)
                .await?;
        let (position_ms, state) = match state {
            Some((p, _)) if p > 0 => (p, "resume"),
            Some((_, true)) => (0, "rewatch"),
            _ => (0, "start"),
        };
        return Ok(Some(Target {
            title_id: title,
            episode_id: None,
            season: None,
            episode: None,
            episode_title: None,
            position_ms,
            duration_ms: duration.unwrap_or(0),
            state,
            recall: None,
        }));
    }
    let eps: Vec<Ep> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT e.id, e.season, e.number, e.title, (SELECT max(f.duration_ms) FROM file_episodes fe JOIN files f ON f.id = fe.file_id AND f.kind = 'video' AND NOT f.missing WHERE fe.episode_id = e.id) AS duration_ms,
                w.position_ms, w.watched, w.updated_at, {SKIPPED} AS skip
         FROM episodes e LEFT JOIN watch_state w ON w.user_id = $1 AND w.title_id = $2 AND w.episode_id = e.id
         WHERE e.title_id = $2 AND EXISTS (SELECT 1 FROM file_episodes fe JOIN files f ON f.id = fe.file_id AND f.kind = 'video' AND NOT f.missing WHERE fe.episode_id = e.id) ORDER BY {ORDER}"
    ))).bind(user).bind(title).fetch_all(db).await?;
    if eps.is_empty() {
        return Ok(None);
    }
    let last = eps.iter().enumerate().filter(|(_, e)| e.updated_at.is_some()).max_by_key(|(_, e)| e.updated_at).map(|(i, _)| i);
    let (at, state) = match last {
        // Пересказ первой серией не ставят, но с филлера не начинаем и тогда
        None => (eps.iter().position(|e| !e.skip && e.season > 0).unwrap_or(0), "start"),
        Some(i) if eps[i].position_ms.unwrap_or(0) > 0 => (i, "resume"),
        Some(i) if eps[i].watched != Some(true) => (i, "start"),
        // Следующая после последней просмотренной; если дальше ничего — первая пропущенная
        Some(i) => {
            // Спешлы предлагаем только тому, кто их и смотрит
            let open = |e: &Ep| e.watched != Some(true) && !e.skip && (e.season > 0 || eps[i].season == 0);
            match (i + 1..eps.len()).find(|n| open(&eps[*n])).or_else(|| eps.iter().position(open)) {
                Some(n) => (n, if eps[n].position_ms.unwrap_or(0) > 0 { "resume" } else { "next" }),
                None => (0, "rewatch"),
            }
        }
    };
    let e = &eps[at];
    Ok(Some(Target {
        title_id: title,
        episode_id: Some(e.id),
        season: Some(e.season),
        episode: Some(e.number),
        episode_title: e.title.clone(),
        position_ms: if state == "resume" { e.position_ms.unwrap_or(0) } else { 0 },
        duration_ms: e.duration_ms.unwrap_or(0),
        state,
        recall: if matches!(state, "resume" | "next") { recall::since(db, user, title, e.id).await? } else { None },
    }))
}

#[derive(Clone, Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Episode {
    pub id: Uuid,
    #[serde(skip)]
    pub title_id: Uuid,
    pub season: i32,
    pub number: i32,
    pub title: Option<String>,
    pub overview: Option<String>,
    #[serde(skip)]
    still_id: Option<Uuid>,
    #[sqlx(skip)]
    pub still: Option<String>,
    pub air_date: Option<NaiveDate>,
    pub duration_ms: Option<i64>,
    pub available: bool,
    pub has_dub: bool,
    pub has_subs: bool,
    pub position_ms: i64,
    pub watched: bool,
    pub favorite: bool,
    /// Снята не по первоисточнику; пересказ прежних
    pub filler: bool,
    pub recap: bool,
}

/// Серии по условию на `e` (таблица episodes). `$1` — человек, `$2` — значение условия.
async fn episodes_where<'a, T>(db: &PgPool, user: Uuid, cond: &str, value: T) -> sqlx::Result<Vec<Episode>>
where
    T: 'a + Send + sqlx::Encode<'a, Postgres> + sqlx::Type<Postgres>,
{
    let sql = format!(
        "SELECT e.id, e.title_id, e.season, e.number, e.title, e.overview, e.still_id, e.air_date, coalesce(a.duration, e.runtime_ms) AS duration_ms, a.available,
                coalesce(a.dub, false) AS has_dub, coalesce(a.subs, false) AS has_subs, coalesce(w.position_ms, 0) AS position_ms, coalesce(w.watched, false) AS watched,
                EXISTS (SELECT 1 FROM favorite_episodes l WHERE l.user_id = $1 AND l.episode_id = e.id) AS favorite, e.filler, e.recap
         FROM episodes e JOIN titles t ON t.id = e.title_id LEFT JOIN watch_state w ON w.user_id = $1 AND w.title_id = e.title_id AND w.episode_id = e.id
         CROSS JOIN LATERAL (
            SELECT max(f.duration_ms) FILTER (WHERE f.kind = 'video') AS duration, count(*) FILTER (WHERE f.kind = 'video') > 0 AS available,
                   bool_or(tr.kind = 'audio' AND NOT tr.commentary AND (tr.studio_id IS NOT NULL OR tr.dub_type NOT IN ('original', 'unknown') OR tr.lang <> coalesce(t.original_lang, CASE WHEN t.anime THEN 'ja' END))) AS dub,
                   bool_or(tr.kind = 'subtitle') AS subs
            FROM file_episodes fe JOIN files f ON f.id = fe.file_id AND NOT f.missing LEFT JOIN tracks tr ON tr.file_id = f.id WHERE fe.episode_id = e.id) a
         WHERE {cond} ORDER BY {ORDER}"
    );
    let mut rows: Vec<Episode> = sqlx::query_as(sqlx::AssertSqlSafe(sql)).bind(user).bind(value).fetch_all(db).await?;
    for e in &mut rows {
        e.still = url(e.still_id);
    }
    Ok(rows)
}
pub async fn episode(db: &PgPool, user: Uuid, id: Uuid) -> sqlx::Result<Episode> {
    episodes_where(db, user, "e.id = $2", id).await?.pop().ok_or(sqlx::Error::RowNotFound)
}
pub async fn episodes_by_ids(db: &PgPool, user: Uuid, ids: Vec<Uuid>) -> sqlx::Result<HashMap<Uuid, Episode>> {
    Ok(episodes_where(db, user, "e.id = ANY($2)", ids).await?.into_iter().map(|e| (e.id, e)).collect())
}
/// Соседние серии, которые можно включить: (предыдущая, следующая). Серии из того же файла пропускаются:
/// в «S01E01-E02» вторая уже идёт следом за первой.
pub async fn neighbours(db: &PgPool, user: Uuid, id: Uuid, title: Uuid, file: Uuid) -> sqlx::Result<(Option<Episode>, Option<Episode>)> {
    let here: Vec<Uuid> = sqlx::query_scalar("SELECT episode_id FROM file_episodes WHERE file_id = $1").bind(file).fetch_all(db).await?;
    let mut all = episodes_where(db, user, "e.title_id = $2", title).await?;
    all.retain(|e| e.id == id || (e.available && !here.contains(&e.id)));
    let Some(i) = all.iter().position(|e| e.id == id) else { return Ok((None, None)) };
    let skip: Vec<Uuid> =
        sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT e.id FROM episodes e WHERE e.title_id = $2 AND {SKIPPED}")))
            .bind(user)
            .bind(title)
            .fetch_all(db)
            .await?;
    // Филлеры перешагивает только «дальше»: назад человек возвращается к тому, что было
    Ok((i.checked_sub(1).map(|p| all[p].clone()), all[i + 1..].iter().find(|e| !skip.contains(&e.id)).cloned()))
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/genres", get(genres))
        .route("/api/search", get(search))
        .route("/api/people/{id}", get(person))
        .route("/api/titles/{id}", get(detail))
        .route("/api/titles/{id}/episodes", get(episodes))
        .route("/api/titles/{id}/similar", get(similar))
        .route("/api/titles/{id}/versions", get(versions))
        .route("/api/titles/{id}/prefs", put(prefs))
        .route("/api/titles/{id}/list", put(add_to_list).delete(remove_from_list))
        .route("/api/titles/{id}/rating", put(rate))
        .route("/api/titles/{id}/watched", put(watched))
        .route("/api/continue/{id}", delete(hide))
        .route("/api/studios", get(studios))
        .route("/api/libraries", get(libraries))
}

async fn genres(State(st): State<AppState>, Viewer(u): Viewer, Query(q): Query<filters::ListQuery>) -> AppResult<Json<Vec<Value>>> {
    let rows: Vec<(String, i64)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT g, count(*) FROM titles t, unnest(t.genres) g WHERE {} AND ($1::text IS NULL OR t.kind = $1) AND ($2::bool IS NULL OR t.anime = $2) GROUP BY g ORDER BY count(*) DESC, g",
        visible(&u)
    ))).bind(q.kind).bind(q.anime).fetch_all(&st.db).await?;
    Ok(Json(rows.into_iter().map(|(name, count)| json!({"name": name, "count": count})).collect()))
}

#[derive(Deserialize)]
struct SearchQuery {
    #[serde(default)]
    q: String,
}
async fn search(State(st): State<AppState>, Viewer(u): Viewer, Query(SearchQuery { q }): Query<SearchQuery>) -> AppResult<Json<Value>> {
    let (ids, episodes, people) = lookup(&st, &u, q.trim()).await?;
    Ok(Json(json!({"titles": cards(&st.db, &u, &ids).await?, "episodes": episodes, "people": people})))
}
/// Поиск по своему: тайтлы по порядку, серии и люди. Не нашлось наверняка — самое похожее.
pub(super) async fn lookup(st: &AppState, u: &User, q: &str) -> AppResult<(Vec<Uuid>, Vec<Value>, Vec<Value>)> {
    if q.is_empty() {
        return Ok(Default::default());
    }
    let attempts = spelling::attempts(q);
    let mut weak: Vec<Uuid> = Vec::new();
    for asked in &attempts {
        let found = titles_like(st, u, asked).await?;
        let (episodes, people) = others_like(st, u, &asked.text).await?;
        // Похожесть по кускам слов подбирает и случайное: с ней ещё стоит попробовать иначе
        let sure = found.first().is_some_and(|t| t.1 >= 1.0) || !episodes.is_empty() || !people.is_empty();
        let ids = found.into_iter().map(|t| t.0);
        if sure {
            return Ok((ids.collect(), episodes, people));
        }
        weak.extend(ids);
    }
    let names: Vec<(Uuid, Vec<String>)> =
        sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT t.id, t.search_names FROM titles t WHERE {}", visible(u))))
            .fetch_all(&st.db)
            .await?;
    let far = spelling::far(&attempts[0].text);
    let mut near: Vec<(usize, Uuid)> = names.iter().filter_map(|(id, n)| Some((n.iter().filter_map(|n| far(n)).min()?, *id))).collect();
    near.sort_unstable();
    let mut ids: Vec<Uuid> = Vec::new();
    for id in near.into_iter().map(|n| n.1).chain(weak) {
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    ids.truncate(20);
    Ok((ids, vec![], vec![]))
}

/// Своё для общего поиска: только то, в чём запрос узнаётся наверняка.
pub(super) async fn found(st: &AppState, u: &User, asked: &spelling::Asked) -> AppResult<Vec<Card>> {
    if asked.text.is_empty() {
        return Ok(vec![]);
    }
    let ids: Vec<Uuid> = titles_like(st, u, asked).await?.into_iter().filter(|t| t.1 >= 1.0).map(|t| t.0).take(20).collect();
    Ok(cards(&st.db, u, &ids).await?)
}

/// Тайтлы и насколько они подходят: от единицы название содержит запрос.
async fn titles_like(st: &AppState, u: &User, asked: &spelling::Asked) -> AppResult<Vec<(Uuid, f64)>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        // Пустых слагаемых быть не должно: NULL в любом из них спрятал бы тайтл целиком.
        // Год и сезон из запроса только поднимают: человек мог и ошибиться
        "SELECT id, score FROM (SELECT t.id, t.rating,
            (coalesce(abs(t.year - $4) <= 1, false)::int + coalesce(t.year = $4, false)::int + EXISTS (SELECT 1 FROM seasons s WHERE s.title_id = t.id AND s.number = $5)::int) * 3 AS hint,
            ((lower(t.title) = lower($1))::int * 4 + (concat_ws(E'\\n', t.title, t.original_title, t.native_title) ILIKE $2)::int * 2
            + CASE WHEN $3 = '' THEN 0 ELSE (array_to_string(t.search_names, ' ') LIKE '%' || $3 || '%')::int + word_similarity($3, array_to_string(t.search_names, ' ')) END)::float8 AS score
         FROM titles t WHERE {}) s WHERE score >= 0.4 ORDER BY (score >= 1) DESC, score + hint DESC, rating DESC NULLS LAST LIMIT 40",
        visible(u)
    )))
    .bind(&asked.text)
    .bind(like(&asked.text))
    .bind(normalize(&asked.text).replace(['%', '_', '\\'], ""))
    .bind(asked.year)
    .bind(asked.season)
    .fetch_all(&st.db)
    .await?)
}
async fn others_like(st: &AppState, u: &User, q: &str) -> AppResult<(Vec<Value>, Vec<Value>)> {
    let mask = like(q);
    let found: Vec<(Uuid, String)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT e.id, t.title FROM episodes e JOIN titles t ON t.id = e.title_id WHERE e.title ILIKE $1 AND {} AND EXISTS (SELECT 1 FROM file_episodes fe JOIN files f ON f.id = fe.file_id AND NOT f.missing AND f.kind = 'video' WHERE fe.episode_id = e.id) ORDER BY length(e.title), e.id LIMIT 12",
        u.sees()
    ))).bind(&mask).fetch_all(&st.db).await?;
    let mut eps = episodes_by_ids(&st.db, u.id, found.iter().map(|f| f.0).collect()).await?;
    let episodes: Vec<Value> = found
        .into_iter()
        .filter_map(|(id, name)| eps.remove(&id).map(|e| json!({"titleId": e.title_id, "titleName": name, "episode": e})))
        .collect();
    let people: Vec<PersonRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT p.id, p.name, p.photo_id, NULL::text AS role, (SELECT c.job FROM credits c WHERE c.person_id = p.id GROUP BY c.job ORDER BY count(*) DESC LIMIT 1) AS job
         FROM people p WHERE p.name ILIKE $1 AND EXISTS (SELECT 1 FROM credits c JOIN titles t ON t.id = c.title_id WHERE c.person_id = p.id AND {})
         ORDER BY (SELECT count(*) FROM credits c WHERE c.person_id = p.id) DESC, p.name LIMIT 12",
        visible(u)
    ))).bind(&mask).fetch_all(&st.db).await?;
    Ok((episodes, people.into_iter().map(PersonRow::json).collect()))
}

#[derive(sqlx::FromRow)]
pub struct PersonRow {
    id: Uuid,
    name: String,
    photo_id: Option<Uuid>,
    role: Option<String>,
    job: String,
}
/// «Рин (voice)» — так TMDB помечает озвучку; в мультфильме это видно и так.
pub fn unvoiced(role: &str) -> &str {
    role.trim_end().trim_end_matches("(voice)").trim_end()
}
impl PersonRow {
    pub fn json(self) -> Value {
        json!({"id": self.id, "name": self.name, "photo": url(self.photo_id), "role": self.role.as_deref().map(unvoiced).filter(|r| !r.is_empty()), "job": self.job})
    }
}

async fn person(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>) -> AppResult<Json<Value>> {
    // Плагин расскажет о человеке, но долго его не ждём: в следующий раз рассказ уже будет
    let later = st.clone();
    let ask = tokio::spawn(async move { info::person(&later, id).await });
    if let Ok(Ok(Err(e))) = tokio::time::timeout(Duration::from_secs(2), ask).await {
        tracing::warn!(error = format!("{e:#}"), "cannot ask about a person");
    }
    let (name, photo, bio, favorite): (String, Option<Uuid>, Option<String>, bool) =
        sqlx::query_as("SELECT name, photo_id, bio, EXISTS (SELECT 1 FROM favorite_people WHERE user_id = $2 AND person_id = $1) FROM people WHERE id = $1")
            .bind(id)
            .bind(u.id)
            .fetch_one(&st.db)
            .await?;
    let ids: Vec<Uuid> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT t.id FROM titles t WHERE t.id IN (SELECT title_id FROM credits WHERE person_id = $1) AND {} ORDER BY t.year DESC NULLS LAST", visible(&u)))).bind(id).fetch_all(&st.db).await?;
    Ok(Json(
        json!({"id": id, "name": name, "photo": url(photo), "bio": bio, "favorite": favorite, "titles": cards(&st.db, &u, &ids).await?}),
    ))
}

#[derive(sqlx::FromRow)]
struct More {
    native_title: Option<String>,
    tagline: Option<String>,
    end_year: Option<i32>,
    status: Option<String>,
    countries: Vec<String>,
    studios: Vec<String>,
    franchise_id: Option<Uuid>,
    tmdb_id: Option<i64>,
    imdb_id: Option<String>,
    anilist_id: Option<i64>,
    tvmaze_id: Option<i64>,
    keywords: Vec<String>,
    trailers: Db<Vec<Trailer>>,
    external_ids: Db<Ids>,
    sources: Db<BTreeMap<String, String>>,
    ratings: Db<Vec<Score>>,
    locked: Vec<String>,
    nfo_locked: Vec<String>,
}
impl More {
    /// Поле → кто его заполнил: поставщик, человек или файл `.nfo`.
    fn origin(&self) -> BTreeMap<String, String> {
        let mut all = self.sources.0.clone();
        all.extend(self.nfo_locked.iter().map(|f| (f.clone(), "nfo".into())));
        all.extend(self.locked.iter().map(|f| (f.clone(), "manual".into())));
        all
    }
}
#[derive(Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
struct Season {
    id: Uuid,
    number: i32,
    name: Option<String>,
    year: Option<i32>,
    overview: Option<String>,
    #[serde(skip)]
    poster_id: Option<Uuid>,
    #[sqlx(skip)]
    poster: Option<String>,
    episode_count: i32,
    watched_count: i32,
}
type Part = (Uuid, String, Option<i32>, Option<Uuid>, bool, bool);

pub async fn detail_json(st: &AppState, u: &User, id: Uuid) -> AppResult<Value> {
    let card = cards(&st.db, u, &[id]).await?.pop().ok_or(crate::error::AppError::NotFound)?;
    let m: More = sqlx::query_as(
        "SELECT native_title, tagline, end_year, status, countries, studios, franchise_id, tmdb_id, imdb_id, anilist_id, tvmaze_id, keywords, trailers,
            external_ids, sources, ratings, locked, nfo_locked FROM titles WHERE id = $1",
    )
    .bind(id)
    .fetch_one(&st.db)
    .await?;
    let mut seasons: Vec<Season> = sqlx::query_as(
        "SELECT s.id, s.number, s.name, coalesce(s.year, extract(year FROM min(e.air_date))::int) AS year, s.overview, s.poster_id, count(e.id)::int AS episode_count, (count(e.id) FILTER (WHERE w.watched))::int AS watched_count
         FROM seasons s JOIN episodes e ON e.title_id = s.title_id AND e.season = s.number LEFT JOIN watch_state w ON w.user_id = $1 AND w.title_id = s.title_id AND w.episode_id = e.id
         WHERE s.title_id = $2 GROUP BY s.id ORDER BY s.number = 0, s.number",
    ).bind(u.id).bind(id).fetch_all(&st.db).await?;
    for s in &mut seasons {
        s.poster = url(s.poster_id);
    }
    let target = target(&st.db, u.id, id).await?;
    let (versions, selection, prefs) = match &target {
        Some(t) => {
            let set = tracks::load(&st.db, u, id, t.episode_id).await?;
            let pick = set.select(u, None);
            (set.versions, pick, set.prefs)
        }
        None => (vec![], tracks::Selection::default(), tracks::Prefs::default()),
    };
    let people: Vec<PersonRow> = sqlx::query_as("SELECT p.id, p.name, p.photo_id, c.role, c.job FROM credits c JOIN people p ON p.id = c.person_id WHERE c.title_id = $1 ORDER BY c.ord").bind(id).fetch_all(&st.db).await?;
    let (cast, crew): (Vec<_>, Vec<_>) = people.into_iter().partition(|p| p.job == "Актёр");
    let parts: Vec<Part> = match m.franchise_id {
        Some(f) => sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT t.id, t.title, t.year, t.backdrop_id, EXISTS (SELECT 1 FROM watch_state w WHERE w.user_id = $1 AND w.title_id = t.id AND w.watched), {VISIBLE}
             FROM titles t WHERE t.franchise_id = $2 AND {} AND (t.id = $3 OR EXISTS (SELECT 1 FROM files f WHERE f.title_id = t.id)) ORDER BY t.franchise_order NULLS LAST, t.year NULLS LAST, t.title",
            u.sees()
        ))).bind(u.id).bind(f).bind(id).fetch_all(&st.db).await?,
        None => vec![],
    };
    let franchise: Vec<Value> = if parts.len() < 2 {
        vec![]
    } else {
        parts.into_iter().map(|(t, title, year, backdrop, watched, available)| json!({"titleId": t, "title": title, "year": year, "relation": null, "backdrop": url(backdrop), "current": t == id, "watched": watched, "available": available})).collect()
    };
    let film = card.kind == "movie";
    let mut out = serde_json::to_value(card).map_err(anyhow::Error::from)?;
    let versions = tracks::for_user(versions, u);
    let extras = files::extras(&st.db, u, id).await?;
    let local =
        extras.iter().filter(|x| x.kind == "trailer").map(|x| json!({"name": x.title, "source": "local", "id": x.id, "lang": x.lang}));
    let youtube = m.trailers.0.iter().map(|t| json!({"name": t.name, "source": "youtube", "id": t.id, "lang": t.lang}));
    let trailers: Vec<Value> = local.chain(youtube).collect();
    merge(
        &mut out,
        json!({
            "nativeTitle": m.native_title, "tagline": m.tagline, "endYear": m.end_year, "status": m.status, "countries": m.countries, "studios": m.studios,
            "available": target.is_some(), "target": target, "seasons": seasons, "versions": versions, "selection": selection, "prefs": prefs,
            "cast": cast.into_iter().map(PersonRow::json).collect::<Vec<_>>(), "crew": crew.into_iter().map(PersonRow::json).collect::<Vec<_>>(),
            "request": if st.config.requests { requests::of_title(&st.db, u, id).await? } else { None }, "follow": if st.config.downloads && u.has("downloader") { follow::of_title(&st.db, id).await? } else { None },
            "tags": m.keywords, "trailers": trailers, "extras": extras, "franchise": franchise, "externalIds": {"tmdb": m.tmdb_id, "imdb": m.imdb_id, "anilist": m.anilist_id, "tvmaze": m.tvmaze_id},
            "animeInfo": anime::info(st, u, id).await?, "dubs": dubs::reach(&st.db, u, id).await?,
            "ratings": info::scores(st, &m.ratings).await?, "sources": u.has("admin").then(|| m.origin()), "links": info::links(st, &m.external_ids).await?,
        }),
    );
    merge(&mut out, films::of_title(&st.db, u, m.tmdb_id.filter(|_| film), m.franchise_id).await?);
    Ok(out)
}
async fn detail(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>) -> AppResult<Json<Value>> {
    let page = detail_json(&st, &u, id).await?;
    sqlx::query("UPDATE titles SET opened_at = now() WHERE id = $1 AND opened_at < now() - interval '1 day'")
        .bind(id)
        .execute(&st.db)
        .await?;
    Ok(Json(page))
}

#[derive(Deserialize)]
struct SeasonQuery {
    season: Option<i32>,
}
async fn episodes(
    State(st): State<AppState>,
    Viewer(u): Viewer,
    Path(id): Path<Uuid>,
    Query(q): Query<SeasonQuery>,
) -> AppResult<Json<Vec<Episode>>> {
    access::title(&st.db, &u, id).await?;
    let mut all = episodes_where(&st.db, u.id, "e.title_id = $2", id).await?;
    if let Some(s) = q.season {
        all.retain(|e| e.season == s);
    }
    Ok(Json(all))
}
async fn similar(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>) -> AppResult<Json<Vec<Card>>> {
    access::title(&st.db, &u, id).await?;
    let mut ids: Vec<Uuid> = st.taste.model(&st.db).await?.similar(id, 60).into_iter().map(|s| s.0).collect();
    // Советы плагинов встают после самых похожих, а не за пределами двадцати
    let mut advice = st.plugins.advised(&st, id).await;
    advice.retain(|x| !ids[..ids.len().min(5)].contains(x));
    ids.retain(|x| !advice.contains(x));
    let at = ids.len().min(5);
    ids.splice(at..at, advice);
    let mut found = cards(&st.db, &u, &ids).await?;
    found.truncate(20);
    Ok(Json(found))
}
#[derive(Deserialize)]
struct VersionsQuery {
    episode: Option<Uuid>,
}
async fn versions(
    State(st): State<AppState>,
    Viewer(u): Viewer,
    Path(id): Path<Uuid>,
    Query(q): Query<VersionsQuery>,
) -> AppResult<Json<Value>> {
    access::title(&st.db, &u, id).await?;
    let set = tracks::load(&st.db, &u, id, q.episode).await?;
    let selection = set.select(&u, None);
    Ok(Json(json!({"versions": tracks::for_user(set.versions, &u), "selection": selection})))
}

// ─── Моё ───

pub async fn save_prefs(db: &PgPool, user: Uuid, title: Uuid, patch: Value) -> AppResult<tracks::Prefs> {
    let mut now: Value = sqlx::query_scalar::<_, Db<Value>>("SELECT prefs FROM user_titles WHERE user_id = $1 AND title_id = $2")
        .bind(user)
        .bind(title)
        .fetch_optional(db)
        .await?
        .map_or_else(|| json!({}), |v| v.0);
    merge(&mut now, patch);
    // Лишние поля отбрасываются разбором, неверные типы — ошибка
    let prefs: tracks::Prefs = serde_json::from_value(now).map_err(|e| bad(e.to_string()))?;
    sqlx::query(
        "INSERT INTO user_titles (user_id, title_id, prefs) VALUES ($1,$2,$3) ON CONFLICT (user_id, title_id) DO UPDATE SET prefs = $3",
    )
    .bind(user)
    .bind(title)
    .bind(Db(&prefs))
    .execute(db)
    .await?;
    Ok(prefs)
}
async fn prefs(
    State(st): State<AppState>,
    Viewer(u): Viewer,
    Path(id): Path<Uuid>,
    Body(mut patch): Body<Value>,
) -> AppResult<Json<tracks::Prefs>> {
    access::title(&st.db, &u, id).await?;
    // Приложение постарше подписи не присылает: прежняя осталась бы от другой озвучки
    if patch.get("audioLang").is_some() && patch.get("audioIndex").is_none() {
        merge(&mut patch, json!({"audioName": null, "audioIndex": null}));
    }
    // Другая версия без указания раздачи — прежняя раздача больше не в счёт
    if patch.get("versionHeight").is_some() && patch.get("release").is_none() {
        merge(&mut patch, json!({"release": null}));
    }
    let prefs = save_prefs(&st.db, u.id, id, patch).await?;
    st.live.tell(u.id, &json!({"type": "title", "titleId": id}));
    Ok(Json(prefs))
}
async fn set_list(st: &AppState, u: &User, id: Uuid, on: bool) -> AppResult<StatusCode> {
    access::title(&st.db, u, id).await?;
    marks::set_list(&st.db, u.id, &[id], on).await?;
    Ok(StatusCode::NO_CONTENT)
}
async fn add_to_list(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    set_list(&st, &u, id, true).await
}
async fn remove_from_list(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    set_list(&st, &u, id, false).await
}
#[derive(Deserialize)]
struct Rating {
    value: i16,
}
async fn rate(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>, Body(r): Body<Rating>) -> AppResult<StatusCode> {
    if !(-1..=1).contains(&r.value) {
        return Err(bad("оценка — -1, 0 или 1"));
    }
    access::title(&st.db, &u, id).await?;
    // Оценка, которая говорила другое, больше не нужна
    sqlx::query(
        "INSERT INTO user_titles (user_id, title_id, liked, liked_at) VALUES ($1, $2, $3, now())
         ON CONFLICT (user_id, title_id) DO UPDATE SET liked = $3, liked_at = now(),
            score = CASE WHEN thumb(0::smallint, user_titles.score) = $3 THEN user_titles.score END,
            score_by = CASE WHEN thumb(0::smallint, user_titles.score) = $3 THEN user_titles.score_by ELSE 'hand' END",
    )
    .bind(u.id)
    .bind(id)
    .bind(r.value)
    .execute(&st.db)
    .await?;
    if r.value > 0 {
        universe::notice(&st, vec![super::taste::own_key(&st.db, id).await?]);
    }
    Ok(StatusCode::NO_CONTENT)
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Watched {
    watched: bool,
    season: Option<i32>,
    episode_id: Option<Uuid>,
}
async fn watched(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>, Body(b): Body<Watched>) -> AppResult<StatusCode> {
    access::title(&st.db, &u, id).await?;
    let kind: String = sqlx::query_scalar("SELECT kind FROM titles WHERE id = $1").bind(id).fetch_one(&st.db).await?;
    // Отметка рукой — не просмотр: в журнал и время она не попадает
    let source = if kind == "movie" {
        "SELECT NULL::uuid AS id"
    } else {
        "SELECT e.id FROM episodes e WHERE e.title_id = $2 AND ($4::int IS NULL OR e.season = $4) AND ($5::uuid IS NULL OR e.id = $5) AND ($5::uuid IS NOT NULL OR $4::int IS NOT NULL OR e.season > 0)
         AND EXISTS (SELECT 1 FROM file_episodes fe JOIN files f ON f.id = fe.file_id AND f.kind = 'video' AND NOT f.missing WHERE fe.episode_id = e.id)"
    };
    if b.watched {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "INSERT INTO watch_state (user_id, title_id, episode_id, watched, position_ms, plays, private) SELECT $1, $2, x.id, $3, 0, 1, {PRIVATE} FROM ({source}) x WHERE $4::int IS NULL OR true OR $5::uuid IS NULL
             ON CONFLICT (user_id, title_id, episode_id) DO UPDATE SET watched = $3, position_ms = 0, private = excluded.private, plays = greatest(watch_state.plays, 1), updated_at = now()"
        ))).bind(u.id).bind(id).bind(true).bind(b.season).bind(b.episode_id).execute(&st.db).await?;
    } else {
        sqlx::query("DELETE FROM watch_state w WHERE user_id = $1 AND title_id = $2 AND ($4::uuid IS NULL OR episode_id = $4) AND ($3::int IS NULL OR episode_id IN (SELECT id FROM episodes WHERE title_id = $2 AND season = $3))")
            .bind(u.id).bind(id).bind(b.season).bind(b.episode_id).execute(&st.db).await?;
    }
    st.hub.shelves(&[u.id]);
    Ok(StatusCode::NO_CONTENT)
}
async fn hide(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    access::title(&st.db, &u, id).await?;
    sqlx::query("INSERT INTO user_titles (user_id, title_id, hidden) VALUES ($1,$2,true) ON CONFLICT (user_id, title_id) DO UPDATE SET hidden = true").bind(u.id).bind(id).execute(&st.db).await?;
    st.hub.shelves(&[u.id]);
    Ok(StatusCode::NO_CONTENT)
}

async fn studios(State(st): State<AppState>, Viewer(_): Viewer) -> AppResult<Json<Vec<Value>>> {
    let rows: Vec<(Uuid, String)> = sqlx::query_as("SELECT s.id, s.name FROM studios s WHERE EXISTS (SELECT 1 FROM tracks t WHERE t.studio_id = s.id) OR EXISTS (SELECT 1 FROM dubs d WHERE d.studio_id = s.id) ORDER BY (SELECT count(*) FROM tracks t WHERE t.studio_id = s.id) DESC, s.name").fetch_all(&st.db).await?;
    Ok(Json(rows.into_iter().map(|(id, name)| json!({"id": id, "name": name})).collect()))
}
async fn libraries(State(st): State<AppState>, Viewer(u): Viewer) -> AppResult<Json<Vec<Value>>> {
    let rows: Vec<(Uuid, String, String)> =
        sqlx::query_as("SELECT id, name, kind FROM libraries WHERE enabled ORDER BY created_at").fetch_all(&st.db).await?;
    let open = |id: &Uuid| u.is_admin() || u.library_ids.as_ref().is_none_or(|l| l.contains(id));
    Ok(Json(rows.into_iter().filter(|r| open(&r.0)).map(|(id, name, kind)| json!({"id": id, "name": name, "kind": kind})).collect()))
}
