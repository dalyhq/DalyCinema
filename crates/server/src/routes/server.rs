//! Сервер: расписание, журнал сервера, журнал действий и резервная копия.

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::types::Json as Db;
use tokio_util::io::ReaderStream;
use uuid::Uuid;

use crate::{
    AppState,
    audit::{self, Change},
    auth::Admin,
    backup,
    error::{AppError, AppResult, bad},
    logs,
    plugins::ticks,
    say::{Lang, lang},
    schedule,
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/admin/schedule", get(planned))
        .route("/api/admin/schedule/{key}/run", post(run))
        .route("/api/admin/logs", get(server_log))
        .route("/api/admin/audit", get(actions))
        .route("/api/admin/flow", get(flows))
        .route("/api/admin/flow/{id}", get(flow))
        .route("/api/admin/backup", get(backup_state).post(make_backup))
}
/// Копия уже сжата, поэтому отдаётся мимо общего сжатия.
pub fn files() -> Router<AppState> {
    Router::new().route("/api/admin/backup/file", get(backup_file))
}

// ─── Расписание ───

async fn planned(State(st): State<AppState>, Admin(_): Admin, h: HeaderMap) -> AppResult<Json<Vec<schedule::Row>>> {
    Ok(Json(schedule::list(&st, lang(&h)).await?))
}
async fn run(State(st): State<AppState>, Admin(me): Admin, Path(key): Path<String>) -> AppResult<StatusCode> {
    let name = if key.starts_with("plugin:") {
        ticks::run(&st, &key).await?
    } else {
        st.schedule.run(&key)?;
        schedule::word(&key, "name", Lang::RU).into()
    };
    audit::write(&st.db, &me, "schedule.run", Some(&name), None, vec![]).await;
    Ok(StatusCode::ACCEPTED)
}

// ─── Журналы ───

#[derive(Deserialize)]
struct LogQuery {
    level: Option<String>,
    q: Option<String>,
    before: Option<DateTime<Utc>>,
    after: Option<DateTime<Utc>>,
}
async fn server_log(Admin(_): Admin, Query(q): Query<LogQuery>) -> AppResult<Json<Value>> {
    let level = q.level.as_deref().filter(|l| !l.is_empty());
    if level.is_some_and(|l| !logs::known(l)) {
        return Err(bad("level — error, warn, info, debug или trace"));
    }
    let (items, more) = logs::read(&logs::Ask { level, q: q.q.as_deref(), before: q.before, after: q.after }, 200);
    let next = items.last().filter(|_| more).map(|l| l.at);
    Ok(Json(json!({"items": items, "next": next})))
}

#[derive(Deserialize)]
struct AuditQuery {
    /// Кто действовал или над кем
    user: Option<Uuid>,
    /// Вид целиком или его начало: `person.block`, `person`
    kind: Option<String>,
    before: Option<Uuid>,
}
#[derive(sqlx::FromRow)]
struct Act {
    id: Uuid,
    at: DateTime<Utc>,
    user_id: Option<Uuid>,
    user_name: String,
    via: Option<String>,
    kind: String,
    target: Option<String>,
    changes: Db<Vec<Change>>,
}
async fn actions(State(st): State<AppState>, Admin(_): Admin, Query(q): Query<AuditQuery>, h: HeaderMap) -> AppResult<Json<Value>> {
    const PAGE: usize = 100;
    let lang = lang(&h);
    let mut rows: Vec<Act> = sqlx::query_as(
        "SELECT id, at, user_id, user_name, via, kind, target, changes FROM audit WHERE ($1::uuid IS NULL OR user_id = $1 OR target_id = $1)
            AND ($2::text IS NULL OR kind = $2 OR split_part(kind, '.', 1) = $2)
            AND ($3::uuid IS NULL OR (at, id) < (SELECT at, id FROM audit WHERE id = $3)) ORDER BY at DESC, id DESC LIMIT $4",
    )
    .bind(q.user)
    .bind(q.kind.filter(|k| !k.is_empty()))
    .bind(q.before)
    .bind(PAGE as i64 + 1)
    .fetch_all(&st.db)
    .await?;
    let more = rows.len() > PAGE;
    rows.truncate(PAGE);
    let next = rows.last().filter(|_| more).map(|r| r.id);
    let items: Vec<Value> = rows
        .into_iter()
        .map(|r| {
            let changes: Vec<Value> = r
                .changes
                .iter()
                .map(|c| json!({"field": c.field, "from": c.from, "to": if c.is_hidden() { lang.say("audit.hidden").into() } else { c.to.clone() }}))
                .collect();
            json!({
                "id": r.id, "at": r.at, "by": {"id": r.user_id, "name": r.user_name}, "kind": r.kind, "target": r.target,
                "text": audit::words(&r.kind, r.target.as_deref(), r.via.as_deref(), lang), "changes": changes,
            })
        })
        .collect();
    Ok(Json(json!({"items": items, "next": next})))
}

