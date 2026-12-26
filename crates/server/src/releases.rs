//! Выпуски на GitHub: сервер сам узнаёт о новой версии и раздаёт приложения оттуда.
//!
//! Приложения и сайт обращаются только к своему серверу, а к GitHub ходит он: раз в несколько часов — за списком, за файлом —
//! когда его впервые попросят. Файл остаётся на диске, и дальше интернет для него не нужен.

use std::{
    collections::HashMap,
    io::Read as _,
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError, RwLock},
    time::{Duration, SystemTime},
};

use anyhow::Context;
use bytes::{Bytes, BytesMut};
use chrono::{DateTime, Utc};
use futures_util::Stream;
use reqwest::{
    StatusCode,
    header::{ACCEPT, ETAG, IF_NONE_MATCH},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::{
    io::{AsyncReadExt, AsyncSeekExt},
    sync::watch,
    task::JoinHandle,
};

use crate::{AppState, download};

const EVERY: Duration = Duration::from_secs(6 * 3600);
/// GitHub не ответил — спросить снова раньше обычного
const AGAIN: Duration = Duration::from_secs(20 * 60);
/// Больше этого приложения не бывают
const LARGEST: u64 = 2 << 30;
/// Подписи всех файлов выпуска: имя → base64
const SIGNATURES: &str = "signatures.json";
/// Конец файла человек получает, только когда сошлась сумма: испорченное целым не станет
const TAIL: u64 = 64 << 10;
const CHUNK: usize = 256 << 10;

/// Файл выпуска, который можно скачать.
#[derive(Clone, Debug)]
pub struct Asset {
    pub name: String,
    pub size: u64,
    pub sha256: String,
    pub signature: Option<String>,
    pub at: DateTime<Utc>,
    url: String,
}
#[derive(Clone, Debug)]
struct Latest {
    version: String,
    page: String,
    at: DateTime<Utc>,
    assets: Vec<Asset>,
}
/// Новая версия сервера.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Update {
    pub version: String,
    pub url: String,
    pub published_at: DateTime<Utc>,
}

#[derive(Clone, Copy, Debug)]
enum Step {
    Have(u64),
    Done,
    Failed,
}
/// Файл уже на диске или ещё идёт с GitHub.
pub enum Taken {
    Ready(PathBuf),
    Coming(Coming),
}
pub struct Coming {
    file: tokio::fs::File,
    step: watch::Receiver<Step>,
}

pub struct Releases {
    /// Скачанное отсюда. Своя папка: в той, куда кладёт администратор, сервер ничего не удаляет
    pub dir: PathBuf,
    latest: RwLock<Option<Latest>>,
    /// Приложение вышло в App Store
    store: RwLock<bool>,
    loads: tokio::sync::Mutex<HashMap<String, watch::Receiver<Step>>>,
    sums: Mutex<HashMap<PathBuf, (u64, SystemTime, String)>>,
}

impl Releases {
    pub fn new(data: &Path) -> Self {
        Self {
            dir: data.join("releases"),
            latest: RwLock::default(),
            store: RwLock::default(),
            loads: tokio::sync::Mutex::default(),
            sums: Mutex::default(),
        }
    }
    pub fn assets(&self) -> Vec<Asset> {
        self.latest.read().unwrap_or_else(PoisonError::into_inner).as_ref().map(|l| l.assets.clone()).unwrap_or_default()
    }
    pub fn in_store(&self) -> bool {
        *self.store.read().unwrap_or_else(PoisonError::into_inner)
    }
    /// Есть ли версия новее той, что работает.
    pub fn update(&self) -> Option<Update> {
        let l = self.latest.read().unwrap_or_else(PoisonError::into_inner);
        let l = l.as_ref().filter(|l| newer(&l.version, env!("CARGO_PKG_VERSION")))?;
        Some(Update { version: l.version.clone(), url: l.page.clone(), published_at: l.at })
    }

