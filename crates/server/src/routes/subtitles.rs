//! Субтитры, которые загружает человек, и их сдвиг.

use axum::{
    Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, Path, Query, State, rejection::BytesRejection},
    http::StatusCode,
    routing::{delete, get, post, put},
};
use dalycinema_plugin::SubQuery;
use serde::Deserialize;
use uuid::Uuid;

use super::tracks::{Subtitle, lang_name};
use crate::{
    AppState, access,
    auth::{Downloader, User, Viewer},
    error::{AppError, AppResult, Body, bad},
    library::analyze,
    plugins::{self, FoundSubtitle},
};

pub const MAX: usize = 5 << 20;
/// Номера дорожек самого файла до этого не доходят
const FIRST: i32 = 10_000;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/versions/{id}/subtitles", post(upload).layer(DefaultBodyLimit::max(MAX)))
        .route("/api/versions/{id}/subtitles/find", get(find))
        .route("/api/versions/{id}/subtitles/take", post(take))
        .route("/api/subtitles/{id}", delete(remove))
        .route("/api/versions/{id}/subtitle-offset", put(offset))
}

/// Версия, которую видит человек.
async fn version(st: &AppState, u: &User, id: Uuid) -> AppResult<Uuid> {
    let title: Option<Uuid> = sqlx::query_scalar("SELECT title_id FROM files WHERE id = $1 AND kind = 'video' AND state = 'matched'")
        .bind(id)
        .fetch_one(&st.db)
        .await?;
    let title = title.ok_or(AppError::NotFound)?;
    access::title(&st.db, u, title).await?;
    Ok(title)
}

#[derive(Deserialize)]
struct Named {
    lang: Option<String>,
    title: Option<String>,
}
async fn upload(
    State(st): State<AppState>,
    Downloader(u): Downloader,
    Path(file): Path<Uuid>,
    Query(q): Query<Named>,
    raw: Result<Bytes, BytesRejection>,
) -> AppResult<Json<Subtitle>> {
    version(&st, &u, file).await?;
    let raw = raw.map_err(|_| bad("файл субтитров — не больше 5 МБ"))?;
    let lang = match q.lang.as_deref().map(str::trim).filter(|l| !l.is_empty()) {
        Some(l) => Some(dalycinema_naming::lang_code(l).ok_or_else(|| bad("неизвестный язык"))?.to_string()),
        None => None,
    };
    save(&st, file, &raw, lang, q.title).await.map(Json)
}
pub async fn save(st: &AppState, file: Uuid, raw: &[u8], lang: Option<String>, title: Option<String>) -> AppResult<Subtitle> {
    add(st, file, raw, lang, title, false).await?.ok_or(AppError::NotFound)
}
/// Приводит субтитры к своему виду и добавляет дорожку к версии. Найденные сервером (`found`) человеческим не мешают:
/// есть загруженные на том же языке — новых не будет, и ответ пустой.
pub async fn add(
    st: &AppState,
    file: Uuid,
    raw: &[u8],
    lang: Option<String>,
    title: Option<String>,
    found: bool,
) -> AppResult<Option<Subtitle>> {
    let title = title.map(|t| t.trim().chars().take(200).collect::<String>()).filter(|t| !t.is_empty());
    let id = Uuid::now_v7();
    let format = analyze::import(st, id, raw).await.map_err(|e| {
        tracing::info!(error = format!("{e:#}"), "cannot read uploaded subtitles");
        bad("это не похоже на субтитры srt, ass или vtt")
    })?;
    let saved = async {
        let mut tx = st.db.begin().await?;
        // Двое загружают разом — номера не должны совпасть
        sqlx::query("SELECT 1 FROM files WHERE id = $1 FOR UPDATE").bind(file).fetch_one(&mut *tx).await?;
        let have = "SELECT EXISTS (SELECT 1 FROM tracks WHERE file_id = $1 AND kind = 'subtitle' AND uploaded AND lang = $2)";
        if found && sqlx::query_scalar(have).bind(file).bind(&lang).fetch_one(&mut *tx).await? {
            return Ok(false);
        }
        sqlx::query(
            "INSERT INTO tracks (id, file_id, idx, kind, codec, lang, title, uploaded, found)
             SELECT $1, $2, coalesce(max(idx) + 1, $3), 'subtitle', $4, $5, $6, true, $7 FROM tracks WHERE file_id = $2 AND uploaded",
        )
        .bind(id)
        .bind(file)
        .bind(FIRST)
        .bind(match format {
            "srt" => "subrip",
            "vtt" => "webvtt",
            f => f,
        })
        .bind(&lang)
        .bind(&title)
        .bind(found)
        .execute(&mut *tx)
        .await?;
        tx.commit().await.map(|()| true)
    };
    match saved.await {
        Ok(true) => {}
        Ok(false) => {
            analyze::forget(st, id).await;
            return Ok(None);
        }
        Err(e) => {
            let e: sqlx::Error = e;
            analyze::forget(st, id).await;
            return Err(e.into());
        }
    }
    Ok(Some(Subtitle {
        id,
        lang_name: lang_name(lang.as_deref()),
        lang,
        title,
        format,
        forced: false,
        sdh: false,
        external: true,
        uploaded: true,
        found,
        default: false,
        offset_ms: 0,
        idx: FIRST,
        file_id: id,
    }))
}

