//! Раздачи: скачать в медиатеку или смотреть сразу.

use std::{
    collections::{HashMap, HashSet},
    path::{Path as FsPath, PathBuf},
    sync::Mutex,
    time::Duration,
};

use anyhow::{Context, ensure};
use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{delete, get, post},
};
use base64::Engine;
use bytes::Bytes;
use chrono::{DateTime, SubsecRound, Utc};
use dalycinema_indexers::Torrent;
use dalycinema_naming::{FileKind, file_kind};
use dalycinema_torrents::engine::{Info, Status};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    AppState, access,
    auth::{Downloader, Finder, User},
    error::{AppError, AppResult, Body, bad},
    library::{self, follow, streaming},
    limits,
};

#[derive(Default)]
pub struct Downloads {
    /// За кем уже следит задача: «продолжить» не заведёт вторую
    running: Mutex<HashSet<Uuid>>,
    /// Найденные раздачи. Наружу уходит только номер: в адресе бывает ключ источника
    pub(super) releases: Mutex<HashMap<Uuid, super::releases::Cached>>,
}

impl Downloads {
    /// Продолжает незаконченные загрузки после перезапуска.
    pub fn start(&self, st: AppState) {
        tokio::spawn(async move {
            // Пока сервер стоял, качать было некому: раздача не застряла
            let rows: Vec<Uuid> = sqlx::query_scalar(
                "UPDATE downloads SET progress_at = now() WHERE state IN ('queued', 'downloading', 'importing') RETURNING id",
            )
            .fetch_all(&st.db)
            .await
            .unwrap_or_default();
            for id in rows {
                spawn(st.clone(), id);
            }
        });
    }
}

#[derive(sqlx::FromRow)]
struct Row {
    id: Uuid,
    info_hash: String,
    name: String,
    source: Option<Vec<u8>>,
    library_id: Uuid,
    library_name: String,
    library_path: String,
    library_folders: Vec<String>,
    title_id: Option<Uuid>,
    files: Option<Vec<i32>>,
    state: String,
    error: Option<String>,
    added_at: DateTime<Utc>,
    downloaded: bool,
    keep: bool,
    grab_id: Option<Uuid>,
    user_id: Option<Uuid>,
    placed: Vec<String>,
}
const SELECT: &str = "SELECT d.user_id, d.placed, d.downloaded, d.keep, d.grab_id, d.id, d.info_hash, d.name, d.source, d.library_id, l.name AS library_name, l.path AS library_path, ARRAY[l.path] || l.extra_paths AS library_folders, d.title_id, d.files, d.state, d.error, d.added_at FROM downloads d JOIN libraries l ON l.id = d.library_id";
async fn row(st: &AppState, id: Uuid) -> AppResult<Row> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!("{SELECT} WHERE d.id = $1"))).bind(id).fetch_one(&st.db).await?)
}
async fn set_state(st: &AppState, id: Uuid, state: &str, error: Option<String>) {
    if let Err(e) =
        sqlx::query("UPDATE downloads SET state = $2, error = $3, finished_at = CASE WHEN $2 = 'done' THEN now() END WHERE id = $1")
            .bind(id)
            .bind(state)
            .bind(error)
            .execute(&st.db)
            .await
    {
        tracing::error!(error = %e, "cannot save download state");
    }
}

fn spawn(st: AppState, id: Uuid) {
    let lock =
        |st: &AppState, act: &dyn Fn(&mut HashSet<Uuid>) -> bool| act(&mut st.downloads.running.lock().unwrap_or_else(|e| e.into_inner()));
    if !lock(&st, &|r| r.insert(id)) {
        return;
    }
    tokio::spawn(async move {
        if let Err(e) = run(&st, id).await {
            tracing::warn!(download = %id, error = format!("{e:#}"), "download failed");
            set_state(&st, id, "error", Some(format!("{e:#}"))).await;
        }
        lock(&st, &|r| r.remove(&id));
    });
}

fn folder(st: &AppState, hash: &str) -> PathBuf {
    st.config.data_dir.join("downloads").join(hash)
}

