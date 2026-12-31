//! «Сообщить о проблеме»: приём от людей и список администратора. Что уходит наружу — `crate::problems`.

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::IntoResponse,
    routing::{get, post},
};
use base64::{Engine, prelude::BASE64_STANDARD};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    AppState, audit,
    auth::{Admin, User, Viewer, device_name},
    error::{AppError, AppResult, Body, field},
    problems::{self, Failure, Place, Step},
    stickers,
};

const LONGEST: usize = 2000;
const PAGE: i64 = 200;
/// Снимок экрана вместе с письмом
const MAX: usize = 12 << 20;
/// Надписи на снимке ещё читаются
const SHOT_SIDE: u32 = 1600;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/problems", post(tell).layer(DefaultBodyLimit::max(MAX)))
        .route("/api/errors", post(failed))
        .route("/api/admin/problems", get(list))
        .route("/api/admin/problems/{id}/shot", get(shot))
        .route("/api/admin/problems/{id}/resolve", post(resolve))
}

#[derive(Deserialize)]
struct Problem {
    text: String,
    #[serde(flatten)]
    at: Where,
    /// Снимок экрана в base64: приложил сам человек
    shot: Option<String>,
}
#[derive(Deserialize)]
struct Failed {
    #[serde(flatten)]
    what: Failure,
    #[serde(flatten)]
    at: Where,
}
#[derive(Deserialize)]
struct Where {
    /// Вид экрана, а не адрес: `player`, `title`, `settings`
    screen: Option<String>,
    /// Версия приложения; старые сайты её не присылали
    app: Option<String>,
    system: Option<String>,
    #[serde(default)]
    trail: Vec<Step>,
}

/// Короткое слово из своих: всё, что на него не похоже, не берём, чтобы сюда не попал адрес с названием.
fn word(s: Option<String>, ok: fn(char) -> bool) -> Option<String> {
    s.map(|s| s.trim().to_string()).filter(|s| !s.is_empty() && s.len() <= 60 && s.chars().all(ok))
}

/// Приложение, система и шаги — только то, что похоже на себя.
async fn place(st: &AppState, u: &User, headers: &HeaderMap, w: Where) -> AppResult<Place> {
    let platform: Option<String> =
        sqlx::query_scalar("SELECT platform FROM sessions WHERE id = $1").bind(u.session_id).fetch_optional(&st.db).await?;
    let platform = platform.filter(|p| !p.is_empty()).unwrap_or_else(|| "web".into());
    let system =
        if platform == "web" { Some(device_name(headers)) } else { word(w.system, |c| c.is_ascii_alphanumeric() || " .,()-_".contains(c)) };
    Ok(Place {
        app: word(w.app, |c| c.is_ascii_alphanumeric() || ".-+ ()".contains(c)).unwrap_or_else(|| env!("CARGO_PKG_VERSION").into()),
        screen: word(w.screen, |c| c.is_ascii_lowercase() || c == '-'),
        trail: problems::steps(w.trail),
        platform,
        system,
    })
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
    let shot = match b.shot {
        Some(raw) => Some(
            tokio::task::spawn_blocking(move || {
                let raw = BASE64_STANDARD.decode(raw)?;
                // Пересохраняем: в файле с телефона лежит место съёмки
                let p = stickers::picture_to(&raw, SHOT_SIDE)?;
                if p.mime == "image/jpeg" { Ok(p.data) } else { flat(&p.data) }
            })
            .await
            .map_err(anyhow::Error::from)?
            .map_err(|_| field("shot", "не получилось прочитать картинку"))?,
        ),
        None => None,
    };
    let p = place(&st, &u, &headers, b.at).await?;
    sqlx::query(
        "INSERT INTO problems (user_id, text, outgoing, screen, platform, app, system, server, send_at, trail, shot)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, CASE WHEN $9 THEN now() END, $10, $11)",
    )
    .bind(u.id)
    .bind(text)
    .bind(problems::outgoing(&st.db, text).await?)
    .bind(p.screen)
    .bind(p.platform)
    .bind(p.app)
    .bind(p.system)
    .bind(env!("CARGO_PKG_VERSION"))
    .bind(st.config.problems.is_some() && st.settings().await?.problems_to_developers && u.settings().share_problems)
    .bind(sqlx::types::Json(p.trail))
    .bind(shot)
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

/// Прозрачный или движущийся снимок — в обычный JPEG.
fn flat(raw: &[u8]) -> anyhow::Result<Vec<u8>> {
    let mut out = Vec::new();
    image::load_from_memory(raw)?.to_rgb8().write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Jpeg)?;
    Ok(out)
}

/// Ошибка программы. Выключено — молча забываем: приложение могло не узнать об этом вовремя.
async fn failed(State(st): State<AppState>, Viewer(u): Viewer, headers: HeaderMap, Body(b): Body<Failed>) -> AppResult<StatusCode> {
    let on = st.config.problems.is_some() && !u.guest && st.settings().await?.errors_to_developers && u.settings().share_problems;
    if !on {
        return Ok(StatusCode::NO_CONTENT);
    }
    st.limiter.person(u.id, "error", 10)?;
    let place = place(&st, &u, &headers, b.at).await?;
    tokio::spawn(async move {
        let Some(dsn) = &st.config.problems else { return };
        if let Err(e) = problems::failure(&st, dsn, b.what, place).await {
            tracing::warn!(error = %e, "send app error");
        }
    });
    Ok(StatusCode::NO_CONTENT)
}

/// Снимок видит администратор: в нём то же, что человек видел на экране.
async fn shot(State(st): State<AppState>, Admin(_): Admin, Path(id): Path<Uuid>) -> AppResult<impl IntoResponse> {
    let data: Option<Vec<u8>> = sqlx::query_scalar("SELECT shot FROM problems WHERE id = $1").bind(id).fetch_one(&st.db).await?;
    let data = data.ok_or(AppError::NotFound)?;
    Ok(([(header::CONTENT_TYPE, "image/jpeg"), (header::CACHE_CONTROL, "private, max-age=3600")], data))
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
    trail: sqlx::types::Json<Vec<Step>>,
    /// Есть ли снимок
    shot: bool,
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
            p.server, p.trail, p.shot IS NOT NULL AS shot, p.at, p.sent_at, p.send_at IS NOT NULL AS waiting, p.resolved_at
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
