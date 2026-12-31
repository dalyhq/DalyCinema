//! Клиент торрент-сервиса. Сам сервис — крейт `dalycinema-torrents`: отдельный процесс или задача внутри сервера.
//!
//! Файл раздачи в каталоге записан путём `torrent://<хеш>/<путь в раздаче>`. ffmpeg и всё, что читает
//! медиафайлы, получает вместо него адрес сервиса, см. [`url`].

use std::{
    path::Path,
    sync::{Mutex, OnceLock},
    time::Duration,
};

use anyhow::{Context, ensure};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use bytes::Bytes;
use dalycinema_torrents::{
    Engine, Options, WATCH, api,
    engine::{Have, Limits, Status},
};
use reqwest::{Method, StatusCode, header};
use serde::{Serialize, de::DeserializeOwned};
use tokio::{sync::oneshot, task::JoinHandle};

use crate::{
    Config,
    error::{AppError, AppResult},
    state::ServerSettings,
};

pub const SCHEME: &str = "torrent://";

/// Адрес сервиса с токеном. Один на процесс: путь превращается в адрес там, где состояния сервера нет.
static BASE: OnceLock<String> = OnceLock::new();

pub fn path(hash: &str, file: &str) -> String {
    format!("{SCHEME}{hash}/{file}")
}
pub fn is_torrent(path: &Path) -> bool {
    path.to_str().is_some_and(|p| p.starts_with(SCHEME))
}
/// Откуда читать файл раздачи; None — это обычный файл.
pub fn url(path: &Path) -> Option<String> {
    let (hash, file) = path.to_str()?.strip_prefix(SCHEME)?.split_once('/')?;
    let mut u = url::Url::parse(BASE.get()?).ok()?;
    u.path_segments_mut().ok()?.extend(["torrents", hash, "files"]).extend(file.split('/'));
    Some(u.into())
}

pub struct Torrents {
    http: reqwest::Client,
    /// Нет — модуль загрузок выключен: сервис не запущен, и любая просьба к нему отвечает «не найдено»
    on: bool,
    /// Встроенный сервис: чем остановить и чего дождаться
    inner: Mutex<Option<(oneshot::Sender<()>, JoinHandle<()>)>>,
}

impl Torrents {
    pub async fn start(config: &Config) -> anyhow::Result<Self> {
        let http = reqwest::Client::builder().no_proxy().connect_timeout(Duration::from_secs(5)).build()?;
        if !config.downloads {
            return Ok(Self { http, on: false, inner: Mutex::default() });
        }
        let (base, inner) = match &config.torrents {
            Some((url, token)) => (format!("{url}/{token}"), None),
            None => {
                let options = Options {
                    root: config.data_dir.join("downloads"),
                    port: config.torrent_port,
                    watch: WATCH,
                    guest: config.torrent_guest,
                };
                let engine = Engine::new(options).context("downloads folder")?;
                let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
                let token = hex::encode(crate::crypto::random_bytes::<32>()?);
                let base = format!("http://{}/{token}", listener.local_addr()?);
                let (tx, rx) = oneshot::channel();
                let task = tokio::spawn(async move {
                    let stop = async move {
                        let _ = rx.await;
                    };
                    if let Err(e) = dalycinema_torrents::serve(engine, listener, &token, stop).await {
                        tracing::error!(error = format!("{e:#}"), "torrent service stopped");
                    }
                });
                (base, Some((tx, task)))
            }
        };
        let _ = BASE.set(base);
        Ok(Self { http, on: true, inner: Mutex::new(inner) })
    }

    pub async fn stop(&self) {
        let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some((tx, task)) = inner {
            let _ = tx.send(());
            let _ = tokio::time::timeout(Duration::from_secs(12), task).await;
        }
    }

    async fn call(&self, method: Method, path: &str, body: Option<&impl Serialize>, limit: Duration) -> AppResult<Bytes> {
        if !self.on {
            return Err(AppError::NotFound);
        }
        let mut r = self.http.request(method, format!("{}{path}", BASE.get().map_or("", String::as_str))).timeout(limit);
        if let Some(b) = body {
            r = r.json(b);
        }
        let down = |e: reqwest::Error| {
            tracing::warn!(error = %e.without_url(), "torrent service is unreachable");
            AppError::Unavailable("торрент-сервис не отвечает".into())
        };
        let res = r.send().await.map_err(down)?;
        let status = res.status();
        let data = res.bytes().await.map_err(down)?;
        let text = || String::from_utf8_lossy(&data).into_owned();
        match status {
            s if s.is_success() => Ok(data),
            StatusCode::NOT_FOUND => Err(AppError::NotFound),
            StatusCode::GATEWAY_TIMEOUT => Err(AppError::Unavailable(text())),
            _ => Err(crate::error::bad(format!("не получилось открыть раздачу: {}", text()))),
        }
    }
    async fn get<T: DeserializeOwned>(&self, path: &str) -> AppResult<T> {
        let data = self.call(Method::GET, path, None::<&()>, Duration::from_secs(20)).await?;
        Ok(serde_json::from_slice(&data).map_err(anyhow::Error::from)?)
    }
    async fn send(&self, method: Method, path: &str, body: &impl Serialize) -> AppResult<()> {
        self.call(method, path, Some(body), Duration::from_secs(30)).await.map(|_| ())
    }

