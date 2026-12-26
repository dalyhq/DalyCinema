//! Подборки: свои и общие. Порядок — как расставил владелец.

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{get, put},
};
use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use super::catalog::{Card, cards};
use crate::{
    AppState, access,
    auth::{User, Viewer},
    error::{AppError, AppResult, Body, bad},
    images::url,
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/collections", get(list).post(create))
        .route("/api/collections/{id}", get(one).patch(edit).delete(remove))
        .route("/api/collections/{id}/titles/{title}", put(add_title).delete(remove_title))
}

#[derive(Serialize, sqlx::FromRow)]
struct View {
    id: Uuid,
    title: String,
    shared: bool,
    mine: bool,
    /// Сколько тайтлов подборки видит этот человек
    count: i64,
    /// Есть ли в ней тайтл, о котором спросили
    #[serde(skip_serializing_if = "Option::is_none")]
    has: Option<bool>,
    #[serde(skip)]
    poster_ids: Vec<Uuid>,
    #[sqlx(skip)]
    posters: Vec<String>,
}
async fn views(db: &PgPool, u: &User, id: Option<Uuid>, title: Option<Uuid>) -> sqlx::Result<Vec<View>> {
    let mut rows: Vec<View> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT c.id, c.title, c.shared, c.user_id = $1 AS mine, x.count,
                CASE WHEN $3::uuid IS NOT NULL THEN EXISTS (SELECT 1 FROM collection_titles h JOIN titles t ON t.id = h.title_id WHERE h.collection_id = c.id AND t.id = $3 AND {0}) END AS has, coalesce(x.posters[:4], '{{}}') AS poster_ids
         FROM collections c CROSS JOIN LATERAL (
            SELECT count(*) AS count, array_agg(t.poster_id ORDER BY i.ord) FILTER (WHERE t.poster_id IS NOT NULL) AS posters
            FROM collection_titles i JOIN titles t ON t.id = i.title_id WHERE i.collection_id = c.id AND {0}) x
         WHERE (c.user_id = $1 OR c.shared) AND ($2::uuid IS NULL OR c.id = $2) ORDER BY c.user_id = $1 DESC, c.created_at DESC",
        u.sees()
    )))
    .bind(u.id)
    .bind(id)
    .bind(title)
    .fetch_all(db)
    .await?;
    for v in &mut rows {
        v.posters = v.poster_ids.iter().filter_map(|i| url(Some(*i))).collect();
    }
    Ok(rows)
}
async fn view(db: &PgPool, u: &User, id: Uuid) -> AppResult<View> {
    views(db, u, Some(id), None).await?.pop().ok_or(AppError::NotFound)
}

/// Менять может владелец, общую — ещё и админ. Строка запирается: порядок двое разом не перепутают.
async fn lock(tx: &mut PgConnection, u: &User, id: Uuid) -> AppResult<()> {
    let (owner, shared): (Uuid, bool) =
        sqlx::query_as("SELECT user_id, shared FROM collections WHERE id = $1 FOR UPDATE").bind(id).fetch_one(tx).await?;
    match (owner == u.id, shared) {
        (true, _) => Ok(()),
        (false, true) if u.is_admin() => Ok(()),
        (false, true) => Err(AppError::Forbidden("эту подборку меняет её владелец")),
        (false, false) => Err(AppError::NotFound),
    }
}

#[derive(Deserialize)]
struct ListQuery {
    title: Option<Uuid>,
}
async fn list(State(st): State<AppState>, Viewer(u): Viewer, Query(q): Query<ListQuery>) -> AppResult<Json<Vec<View>>> {
    Ok(Json(views(&st.db, &u, None, q.title).await?))
}

#[derive(Serialize)]
struct Full {
    #[serde(flatten)]
    view: View,
    items: Vec<Card>,
}
async fn one(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>) -> AppResult<Json<Full>> {
    let view = view(&st.db, &u, id).await?;
    let ids: Vec<Uuid> = sqlx::query_scalar("SELECT title_id FROM collection_titles WHERE collection_id = $1 ORDER BY ord, title_id")
        .bind(id)
        .fetch_all(&st.db)
        .await?;
    Ok(Json(Full { view, items: cards(&st.db, &u, &ids).await? }))
}

