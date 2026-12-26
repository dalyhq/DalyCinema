//! Уведомления на устройства: подписки человека и ключ Apple у администратора.

use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    routing::{delete, get, post, put},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    AppState,
    auth::{Admin, Viewer},
    error::{AppError, AppResult, Body, bad},
    push::{self, Address, apple},
    say::lang,
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/me/push", get(state).put(join))
        .route("/api/me/push/test", post(test))
        .route("/api/me/push/{id}", delete(leave))
        .route("/api/admin/push", get(overview))
        .route("/api/admin/push/apple", put(set_key).delete(drop_key))
}

#[derive(Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
struct Device {
    id: Uuid,
    name: String,
    platform: String,
    current: bool,
    last_seen_at: DateTime<Utc>,
    error: Option<String>,
}
async fn state(State(st): State<AppState>, Viewer(u): Viewer) -> AppResult<Json<Value>> {
    // Сперва ключ: с новым ключом прежних подписок уже нет
    let key = push::web::public(push::own_key(&st).await?);
    let devices: Vec<Device> = sqlx::query_as(
        "SELECT s.id, s.name, s.platform, s.id = $2 AS current, s.last_seen_at, d.last_error AS error FROM push_devices d
         JOIN sessions s ON s.id = d.session_id WHERE s.user_id = $1 AND s.expires_at > now() ORDER BY s.id = $2 DESC, s.last_seen_at DESC",
    )
    .bind(u.id)
    .bind(u.session_id)
    .fetch_all(&st.db)
    .await?;
    Ok(Json(json!({"key": key, "apple": push::apple_key(&st).await?.is_some(), "devices": devices})))
}

#[derive(Deserialize)]
struct Join {
    web: Option<push::web::Subscription>,
    apple: Option<apple::Phone>,
    #[serde(default)]
    renew: bool,
}
async fn join(State(st): State<AppState>, Viewer(u): Viewer, headers: HeaderMap, Body(b): Body<Join>) -> AppResult<StatusCode> {
    st.limiter.person(u.id, "push", 20)?;
    let to = match (b.web, b.apple) {
        (Some(s), None) => Address::Web(s),
        (None, Some(p)) => {
            if push::apple_key(&st).await?.is_none() {
                return Err(AppError::Missing("администратор не настроил уведомления Apple"));
            }
            Address::Apple(p)
        }
        _ => return Err(bad("нужна подписка браузера или адрес приложения")),
    };
    // Без ключа сервера подписку было бы нечем подписать
    push::own_key(&st).await?;
    push::join(&st, &u, &to, lang(&headers), b.renew).await?;
    Ok(StatusCode::NO_CONTENT)
}
async fn leave(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    sqlx::query("DELETE FROM push_devices d USING sessions s WHERE s.id = d.session_id AND s.id = $1 AND s.user_id = $2")
        .bind(id)
        .bind(u.id)
        .execute(&st.db)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
async fn test(State(st): State<AppState>, Viewer(u): Viewer) -> AppResult<Json<Value>> {
    st.limiter.person(u.id, "push-test", 6)?;
    Ok(Json(match push::test(&st, u.session_id).await? {
        None => json!({"ok": true}),
        Some(e) => json!({"ok": false, "error": e}),
    }))
}

// ─── Администратор ───

async fn overview(State(st): State<AppState>, Admin(_): Admin) -> AppResult<Json<Value>> {
    let key: Option<(String, String, Option<String>)> =
        sqlx::query_as("SELECT key_id, team_id, last_error FROM push_keys WHERE name = 'apple'").fetch_optional(&st.db).await?;
    // После смены ключа сервера запись есть, а прочесть её нельзя
    let readable = push::apple_key(&st).await?.is_some();
    let (web, apple): (i64, i64) =
        sqlx::query_as("SELECT count(*) FILTER (WHERE kind = 'web'), count(*) FILTER (WHERE kind = 'apple') FROM push_devices")
            .fetch_one(&st.db)
            .await?;
    let key = key.filter(|_| readable).map(|(id, team, error)| json!({"keyId": id, "teamId": team, "error": error}));
    Ok(Json(json!({"web": web, "apple": apple, "key": key})))
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct KeyBody {
    key: String,
    key_id: String,
    team_id: String,
}
async fn set_key(State(st): State<AppState>, Admin(_): Admin, Body(b): Body<KeyBody>) -> AppResult<StatusCode> {
    push::set_apple_key(&st, &apple::Key { pem: b.key, id: b.key_id.trim().into(), team: b.team_id.trim().into() }).await?;
    Ok(StatusCode::NO_CONTENT)
}
async fn drop_key(State(st): State<AppState>, Admin(_): Admin) -> AppResult<StatusCode> {
    sqlx::query("DELETE FROM push_keys WHERE name = 'apple'").execute(&st.db).await?;
    st.push.signature.forget();
    Ok(StatusCode::NO_CONTENT)
}
