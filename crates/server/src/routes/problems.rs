//! «Сообщить о проблеме»: приём от людей и список администратора. Что уходит наружу — `crate::problems`.

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    routing::{get, post},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    AppState, audit,
    auth::{Admin, Viewer, device_name},
    error::{AppError, AppResult, Body, field},
    problems,
};

const LONGEST: usize = 2000;
const PAGE: i64 = 200;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/problems", post(tell))
        .route("/api/admin/problems", get(list))
        .route("/api/admin/problems/{id}/resolve", post(resolve))
}

#[derive(Deserialize)]
struct Problem {
    text: String,
    /// Вид экрана, а не адрес: `player`, `title`, `settings`
    screen: Option<String>,
    /// Версия приложения; у сайта она та же, что у сервера
    app: Option<String>,
    system: Option<String>,
}

/// Короткое слово из своих: всё, что на него не похоже, не берём, чтобы сюда не попал адрес с названием.
fn word(s: Option<String>, ok: fn(char) -> bool) -> Option<String> {
    s.map(|s| s.trim().to_string()).filter(|s| !s.is_empty() && s.len() <= 60 && s.chars().all(ok))
}

async fn tell(State(st): State<AppState>, Viewer(u): Viewer, headers: HeaderMap, Body(b): Body<Problem>) -> AppResult<StatusCode> {
    // Гость демо-сервера — кто угодно из интернета
    if u.guest {
        return Err(AppError::Forbidden("гостю это недоступно"));
    }
    let text = b.text.trim();
    if text.is_empty() {
        return Err(field("text", "напишите, что случилось"));
    }
    if text.chars().count() > LONGEST {
        return Err(field("text", "слишком длинно"));
    }
    st.limiter.person(u.id, "problem", 3)?;
    let platform: Option<String> =
        sqlx::query_scalar("SELECT platform FROM sessions WHERE id = $1").bind(u.session_id).fetch_optional(&st.db).await?;
    let platform = platform.filter(|p| !p.is_empty()).unwrap_or_else(|| "web".into());
    let system = if platform == "web" {
        Some(device_name(&headers))
    } else {
        word(b.system, |c| c.is_ascii_alphanumeric() || " .,()-_".contains(c))
    };
    let app = word(b.app, |c| c.is_ascii_alphanumeric() || ".-+ ()".contains(c)).unwrap_or_else(|| env!("CARGO_PKG_VERSION").into());
    sqlx::query(
        "INSERT INTO problems (user_id, text, outgoing, screen, platform, app, system, server, send_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, CASE WHEN $9 THEN now() END)",
    )
    .bind(u.id)
    .bind(text)
    .bind(problems::outgoing(&st.db, text).await?)
    .bind(word(b.screen, |c| c.is_ascii_lowercase() || c == '-'))
    .bind(platform)
    .bind(app)
    .bind(system)
    .bind(env!("CARGO_PKG_VERSION"))
    .bind(st.config.problems.is_some() && st.settings().await?.problems_to_developers && u.settings().share_problems)
    .execute(&st.db)
    .await?;
    st.live.poke();
    // Человек не ждёт чужой службы: не ушло сейчас — уйдёт позже
    tokio::spawn(async move {
        if let Err(e) = problems::send(&st).await {
            tracing::warn!(error = %e, "send problem reports");
        }
    });
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
struct Case {
    id: Uuid,
    #[sqlx(json)]
    by: serde_json::Value,
    text: String,
    outgoing: String,
    screen: Option<String>,
    platform: String,
    app: String,
    system: Option<String>,
    server: String,
    at: DateTime<Utc>,
    sent_at: Option<DateTime<Utc>>,
    /// Ещё уйдёт само
    waiting: bool,
    resolved_at: Option<DateTime<Utc>>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Cases {
    items: Vec<Case>,
    /// Где завести issue руками: «владелец/репозиторий»
    repository: Option<String>,
}
#[derive(Deserialize)]
struct Which {
    #[serde(default)]
    all: bool,
}
async fn list(State(st): State<AppState>, Admin(_): Admin, Query(q): Query<Which>) -> AppResult<Json<Cases>> {
    let sql =
        "SELECT p.id, jsonb_build_object('id', u.id, 'name', u.name) AS by, p.text, p.outgoing, p.screen, p.platform, p.app, p.system,
            p.server, p.at, p.sent_at, p.send_at IS NOT NULL AS waiting, p.resolved_at
        FROM problems p JOIN users u ON u.id = p.user_id
        WHERE $1 OR p.resolved_at IS NULL ORDER BY p.resolved_at IS NOT NULL, p.at DESC, p.id LIMIT $2";
    let items = sqlx::query_as(sql).bind(q.all).bind(PAGE).fetch_all(&st.db).await?;
    Ok(Json(Cases { items, repository: st.config.releases.clone() }))
}
async fn resolve(State(st): State<AppState>, Admin(me): Admin, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    let fresh: bool = sqlx::query_scalar(
        "UPDATE problems SET resolved_at = coalesce(resolved_at, now()), resolved_by = coalesce(resolved_by, $2)
         WHERE id = $1 RETURNING old.resolved_at IS NULL",
    )
    .bind(id)
    .bind(me.id)
    .fetch_one(&st.db)
    .await?;
    if fresh {
        st.live.poke();
        audit::write(&st.db, &me, "problem.resolve", None, None, vec![]).await;
    }
    Ok(StatusCode::NO_CONTENT)
}
