//! Жалобы и блокировка людей.
//!
//! Блокировку сервер исполняет сам: сообщения, стикеры и гифки заблокированного до блокировавшего не доходят, дружить с
//! ним и звать его в комнаты он не может. О блокировке ему не сообщают.

use std::collections::HashSet;

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{get, post, put},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    AppState, audit,
    auth::{Admin, Viewer},
    error::{AppError, AppResult, Body, bad, field},
    friends,
    notices::{self, Data},
    rooms::MAX_TEXT,
};

const REASONS: [&str; 4] = ["spam", "abuse", "sexual", "other"];
const PAGE: i64 = 200;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/reports", post(report))
        .route("/api/blocks", get(list))
        .route("/api/blocks/{id}", put(block).delete(unblock))
        .route("/api/admin/reports", get(reports))
        .route("/api/admin/reports/{id}/resolve", post(resolve))
}

// ─── Кто кого заблокировал ───

/// Кого заблокировал этот человек.
pub async fn hidden(db: &PgPool, me: Uuid) -> sqlx::Result<HashSet<Uuid>> {
    Ok(sqlx::query_scalar("SELECT blocked_id FROM blocks WHERE user_id = $1").bind(me).fetch_all(db).await?.into_iter().collect())
}
/// С кем у него ничего общего: заблокировал он или его.
pub async fn strangers(db: impl sqlx::PgExecutor<'_>, me: Uuid) -> sqlx::Result<HashSet<Uuid>> {
    let ids: Vec<Uuid> =
        sqlx::query_scalar("SELECT blocked_id FROM blocks WHERE user_id = $1 UNION SELECT user_id FROM blocks WHERE blocked_id = $1")
            .bind(me)
            .fetch_all(db)
            .await?;
    Ok(ids.into_iter().collect())
}
pub async fn blocked(db: &PgPool, by: Uuid, whom: Uuid) -> sqlx::Result<bool> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM blocks WHERE user_id = $1 AND blocked_id = $2)")
        .bind(by)
        .bind(whom)
        .fetch_one(db)
        .await
}
/// Условие для запросов, где `u` — другой человек, а `$1` — тот, кто смотрит: заблокированные и гости с настоящими
/// людьми друг друга не видят.
pub const MEETS: &str = "NOT EXISTS (SELECT 1 FROM blocks b WHERE (b.user_id, b.blocked_id) IN (($1, u.id), (u.id, $1)))
    AND u.guest = (SELECT m.guest FROM users m WHERE m.id = $1)";

#[derive(Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
struct Brief {
    id: Uuid,
    name: String,
    avatar_url: Option<String>,
}
async fn list(State(st): State<AppState>, Viewer(u): Viewer) -> AppResult<Json<Vec<Brief>>> {
    let sql =
        "SELECT u.id, u.name, u.avatar_url FROM blocks b JOIN users u ON u.id = b.blocked_id WHERE b.user_id = $1 ORDER BY b.at DESC, u.id";
    Ok(Json(sqlx::query_as(sql).bind(u.id).fetch_all(&st.db).await?))
}
async fn block(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    if id == u.id {
        return Err(bad("себя заблокировать нельзя"));
    }
    st.limiter.person(u.id, "block", 30)?;
    sqlx::query("INSERT INTO blocks (user_id, blocked_id) SELECT $1, id FROM users WHERE id = $2 ON CONFLICT DO NOTHING")
        .bind(u.id)
        .bind(id)
        .execute(&st.db)
        .await?;
    if !blocked(&st.db, u.id, id).await? {
        return Err(AppError::NotFound);
    }
    // Сообщения перестают приходить сразу, а общий список друзей может отвечать долго
    st.rooms.recheck();
    friends::part(&st, u.id, id).await?;
    st.live.poke();
    Ok(StatusCode::NO_CONTENT)
}
async fn unblock(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    sqlx::query("DELETE FROM blocks WHERE user_id = $1 AND blocked_id = $2").bind(u.id).bind(id).execute(&st.db).await?;
    st.rooms.recheck();
    Ok(StatusCode::NO_CONTENT)
}

