//! Домашний агент: его соединение и токен общего. Личные — в [`super::own_agents`].
//!
//! На `/api/agent/*` пускает только токен `dca_…`: ни сеансы людей, ни ключи API. Он же не открывает ничего другого:
//! остальные маршруты знают только сеансы.

use axum::{
    Json, Router,
    extract::{
        FromRequestParts, State,
        ws::{WebSocketUpgrade, rejection::WebSocketUpgradeRejection},
    },
    http::{StatusCode, header, request::Parts},
    response::Response,
    routing::{get, post},
};
use dalycinema_indexers::wire;
use serde_json::{Value, json};

use crate::{
    AppState,
    agent::{self, Badge, View},
    auth::{Admin, ClientIp},
    error::{AppError, AppResult, bad},
    hub,
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route(wire::PATH, get(live))
        .route("/api/agent/status", get(status))
        .route("/api/admin/agent", get(show))
        .route("/api/admin/agent/token", post(issue).delete(revoke))
}

/// Агент по своему токену.
struct Agent(Badge);
impl FromRequestParts<AppState> for Agent {
    type Rejection = AppError;
    async fn from_request_parts(parts: &mut Parts, st: &AppState) -> Result<Self, AppError> {
        let token = parts.headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Bearer "));
        if let Some(badge) = agent::whose(st, token.unwrap_or_default()).await? {
            return Ok(Self(badge));
        }
        let Ok(ClientIp(ip)) = ClientIp::from_request_parts(parts, st).await;
        st.limiter.check(ip, "agent", 30)?;
        Err(AppError::Unauthorized)
    }
}

async fn live(
    State(st): State<AppState>,
    Agent(badge): Agent,
    ws: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> AppResult<Response> {
    let ws = ws.map_err(|_| bad("здесь отвечают только по WebSocket"))?;
    Ok(ws.max_message_size(wire::MAX_MESSAGE).max_frame_size(wire::MAX_MESSAGE).on_upgrade(move |socket| agent::serve(st, badge, socket)))
}
/// Для `dalycinema-agent status` и `setup`: соединения не открывает и никого не вытесняет.
async fn status(State(st): State<AppState>, Agent(badge): Agent) -> AppResult<Json<View>> {
    Ok(Json(agent::view(&st, badge.owner.and(Some(badge.id))).await?))
}

/// `hub` — компьютер из DalyHub: пока сервер подключён к нему, агента заводят там, а здешний только запасной.
async fn show(State(st): State<AppState>, Admin(_): Admin) -> AppResult<Json<Value>> {
    let mut v = json!(agent::view(&st, None).await?);
    v["hub"] = json!(hub::computer(&st, None).await?);
    Ok(Json(v))
}
async fn issue(State(st): State<AppState>, Admin(_): Admin) -> AppResult<Json<Value>> {
    let (id, token) = agent::issue(&st).await?;
    Ok(Json(json!({"id": id, "token": token})))
}
async fn revoke(State(st): State<AppState>, Admin(_): Admin) -> AppResult<StatusCode> {
    agent::revoke(&st).await?;
    Ok(StatusCode::NO_CONTENT)
}
