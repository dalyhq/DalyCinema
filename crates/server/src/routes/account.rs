//! Свой аккаунт целиком: удалить его может сам человек.

use axum::{
    Router,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::delete,
};
use axum_extra::extract::cookie::CookieJar;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use super::people::{RULES, others_rule};
use crate::{
    AppState, access,
    auth::{AnyUser, User, no_cookie},
    error::AppResult,
    offline,
};

pub fn routes() -> Router<AppState> {
    Router::new().route("/api/me", delete(leave))
}

/// Может ли человек удалить себя: сервер без хозяина не остаётся.
pub async fn may_leave(db: &PgPool, u: &User) -> sqlx::Result<bool> {
    if !u.is_admin() {
        return Ok(true);
    }
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT NOT EXISTS (SELECT 1 FROM users u WHERE u.id = $1 AND {RULES}) OR EXISTS (SELECT 1 FROM users u WHERE u.id <> $1 AND {RULES})"
    )))
    .bind(u.id)
    .fetch_one(db)
    .await
}

async fn leave(State(st): State<AppState>, AnyUser(u): AnyUser, jar: CookieJar) -> AppResult<Response> {
    let mut tx = st.db.begin().await?;
    // Замок общий с правкой людей: двое последних администраторов не уйдут разом
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('people'))").execute(&mut *tx).await?;
    let rules: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT EXISTS (SELECT 1 FROM users u WHERE u.id = $1 AND {RULES})")))
        .bind(u.id)
        .fetch_one(&mut *tx)
        .await?;
    if rules {
        others_rule(&mut tx, u.id).await?;
    }
    erase(&mut tx, &[u.id]).await?;
    tx.commit().await?;
    forget(&st, &[u.id]).await?;
    Ok((jar.remove(no_cookie()), StatusCode::NO_CONTENT).into_response())
}

/// Стирает людей и упоминания о них. Просмотр, списки, оценки, входы, стикеры и жалобы уходят вместе со строкой человека.
pub async fn erase(tx: &mut PgConnection, ids: &[Uuid]) -> sqlx::Result<()> {
    // Уведомления другим: в них его имя и слова
    sqlx::query(
        "DELETE FROM notifications n USING users u WHERE u.id = ANY($1) AND (n.data->>'by' = u.id::text
            OR NOT n.data ? 'by' AND n.data->>'who' = u.name AND n.kind IN ('friend', 'invite', 'advice', 'request')
            OR n.data->>'report' IN (SELECT r.id::text FROM reports r WHERE u.id IN (r.user_id, r.about_id)))",
    )
    .bind(ids)
    .execute(&mut *tx)
    .await?;
    // Журнал управления остаётся, но уже без имени
    sqlx::query("UPDATE audit SET user_name = '—' WHERE user_id = ANY($1)").bind(ids).execute(&mut *tx).await?;
    sqlx::query("UPDATE audit SET target = NULL, target_id = NULL, changes = '[]' WHERE target_id = ANY($1)")
        .bind(ids)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM users WHERE id = ANY($1)").bind(ids).execute(tx).await?;
    Ok(())
}
/// То же для памяти и диска: сообщения в комнатах, начатые просмотры, копии для просмотра без сети.
pub async fn forget(st: &AppState, ids: &[Uuid]) -> AppResult<()> {
    st.rooms.forget(ids);
    st.friends.forget(ids);
    access::enforce(st).await?;
    offline::clean(st).await?;
    Ok(())
}