async fn run(st: &AppState, id: Uuid) -> anyhow::Result<()> {
    let r = row(st, id).await?;
    if !r.downloaded && !fetch(st, &r).await? {
        return Ok(());
    }
    // Переезд оборвал бы того, кто уже смотрит
    while st.sessions.live().iter().any(|s| s.torrent.as_ref().is_some_and(|t| t.hash == r.info_hash)) {
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
    set_state(st, id, "importing", None).await;
    st.torrents.remove(&r.info_hash, false).await?;
    let (from, to) = (folder(st, &r.info_hash), PathBuf::from(&r.library_path).join(safe_name(&r.name)));
    let list = files_of(r.source.as_deref().unwrap_or_default(), r.files.as_deref())?;
    for f in list.iter().filter(|f| f.selected) {
        let (a, b) = (from.join(&f.path), if list.len() == 1 { PathBuf::from(&r.library_path).join(&f.path) } else { to.join(&f.path) });
        if let Some((path, ours)) = move_file(&a, &b).await.with_context(|| format!("не получилось перенести {}", f.path))?
        {
            if ours && let Some(p) = path.to_str() {
                sqlx::query("UPDATE downloads SET placed = array_append(placed, $2) WHERE id = $1")
                    .bind(id)
                    .bind(p)
                    .execute(&st.db)
                    .await?;
            }
            adopt(st, id, f.index as i32, &path).await?;
        }
    }
    let _ = tokio::fs::remove_dir_all(&from).await;
    sqlx::query("DELETE FROM files WHERE torrent_id = $1").bind(id).execute(&st.db).await?;
    set_state(st, id, "done", None).await;
    library::queue_scan(&st.db, r.library_id).await?;
    Ok(())
}

/// Файл раздачи стал обычным файлом медиатеки: место остановки, отметки и выбор дорожек остаются при нём.
async fn adopt(st: &AppState, download: Uuid, index: i32, path: &FsPath) -> anyhow::Result<()> {
    let Some(name) = path.to_str() else { return Ok(()) };
    let meta = tokio::fs::metadata(path).await?;
    let mtime: DateTime<Utc> = meta.modified()?.into();
    let mut tx = st.db.begin().await?;
    let ours: Option<Uuid> = sqlx::query_scalar("SELECT id FROM files WHERE torrent_id = $1 AND torrent_index = $2")
        .bind(download)
        .bind(index)
        .fetch_optional(&mut *tx)
        .await?;
    let Some(id) = ours else { return Ok(()) };
    // Сканер мог успеть завести этот файл заново
    sqlx::query("DELETE FROM files WHERE path = $1").bind(name).execute(&mut *tx).await?;
    let (probed, kind): (bool, String) = sqlx::query_as(
        "UPDATE files SET path = $2, size_bytes = $3, mtime = $4, torrent_id = NULL, torrent_index = NULL WHERE id = $1 RETURNING probed, kind",
    )
    .bind(id)
    .bind(name)
    .bind(meta.len() as i64)
    .bind(mtime.trunc_subsecs(3))
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    if !probed && let Err(e) = streaming::probe_file(st, id).await {
        sqlx::query("UPDATE files SET probe_error = $2 WHERE id = $1").bind(id).bind(format!("{e:#}")).execute(&st.db).await?;
        return Ok(());
    }
    if kind != "audio" {
        library::queue_prepare(&st.db, id, library::file_name(name)).await?;
    }
    Ok(())
}

/// Качает раздачу до конца. `false` — её убрали из списка.
async fn fetch(st: &AppState, r: &Row) -> anyhow::Result<bool> {
    let id = r.id;
    let source = r.source.as_deref().context("нет описания раздачи")?;
    let wanted: Vec<TorrentFile> = files_of(source, r.files.as_deref())?.into_iter().filter(|f| f.selected).collect();
    let keep = || wanted.iter().map(|f| f.index).collect();
    st.torrents.add(source, keep()).await?;
    st.torrents.pause(&r.info_hash, false).await?;
    set_state(st, id, "downloading", None).await;
    let size: u64 = wanted.iter().map(|f| f.size_bytes).sum();
    loop {
        tokio::time::sleep(Duration::from_secs(2)).await;
        let there: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM downloads WHERE id = $1)").bind(id).fetch_one(&st.db).await?;
        if !there {
            return Ok(false);
        }
        let s = match st.torrents.status(&r.info_hash).await {
            Ok(s) => s,
            // Сервис перезапустили с пустой папкой
            Err(AppError::NotFound) => {
                st.torrents.add(source, keep()).await?;
                continue;
            }
            Err(_) => continue,
        };
        ensure!(s.error.is_none(), "{}", s.error.unwrap_or_default());
        let done: u64 = wanted.iter().filter_map(|f| s.files.get(f.index)).map(|f| f.done).sum();
        sqlx::query("UPDATE downloads SET progress_at = CASE WHEN done_bytes = $2 THEN progress_at ELSE now() END, done_bytes = $2, size_bytes = $3 WHERE id = $1")
            .bind(id)
            .bind(done as i64)
            .bind(size as i64)
            .execute(&st.db)
            .await?;
        if wanted.iter().all(|f| s.files.get(f.index).is_some_and(|x| x.complete)) {
            break;
        }
    }
    // Сначала запись, потом перенос: после сбоя посередине докачивать перенесённое нельзя
    sqlx::query("UPDATE downloads SET downloaded = true WHERE id = $1").bind(id).execute(&st.db).await?;
    Ok(true)
}

