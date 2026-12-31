//! Плейлисты и очередь: фильмы и серии подряд. Очередь держит клиент, сервер только собирает её.
//!
//! Скрытое от человека он не видит и в чужом плейлисте: ни в списке, ни в счёте, ни на обложке.

use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    routing::{delete, get, post, put},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use super::{double, playback::PRIVATE, safety::MEETS};
use crate::{
    AppState,
    auth::{User, Viewer},
    error::{AppError, AppResult, Body, bad, field},
    images::url,
};

/// Плейлист длиннее не нужен, а страница с ним — тяжелее
const MAX_ITEMS: usize = 5000;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/playlists", get(list).post(create))
        .route("/api/playlists/people", get(people))
        .route("/api/playlists/{id}", get(one).patch(edit).delete(remove))
        .route("/api/playlists/{id}/items", post(add))
        .route("/api/playlists/{id}/items/{key}", delete(drop_item))
        .route("/api/playlists/{id}/order", put(reorder))
        .route("/api/queue", post(queue))
}

#[derive(Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
struct View {
    id: Uuid,
    title: String,
    description: Option<String>,
    mine: bool,
    can_edit: bool,
    shared: bool,
    editors: Value,
    count: i64,
    duration_ms: i64,
    #[serde(skip)]
    poster_ids: Vec<Uuid>,
    #[sqlx(skip)]
    posters: Vec<String>,
}

/// Сколько идёт: серия или фильм (`i` — пункт плейлиста, `e` — его серия).
const DURATION: &str = "coalesce((SELECT max(f.duration_ms) FROM files f LEFT JOIN file_episodes fe ON fe.file_id = f.id AND fe.episode_id = e.id
    WHERE f.title_id = t.id AND f.kind = 'video' AND f.state = 'matched' AND NOT f.missing AND (e.id IS NULL OR fe.file_id IS NOT NULL)), e.runtime_ms, t.runtime_ms)";

async fn views(db: &PgPool, u: &User, id: Option<Uuid>) -> sqlx::Result<Vec<View>> {
    let mut rows: Vec<View> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT p.id, p.title, p.description, p.user_id = $1 AS mine, p.shared, r.mine OR p.user_id = $1 OR p.shared AND $3 AS can_edit, r.editors, x.count, x.duration_ms, coalesce(x.posters, '{{}}') AS poster_ids
         FROM playlists p
         CROSS JOIN LATERAL (SELECT coalesce(bool_or(q.user_id = $1), false) AS mine, coalesce(jsonb_agg(jsonb_build_object('id', q.user_id, 'name', w.name) ORDER BY w.name), '[]') AS editors
            FROM playlist_editors q JOIN users w ON w.id = q.user_id WHERE q.playlist_id = p.id) r
         CROSS JOIN LATERAL (SELECT count(*) AS count, coalesce(sum({DURATION}), 0)::bigint AS duration_ms,
                array(SELECT t.poster_id FROM playlist_items i JOIN titles t ON t.id = i.title_id WHERE i.playlist_id = p.id AND t.poster_id IS NOT NULL AND {0} GROUP BY t.poster_id ORDER BY min(i.ord) LIMIT 4) AS posters
            FROM playlist_items i JOIN titles t ON t.id = i.title_id LEFT JOIN episodes e ON e.id = i.episode_id WHERE i.playlist_id = p.id AND {0}) x
         WHERE (p.user_id = $1 OR p.shared OR r.mine) AND ($2::uuid IS NULL OR p.id = $2) ORDER BY p.user_id = $1 DESC, p.created_at DESC",
        u.sees()
    )))
    .bind(u.id)
    .bind(id)
    .bind(u.is_admin())
    .fetch_all(db)
    .await?;
    for v in &mut rows {
        v.posters = v.poster_ids.iter().filter_map(|i| url(Some(*i))).collect();
    }
    Ok(rows)
}
async fn view(db: &PgPool, u: &User, id: Uuid) -> AppResult<View> {
    views(db, u, Some(id)).await?.pop().ok_or(AppError::NotFound)
}