    /// Сумма файла на диске. Считается один раз, пока файл не поменялся.
    pub async fn sum(&self, path: &Path, size: u64, at: SystemTime) -> Option<String> {
        let known = |s: &HashMap<PathBuf, (u64, SystemTime, String)>| s.get(path).filter(|k| (k.0, k.1) == (size, at)).map(|k| k.2.clone());
        if let Some(sum) = known(&self.sums.lock().unwrap_or_else(PoisonError::into_inner)) {
            return Some(sum);
        }
        let from = path.to_owned();
        let sum = tokio::task::spawn_blocking(move || -> std::io::Result<String> {
            let (mut file, mut hash, mut buf) = (std::fs::File::open(from)?, Sha256::new(), vec![0; 1 << 20]);
            loop {
                match file.read(&mut buf)? {
                    0 => return Ok(hex::encode(hash.finalize())),
                    n => hash.update(&buf[..n]),
                }
            }
        });
        let sum = sum.await.ok()?.ok()?;
        self.sums.lock().unwrap_or_else(PoisonError::into_inner).insert(path.to_owned(), (size, at, sum.clone()));
        Some(sum)
    }
}

/// Числа версии: 1.10 новее 1.9, а 1.1 и 1.1.0 — одно и то же.
fn numbers(v: &str) -> Option<Vec<u32>> {
    let mut n = v.split('.').map(|p| p.parse().ok()).collect::<Option<Vec<u32>>>()?;
    while n.last() == Some(&0) {
        n.pop();
    }
    Some(n)
}
fn newer(a: &str, b: &str) -> bool {
    matches!((numbers(a), numbers(b)), (Some(a), Some(b)) if a > b)
}

// ─── Список ───

#[derive(Deserialize)]
struct Answer {
    tag_name: String,
    html_url: String,
    published_at: DateTime<Utc>,
    #[serde(default)]
    assets: Vec<Raw>,
}
#[derive(Deserialize)]
struct Raw {
    name: String,
    size: u64,
    /// «sha256:…». Его считает сам GitHub, когда файл загружают
    digest: Option<String>,
    browser_download_url: String,
    updated_at: DateTime<Utc>,
}

/// Файл без суммы не раздаём: проверить его нечем.
fn assets(raw: Vec<Raw>, signatures: &HashMap<String, String>) -> Vec<Asset> {
    let fit = |r: Raw| {
        let sha256 = r.digest?.strip_prefix("sha256:")?.to_ascii_lowercase();
        let good = sha256.len() == 64 && sha256.bytes().all(|b| b.is_ascii_hexdigit()) && (1..=LARGEST).contains(&r.size);
        good.then(|| Asset {
            signature: signatures.get(&r.name).cloned(),
            name: r.name,
            size: r.size,
            sha256,
            at: r.updated_at,
            url: r.browser_download_url,
        })
    };
    raw.into_iter().filter_map(fit).collect()
}

/// `None` — с прошлого раза ничего не изменилось.
async fn ask(st: &AppState, repo: &str, tag: &mut Option<String>) -> anyhow::Result<Option<Latest>> {
    let url = format!("{}/repos/{repo}/releases/latest", st.config.hosts.github);
    let mut q = st.http.get(url).header(ACCEPT, "application/vnd.github+json");
    if let Some(t) = &*tag {
        q = q.header(IF_NONE_MATCH, t);
    }
    let res = q.send().await?;
    // Выпусков ещё нет — тоже ответ
    if matches!(res.status(), StatusCode::NOT_MODIFIED | StatusCode::NOT_FOUND) {
        return Ok(None);
    }
    let res = res.error_for_status()?;
    let fresh = res.headers().get(ETAG).and_then(|v| v.to_str().ok()).map(str::to_string);
    let a: Answer = res.json().await?;
    let version = a.tag_name.trim_start_matches('v').to_string();
    anyhow::ensure!(numbers(&version).is_some(), "the tag {:?} is not a version", a.tag_name);
    anyhow::ensure!(a.html_url.starts_with("https://") || st.config.hosts.github.starts_with("http://"), "the release page is not https");
    let signatures = match a.assets.iter().find(|x| x.name == SIGNATURES && x.size < 64 << 10) {
        Some(s) => st.http.get(&s.browser_download_url).send().await?.error_for_status()?.json().await.context(SIGNATURES)?,
        None => HashMap::new(),
    };
    *tag = fresh;
    Ok(Some(Latest { version, page: a.html_url, at: a.published_at, assets: assets(a.assets, &signatures) }))
}
/// Страница нашего приложения открывается, только когда его выпустили: раньше она вела бы в никуда.
async fn released(st: &AppState, page: &str) -> anyhow::Result<bool> {
    let id = page.rsplit("/id").next().unwrap_or_default();
    // Справочник отвечает как text/javascript, поэтому разбираем сами
    let text = st.http.get(format!("{}/lookup?id={id}", st.config.hosts.itunes)).send().await?.error_for_status()?.text().await?;
    Ok(serde_json::from_str::<serde_json::Value>(&text)?["resultCount"].as_u64().unwrap_or(0) > 0)
}