/// Готовый файл в библиотеке не затираем: у нового будет свой номер. Тот же файл второй раз не кладём.
/// Возвращает, где файл теперь лежит и мы ли его сейчас туда положили.
async fn move_file(from: &FsPath, to: &FsPath) -> anyhow::Result<Option<(PathBuf, bool)>> {
    if !tokio::fs::try_exists(from).await? {
        // Уже перенесён до сбоя
        return Ok(tokio::fs::try_exists(to).await?.then(|| (to.to_path_buf(), false)));
    }
    tokio::fs::create_dir_all(to.parent().context("no parent")?).await?;
    let (stem, ext) = (
        to.file_stem().unwrap_or_default().to_string_lossy().into_owned(),
        to.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default(),
    );
    let mut target = to.to_path_buf();
    let mut n = 2;
    let size = tokio::fs::metadata(from).await?.len();
    while let Ok(there) = tokio::fs::metadata(&target).await {
        if there.is_file() && there.len() == size {
            tokio::fs::remove_file(from).await?;
            return Ok(Some((target, false)));
        }
        target = to.with_file_name(format!("{stem} ({n}){ext}"));
        n += 1;
    }
    if tokio::fs::rename(from, &target).await.is_ok() {
        return Ok(Some((target, true)));
    }
    // Другой диск. Точка в начале имени: сканер не возьмёт недописанный файл
    let part = target.with_file_name(format!(".{}.part", Uuid::new_v4()));
    tokio::fs::copy(from, &part).await?;
    tokio::fs::rename(&part, &target).await?;
    let _ = tokio::fs::remove_file(from).await;
    Ok(Some((target, true)))
}