/// Кто пришёл менять плейлист.
#[derive(Clone, Copy, PartialEq)]
enum Hand {
    Owner,
    Editor,
    /// Админ общего плейлиста
    Keeper,
}
/// Запирает плейлист: двое разом порядок не перепутают. Чужой и закрытый отвечает так же, как несуществующий.
async fn lock(tx: &mut PgConnection, u: &User, id: Uuid) -> AppResult<Hand> {
    let (owner, shared): (Uuid, bool) =
        sqlx::query_as("SELECT user_id, shared FROM playlists WHERE id = $1 FOR UPDATE").bind(id).fetch_one(&mut *tx).await?;
    if owner == u.id {
        return Ok(Hand::Owner);
    }
    let editor: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM playlist_editors WHERE playlist_id = $1 AND user_id = $2)")
        .bind(id)
        .bind(u.id)
        .fetch_one(&mut *tx)
        .await?;
    match (editor, shared) {
        (true, _) => Ok(Hand::Editor),
        (_, true) if u.is_admin() => Ok(Hand::Keeper),
        (_, true) => Err(AppError::Forbidden("этот плейлист меняет его владелец")),
        _ => Err(AppError::NotFound),
    }
}

async fn list(State(st): State<AppState>, Viewer(u): Viewer) -> AppResult<Json<Vec<View>>> {
    Ok(Json(views(&st.db, &u, None).await?))
}
/// Кого можно позвать править: все, у кого есть доступ.
async fn people(State(st): State<AppState>, Viewer(u): Viewer) -> AppResult<Json<Vec<Value>>> {
    if u.guest {
        return Ok(Json(vec![]));
    }
    let rows: Vec<(Uuid, String)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT u.id, u.name FROM users u WHERE (u.idp_admin OR u.roles <> '{{}}') AND u.id <> $1 AND {MEETS} ORDER BY u.name"
    )))
    .bind(u.id)
    .fetch_all(&st.db)
    .await?;
    Ok(Json(rows.into_iter().map(|(id, name)| json!({"id": id, "name": name})).collect()))
}

// ─── Пункты ───

#[derive(Clone, Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    key: Uuid,
    title_id: Uuid,
    episode_id: Option<Uuid>,
    name: String,
    note: Option<String>,
    #[serde(skip)]
    still_id: Option<Uuid>,
    #[sqlx(skip)]
    still: Option<String>,
    duration_ms: Option<i64>,
    position_ms: i64,
    watched: bool,
    available: bool,
}
/// Что и в каком порядке: ключ, тайтл, серия.
type Pick = (Uuid, Uuid, Option<Uuid>);

async fn items(db: &PgPool, u: &User, picks: &[Pick]) -> sqlx::Result<Vec<Item>> {
    let mut rows: Vec<Item> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT i.key, t.id AS title_id, e.id AS episode_id, t.title AS name,
                CASE WHEN e.id IS NULL THEN t.year::text ELSE concat('S', e.season, 'E', e.number, ' · ' || e.title) END AS note,
                coalesce(e.still_id, t.backdrop_id) AS still_id, {DURATION} AS duration_ms, coalesce(w.position_ms, 0) AS position_ms, coalesce(w.watched, false) AS watched,
                EXISTS (SELECT 1 FROM files f LEFT JOIN file_episodes fe ON fe.file_id = f.id AND fe.episode_id = e.id
                    WHERE f.title_id = t.id AND f.kind = 'video' AND f.state = 'matched' AND NOT f.missing AND (e.id IS NULL OR fe.file_id IS NOT NULL)) AS available
         FROM unnest($2::uuid[], $3::uuid[], $4::uuid[]) WITH ORDINALITY i(key, title_id, episode_id, n) JOIN titles t ON t.id = i.title_id LEFT JOIN episodes e ON e.id = i.episode_id
         LEFT JOIN watch_state w ON w.user_id = $1 AND w.title_id = t.id AND w.episode_id IS NOT DISTINCT FROM e.id
         WHERE {} ORDER BY i.n",
        u.sees()
    )))
    .bind(u.id)
    .bind(picks.iter().map(|p| p.0).collect::<Vec<_>>())
    .bind(picks.iter().map(|p| p.1).collect::<Vec<_>>())
    .bind(picks.iter().map(|p| p.2).collect::<Vec<_>>())
    .fetch_all(db)
    .await?;
    for i in &mut rows {
        i.still = url(i.still_id);
    }
    Ok(rows)
}
async fn stored(db: &PgPool, id: Uuid) -> sqlx::Result<Vec<Pick>> {
    sqlx::query_as("SELECT key, title_id, episode_id FROM playlist_items WHERE playlist_id = $1 ORDER BY ord, key")
        .bind(id)
        .fetch_all(db)
        .await
}