pub fn spawn(st: AppState) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut tag = None;
        loop {
            let mut wait = EVERY;
            if let Some(repo) = &st.config.releases {
                match ask(&st, repo, &mut tag).await {
                    Ok(Some(l)) => {
                        tracing::info!(version = l.version, files = l.assets.len(), "latest release");
                        *st.releases.latest.write().unwrap_or_else(PoisonError::into_inner) = Some(l);
                    }
                    Ok(None) => {}
                    Err(e) => {
                        tracing::warn!(error = format!("{e:#}"), "cannot read releases");
                        wait = AGAIN;
                    }
                }
            }
            if let Some(page) = &st.config.own_store
                && st.config.releases.is_some()
                && !st.releases.in_store()
            {
                match released(&st, page).await {
                    Ok(yes) => *st.releases.store.write().unwrap_or_else(PoisonError::into_inner) = yes,
                    Err(e) => tracing::debug!(error = format!("{e:#}"), "cannot ask the App Store"),
                }
            }
            tokio::time::sleep(wait).await;
        }
    })
}

// ─── Файлы ───

/// Качает файл один раз, сколько бы людей его ни попросили.
pub async fn take(st: &AppState, a: &Asset) -> anyhow::Result<Taken> {
    let r = &st.releases;
    let (done, part) = (r.dir.join(&a.name), r.dir.join(format!("{}.part", a.name)));
    let mut step = {
        let mut loads = r.loads.lock().await;
        if tokio::fs::metadata(&done).await.is_ok_and(|m| m.len() == a.size) {
            return Ok(Taken::Ready(done));
        }
        if let Some(step) = loads.get(&a.name) {
            step.clone()
        } else {
            tokio::fs::create_dir_all(&r.dir).await?;
            let (tell, step) = watch::channel(Step::Have(0));
            loads.insert(a.name.clone(), step.clone());
            let (st, a, part, done) = (st.clone(), a.clone(), part.clone(), done.clone());
            tokio::spawn(async move {
                let got = load(&st, &a, &part, &done, &tell).await;
                if got.is_ok() {
                    crate::routes::apps::tidy(&st).await;
                }
                if let Err(e) = &got {
                    tracing::warn!(file = a.name, error = format!("{e:#}"), "cannot download the app");
                    let _ = tokio::fs::remove_file(&part).await;
                }
                // Сперва место на диске, потом слово: следующий увидит уже готовый файл
                st.releases.loads.lock().await.remove(&a.name);
                let _ = tell.send(if got.is_ok() { Step::Done } else { Step::Failed });
            });
            step
        }
    };
    // Первые байты пришли — файл есть. До этого можно честно ответить ошибкой, а не оборвать начатое
    let first = *step.wait_for(|s| !matches!(s, Step::Have(0))).await.context("the download stopped")?;
    anyhow::ensure!(!matches!(first, Step::Failed), "GitHub did not send the file");
    match tokio::fs::File::open(&part).await {
        Ok(file) => Ok(Taken::Coming(Coming { file, step })),
        Err(_) => Ok(Taken::Ready(done)),
    }
}
async fn load(st: &AppState, a: &Asset, part: &Path, done: &Path, tell: &watch::Sender<Step>) -> anyhow::Result<()> {
    if let Some(free) = crate::library::free_space(vec![st.releases.dir.clone()]).await? {
        anyhow::ensure!(free > a.size + (512 << 20), "no room for {}", a.name);
    }
    let file = download::File { url: &a.url, name: &a.name, size: a.size, sha256: &a.sha256 };
    download::get(&st.http, &file, part, |have| {
        tell.send_replace(Step::Have(have));
    })
    .await?;
    if let Some(s) = &a.signature {
        tokio::fs::write(done.with_added_extension("sig"), s).await?;
    }
    tokio::fs::rename(part, done).await?;
    tracing::info!(file = a.name, "the app is downloaded");
    Ok(())
}