fn safe_name(name: &str) -> String {
    let s: String = name.chars().map(|c| if matches!(c, '/' | '\\' | ':' | '\0') || c.is_control() { ' ' } else { c }).collect();
    let s = s.trim().trim_start_matches('.').trim();
    if s.is_empty() { "Загрузка".into() } else { s.chars().take(120).collect() }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct TorrentFile {
    index: usize,
    path: String,
    size_bytes: u64,
    selected: bool,
    video: bool,
    done_bytes: u64,
}

fn details(info: Info, wanted: Option<&[i32]>) -> Vec<TorrentFile> {
    let view = |(index, f): (usize, dalycinema_torrents::engine::FileInfo)| TorrentFile {
        index,
        video: file_kind(&f.path) == FileKind::Video,
        path: f.path,
        size_bytes: f.size,
        selected: wanted.is_none_or(|w| w.contains(&(index as i32))),
        done_bytes: 0,
    };
    info.files.into_iter().enumerate().map(view).collect()
}
fn files_of(torrent: &[u8], wanted: Option<&[i32]>) -> anyhow::Result<Vec<TorrentFile>> {
    Ok(details(dalycinema_torrents::parse(torrent)?, wanted))
}

pub(crate) struct Inspected {
    pub info: Info,
    pub torrent: Bytes,
}

/// Разбирает источник: найденная раздача, magnet, адрес .torrent или сам файл в base64.
///
/// `inner` — можно ли ходить по адресам домашней сети. Загрузчику нельзя: иначе через сервер он
/// прощупал бы роутер и соседние службы.
pub(crate) async fn inspect_source(st: &AppState, source: &str, inner: bool) -> AppResult<Inspected> {
    let mut source = source.trim().to_string();
    let wrong = |e: anyhow::Error| bad(format!("не получилось прочитать раздачу: {e:#}"));
    if let Some(id) = source.strip_prefix("release:") {
        return parsed(super::releases::torrent(st, id).await?).map_err(wrong);
    }
    if source.starts_with("http://") || source.starts_with("https://") {
        match dalycinema_indexers::open_link(&source, inner).await.map_err(wrong)? {
            Torrent::File(t) => return parsed(t).map_err(wrong),
            Torrent::Magnet(m) => source = m,
        }
    }
    if source.starts_with("magnet:") {
        return parsed(st.torrents.resolve(source).await?).map_err(wrong);
    }
    let raw = base64::engine::general_purpose::STANDARD
        .decode(source.rsplit(',').next().unwrap_or(""))
        .map_err(|_| bad("нужна magnet-ссылка, адрес или файл .torrent"))?;
    parsed(raw.into()).map_err(wrong)
}
fn parsed(torrent: Bytes) -> anyhow::Result<Inspected> {
    Ok(Inspected { info: dalycinema_torrents::parse(&torrent)?, torrent })
}

// ─── Маршруты ───

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/downloads", get(list).post(create))
        .route("/api/downloads/inspect", post(inspect))
        .route("/api/downloads/{id}", delete(remove))
        .route("/api/downloads/{id}/pause", post(pause))
        .route("/api/downloads/{id}/resume", post(resume))
        .route("/api/downloads/{id}/keep", post(keep))
        .route("/api/downloads/{id}/block", post(block))
}

async fn view(st: &AppState, r: Row, u: &User) -> Value {
    let removable = removable(&r, u);
    let s = if r.state == "done" { Status::default() } else { st.torrents.status(&r.info_hash).await.unwrap_or_default() };
    let mut files = r.source.as_deref().and_then(|s| files_of(s, r.files.as_deref()).ok()).unwrap_or_default();
    for f in &mut files {
        f.done_bytes = match s.files.get(f.index) {
            Some(s) => s.done,
            None if r.state == "done" && f.selected => f.size_bytes,
            None => 0,
        };
    }
    let own = files.iter().filter(|f| f.selected);
    let (done, size) = own.fold((0, 0), |a, f| (a.0 + f.done_bytes, a.1 + f.size_bytes));
    let eta = (r.keep && s.down_bps > 0 && size > done).then(|| (size - done) * 1000 / s.down_bps.max(1));
    json!({
        "id": r.id, "name": r.name, "state": r.state, "keep": r.keep, "followed": r.grab_id.is_some(), "removable": removable, "error": r.error.or(s.error), "sizeBytes": size, "doneBytes": done, "downBps": s.down_bps,
        "upBps": s.up_bps, "peers": s.peers, "etaMs": eta, "libraryId": r.library_id, "libraryName": r.library_name, "titleId": r.title_id, "files": files, "addedAt": r.added_at,
    })
}

/// Загрузчик видит всё, остальные — только то, что открыли сами.
async fn list(State(st): State<AppState>, Finder(u): Finder) -> AppResult<Json<Vec<Value>>> {
    let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{SELECT} WHERE NOT EXISTS (SELECT 1 FROM titles t WHERE t.id = d.title_id AND NOT ({})) AND ($1 OR d.user_id = $2) ORDER BY d.finished_at IS NOT NULL, d.added_at DESC LIMIT 200",
        u.sees()
    )))
    .bind(u.has("downloader"))
    .bind(u.id)
    .fetch_all(&st.db)
    .await?;
    Ok(Json(futures_util::future::join_all(rows.into_iter().map(|r| view(&st, r, &u))).await))
}

#[derive(Deserialize)]
struct Source {
    source: String,
}
async fn inspect(State(st): State<AppState>, Downloader(u): Downloader, Body(b): Body<Source>) -> AppResult<Json<Value>> {
    let i = inspect_source(&st, &b.source, u.is_admin()).await?;
    Ok(Json(json!({"name": i.info.name, "infoHash": i.info.hash, "files": details(i.info, None)})))
}