/// Фильм — он сам, сериал — его серии, которые можно включить. Скрытых тайтлов в ответе нет.
async fn expand(db: &PgPool, u: &User, titles: &[Uuid], season: Option<i32>) -> sqlx::Result<Vec<(Uuid, Option<Uuid>)>> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT t.id, e.id FROM unnest($1::uuid[]) WITH ORDINALITY o(id, n) JOIN titles t ON t.id = o.id
         LEFT JOIN episodes e ON t.kind = 'series' AND e.title_id = t.id
            AND EXISTS (SELECT 1 FROM file_episodes fe JOIN files f ON f.id = fe.file_id AND f.kind = 'video' AND f.state = 'matched' AND NOT f.missing WHERE fe.episode_id = e.id)
            AND CASE WHEN $2::int IS NULL THEN e.season > 0 ELSE e.season = $2 END
         WHERE {} AND (t.kind = 'movie' OR e.id IS NOT NULL) ORDER BY o.n, e.season, e.number",
        u.sees()
    )))
    .bind(titles)
    .bind(season)
    .fetch_all(db)
    .await
}

#[derive(Serialize)]
struct Full {
    #[serde(flatten)]
    view: View,
    items: Vec<Item>,
}
async fn full(st: &AppState, u: &User, id: Uuid) -> AppResult<Json<Full>> {
    let view = view(&st.db, u, id).await?;
    Ok(Json(Full { view, items: items(&st.db, u, &stored(&st.db, id).await?).await? }))
}
async fn one(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>) -> AppResult<Json<Full>> {
    full(&st, &u, id).await
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SeasonOf {
    title_id: Uuid,
    number: i32,
}
#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Add {
    title_id: Option<Uuid>,
    episode_id: Option<Uuid>,
    season: Option<SeasonOf>,
}
async fn wanted(db: &PgPool, u: &User, adds: &[Add]) -> AppResult<Vec<(Uuid, Option<Uuid>)>> {
    if adds.len() > MAX_ITEMS {
        return Err(bad("слишком много за один раз"));
    }
    let mut out = Vec::new();
    for a in adds {
        let more = match *a {
            Add { episode_id: Some(e), .. } => {
                sqlx::query_as(sqlx::AssertSqlSafe(format!(
                    "SELECT t.id, e.id FROM episodes e JOIN titles t ON t.id = e.title_id WHERE e.id = $1 AND {}",
                    u.sees()
                )))
                .bind(e)
                .fetch_all(db)
                .await?
            }
            Add { season: Some(s), .. } => expand(db, u, &[s.title_id], Some(s.number)).await?,
            Add { title_id: Some(t), .. } => expand(db, u, &[t], None).await?,
            _ => return Err(bad("нужен titleId, episodeId или season")),
        };
        if more.is_empty() {
            return Err(AppError::NotFound);
        }
        out.extend(more);
    }
    Ok(out)
}
async fn append(tx: &mut PgConnection, id: Uuid, what: &[(Uuid, Option<Uuid>)]) -> AppResult<()> {
    let (have, last): (i64, i32) = sqlx::query_as("SELECT count(*), coalesce(max(ord), 0) FROM playlist_items WHERE playlist_id = $1")
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    if have as usize + what.len() > MAX_ITEMS {
        return Err(bad(format!("в плейлисте помещается не больше {MAX_ITEMS} пунктов")));
    }
    sqlx::query("INSERT INTO playlist_items (playlist_id, title_id, episode_id, ord) SELECT $1, t, e, $4 + n::int FROM unnest($2::uuid[], $3::uuid[]) WITH ORDINALITY x(t, e, n)")
        .bind(id)
        .bind(what.iter().map(|w| w.0).collect::<Vec<_>>())
        .bind(what.iter().map(|w| w.1).collect::<Vec<_>>())
        .bind(last)
        .execute(&mut *tx)
        .await?;
    Ok(())
}
/// Дописывает тайтлы в плейлист — для действий над несколькими сразу.
pub async fn add_titles(st: &AppState, u: &User, id: Uuid, titles: &[Uuid]) -> AppResult<()> {
    let what = expand(&st.db, u, titles, None).await?;
    let mut tx = st.db.begin().await?;
    lock(&mut tx, u, id).await?;
    append(&mut tx, id, &what).await?;
    tx.commit().await?;
    Ok(())
}