/// Байты `from..to`: отдаёт то, что уже есть, и ждёт остального.
pub fn follow(c: Coming, from: u64, to: u64, size: u64) -> impl Stream<Item = std::io::Result<Bytes>> + Send + 'static {
    let broken = |why: &str| std::io::Error::other(why.to_string());
    futures_util::stream::try_unfold((c, from, false), move |(mut c, at, moved)| async move {
        if at >= to {
            return Ok(None);
        }
        if !moved {
            c.file.seek(std::io::SeekFrom::Start(at)).await?;
        }
        loop {
            let step = *c.step.borrow_and_update();
            let ready = match step {
                Step::Have(n) => n.min(size.saturating_sub(TAIL)),
                Step::Done => size,
                Step::Failed => return Err(broken("the download failed")),
            }
            .min(to);
            if at < ready {
                #[allow(clippy::cast_possible_truncation)]
                let mut buf = BytesMut::with_capacity(CHUNK.min((ready - at) as usize));
                let n = (&mut c.file).take(buf.capacity() as u64).read_buf(&mut buf).await?;
                if n > 0 {
                    return Ok(Some((buf.freeze(), (c, at + n as u64, true))));
                }
                if matches!(step, Step::Done) {
                    return Err(broken("the file is too short"));
                }
            }
            c.step.changed().await.map_err(|_| broken("the download stopped"))?;
        }
    })
}

#[cfg(test)]
mod tests {
    use futures_util::StreamExt;

    use super::*;

    #[test]
    fn versions_go_by_numbers() {
        assert!(newer("1.10", "1.9.4") && newer("2", "1.99") && newer("1.2.1", "1.2"));
        assert!(!newer("1.2.0", "1.2") && !newer("1.1", "1.2") && !newer("1.3-beta", "1.2") && !newer("", "1.2"));
    }

    #[test]
    fn only_files_that_can_be_checked() {
        let raw = |name: &str, size, digest: Option<String>| Raw {
            name: name.into(),
            size,
            digest,
            browser_download_url: "https://example.org/x".into(),
            updated_at: Utc::now(),
        };
        let sum = "AB".repeat(32);
        let all = vec![
            raw("a.apk", 5, Some(format!("sha256:{sum}"))),
            raw("b.apk", 5, None),
            raw("c.apk", 5, Some("sha256:12".into())),
            raw("d.apk", 0, Some(format!("sha256:{sum}"))),
            raw("e.apk", 5, Some(format!("sha512:{sum}"))),
        ];
        let got = assets(all, &HashMap::from([("a.apk".into(), "подпись".into())]));
        assert_eq!(got.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), ["a.apk"]);
        assert_eq!((got[0].sha256.as_str(), got[0].signature.as_deref()), (sum.to_ascii_lowercase().as_str(), Some("подпись")));
    }

    /// Читатель идёт следом за загрузкой, а конец получает только после проверки.
    #[tokio::test]
    async fn reader_follows_the_download() {
        let dir = std::env::temp_dir().join(format!("dalycinema-follow-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("x.part");
        let data: Vec<u8> = (0..300_000u32).map(|i| i.to_le_bytes()[0] ^ i.to_le_bytes()[1]).collect();
        let size = data.len() as u64;
        std::fs::write(&path, &data[..100_000]).unwrap();
        let open = || async { tokio::fs::File::open(&path).await.unwrap() };
        let (tell, step) = watch::channel(Step::Have(100_000));

        let mut all = Box::pin(follow(Coming { file: open().await, step: step.clone() }, 10, size, size));
        let mut got = Vec::new();
        while got.len() < 99_990 {
            got.extend_from_slice(&all.next().await.unwrap().unwrap());
        }
        assert!(futures_util::poll!(all.next()).is_pending(), "дальше ещё не скачано");
        std::fs::write(&path, &data).unwrap();
        tell.send_replace(Step::Have(size));
        while got.len() as u64 + 10 < size - TAIL {
            got.extend_from_slice(&all.next().await.unwrap().unwrap());
        }
        assert!(futures_util::poll!(all.next()).is_pending(), "сумму ещё не сверили");
        let mut other = Box::pin(follow(Coming { file: open().await, step: step.clone() }, size - 5, size, size));
        assert!(futures_util::poll!(other.next()).is_pending());
        tell.send_replace(Step::Done);
        while let Some(more) = all.next().await {
            got.extend_from_slice(&more.unwrap());
        }
        assert!(got == data[10..], "байты те же");
        assert_eq!(other.next().await.unwrap().unwrap(), data[data.len() - 5..]);

        let (_tell, bad) = watch::channel(Step::Failed);
        assert!(Box::pin(follow(Coming { file: open().await, step: bad }, 0, size, size)).next().await.unwrap().is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
