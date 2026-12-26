//! HTTP API сервиса. Все адреса начинаются с токена: ffmpeg читает файл по такой же ссылке, а заголовков не шлёт.

use std::{io::SeekFrom, sync::Arc, time::Duration};

use axum::{
    Json, Router,
    body::Body,
    extract::{DefaultBodyLimit, Path, Query, Request, State},
    http::{HeaderMap, StatusCode, header},
    middleware::{Next, from_fn},
    response::{IntoResponse, Response},
    routing::{get, post, put},
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use bytes::Bytes;
use serde::{Deserialize, Serialize};
use subtle::ConstantTimeEq;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncSeekExt};

use crate::engine::{Engine, Entry, Have, Hold, Info, Limits, Status, parse};

pub struct Error(StatusCode, String);
impl IntoResponse for Error {
    fn into_response(self) -> Response {
        (self.0, self.1).into_response()
    }
}
impl From<anyhow::Error> for Error {
    fn from(e: anyhow::Error) -> Self {
        Self(StatusCode::UNPROCESSABLE_ENTITY, format!("{e:#}"))
    }
}
type Result<T> = std::result::Result<T, Error>;
type App = State<Arc<Engine>>;

fn entry(e: &Engine, hash: &str) -> Result<Arc<Entry>> {
    e.get(hash).ok_or_else(|| Error(StatusCode::NOT_FOUND, "нет такой раздачи".into()))
}

/// Описание раздачи: сам файл .torrent в base64.
#[derive(Serialize, Deserialize)]
pub struct Resolved {
    pub torrent: String,
    pub info: Info,
}
#[derive(Serialize, Deserialize)]
pub struct Magnet {
    pub magnet: String,
}
async fn resolve(State(e): App, Json(b): Json<Magnet>) -> Result<Json<Resolved>> {
    let torrent = tokio::time::timeout(Duration::from_secs(60), e.resolve(b.magnet))
        .await
        .map_err(|_| Error(StatusCode::GATEWAY_TIMEOUT, "никто из участников раздачи не ответил за минуту".into()))??;
    Ok(Json(Resolved { info: parse(&torrent)?, torrent: STANDARD.encode(torrent) }))
}