const fn yes() -> bool {
    true
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct NewDownload {
    source: String,
    library_id: Option<Uuid>,
    files: Option<Vec<i32>>,
    /// false — только смотреть
    #[serde(default = "yes")]
    keep: bool,
    title_id: Option<Uuid>,
    season: Option<i32>,
    /// Серия, ради которой раздачу открывают: с неё и начнём
    episode: Option<i32>,
}
async fn create(State(st): State<AppState>, Finder(u): Finder, Body(b): Body<NewDownload>) -> AppResult<Json<Value>> {
    if !u.has("downloader") {
        if b.keep {
            return Err(AppError::Forbidden("оставлять раздачи на сервере может роль «Загрузки»"));
        }
        // Только найденное для этого тайтла: чужая ссылка завела бы в каталоге что угодно
        if b.title_id.is_none() || !b.source.trim().starts_with("release:") {
            return Err(AppError::Forbidden("свои ссылки и файлы открывает роль «Загрузки»"));
        }
    }
    if let Some(t) = b.title_id {
        access::title(&st.db, &u, t).await?;
    }
    let i = inspect_source(&st, &b.source, u.is_admin()).await?;
    if let Some(f) = &b.files
        && (f.is_empty() || f.iter().any(|x| *x < 0 || *x as usize >= i.info.files.len()))
    {
        return Err(bad("выберите хотя бы один файл"));
    }
    let what = Take {
        library_id: b.library_id,
        files: b.files,
        keep: b.keep,
        title_id: b.title_id,
        season: b.season,
        episode: b.episode,
        user_id: Some(u.id),
        grab_id: None,
    };
    let id = take(&st, &b.source, &i, what).await?;
    // Открыли, чтобы смотреть: дальше тайтл играет из этой раздачи, а не из той, что крупнее
    if let (Some(t), false) = (b.title_id, b.keep) {
        super::catalog::save_prefs(&st.db, u.id, t, json!({"release": id, "versionHeight": null})).await?;
    }
    Ok(Json(view(&st, row(&st, id).await?, &u).await))
}

pub(crate) struct Take {
    /// Пусто — подходящая тайтлу
    pub library_id: Option<Uuid>,
    /// Пусто — вся раздача
    pub files: Option<Vec<i32>>,
    /// false — только смотреть
    pub keep: bool,
    pub title_id: Option<Uuid>,
    pub season: Option<i32>,
    pub episode: Option<i32>,
    pub user_id: Option<Uuid>,
    /// Берёт слежение, а не человек
    pub grab_id: Option<Uuid>,
}

/// Заводит раздачу и сразу показывает её файлы в каталоге. Одна дорога для человека и для слежения.
pub(crate) async fn take(st: &AppState, source: &str, i: &Inspected, t: Take) -> AppResult<Uuid> {
    let library = match t.library_id {
        Some(l) => sqlx::query_scalar("SELECT id FROM libraries WHERE id = $1").bind(l).fetch_one(&st.db).await?,
        None => streaming::library_for(st, t.title_id, &i.info.files).await?,
    };
    let wanted = |n: usize| t.files.as_ref().is_none_or(|f| f.contains(&(n as i32)));
    let size: u64 = i.info.files.iter().enumerate().filter(|(n, _)| wanted(*n)).map(|(_, f)| f.size).sum();
    let room = match t.user_id.filter(|_| t.keep) {
        Some(user) => Some(limits::download(st, user, &i.info.hash, size).await?),
        None => None,
    };
    // Законченную раньше раздачу можно взять снова
    sqlx::query("DELETE FROM downloads WHERE info_hash = $1 AND state IN ('done', 'error')").bind(&i.info.hash).execute(&st.db).await?;
    let new: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO downloads (info_hash, name, source, library_id, user_id, files, keep, grab_id, state) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,CASE WHEN $7 THEN 'queued' ELSE 'watch' END)
         ON CONFLICT (info_hash) DO NOTHING RETURNING id",
    )
    .bind(&i.info.hash).bind(&i.info.name).bind(i.torrent.to_vec()).bind(library).bind(t.user_id).bind(&t.files).bind(t.keep).bind(t.grab_id)
    .fetch_optional(&st.db).await?;
    let id = match new {
        Some(id) => id,
        // Уже открыта для просмотра, а теперь её решили скачать или пришли к ней со страницы тайтла
        None => {
            let (id, keep, title): (Uuid, bool, Option<Uuid>) =
                sqlx::query_as("SELECT id, keep, title_id FROM downloads WHERE info_hash = $1")
                    .bind(&i.info.hash)
                    .fetch_one(&st.db)
                    .await?;
            let same = keep == t.keep && (t.title_id.is_none() || title == t.title_id);
            if t.grab_id.is_some() {
                if keep || t.keep {
                    return Err(AppError::Conflict {
                        code: "already_added", message: "эта раздача ещё качается".into()
                    });
                }
                // В открытой для просмотра появились нужные файлы
                sqlx::query("UPDATE downloads SET files = CASE WHEN files IS NOT NULL AND $2::int[] IS NOT NULL THEN array(SELECT DISTINCT unnest(files || $2)) END WHERE id = $1")
                    .bind(id).bind(&t.files).execute(&st.db).await?;
            } else {
                // Раздачу выбрал человек: дальше слежение её не трогает
                sqlx::query("UPDATE downloads SET grab_id = NULL WHERE id = $1").bind(id).execute(&st.db).await?;
                sqlx::query("UPDATE files SET grab_id = NULL WHERE torrent_id = $1").bind(id).execute(&st.db).await?;
                if same {
                    if t.title_id.is_some() {
                        return Ok(id);
                    }
                    return Err(AppError::Conflict {
                        code: "already_added", message: "эта раздача уже в загрузках".into()
                    });
                }
                if t.keep && !keep {
                    keep_all(st, id, None).await?;
                }
            }
            id
        }
    };
    if let Some(room) = room {
        room.count(&st.db).await?;
    }
    st.torrents.add(&i.torrent, vec![]).await?;
    streaming::register(st, id, t.title_id, t.season).await?;
    sqlx::query("UPDATE files f SET grab_id = d.grab_id FROM downloads d WHERE d.id = $1 AND f.torrent_id = d.id")
        .bind(id)
        .execute(&st.db)
        .await?;
    super::releases::count_taken(st, source).await;
    streaming::peek(st.clone(), id, t.episode.map(|e| (t.season, e)));
    if t.keep {
        spawn(st.clone(), id);
    }
    Ok(id)
}