    /// Файл .torrent по magnet-ссылке.
    pub async fn resolve(&self, magnet: String) -> AppResult<Bytes> {
        let data = self.call(Method::POST, "/magnet", Some(&api::Magnet { magnet }), Duration::from_secs(70)).await?;
        let r: api::Resolved = serde_json::from_slice(&data).map_err(anyhow::Error::from)?;
        Ok(STANDARD.decode(r.torrent).map_err(anyhow::Error::from)?.into())
    }
    pub async fn add(&self, torrent: &[u8], keep: Vec<usize>) -> AppResult<()> {
        self.send(Method::POST, "/torrents", &api::Add { torrent: STANDARD.encode(torrent), keep, guest: false }).await
    }
    /// Раздача, в которую только заглядывают: сервис сам её уберёт, если её не выберут.
    pub async fn peek(&self, torrent: &[u8]) -> AppResult<()> {
        self.send(Method::POST, "/torrents", &api::Add { torrent: STANDARD.encode(torrent), keep: vec![], guest: true }).await
    }
    pub async fn status(&self, hash: &str) -> AppResult<Status> {
        self.get(&format!("/torrents/{hash}")).await
    }
    /// Скачанные части файла.
    pub async fn have(&self, hash: &str, file: usize) -> AppResult<Have> {
        self.get(&format!("/torrents/{hash}/have/{file}")).await
    }
    pub async fn watch(&self, hash: &str, files: &[usize]) -> AppResult<()> {
        self.send(Method::POST, &format!("/torrents/{hash}/watch"), &api::Watch { files: files.to_vec() }).await
    }
    pub async fn pause(&self, hash: &str, paused: bool) -> AppResult<()> {
        self.send(Method::POST, &format!("/torrents/{hash}/pause"), &api::Pause { paused }).await
    }
    pub async fn remove(&self, hash: &str, files: bool) -> AppResult<()> {
        self.call(Method::DELETE, &format!("/torrents/{hash}?files={files}"), None::<&()>, Duration::from_secs(60)).await.map(|_| ())
    }
    pub async fn set_limits(&self, s: &ServerSettings) -> AppResult<()> {
        if !self.on {
            return Ok(());
        }
        let limits = Limits { down_bps: s.download_limit_bps, up_bps: s.upload_limit_bps, cache_bytes: u64::from(s.cache_limit_gb) << 30 };
        self.send(Method::PUT, "/limits", &limits).await
    }
    pub async fn cache_used(&self) -> AppResult<u64> {
        Ok(self.get::<api::CacheInfo>("/cache").await?.used_bytes)
    }
    pub async fn clear_cache(&self) -> AppResult<()> {
        self.call(Method::DELETE, "/cache", None::<&()>, Duration::from_secs(120)).await.map(|_| ())
    }

    /// Ответ сервиса с содержимым файла; `range` — заголовок плеера как есть.
    pub async fn open(&self, path: &Path, range: Option<&header::HeaderValue>) -> anyhow::Result<reqwest::Response> {
        let mut r = self.http.get(url(path).context("not a torrent file")?);
        if let Some(v) = range {
            r = r.header(header::RANGE, v);
        }
        Ok(r.send().await.map_err(reqwest::Error::without_url)?)
    }
    /// Кусок файла раздачи: ждёт, пока он скачается.
    pub async fn read(&self, path: &Path, at: u64, len: u64) -> anyhow::Result<Vec<u8>> {
        let range = header::HeaderValue::from_str(&format!("bytes={at}-{}", at + len.max(1) - 1))?;
        let res = self.open(path, Some(&range)).await?;
        ensure!(res.status().is_success(), "torrent service answered {}", res.status());
        Ok(res.bytes().await.map_err(reqwest::Error::without_url)?.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_become_addresses() {
        // Адрес один на процесс: его мог задать сервер, поднятый соседней проверкой
        let base = BASE.get_or_init(|| "http://127.0.0.1:1/t".into());
        let p = path("abc", "Сезон 1/Серия #1?.mkv");
        let u = url(Path::new(&p)).unwrap();
        assert!(u.starts_with(&format!("{base}/torrents/abc/files/%D0%A1")) && u.ends_with("%231%3F.mkv"), "{u}");
        assert!(url(Path::new("/media/torrent:/a.mkv")).is_none());
    }
}