// ─── Журнал передачи ───

#[derive(Deserialize)]
struct FlowQuery {
    user: Option<Uuid>,
    /// Только те, где что-то шло не так
    #[serde(default)]
    bad: bool,
    before: Option<DateTime<Utc>>,
}
#[derive(sqlx::FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct Flow {
    id: Uuid,
    user_id: Uuid,
    user_name: String,
    /// Пусто, если администраторам историю видеть не положено
    title: Option<String>,
    episode: Option<String>,
    platform: String,
    device: Option<String>,
    way: Value,
    about: Option<Value>,
    smooth: i32,
    trouble: Value,
    started_at: DateTime<Utc>,
    last_at: DateTime<Utc>,
}
/// Что человек смотрит, видно, только если это разрешено настройкой; свои просмотры видны всегда.
const FLOW: &str = "SELECT f.id, f.user_id, u.name AS user_name, CASE WHEN $1 OR f.user_id = $2 THEN t.title END AS title,
    CASE WHEN $1 OR f.user_id = $2 THEN f.episode END AS episode, f.platform, f.device, f.way, f.about, f.smooth, f.trouble, f.started_at, f.last_at
    FROM flows f JOIN users u ON u.id = f.user_id JOIN titles t ON t.id = f.title_id";

async fn flows(State(st): State<AppState>, Admin(me): Admin, Query(q): Query<FlowQuery>) -> AppResult<Json<Value>> {
    const PAGE: usize = 60;
    let mut rows: Vec<Flow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{FLOW} WHERE ($3::uuid IS NULL OR f.user_id = $3) AND (NOT $4 OR f.trouble <> '{{}}') AND ($5::timestamptz IS NULL OR f.last_at < $5) ORDER BY f.last_at DESC LIMIT $6"
    )))
    .bind(st.settings().await?.admins_see_history)
    .bind(me.id)
    .bind(q.user)
    .bind(q.bad)
    .bind(q.before)
    .bind(PAGE as i64 + 1)
    .fetch_all(&st.db)
    .await?;
    let more = rows.len() > PAGE;
    rows.truncate(PAGE);
    let next = rows.last().filter(|_| more).map(|r| r.last_at);
    Ok(Json(json!({"items": rows, "next": next})))
}
async fn flow(State(st): State<AppState>, Admin(me): Admin, Path(id): Path<Uuid>) -> AppResult<Json<Value>> {
    let row: Flow = sqlx::query_as(sqlx::AssertSqlSafe(format!("{FLOW} WHERE f.id = $3")))
        .bind(st.settings().await?.admins_see_history)
        .bind(me.id)
        .bind(id)
        .fetch_optional(&st.db)
        .await?
        .ok_or(AppError::NotFound)?;
    // Последние полтора часа: старое — в выгрузке не нужно
    let lines: Vec<(DateTime<Utc>, i64, Value)> =
        sqlx::query_as("SELECT at, position_ms, data FROM flow_lines WHERE flow_id = $1 ORDER BY n DESC LIMIT 1500")
            .bind(id)
            .fetch_all(&st.db)
            .await?;
    let lines: Vec<Value> = lines
        .into_iter()
        .map(|(at, position, mut data)| {
            data["at"] = json!(at);
            data["positionMs"] = position.into();
            data
        })
        .collect();
    Ok(Json(json!({"flow": row, "lines": lines})))
}

// ─── Резервная копия ───

async fn backup_state(State(st): State<AppState>, Admin(_): Admin) -> AppResult<Json<backup::State>> {
    Ok(Json(backup::state(&st).await?))
}
async fn make_backup(State(st): State<AppState>, Admin(me): Admin) -> AppResult<StatusCode> {
    st.schedule.run("backup")?;
    audit::write(&st.db, &me, "backup.run", None, None, vec![]).await;
    Ok(StatusCode::ACCEPTED)
}
async fn backup_file(State(st): State<AppState>, Admin(me): Admin) -> AppResult<Response> {
    let path = backup::latest(&st).await?.ok_or(AppError::Missing("резервной копии ещё нет"))?;
    let file = tokio::fs::File::open(&path).await?;
    let size = file.metadata().await?.len();
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    audit::write(&st.db, &me, "backup.download", None, None, vec![]).await;
    let headers = [
        (header::CONTENT_TYPE, "application/octet-stream".to_string()),
        (header::CONTENT_LENGTH, size.to_string()),
        (header::CONTENT_DISPOSITION, format!("attachment; filename=\"{name}\"")),
        (header::CACHE_CONTROL, "no-store".into()),
    ];
    Ok((headers, axum::body::Body::from_stream(ReaderStream::new(file))).into_response())
}