/// `by` — кто решил оставить себе: в его предел это и идёт.
pub(crate) async fn keep_all(st: &AppState, id: Uuid, by: Option<Uuid>) -> AppResult<()> {
    if let Some(user) = by {
        let r = row(st, id).await?;
        let files = files_of(r.source.as_deref().unwrap_or_default(), r.files.as_deref())?;
        let size = files.iter().filter(|f| f.selected).map(|f| f.size_bytes).sum();
        let room = limits::download(st, user, &r.info_hash, size).await?;
        sqlx::query("UPDATE downloads SET user_id = $2 WHERE id = $1").bind(id).bind(user).execute(&st.db).await?;
        room.count(&st.db).await?;
    }
    sqlx::query("UPDATE downloads SET keep = true, state = 'queued', progress_at = now() WHERE id = $1 AND NOT keep")
        .bind(id)
        .execute(&st.db)
        .await?;
    spawn(st.clone(), id);
    Ok(())
}
/// Смотрели — понравилось: скачать целиком в медиатеку.
async fn keep(State(st): State<AppState>, Downloader(u): Downloader, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    if !row(&st, id).await?.keep {
        keep_all(&st, id, Some(u.id)).await?;
    }
    // Человек решил оставить её себе: слежение эти файлы больше не заменит
    sqlx::query("UPDATE downloads SET grab_id = NULL WHERE id = $1").bind(id).execute(&st.db).await?;
    sqlx::query("UPDATE files SET grab_id = NULL WHERE torrent_id = $1").bind(id).execute(&st.db).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn pause(State(st): State<AppState>, Downloader(_): Downloader, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    let r = row(&st, id).await?;
    if r.state != "downloading" {
        return Err(bad("эта раздача сейчас не качается"));
    }
    st.torrents.pause(&r.info_hash, true).await?;
    set_state(&st, id, "paused", None).await;
    Ok(StatusCode::NO_CONTENT)
}
async fn resume(State(st): State<AppState>, Downloader(_): Downloader, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    again(&st, id).await?;
    Ok(StatusCode::NO_CONTENT)
}
/// Продолжает остановленное и пробует снова то, что споткнулось.
pub(crate) async fn again(st: &AppState, id: Uuid) -> AppResult<()> {
    let r = row(st, id).await?;
    sqlx::query("UPDATE downloads SET progress_at = now() WHERE id = $1").bind(id).execute(&st.db).await?;
    if !r.keep {
        // Раздача для просмотра споткнулась: сбрасываем ошибку
        st.torrents.add(r.source.as_deref().unwrap_or_default(), vec![]).await?;
    } else if st.downloads.running.lock().unwrap_or_else(|e| e.into_inner()).contains(&id) {
        st.torrents.pause(&r.info_hash, false).await?;
        set_state(st, id, "downloading", None).await;
    } else {
        set_state(st, id, "queued", None).await;
        spawn(st.clone(), id);
    }
    Ok(())
}

#[derive(Deserialize)]
struct Removal {
    #[serde(default)]
    files: bool,
}
async fn remove(
    State(st): State<AppState>,
    Downloader(u): Downloader,
    Path(id): Path<Uuid>,
    Query(q): Query<Removal>,
) -> AppResult<StatusCode> {
    let r = row(&st, id).await?;
    let erase = q.files && !r.placed.is_empty();
    if erase {
        if !removable(&r, &u) {
            return Err(AppError::Forbidden("чужие файлы удаляет администратор"));
        }
        for path in &r.placed {
            library::disk::erase(&st, path, &r.library_folders).await?;
        }
        library::queue_scan(&st.db, r.library_id).await?;
    }
    if r.grab_id.is_some() && (r.state != "done" || erase) {
        // Иначе слежение тут же взяло бы её снова
        follow::block(&st, id, "убрана вручную").await?;
    } else {
        discard(&st, id).await?;
    }
    Ok(StatusCode::NO_CONTENT)
}
async fn block(State(st): State<AppState>, Downloader(_): Downloader, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    follow::block(&st, id, "отмечена негодной вручную").await?;
    Ok(StatusCode::NO_CONTENT)
}
/// Чужие файлы вместе с загрузкой убирает только администратор.
fn removable(r: &Row, u: &User) -> bool {
    !r.placed.is_empty() && (u.is_admin() || r.user_id == Some(u.id))
}
/// Убирает раздачу вместе с недокачанным и её сериями в каталоге. Готовые файлы уже в медиатеке — их не трогаем.
pub(crate) async fn discard(st: &AppState, id: Uuid) -> AppResult<()> {
    let r = row(st, id).await?;
    for s in st.sessions.all().iter().filter(|s| s.torrent.as_ref().is_some_and(|t| t.hash == r.info_hash)) {
        st.sessions.remove(s.id);
    }
    limits::return_download(&st.db, id).await?;
    sqlx::query("DELETE FROM downloads WHERE id = $1").bind(id).execute(&st.db).await?;
    st.torrents.remove(&r.info_hash, true).await?;
    st.taste.reset();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn moved_file_is_not_doubled() {
        let dir = std::env::temp_dir().join(format!("dc-move-{}", Uuid::new_v4()));
        let (from, to) = (dir.join("a/1.mkv"), dir.join("b/1.mkv"));
        std::fs::create_dir_all(dir.join("a")).unwrap();
        // Второй «один» уже лежал в медиатеке: он не наш, и удалять его с загрузкой нельзя
        for (body, count, ours) in [("один", 1, true), ("один", 1, false), ("другой", 2, true)] {
            std::fs::write(&from, body).unwrap();
            assert_eq!(move_file(&from, &to).await.unwrap().unwrap().1, ours);
            assert!(!from.exists());
            assert_eq!(std::fs::read_dir(dir.join("b")).unwrap().count(), count);
        }
        // Уже перенесён до сбоя
        move_file(&from, &to).await.unwrap();
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn folder_names_are_safe() {
        assert!(!safe_name("../../etc").contains('/') && !safe_name("..").starts_with('.'));
    }
}