fn name(title: &str) -> AppResult<String> {
    let title: String = title.trim().chars().take(100).collect();
    if title.is_empty() { Err(field("title", "нужно название")) } else { Ok(title) }
}
fn about(text: Option<String>) -> Option<String> {
    text.map(|t| t.trim().chars().take(1000).collect::<String>()).filter(|t| !t.is_empty())
}

#[derive(Deserialize)]
struct New {
    title: String,
    description: Option<String>,
    #[serde(default)]
    shared: bool,
    #[serde(default)]
    items: Vec<Add>,
}
async fn create(State(st): State<AppState>, Viewer(u): Viewer, Body(b): Body<New>) -> AppResult<Json<Full>> {
    let (title, what) = (name(&b.title)?, wanted(&st.db, &u, &b.items).await?);
    let mut tx = st.db.begin().await?;
    let id: Uuid = sqlx::query_scalar("INSERT INTO playlists (user_id, title, description, shared) VALUES ($1,$2,$3,$4) RETURNING id")
        .bind(u.id)
        .bind(title)
        .bind(about(b.description))
        // Гостю показывать сделанное некому
        .bind(b.shared && !u.guest)
        .fetch_one(&mut *tx)
        .await?;
    append(&mut tx, id, &what).await?;
    tx.commit().await?;
    full(&st, &u, id).await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Patch {
    title: Option<String>,
    #[serde(default, deserialize_with = "double")]
    description: Option<Option<String>>,
    shared: Option<bool>,
    editor_ids: Option<Vec<Uuid>>,
}
async fn edit(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>, Body(b): Body<Patch>) -> AppResult<Json<View>> {
    let title = b.title.as_deref().map(name).transpose()?;
    let mut tx = st.db.begin().await?;
    let hand = lock(&mut tx, &u, id).await?;
    if hand != Hand::Owner && (b.shared.is_some() || b.editor_ids.is_some()) {
        return Err(AppError::Forbidden("кому виден плейлист и кто его правит, решает владелец"));
    }
    sqlx::query("UPDATE playlists SET title = coalesce($2, title), description = CASE WHEN $3 THEN $4 ELSE description END, shared = coalesce($5, shared) WHERE id = $1")
        .bind(id)
        .bind(title)
        .bind(b.description.is_some())
        .bind(about(b.description.flatten()))
        .bind(b.shared.filter(|_| !u.guest))
        .execute(&mut *tx)
        .await?;
    if let Some(ids) = b.editor_ids {
        sqlx::query("DELETE FROM playlist_editors WHERE playlist_id = $1 AND user_id <> ALL($2)")
            .bind(id)
            .bind(&ids)
            .execute(&mut *tx)
            .await?;
        sqlx::query(sqlx::AssertSqlSafe(format!("INSERT INTO playlist_editors (playlist_id, user_id) SELECT $2, u.id FROM users u WHERE u.id = ANY($3) AND u.id <> $1 AND (u.idp_admin OR u.roles <> '{{}}') AND {MEETS} ON CONFLICT DO NOTHING")))
            .bind(u.id)
            .bind(id)
            .bind(&ids)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(Json(view(&st.db, &u, id).await?))
}
async fn remove(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    let mut tx = st.db.begin().await?;
    if lock(&mut tx, &u, id).await? == Hand::Editor {
        return Err(AppError::Forbidden("удалить плейлист может только его владелец"));
    }
    sqlx::query("DELETE FROM playlists WHERE id = $1").bind(id).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
async fn add(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>, Body(b): Body<Vec<Add>>) -> AppResult<Json<View>> {
    let what = wanted(&st.db, &u, &b).await?;
    let mut tx = st.db.begin().await?;
    lock(&mut tx, &u, id).await?;
    append(&mut tx, id, &what).await?;
    tx.commit().await?;
    Ok(Json(view(&st.db, &u, id).await?))
}
async fn reorder(
    State(st): State<AppState>,
    Viewer(u): Viewer,
    Path(id): Path<Uuid>,
    Body(order): Body<Vec<Uuid>>,
) -> AppResult<StatusCode> {
    let mut tx = st.db.begin().await?;
    lock(&mut tx, &u, id).await?;
    // Чего в списке нет — добавили, пока человек переставлял, или скрыто от него, — остаётся в конце
    sqlx::query(
        "UPDATE playlist_items p SET ord = n.n FROM (
            SELECT i.key, row_number() OVER (ORDER BY o.n NULLS LAST, i.ord, i.key) AS n FROM playlist_items i LEFT JOIN unnest($2::uuid[]) WITH ORDINALITY o(key, n) ON o.key = i.key WHERE i.playlist_id = $1) n
         WHERE p.key = n.key AND p.ord <> n.n",
    )
    .bind(id)
    .bind(order)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
async fn drop_item(State(st): State<AppState>, Viewer(u): Viewer, Path((id, key)): Path<(Uuid, Uuid)>) -> AppResult<StatusCode> {
    let mut tx = st.db.begin().await?;
    lock(&mut tx, &u, id).await?;
    sqlx::query("DELETE FROM playlist_items WHERE playlist_id = $1 AND key = $2").bind(id).bind(key).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

// ─── Очередь ───

#[derive(Deserialize)]
struct QueueBody {
    from: From,
}
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct From {
    title_id: Option<Uuid>,
    season: Option<i32>,
    playlist_id: Option<Uuid>,
    collection_id: Option<Uuid>,
    shuffle: bool,
}
async fn queue(State(st): State<AppState>, Viewer(u): Viewer, Body(QueueBody { from }): Body<QueueBody>) -> AppResult<Json<Vec<Item>>> {
    let fresh = |all: Vec<(Uuid, Option<Uuid>)>| all.into_iter().map(|(t, e)| (Uuid::new_v4(), t, e)).collect::<Vec<Pick>>();
    let picks = match &from {
        From { title_id: Some(t), season, .. } => {
            crate::access::title(&st.db, &u, *t).await?;
            let mut all = expand(&st.db, &u, &[*t], *season).await?;
            if all.is_empty() && season.is_none() {
                // Кроме спецвыпусков, ничего нет
                all = expand(&st.db, &u, &[*t], Some(0)).await?;
            }
            fresh(all)
        }
        From { playlist_id: Some(p), .. } => {
            view(&st.db, &u, *p).await?;
            stored(&st.db, *p).await?
        }
        From { collection_id: Some(c), .. } => {
            let ids: Vec<Uuid> = sqlx::query_scalar(
                "SELECT i.title_id FROM collection_titles i JOIN collections c ON c.id = i.collection_id WHERE c.id = $1 AND (c.shared OR c.user_id = $2) ORDER BY i.ord, i.title_id",
            )
            .bind(c)
            .bind(u.id)
            .fetch_all(&st.db)
            .await?;
            fresh(expand(&st.db, &u, &ids, None).await?)
        }
        _ => return Err(bad("нужен titleId, playlistId или collectionId")),
    };
    let mut out = items(&st.db, &u, &picks).await?;
    out.retain(|i| i.available);
    if from.shuffle {
        out.sort_by_cached_key(|_| Uuid::new_v4());
    }
    out.truncate(MAX_ITEMS);
    if out.is_empty() { Err(AppError::NotFound) } else { Ok(Json(out)) }
}

/// Отметка «просмотрено» для целых тайтлов разом.
pub async fn mark(db: &PgPool, u: &User, titles: &[Uuid], watched: bool) -> sqlx::Result<()> {
    if !watched {
        sqlx::query("DELETE FROM watch_state WHERE user_id = $1 AND title_id = ANY($2)").bind(u.id).bind(titles).execute(db).await?;
        return Ok(());
    }
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "INSERT INTO watch_state (user_id, title_id, episode_id, watched, position_ms, plays, private)
         SELECT $1, t.id, e.id, true, 0, 1, {PRIVATE} FROM titles t LEFT JOIN episodes e ON t.kind = 'series' AND e.title_id = t.id AND e.season > 0
            AND EXISTS (SELECT 1 FROM file_episodes fe JOIN files f ON f.id = fe.file_id AND f.kind = 'video' AND NOT f.missing WHERE fe.episode_id = e.id)
         WHERE t.id = ANY($2) AND (t.kind = 'movie' OR e.id IS NOT NULL)
         ON CONFLICT (user_id, title_id, episode_id) DO UPDATE SET watched = true, position_ms = 0, private = excluded.private, plays = greatest(watch_state.plays, 1), updated_at = now()"
    )))
    .bind(u.id)
    .bind(titles)
    .execute(db)
    .await?;
    Ok(())
}
