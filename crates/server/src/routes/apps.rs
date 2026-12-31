//! Приложения для телефона, телевизора и компьютера: из выпусков на GitHub или из папки `DALYCINEMA_APPS_DIR`, что новее.
//!
//! Всё здесь открыто без входа: исходники и так открыты, а на телевизоре приложение ставят раньше, чем входят.

use std::{
    path::PathBuf,
    time::{Duration, SystemTime},
};

use axum::{
    Json, Router,
    body::Body,
    extract::{Path, Request, State},
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::{DateTime, SubsecRound, Utc};
use dalyhub_protocol::bridge::{Build, Platform};
use serde::Serialize;
use serde_json::{Value, json};

use crate::{
    AppState,
    error::{AppError, AppResult},
    releases::{self, Asset, Taken},
    routes::playback::serve_file,
};

struct Kind {
    platform: &'static str,
    /// Начало имени файла: у шлема тоже apk, и расширение их не различит
    prefix: &'static str,
    ext: &'static str,
    mime: &'static str,
    /// Самая старая система, где приложение работает
    min_os: &'static str,
    /// Короткий адрес: его набирают пультом и диктуют
    short: &'static str,
}
const APK: &str = "application/vnd.android.package-archive";
/// Файл для Android один на телефон, планшет и телевизор, у шлема — свой
const KINDS: [Kind; 4] = [
    Kind { platform: "android", prefix: "DalyCinema-", ext: "apk", mime: APK, min_os: "8.0", short: "/apk" },
    Kind { platform: "quest", prefix: "DalyCinema-Quest-", ext: "apk", mime: APK, min_os: "69", short: "/quest" },
    Kind {
        platform: "windows",
        prefix: "DalyCinema-",
        ext: "exe",
        mime: "application/vnd.microsoft.portable-executable",
        min_os: "10",
        short: "/windows",
    },
    Kind { platform: "macos", prefix: "DalyCinema-", ext: "dmg", mime: "application/x-apple-diskimage", min_os: "15", short: "/mac" },
];

pub fn routes() -> Router<AppState> {
    let all = Router::new().route("/api/apps", get(list));
    KINDS.iter().fold(all, |r, k| r.route(k.short, get(move |State(st): State<AppState>| latest(st, k))))
}
/// Файлы уже сжаты и велики: мимо сжатия ответов.
pub fn files() -> Router<AppState> {
    Router::new().route("/api/apps/{name}", get(file))
}

/// Что сказано в имени `DalyCinema-<версия>-<сборка>.<apk|exe|dmg>`, у шлема — `DalyCinema-Quest-…`. Порядок полей — порядок сравнения.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Release {
    /// Числа версии без нулей в конце: 1.1 и 1.1.0 — одно и то же
    order: Vec<u32>,
    build: u64,
    version: String,
}
/// Чужое или кривое имя — `None`: такого файла для сайта нет.
fn parse(name: &str) -> Option<(&'static Kind, Release)> {
    let (stem, ext) = name.rsplit_once('.')?;
    // «Quest» на месте версии обычному apk не подходит: числом оно не читается
    let (kind, rest) = KINDS
        .iter()
        .filter(|k| k.ext == ext)
        .filter_map(|k| Some((k, stem.strip_prefix(k.prefix)?)))
        .max_by_key(|(k, _)| k.prefix.len())?;
    let (version, build) = rest.split_once('-')?;
    let digits = |s: &str, max: usize| (1..=max).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit());
    let parts: Vec<&str> = version.split('.').collect();
    if parts.len() > 4 || !parts.iter().all(|p| digits(p, 6)) || !digits(build, 18) {
        return None;
    }
    let mut order = parts.iter().map(|p| p.parse()).collect::<Result<Vec<u32>, _>>().ok()?;
    while order.last() == Some(&0) {
        order.pop();
    }
    Some((kind, Release { order, build: build.parse().ok()?, version: version.into() }))
}

