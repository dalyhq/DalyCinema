//! Перенос списков: ввезти файлом или по имени на AniList и вывезти своё. Чужих данных здесь не бывает: все запросы — о себе.

use axum::{
    Json, Router,
    body::{Body as Raw, Bytes},
    extract::{DefaultBodyLimit, Path, Query, State, rejection::BytesRejection},
    http::{StatusCode, header},
    response::IntoResponse,
    routing::{get, post},
};
use chrono::Utc;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::{
    AppState,
    auth::{User, Viewer},
    error::{AppError, AppResult, Body, bad, field},
    library::lists::{
        self,
        export::{self, FORMATS, Format},
    },
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/lists/export", get(formats))
        .route("/api/lists/export/{format}", get(download))
        .route("/api/lists/import", get(importing).post(import_name).delete(forget))
        .route("/api/lists/import/file", post(import_file).layer(DefaultBodyLimit::max(lists::MAX)))
        .route("/api/lists/import/start", post(start))
}

// ─── Вывезти ───

async fn formats(State(st): State<AppState>, Viewer(u): Viewer) -> AppResult<Json<Value>> {
    let counts = export::counts(&st, &u).await?;
    Ok(Json(Value::Object(FORMATS.iter().zip(counts).map(|(f, n)| (f.key().to_string(), json!(n))).collect::<Map<_, _>>())))
}
async fn download(State(st): State<AppState>, Viewer(u): Viewer, Path(format): Path<Format>) -> AppResult<impl IntoResponse> {
    let ids = export::titles(&st, &u, format).await?;
    let (name, mime) = format.file(Utc::now());
    let headers = [
        (header::CONTENT_TYPE, mime.to_string()),
        (header::CONTENT_DISPOSITION, format!("attachment; filename=\"{name}\"")),
        (header::CACHE_CONTROL, "no-store".to_string()),
    ];
    Ok((headers, Raw::from_stream(export::write(st, u.id, format, ids))))
}

// ─── Ввезти ───

async fn importing(State(st): State<AppState>, Viewer(u): Viewer) -> AppResult<Json<Value>> {
    type Row = (String, String, String, i32, i32, i32, Value, Option<Value>, Option<String>, Value);
    let row: Option<Row> = sqlx::query_as(
        // Полный список браузеру не нужен: хватит чисел и того, что не нашлось
        "SELECT source, name, state, done, total, known, missing, result, error,
            CASE WHEN state = 'ready' THEN (SELECT coalesce(jsonb_object_agg(m, n), '{}') FROM (SELECT coalesce(x->>'shown', 'none') AS m, count(*) AS n FROM jsonb_array_elements(items) x GROUP BY 1) y) ELSE '{}' END
         FROM anime_imports WHERE user_id = $1",
    )
    .bind(u.id)
    .fetch_optional(&st.db)
    .await?;
    Ok(Json(match row {
        Some((source, name, state, done, total, known, missing, result, error, statuses)) => json!({
            "source": source, "name": name, "state": state, "done": done, "total": total, "known": known, "missing": missing, "statuses": statuses,
            "result": result, "error": error,
        }),
        None => Value::Null,
    }))
}
/// Пока прошлый перенос идёт, новый не начинается: они спорили бы за одни и те же тайтлы.
async fn idle(st: &AppState, u: &User) -> AppResult<()> {
    let busy: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM anime_imports WHERE user_id = $1 AND state = 'running')")
        .bind(u.id)
        .fetch_one(&st.db)
        .await?;
    if busy { Err(AppError::Conflict { code: "busy", message: "перенос уже идёт".into() }) } else { Ok(()) }
}

#[derive(Deserialize)]
struct Name {
    name: String,
}
async fn import_name(State(st): State<AppState>, Viewer(u): Viewer, Body(b): Body<Name>) -> AppResult<StatusCode> {
    // Вставляют и ссылку на страницу
    let name = b.name.trim().trim_end_matches('/');
    let name = name.split_once("anilist.co/user/").map_or(name, |x| x.1).split('/').next().unwrap_or_default().trim_start_matches('@');
    if name.is_empty() || name.len() > 40 || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
        return Err(field("name", "имя на AniList — латиница и цифры"));
    }
    idle(&st, &u).await?;
    lists::begin(&st.db, u.id, "anilist", name, &[]).await?;
    Ok(StatusCode::ACCEPTED)
}

#[derive(Deserialize)]
struct FileName {
    name: Option<String>,
}
async fn import_file(
    State(st): State<AppState>,
    Viewer(u): Viewer,
    Query(q): Query<FileName>,
    raw: Result<Bytes, BytesRejection>,
) -> AppResult<StatusCode> {
    let raw = raw.map_err(|_| bad(format!("файл списка — не больше {} МБ", lists::MAX >> 20)))?;
    idle(&st, &u).await?;
    let name: String = q.name.unwrap_or_default().chars().filter(|c| !c.is_control()).take(100).collect();
    let label = name.clone();
    let (source, entries) =
        tokio::task::spawn_blocking(move || lists::parse(&raw, &label)).await.map_err(|e| AppError::Internal(e.into()))??;
    lists::begin(&st.db, u.id, source, &name, &entries).await?;
    Ok(StatusCode::ACCEPTED)
}
async fn start(State(st): State<AppState>, Viewer(u): Viewer) -> AppResult<StatusCode> {
    let id: Option<Uuid> =
        sqlx::query_scalar("UPDATE anime_imports SET state = 'running', done = 0 WHERE user_id = $1 AND state = 'ready' RETURNING id")
            .bind(u.id)
            .fetch_optional(&st.db)
            .await?;
    let id = id.ok_or_else(|| AppError::Conflict { code: "not_ready", message: "список ещё не прочитан".into() })?;
    lists::queue(&st.db, u.id, id).await?;
    Ok(StatusCode::ACCEPTED)
}
async fn forget(State(st): State<AppState>, Viewer(u): Viewer) -> AppResult<StatusCode> {
    sqlx::query("DELETE FROM anime_imports WHERE user_id = $1").bind(u.id).execute(&st.db).await?;
    Ok(StatusCode::NO_CONTENT)
}
