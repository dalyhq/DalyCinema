//! Быстрый просмотр карточки: одним лёгким запросом — то, чего на самой карточке нет.

use std::path::{Path as FsPath, PathBuf};

use axum::{
    Json, Router,
    extract::{Path, Request, State},
    response::Response,
    routing::get,
};
use serde::Serialize;
use uuid::Uuid;

use super::{
    catalog::{self, Card, Target},
    playback::serve_file,
};
use crate::{
    AppState, access,
    auth::{User, Viewer},
    error::{AppError, AppResult},
    torrents::is_torrent,
};

pub fn routes() -> Router<AppState> {
    Router::new().route("/api/titles/{id}/glance", get(glance))
}
/// Отдельно от остальных: видео не сжимается.
pub fn media() -> Router<AppState> {
    Router::new().route("/api/trailers/{id}", get(trailer))
}

#[derive(Serialize)]
struct Glance {
    card: Card,
    target: Option<Target>,
    trailer: Option<Trailer>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Trailer {
    url: String,
    duration_ms: Option<i64>,
}

const TRAILER: &str = "f.kind = 'extra' AND f.extra = 'trailer' AND f.state = 'matched' AND NOT f.missing AND f.probe_error IS NULL AND ($2::uuid[] IS NULL OR f.library_id = ANY($2))";

async fn glance(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>) -> AppResult<Json<Glance>> {
    let card = catalog::cards(&st.db, &u, &[id]).await?.pop().ok_or(AppError::NotFound)?;
    // Трейлер — только свой файл. Чужой видеосайт на каждое наведение курсора знать не должен
    let file: Option<(Uuid, String, Option<i64>)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT f.id, f.path, f.duration_ms FROM files f WHERE f.title_id = $1 AND {TRAILER} ORDER BY f.path LIMIT 1"
    )))
    .bind(id)
    .bind(u.shelves())
    .fetch_optional(&st.db)
    .await?;
    let trailer =
        file.filter(|f| !is_torrent(f.1.as_ref())).map(|(id, _, duration_ms)| Trailer { url: format!("/api/trailers/{id}"), duration_ms });
    Ok(Json(Glance { target: catalog::target(&st.db, u.id, id).await?, card, trailer }))
}

/// Трейлер без просмотра: места в плеере он не занимает и в историю не попадает.
async fn trailer(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>, req: Request) -> AppResult<Response> {
    let path = open(&st, &u, id).await?;
    let webm = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("webm"));
    serve_file(&path, req, Some(if webm { "video/webm" } else { "video/mp4" }), "private, max-age=3600").await
}
async fn open(st: &AppState, u: &User, id: Uuid) -> AppResult<PathBuf> {
    let (path, title): (String, Uuid) =
        sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT f.path, f.title_id FROM files f WHERE f.id = $1 AND {TRAILER}")))
            .bind(id)
            .bind(u.shelves())
            .fetch_one(&st.db)
            .await?;
    access::title(&st.db, u, title).await?;
    if is_torrent(path.as_ref()) { Err(AppError::NotFound) } else { Ok(FsPath::new(&path).into()) }
}