struct Found {
    kind: &'static Kind,
    release: Release,
    name: String,
    size: u64,
    at: DateTime<Utc>,
    place: Place,
}
enum Place {
    Disk(PathBuf, SystemTime),
    Github(Asset),
}
/// Всё годное: сначала папка администратора, потом скачанное с GitHub, потом то, что там ещё лежит.
async fn found(st: &AppState) -> Vec<Found> {
    let mut out = Vec::new();
    for dir in [&st.config.apps_dir, &st.releases.dir] {
        on_disk(dir, &mut out).await;
    }
    for a in st.releases.assets() {
        if let Some((kind, release)) = parse(&a.name) {
            out.push(Found { kind, release, name: a.name.clone(), size: a.size, at: a.at.trunc_subsecs(0), place: Place::Github(a) });
        }
    }
    out
}
/// Папки нет — раздавать из неё нечего.
async fn on_disk(dir: &std::path::Path, out: &mut Vec<Found>) {
    let Ok(mut files) = tokio::fs::read_dir(dir).await else { return };
    while let Ok(Some(e)) = files.next_entry().await {
        let Ok(name) = e.file_name().into_string() else { continue };
        let Some((kind, release)) = parse(&name) else { continue };
        // Ссылка на файл тоже годится: положить её сюда мог только администратор
        if let Ok(m) = tokio::fs::metadata(e.path()).await
            && m.is_file()
            && m.len() > 0
        {
            // Доли секунды понимают не все приложения
            let at = m.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            out.push(Found {
                kind,
                release,
                name,
                size: m.len(),
                at: DateTime::<Utc>::from(at).trunc_subsecs(0),
                place: Place::Disk(e.path(), at),
            });
        }
    }
}
/// Прошлые сборки с GitHub: последняя остаётся на случай, если её не докачали.
pub async fn tidy(st: &AppState) {
    let mut all = Vec::new();
    on_disk(&st.releases.dir, &mut all).await;
    all.sort_by(|a, b| b.release.cmp(&a.release));
    for k in &KINDS {
        for old in all.iter().filter(|f| f.kind.platform == k.platform).skip(2) {
            if let Place::Disk(path, _) = &old.place {
                let _ = tokio::fs::remove_file(path).await;
                let _ = tokio::fs::remove_file(path.with_added_extension("sig")).await;
            }
        }
    }
}
/// Чем проверить скачанное: сумма и подпись выпуска. Подпись своего файла лежит рядом с ним, в `<имя>.sig`.
async fn proof(st: &AppState, f: &Found) -> (Option<String>, Option<String>) {
    match &f.place {
        Place::Github(a) => (Some(a.sha256.clone()), a.signature.clone()),
        Place::Disk(path, at) => {
            let sign = tokio::fs::read_to_string(path.with_added_extension("sig")).await.ok().filter(|s| s.len() < 4096);
            (st.releases.sum(path, f.size, *at).await, sign.map(|s| s.trim().to_string()))
        }
    }
}
/// Последняя сборка для каждой системы, в порядке `KINDS`.
fn newest(all: Vec<Found>) -> Vec<Found> {
    let mut best: [Option<Found>; KINDS.len()] = Default::default();
    for f in all {
        if let Some(i) = KINDS.iter().position(|k| k.platform == f.kind.platform)
            && best[i].as_ref().is_none_or(|b| b.release < f.release)
        {
            best[i] = Some(f);
        }
    }
    best.into_iter().flatten().collect()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct App {
    platform: &'static str,
    version: String,
    build: String,
    size_bytes: u64,
    file: String,
    published_at: DateTime<Utc>,
    min_os: &'static str,
    sha256: Option<String>,
    signature: Option<String>,
}
pub async fn current(st: &AppState) -> Vec<App> {
    let mut out = Vec::new();
    for f in newest(found(st).await) {
        let (sha256, signature) = proof(st, &f).await;
        out.push(App {
            platform: f.kind.platform,
            version: f.release.version,
            build: f.release.build.to_string(),
            size_bytes: f.size,
            file: f.name,
            published_at: f.at,
            min_os: f.kind.min_os,
            sha256,
            signature,
        });
    }
    out
}

fn store(st: &AppState) -> Option<&String> {
    st.config.app_store.as_ref().or_else(|| st.config.own_store.as_ref().filter(|_| st.releases.in_store()))
}
async fn list(State(st): State<AppState>) -> Json<Value> {
    Json(json!({"apps": current(&st).await, "appStore": store(&st)}))
}
/// То же для страницы «Приложения» в DalyHub. Шлема среди его систем нет.
pub async fn builds(st: &AppState) -> Vec<Build> {
    let public = &st.config.public_url;
    let page = |platform, url: &String, store: Option<&str>| Build {
        platform,
        url: url.clone(),
        version: None,
        size_bytes: None,
        store: store.map(Into::into),
        needs: None,
    };
    let mut out = vec![page(Platform::Web, public, None)];
    if let Some(url) = store(st) {
        out.extend([Platform::Ios, Platform::AppleTv].map(|p| page(p, url, Some("App Store"))));
    }
    for f in newest(found(st).await) {
        let (platforms, system): (&[Platform], _) = match f.kind.platform {
            "android" => (&[Platform::Android, Platform::AndroidTv], "Android"),
            "windows" => (&[Platform::Windows], "Windows"),
            "macos" => (&[Platform::Mac], "macOS"),
            _ => continue,
        };
        out.extend(platforms.iter().map(|p| Build {
            platform: *p,
            url: format!("{public}/api/apps/{}", f.name),
            version: Some(f.release.version.clone()),
            size_bytes: Some(f.size),
            store: None,
            needs: Some(format!("{system} {}", f.kind.min_os)),
        }));
    }
    out
}
/// Короткий адрес ведёт на последний файл, а пока его нет — на страницу приложений.
async fn latest(st: AppState, kind: &'static Kind) -> AppResult<Response> {
    let file = newest(found(&st).await).into_iter().find(|f| f.kind.platform == kind.platform);
    let to = file.map_or_else(|| "/apps".into(), |f| format!("/api/apps/{}", f.name));
    let to = HeaderValue::from_str(&to).map_err(anyhow::Error::from)?;
    Ok((StatusCode::FOUND, [(header::LOCATION, to), (header::CACHE_CONTROL, HeaderValue::from_static("no-store"))]).into_response())
}
/// Имя из адреса только сверяют со списком: в путь оно не попадает. Прошлые сборки отдаём тоже — их могли не докачать.
async fn file(State(st): State<AppState>, Path(name): Path<String>, req: Request) -> AppResult<Response> {
    let f = found(&st).await.into_iter().find(|f| f.name == name).ok_or(AppError::NotFound)?;
    let mut res = match &f.place {
        Place::Disk(path, _) => serve_file(path, req, Some(f.kind.mime), "no-cache").await?,
        // Размер известен и так: ради него качать незачем
        Place::Github(a) if req.method() == Method::HEAD => part(req.headers(), f.kind.mime, a.size, |_, _| Body::empty()),
        Place::Github(a) => {
            let taken =
                tokio::time::timeout(START, releases::take(&st, a)).await.unwrap_or_else(|_| Err(anyhow::anyhow!("GitHub is silent")));
            match taken.map_err(|e| slow_download(&e))? {
                Taken::Ready(path) => serve_file(&path, req, Some(f.kind.mime), "no-cache").await?,
                Taken::Coming(c) => {
                    part(req.headers(), f.kind.mime, a.size, |from, to| Body::from_stream(releases::follow(c, from, to, a.size)))
                }
            }
        }
    };
    let attach = HeaderValue::from_str(&format!("attachment; filename=\"{}\"", f.name)).map_err(anyhow::Error::from)?;
    res.headers_mut().insert(header::CONTENT_DISPOSITION, attach);
    Ok(res)
}

fn slow_download(e: &anyhow::Error) -> AppError {
    tracing::debug!(error = format!("{e:#}"), "no app from GitHub");
    AppError::Unavailable("сервер не смог скачать приложение, попробуйте ещё раз".into())
}
/// Сколько ждать первых байтов
const START: Duration = Duration::from_secs(45);
/// Ответ с куском файла, который ещё не лежит на диске целиком.
fn part(h: &HeaderMap, mime: &'static str, size: u64, body: impl FnOnce(u64, u64) -> Body) -> Response {
    // С чем сверить If-Range, пока нечего: отдаём файл с начала
    let asked = h.get(header::RANGE).filter(|_| !h.contains_key(header::IF_RANGE)).and_then(|v| v.to_str().ok());
    let Some((from, to)) = asked.map_or(Some((0, size)), |r| range(r, size)) else {
        return (StatusCode::RANGE_NOT_SATISFIABLE, [(header::CONTENT_RANGE, format!("bytes */{size}"))]).into_response();
    };
    let mut res = (
        [
            (header::CONTENT_TYPE, mime.to_string()),
            (header::CONTENT_LENGTH, (to - from).to_string()),
            (header::ACCEPT_RANGES, "bytes".into()),
            (header::CACHE_CONTROL, "no-cache".into()),
        ],
        body(from, to),
    )
        .into_response();
    if to - from < size {
        *res.status_mut() = StatusCode::PARTIAL_CONTENT;
        if let Ok(v) = HeaderValue::from_str(&format!("bytes {from}-{}/{size}", to - 1)) {
            res.headers_mut().insert(header::CONTENT_RANGE, v);
        }
    }
    res
}
/// Один кусок, с `from` по `to` не включая. Непонятный запрос — файл целиком, кусок за концом — `None`.
fn range(r: &str, size: u64) -> Option<(u64, u64)> {
    let Some((from, to)) = r.strip_prefix("bytes=").and_then(|r| r.split_once('-')) else { return Some((0, size)) };
    match (from.parse::<u64>(), to.parse::<u64>()) {
        (Ok(from), _) if from >= size => None,
        (Ok(from), Ok(to)) if to >= from => Some((from, size.min(to.saturating_add(1)))),
        (Ok(from), _) if to.is_empty() => Some((from, size)),
        (_, Ok(last)) if from.is_empty() && last > 0 => Some((size.saturating_sub(last), size)),
        _ => Some((0, size)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(name: &str) -> Option<(&'static str, String, u64)> {
        parse(name).map(|(k, r)| (k.platform, r.version, r.build))
    }

    #[test]
    fn names_say_everything() {
        assert_eq!(read("DalyCinema-1.1-202612241830.apk"), Some(("android", "1.1".into(), 202_612_241_830)));
        assert_eq!(read("DalyCinema-2-7.exe"), Some(("windows", "2".into(), 7)));
        assert_eq!(read("DalyCinema-1.10.3-8.dmg"), Some(("macos", "1.10.3".into(), 8)));
        assert_eq!(read("DalyCinema-Quest-1.1-202612241830.apk"), Some(("quest", "1.1".into(), 202_612_241_830)));
    }

    #[test]
    fn strange_names_are_not_ours() {
        for name in [
            "DalyCinema.apk",
            "DalyCinema-1.1.apk",
            "DalyCinema-1.1-.apk",
            "DalyCinema--5.apk",
            "DalyCinema-1.-5.apk",
            "DalyCinema-.1-5.apk",
            "DalyCinema-1.1-5.apk.part",
            "DalyCinema-1.1-5.APK",
            "DalyCinema-1.1-5.zip",
            "DalyCinema-1.1-5-debug.apk",
            "DalyCinema-1.1b-5.apk",
            "DalyCinema-1.1-+5.apk",
            "DalyCinema-1.1-١.apk",
            "DalyCinema-1.2.3.4.5-5.apk",
            "DalyCinema-1.1-9999999999999999999.apk",
            "dalycinema-1.1-5.apk",
            "DalyCinema-Quest-1.1.apk",
            "DalyCinema-Quest-1.1-5.exe",
            "DalyCinema-quest-1.1-5.apk",
            "DalyCinema-1.1-Quest-5.apk",
            "DalyCinema-Quest-Quest-1.1-5.apk",
            "app-release.apk",
            "../DalyCinema-1.1-5.apk",
            ".DalyCinema-1.1-5.apk",
            "DalyCinema-1.1-5.apk/",
            "",
        ] {
            assert!(parse(name).is_none(), "{name}");
        }
    }

    #[test]
    fn pieces_of_a_coming_file() {
        assert_eq!(range("bytes=10-", 100), Some((10, 100)));
        assert_eq!(range("bytes=10-19", 100), Some((10, 20)));
        assert_eq!(range("bytes=90-900", 100), Some((90, 100)));
        assert_eq!(range("bytes=-5", 100), Some((95, 100)));
        assert_eq!(range("bytes=100-", 100), None);
        for whole in ["bytes=0-5,7-9", "bytes=9-3", "items=1-2", "bytes=x-", "bytes=-0"] {
            assert_eq!(range(whole, 100), Some((0, 100)), "{whole}");
        }
    }

    #[test]
    fn newest_goes_by_numbers() {
        let one = |name: &str| {
            let (kind, release) = parse(name).unwrap();
            Found { kind, release, name: name.into(), size: 1, at: Utc::now(), place: Place::Disk(name.into(), SystemTime::UNIX_EPOCH) }
        };
        let best = |names: &[&str]| newest(names.iter().map(|n| one(n)).collect()).into_iter().map(|f| f.name).collect::<Vec<_>>();
        assert_eq!(best(&["DalyCinema-1.10-1.apk", "DalyCinema-1.9-900.apk"]), ["DalyCinema-1.10-1.apk"]);
        // Версии равны, сколько бы нулей ни дописали, — решает сборка, и тоже числом
        assert_eq!(best(&["DalyCinema-1.1-99.exe", "DalyCinema-1.1.0-100.exe"]), ["DalyCinema-1.1.0-100.exe"]);
        assert_eq!(
            best(&["DalyCinema-1.1-5.dmg", "DalyCinema-1.0.9-9.dmg", "DalyCinema-0.9-1.apk"]),
            ["DalyCinema-0.9-1.apk", "DalyCinema-1.1-5.dmg"]
        );
        // Файл для шлема — тоже apk, но с телефонным не соперничает
        assert_eq!(
            best(&["DalyCinema-Quest-2.0-9.apk", "DalyCinema-1.1-5.apk", "DalyCinema-Quest-1.9-9.apk"]),
            ["DalyCinema-1.1-5.apk", "DalyCinema-Quest-2.0-9.apk"]
        );
        assert!(best(&[]).is_empty());
    }
}