#[derive(Serialize, Deserialize)]
pub struct Add {
    pub torrent: String,
    /// Что скачать целиком; остальное качается, только пока смотрят
    #[serde(default)]
    pub keep: Vec<usize>,
    /// Только заглянуть: сама уйдёт, если её не выберут
    #[serde(default)]
    pub guest: bool,
}
async fn add(State(e): App, Json(b): Json<Add>) -> Result<StatusCode> {
    let torrent = STANDARD.decode(b.torrent).map_err(|e| Error(StatusCode::BAD_REQUEST, e.to_string()))?;
    e.put(torrent.into(), &b.keep, b.guest).await?;
    Ok(StatusCode::NO_CONTENT)
}
async fn status(State(e): App, Path((_, hash)): Path<(String, String)>) -> Result<Json<Status>> {
    let t = entry(&e, &hash)?;
    Ok(Json(e.status(&t).await))
}
async fn have(State(e): App, Path((_, hash, file)): Path<(String, String, usize)>) -> Result<Json<Have>> {
    let t = entry(&e, &hash)?;
    e.have(&t, file).await.map(Json).ok_or_else(|| Error(StatusCode::NOT_FOUND, "нет такого файла".into()))
}
#[derive(Deserialize)]
struct Remove {
    #[serde(default)]
    files: bool,
}
async fn remove(State(e): App, Path((_, hash)): Path<(String, String)>, Query(q): Query<Remove>) -> Result<StatusCode> {
    e.remove(&hash, q.files).await?;
    Ok(StatusCode::NO_CONTENT)
}
#[derive(Serialize, Deserialize)]
pub struct Watch {
    pub files: Vec<usize>,
}
async fn watch(State(e): App, Path((_, hash)): Path<(String, String)>, Json(b): Json<Watch>) -> Result<StatusCode> {
    e.watch(&entry(&e, &hash)?, &b.files).await?;
    Ok(StatusCode::NO_CONTENT)
}
#[derive(Serialize, Deserialize)]
pub struct Pause {
    pub paused: bool,
}
async fn pause(State(e): App, Path((_, hash)): Path<(String, String)>, Json(b): Json<Pause>) -> Result<StatusCode> {
    e.set_paused(&entry(&e, &hash)?, b.paused).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn limits(State(e): App, Json(l): Json<Limits>) -> StatusCode {
    e.set_limits(l);
    StatusCode::NO_CONTENT
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheInfo {
    pub used_bytes: u64,
}
async fn cache(State(e): App) -> Json<CacheInfo> {
    Json(CacheInfo { used_bytes: e.cache_used() })
}
async fn clear(State(e): App) -> StatusCode {
    e.trim(0).await;
    StatusCode::NO_CONTENT
}

// ─── Поток ───

/// `bytes=a-b`, `bytes=a-`, `bytes=-n`. None — заголовка нет или он не про один отрезок.
fn range(headers: &HeaderMap, len: u64) -> Option<std::result::Result<(u64, u64), ()>> {
    let (a, b) = headers.get(header::RANGE)?.to_str().ok()?.strip_prefix("bytes=")?.split_once('-')?;
    let (from, to) = match (a.parse::<u64>(), b.parse::<u64>()) {
        (Ok(a), Ok(b)) if b >= a => (a, b.saturating_add(1).min(len)),
        (Ok(a), Err(_)) if b.is_empty() => (a, len),
        (Err(_), Ok(n)) if a.is_empty() => (len.saturating_sub(n), len),
        _ => return None,
    };
    Some(if from < to { Ok((from, to)) } else { Err(()) })
}

struct Reading {
    engine: Arc<Engine>,
    entry: Arc<Entry>,
    file: usize,
    at: u64,
    end: u64,
    source: Option<Box<dyn AsyncRead + Unpin + Send>>,
    failures: u32,
    _hold: Hold,
}
impl Reading {
    async fn open(&mut self) -> anyhow::Result<Box<dyn AsyncRead + Unpin + Send>> {
        if let Some(mut f) = self.engine.ready(&self.entry, self.file).await {
            f.seek(SeekFrom::Start(self.at)).await?;
            return Ok(Box::new(f));
        }
        let mut s = self.engine.stream(&self.entry, self.file).await?;
        s.seek(SeekFrom::Start(self.at)).await?;
        Ok(Box::new(s))
    }
    async fn chunk(&mut self) -> anyhow::Result<Bytes> {
        if self.source.is_none() {
            self.source = Some(self.open().await?);
        }
        let mut buf = vec![0; (256 << 10).min(self.end - self.at) as usize];
        let source = self.source.as_mut().ok_or_else(|| anyhow::anyhow!("no source"))?;
        let n = source.read(&mut buf).await?;
        anyhow::ensure!(n > 0, "файл кончился раньше времени");
        buf.truncate(n);
        Ok(buf.into())
    }
    /// Раздачу могли закрыть и открыть заново — читатель этого не заметит.
    async fn next(mut self) -> Option<(std::io::Result<Bytes>, Self)> {
        while self.at < self.end {
            // Куска может долго не быть, а раздача тем временем — открыться заново: старый поток о нём не узнает
            match tokio::time::timeout(Duration::from_secs(20), self.chunk()).await {
                Ok(Ok(b)) => {
                    self.at += b.len() as u64;
                    self.failures = 0;
                    return Some((Ok(b), self));
                }
                Ok(Err(e)) if self.failures > 10 => return Some((Err(std::io::Error::other(e)), Self { at: self.end, ..self })),
                Ok(Err(e)) => {
                    tracing::debug!(error = format!("{e:#}"), "stream reopens");
                    self.failures += 1;
                    self.source = None;
                    tokio::time::sleep(Duration::from_millis(500)).await;
                }
                Err(_) => self.source = None,
            }
        }
        None
    }
}

async fn file(State(engine): App, Path((_, hash, path)): Path<(String, String, String)>, headers: HeaderMap) -> Result<Response> {
    let entry = entry(&engine, &hash)?;
    let missing = || Error(StatusCode::NOT_FOUND, "нет такого файла".into());
    let (i, len) = entry.info.files.iter().enumerate().find(|(_, f)| f.path == path).map(|(i, f)| (i, f.size)).ok_or_else(missing)?;
    let part = range(&headers, len);
    let (code, (at, end)) = match part {
        None => (StatusCode::OK, (0, len)),
        Some(Ok(r)) => (StatusCode::PARTIAL_CONTENT, r),
        Some(Err(())) => {
            return Ok((StatusCode::RANGE_NOT_SATISFIABLE, [(header::CONTENT_RANGE, format!("bytes */{len}"))]).into_response());
        }
    };
    let hold = engine.hold(&entry, i);
    let reading = Reading { engine, entry, file: i, at, end, source: None, failures: 0, _hold: hold };
    let mut r = Response::builder()
        .status(code)
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_LENGTH, end - at);
    if code == StatusCode::PARTIAL_CONTENT {
        r = r.header(header::CONTENT_RANGE, format!("bytes {at}-{}/{len}", end - 1));
    }
    r.body(Body::from_stream(futures_util::stream::unfold(reading, Reading::next)))
        .map_err(|e| Error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

pub fn app(engine: Arc<Engine>, token: &str) -> Router {
    let routes = Router::new()
        .route("/magnet", post(resolve))
        .route("/torrents", post(add))
        .route("/torrents/{hash}", get(status).delete(remove))
        .route("/torrents/{hash}/have/{file}", get(have))
        .route("/torrents/{hash}/watch", post(watch))
        .route("/torrents/{hash}/pause", post(pause))
        .route("/torrents/{hash}/files/{*path}", get(file))
        .route("/limits", put(limits))
        .route("/cache", get(cache).delete(clear))
        .layer(DefaultBodyLimit::max(32 << 20))
        .with_state(engine);
    let token: Arc<str> = token.into();
    let check = from_fn(move |Path(p): Path<std::collections::HashMap<String, String>>, req: Request, next: Next| {
        let token = token.clone();
        async move {
            let ok = p.get("token").is_some_and(|t| bool::from(t.as_bytes().ct_eq(token.as_bytes())));
            if ok { next.run(req).await } else { StatusCode::NOT_FOUND.into_response() }
        }
    });
    Router::new().nest("/{token}", routes.route_layer(check)).route("/health", get(|| async { "ok" }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges() {
        let r = |v: &str| {
            let mut h = HeaderMap::new();
            h.insert(header::RANGE, v.parse().unwrap());
            range(&h, 100)
        };
        assert_eq!(r("bytes=0-"), Some(Ok((0, 100))));
        assert_eq!(r("bytes=10-19"), Some(Ok((10, 20))));
        assert_eq!(r("bytes=-5"), Some(Ok((95, 100))));
        assert_eq!(r("bytes=90-500"), Some(Ok((90, 100))));
        assert_eq!(r("bytes=100-"), Some(Err(())));
        assert_eq!((r("bytes=5-1"), r("bytes=0-1,4-5"), r("items=0-1")), (None, None, None));
    }
}