#[derive(Deserialize)]
struct Lang {
    lang: Option<String>,
}
/// Ищет субтитры плагинами: по названию, номерам, серии и имени файла.
async fn find(
    State(st): State<AppState>,
    Downloader(u): Downloader,
    Path(file): Path<Uuid>,
    Query(Lang { lang }): Query<Lang>,
) -> AppResult<Json<Vec<FoundSubtitle>>> {
    version(&st, &u, file).await?;
    let lang = lang.as_deref().map(str::trim).filter(|l| !l.is_empty());
    let lang = lang.map(|l| dalycinema_naming::lang_code(l).ok_or_else(|| bad("неизвестный язык"))).transpose()?;
    Ok(Json(plugins::find_subtitles(&st, Some(u.id), &query(&st, file, lang).await?).await?))
}
/// Чего искать: название, номера, серия и имя файла.
pub async fn query(st: &AppState, file: Uuid, lang: Option<&str>) -> sqlx::Result<SubQuery> {
    #[derive(sqlx::FromRow)]
    struct Row {
        title: String,
        original_title: Option<String>,
        year: Option<i32>,
        tmdb_id: Option<i64>,
        imdb_id: Option<String>,
        anilist_id: Option<i64>,
        path: String,
        size_bytes: i64,
        duration_ms: Option<i64>,
        season: Option<i32>,
        number: Option<i32>,
    }
    let r: Row = sqlx::query_as(
        "SELECT t.title, t.original_title, t.year, t.tmdb_id, t.imdb_id, t.anilist_id, f.path, f.size_bytes, f.duration_ms, e.season, e.number
         FROM files f JOIN titles t ON t.id = f.title_id
         LEFT JOIN LATERAL (SELECT e.season, e.number FROM file_episodes x JOIN episodes e ON e.id = x.episode_id
            WHERE x.file_id = f.id ORDER BY e.season, e.number LIMIT 1) e ON true WHERE f.id = $1",
    )
    .bind(file)
    .fetch_one(&st.db)
    .await?;
    Ok(SubQuery {
        title: r.title,
        original_title: r.original_title,
        year: r.year,
        season: r.season,
        episode: r.number,
        tmdb: r.tmdb_id,
        imdb: r.imdb_id,
        anilist: r.anilist_id,
        lang: lang.map(str::to_string),
        // Папки сервера плагину знать незачем
        file: r.path.rsplit('/').next().unwrap_or_default().into(),
        size_bytes: r.size_bytes,
        duration_ms: r.duration_ms,
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Take {
    plugin_id: Uuid,
    id: String,
}
async fn take(
    State(st): State<AppState>,
    Downloader(u): Downloader,
    Path(file): Path<Uuid>,
    Body(b): Body<Take>,
) -> AppResult<Json<Subtitle>> {
    version(&st, &u, file).await?;
    let (raw, name, lang) = plugins::take_subtitles(&st, b.plugin_id, Some(u.id), &b.id).await?;
    if raw.len() > MAX {
        return Err(bad("файл субтитров — не больше 5 МБ"));
    }
    save(&st, file, &raw, lang, Some(name)).await.map(Json)
}

async fn remove(State(st): State<AppState>, Downloader(u): Downloader, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    let file: Uuid = sqlx::query_scalar("SELECT file_id FROM tracks WHERE id = $1 AND uploaded").bind(id).fetch_one(&st.db).await?;
    version(&st, &u, file).await?;
    sqlx::query("DELETE FROM tracks WHERE id = $1 AND uploaded").bind(id).execute(&st.db).await?;
    analyze::forget(&st, id).await;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct OffsetBody {
    track_id: Uuid,
    ms: i32,
}
/// Сервер только помнит сдвиг, а сдвигает реплики плеер.
async fn offset(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>, Body(b): Body<OffsetBody>) -> AppResult<StatusCode> {
    if !(-600_000..=600_000).contains(&b.ms) {
        return Err(bad("сдвиг — не больше десяти минут"));
    }
    let title = version(&st, &u, id).await?;
    sqlx::query("SELECT 1 FROM tracks t JOIN files f ON f.id = t.file_id WHERE t.id = $1 AND t.kind = 'subtitle' AND f.title_id = $2")
        .bind(b.track_id)
        .bind(title)
        .fetch_one(&st.db)
        .await?;
    sqlx::query(
        "INSERT INTO subtitle_offsets (user_id, video_file_id, track_id, offset_ms) VALUES ($1,$2,$3,$4)
         ON CONFLICT (user_id, video_file_id, track_id) DO UPDATE SET offset_ms = $4",
    )
    .bind(u.id)
    .bind(id)
    .bind(b.track_id)
    .bind(b.ms)
    .execute(&st.db)
    .await?;
    Ok(StatusCode::NO_CONTENT)
}