fn name(title: &str) -> AppResult<String> {
    let title: String = title.trim().chars().take(100).collect();
    if title.is_empty() { Err(bad("нужно название")) } else { Ok(title) }
}

#[derive(Deserialize)]
struct New {
    title: String,
    #[serde(default)]
    shared: bool,
}
async fn create(State(st): State<AppState>, Viewer(u): Viewer, Body(b): Body<New>) -> AppResult<Json<View>> {
    let id: Uuid = sqlx::query_scalar("INSERT INTO collections (user_id, title, shared) VALUES ($1,$2,$3) RETURNING id")
        .bind(u.id)
        .bind(name(&b.title)?)
        // Гостю показывать сделанное некому
        .bind(b.shared && !u.guest)
        .fetch_one(&st.db)
        .await?;
    Ok(Json(view(&st.db, &u, id).await?))
}

#[derive(Deserialize)]
struct Patch {
    title: Option<String>,
    shared: Option<bool>,
    order: Option<Vec<Uuid>>,
}
async fn edit(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>, Body(b): Body<Patch>) -> AppResult<Json<View>> {
    let title = b.title.as_deref().map(name).transpose()?;
    let mut tx = st.db.begin().await?;
    lock(&mut tx, &u, id).await?;
    let mine: bool = sqlx::query_scalar(
        "UPDATE collections SET title = coalesce($2, title), shared = coalesce($3, shared) WHERE id = $1 RETURNING user_id = $4",
    )
    .bind(id)
    .bind(title)
    .bind(b.shared.filter(|_| !u.guest))
    .bind(u.id)
    .fetch_one(&mut *tx)
    .await?;
    if !mine && b.shared == Some(false) {
        return Err(AppError::Forbidden("скрыть подборку может только её владелец"));
    }
    if let Some(order) = b.order {
        // Чего в списке нет — появилось, пока человек переставлял, или скрыто от него, — остаётся в конце
        sqlx::query(
            "UPDATE collection_titles c SET ord = n.n FROM (
                SELECT title_id, row_number() OVER (ORDER BY array_position($2::uuid[], title_id) NULLS LAST, ord) AS n FROM collection_titles WHERE collection_id = $1) n
             WHERE c.collection_id = $1 AND c.title_id = n.title_id",
        )
        .bind(id)
        .bind(order)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(Json(view(&st.db, &u, id).await?))
}
async fn remove(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    let mut tx = st.db.begin().await?;
    lock(&mut tx, &u, id).await?;
    sqlx::query("DELETE FROM collections WHERE id = $1").bind(id).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn add_title(State(st): State<AppState>, Viewer(u): Viewer, Path((id, title)): Path<(Uuid, Uuid)>) -> AppResult<StatusCode> {
    access::title(&st.db, &u, title).await?;
    let mut tx = st.db.begin().await?;
    lock(&mut tx, &u, id).await?;
    sqlx::query(
        "INSERT INTO collection_titles (collection_id, title_id, ord) SELECT $1, $2, coalesce(max(ord), 0) + 1 FROM collection_titles WHERE collection_id = $1 ON CONFLICT DO NOTHING",
    )
    .bind(id)
    .bind(title)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
/// Дописывает тайтлы в подборку — для действий над несколькими сразу.
pub async fn add_titles(st: &AppState, u: &User, id: Uuid, titles: &[Uuid]) -> AppResult<()> {
    let mut tx = st.db.begin().await?;
    lock(&mut tx, u, id).await?;
    sqlx::query(
        "INSERT INTO collection_titles (collection_id, title_id, ord)
         SELECT $1, t, (SELECT coalesce(max(ord), 0) FROM collection_titles WHERE collection_id = $1) + n FROM unnest($2::uuid[]) WITH ORDINALITY x(t, n) ON CONFLICT DO NOTHING",
    )
    .bind(id)
    .bind(titles)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}
async fn remove_title(State(st): State<AppState>, Viewer(u): Viewer, Path((id, title)): Path<(Uuid, Uuid)>) -> AppResult<StatusCode> {
    let mut tx = st.db.begin().await?;
    lock(&mut tx, &u, id).await?;
    sqlx::query("DELETE FROM collection_titles WHERE collection_id = $1 AND title_id = $2").bind(id).bind(title).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