// ─── Жалобы ───

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Report {
    user_id: Uuid,
    room_id: Option<Uuid>,
    text: Option<String>,
    reason: String,
    note: Option<String>,
}
async fn report(State(st): State<AppState>, Viewer(u): Viewer, Body(b): Body<Report>) -> AppResult<StatusCode> {
    if b.user_id == u.id {
        return Err(bad("на себя жаловаться не нужно"));
    }
    if !REASONS.contains(&b.reason.as_str()) {
        return Err(field("reason", "причина — spam, abuse, sexual или other"));
    }
    st.limiter.person(u.id, "report", 10)?;
    let name: String = sqlx::query_scalar("SELECT name FROM users WHERE id = $1").bind(b.user_id).fetch_one(&st.db).await?;
    let cut = |t: Option<String>| t.map(|t| t.trim().chars().take(MAX_TEXT).collect::<String>()).filter(|t| !t.is_empty());
    let note = cut(b.note);
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO reports (user_id, about_id, reason, text, note, room_id) VALUES ($1, $2, $3, $4, $5, $6) RETURNING id",
    )
    .bind(u.id)
    .bind(b.user_id)
    .bind(&b.reason)
    .bind(cut(b.text))
    .bind(&note)
    .bind(b.room_id)
    .fetch_one(&st.db)
    .await?;
    let data = Data { who: Some(u.name.clone()), by: Some(u.id), about: Some(name), note, report: Some(id), ..Data::default() };
    notices::reported(&st, u.id, data).await;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
struct Case {
    id: Uuid,
    #[sqlx(json)]
    by: serde_json::Value,
    #[sqlx(json)]
    about: serde_json::Value,
    reason: String,
    text: Option<String>,
    note: Option<String>,
    at: DateTime<Utc>,
    resolved_at: Option<DateTime<Utc>>,
    resolved_by: Option<String>,
}
#[derive(Deserialize)]
struct Which {
    /// Показать и разобранные
    #[serde(default)]
    all: bool,
}
async fn reports(State(st): State<AppState>, Admin(_): Admin, Query(q): Query<Which>) -> AppResult<Json<Vec<Case>>> {
    let sql = "SELECT r.id, jsonb_build_object('id', b.id, 'name', b.name) AS by, r.reason, r.text, r.note, r.at, r.resolved_at,
            jsonb_build_object('id', a.id, 'name', a.name, 'avatarUrl', a.avatar_url, 'blocked', a.blocked_at IS NOT NULL OR a.hub_closed) AS about,
            (SELECT name FROM users WHERE id = r.resolved_by) AS resolved_by
        FROM reports r JOIN users b ON b.id = r.user_id JOIN users a ON a.id = r.about_id
        WHERE $1 OR r.resolved_at IS NULL ORDER BY r.resolved_at IS NOT NULL, r.at DESC, r.id LIMIT $2";
    Ok(Json(sqlx::query_as(sql).bind(q.all).bind(PAGE).fetch_all(&st.db).await?))
}
async fn resolve(State(st): State<AppState>, Admin(me): Admin, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    let (about, name, fresh): (Uuid, String, bool) = sqlx::query_as(
        "UPDATE reports r SET resolved_at = coalesce(r.resolved_at, now()), resolved_by = coalesce(r.resolved_by, $2) FROM users u
         WHERE r.id = $1 AND u.id = r.about_id RETURNING u.id, u.name, old.resolved_at IS NULL",
    )
    .bind(id)
    .bind(me.id)
    .fetch_one(&st.db)
    .await?;
    if fresh {
        sqlx::query("UPDATE notifications SET read = true WHERE kind = 'report' AND NOT read AND data->>'report' = $1::text")
            .bind(id)
            .execute(&st.db)
            .await?;
        st.live.poke();
        audit::write(&st.db, &me, "report.resolve", Some(&name), Some(about), vec![]).await;
    }
    Ok(StatusCode::NO_CONTENT)
}
