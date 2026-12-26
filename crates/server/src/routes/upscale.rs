//! Готовый 4K: администратор просит сервер сделать его заранее, отменяет и удаляет. Как он делается — `src/upscale.rs`.

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{delete, get},
};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    AppState, audit,
    auth::Admin,
    error::{AppError, AppResult, Body, field},
    library::free_space,
    say::Lang,
    tell,
    upscale::{self, NETS, RESERVE, Scope, Sorted, Video},
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/admin/upscale", get(state).post(start).delete(cancel))
        .route("/api/admin/upscale/estimate", get(estimate))
        .route("/api/admin/upscale/ready", delete(remove))
        .route("/api/admin/upscale/titles", get(titles))
        .route("/api/admin/jobs/{id}", delete(drop_job))
}

struct Found {
    name: String,
    sorted: Sorted,
}
async fn find(st: &AppState, s: &Scope) -> AppResult<Found> {
    // Только рисованное: сети учились на нём, живому кино они вредят
    let (name, drawn): (String, bool) = sqlx::query_as("SELECT title, anime OR $2 = ANY(genres) FROM titles WHERE id = $1")
        .bind(s.title_id)
        .bind(tell::genre("animation", Lang::RU))
        .fetch_one(&st.db)
        .await?;
    let mut sorted = upscale::sort(upscale::videos(&st.db, s).await?);
    if !drawn {
        sorted.todo.clear();
        if sorted.ready.is_empty() && sorted.queued.is_empty() {
            sorted.reason = Some("улучшаем только аниме и мультфильмы");
        }
    }
    Ok(Found { name, sorted })
}
fn shown(s: &Sorted) -> Json<Value> {
    Json(json!({
        "todo": s.todo.len(), "queued": s.queued.len(), "ready": s.ready.len(),
        "readyBytes": s.ready.iter().map(|v| v.size_bytes).sum::<i64>(), "reason": s.reason,
    }))
}

async fn state(State(st): State<AppState>, Admin(_): Admin, Query(s): Query<Scope>) -> AppResult<Json<Value>> {
    Ok(shown(&find(&st, &s).await?.sorted))
}

/// Место: сколько займёт готовое и сколько свободно там, где лежат файлы.
struct Room {
    ms: Option<i64>,
    bytes: i64,
    free: Option<u64>,
    enough: bool,
}
async fn measure(st: &AppState, todo: &[Video], net: &str) -> AppResult<Room> {
    let Some(sample) = todo.first() else { return Err(AppError::Missing("здесь улучшать нечего")) };
    let pace = upscale::pace(st, net, sample).await.unwrap_or_else(|e| {
        // Без пробы можно обойтись: скажем только о месте
        tracing::warn!(error = format!("{e:#}"), net, "cannot measure the net");
        None
    });
    let (ms, bytes) = upscale::estimate(todo, pace);
    // Пока готовое собирается из кусков, самое большое видео лежит на диске дважды
    let twice = todo.iter().map(|v| upscale::estimate(std::slice::from_ref(v), pace).1).max().unwrap_or(0);
    let mut dirs: Vec<_> = todo.iter().filter_map(|v| Some(std::path::Path::new(&v.path).parent()?.to_path_buf())).collect();
    dirs.dedup();
    let free = free_space(dirs).await?;
    let need = (bytes + twice).unsigned_abs() + RESERVE;
    Ok(Room { ms, bytes, free, enough: free.is_none_or(|f| f >= need) })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Which {
    title_id: Uuid,
    season: Option<i32>,
    episode_id: Option<Uuid>,
    net: String,
}
impl Which {
    fn scope(&self) -> AppResult<Scope> {
        if !NETS.contains(&self.net.as_str()) {
            return Err(field("net", "такой сети нет"));
        }
        Ok(Scope { title_id: self.title_id, season: self.season, episode_id: self.episode_id })
    }
}

async fn estimate(State(st): State<AppState>, Admin(_): Admin, Query(w): Query<Which>) -> AppResult<Json<Value>> {
    let found = find(&st, &w.scope()?).await?;
    let r = measure(&st, &found.sorted.todo, &w.net).await?;
    Ok(Json(json!({"ms": r.ms, "sizeBytes": r.bytes, "freeBytes": r.free, "enough": r.enough})))
}

async fn start(State(st): State<AppState>, Admin(u): Admin, Body(w): Body<Which>) -> AppResult<Json<Value>> {
    let s = w.scope()?;
    let found = find(&st, &s).await?;
    if let Some(why) = found.sorted.reason {
        return Err(AppError::Conflict { code: "upscale_unfit", message: why.into() });
    }
    if !found.sorted.todo.is_empty() {
        if !measure(&st, &found.sorted.todo, &w.net).await?.enough {
            return Err(AppError::Conflict {
                code: "no_space", message: "на диске не хватает места для готового 4K".into()
            });
        }
        for v in &found.sorted.todo {
            upscale::queue(&st.db, &found.name, v, &w.net).await?;
        }
        audit::write(&st.db, &u, "upscale.start", Some(&found.name), Some(s.title_id), vec![]).await;
    }
    Ok(shown(&find(&st, &s).await?.sorted))
}

async fn cancel(State(st): State<AppState>, Admin(u): Admin, Query(s): Query<Scope>) -> AppResult<Json<Value>> {
    let ids: Vec<Uuid> = upscale::videos(&st.db, &s).await?.iter().map(|v| v.id).collect();
    if upscale::cancel(&st, &ids).await? > 0 {
        audit::write(&st.db, &u, "upscale.stop", Some(&find(&st, &s).await?.name), Some(s.title_id), vec![]).await;
    }
    Ok(shown(&find(&st, &s).await?.sorted))
}

/// Снимает одну работу — идущую или неудачную — из списка задач. Остальные задачи сервер ведёт сам.
async fn drop_job(State(st): State<AppState>, Admin(u): Admin, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    let (file, title, name): (Uuid, Option<Uuid>, Option<String>) = sqlx::query_as(
        "SELECT f.id, t.id, t.title FROM jobs j JOIN files f ON f.id::text = j.key LEFT JOIN titles t ON t.id = f.title_id WHERE j.id = $1 AND j.kind = 'upscale'",
    )
    .bind(id)
    .fetch_one(&st.db)
    .await?;
    if upscale::cancel(&st, &[file]).await? > 0 {
        audit::write(&st.db, &u, "upscale.stop", name.as_deref(), title, vec![]).await;
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Удаляет готовое с диска. Исходные файлы остаются.
async fn remove(State(st): State<AppState>, Admin(u): Admin, Query(s): Query<Scope>) -> AppResult<Json<Value>> {
    let found = find(&st, &s).await?;
    let all = upscale::videos(&st.db, &s).await?;
    // Исходной версии больше нет — эта единственная, и удаляют её там, где удаляют видео
    let extra = |v: &&Video| all.iter().any(|o| !o.made && o.episodes == v.episodes);
    let gone: Vec<(Uuid, String)> = found.sorted.ready.iter().filter(extra).map(|v| (v.id, v.path.clone())).collect();
    if !gone.is_empty() {
        upscale::erase(&st, &gone).await.map_err(|e| {
            tracing::warn!(error = format!("{e:#}"), "cannot delete upscaled files");
            crate::error::bad(e.to_string())
        })?;
        audit::write(&st.db, &u, "upscale.remove", Some(&found.name), Some(s.title_id), vec![]).await;
    }
    Ok(shown(&find(&st, &s).await?.sorted))
}

/// Тайтлы, у которых есть готовый 4K или работа над ним.
async fn titles(State(st): State<AppState>, Admin(_): Admin) -> AppResult<Json<Vec<Value>>> {
    let rows: Vec<(Uuid, String, i64, i64, i64)> = sqlx::query_as(
        "SELECT t.id, t.title, count(*) FILTER (WHERE f.upscaled IS NOT NULL), coalesce(sum(f.size_bytes) FILTER (WHERE f.upscaled IS NOT NULL), 0)::bigint, count(j.id)
         FROM files f JOIN titles t ON t.id = f.title_id LEFT JOIN jobs j ON j.kind = 'upscale' AND j.key = f.id::text AND j.state <> 'failed'
         WHERE f.kind = 'video' AND NOT f.missing AND (f.upscaled IS NOT NULL OR j.id IS NOT NULL) GROUP BY t.id ORDER BY t.title",
    )
    .fetch_all(&st.db)
    .await?;
    let view =
        |(id, title, ready, bytes, queued)| json!({"titleId": id, "title": title, "ready": ready, "readyBytes": bytes, "queued": queued});
    Ok(Json(rows.into_iter().map(view).collect()))
}
