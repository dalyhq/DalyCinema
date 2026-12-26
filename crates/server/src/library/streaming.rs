//! Раздача как часть каталога: её серии видны сразу, а на диск попадает то, что смотрят.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::{Arc, atomic::Ordering},
    time::Duration,
};

use dalycinema_naming::{FileKind, Hint, file_kind, similarity};
use futures_util::future::{BoxFuture, join_all};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{analyze, markers, matching, queue_metadata, queue_prepare, scan};
use crate::{
    AppState,
    error::{AppError, AppResult},
    media::probe::{self, Probe, Stream},
    shared::{Shared, Ticket},
    torrents,
};

/// Столько ждём заголовок файла в одном запросе. Чтение на этом не кончается: следующий запрос его продолжит.
const PATIENCE: Duration = Duration::from_secs(40);
/// Столько заголовок читается, даже если его больше никто не ждёт.
const READING: Duration = Duration::from_secs(300);
/// Крайний кусок файла, где у MKV лежит оглавление.
const TAIL: i64 = 64 << 10;

/// Чтение заголовков. Просмотр и разведка просят об одном и том же файле — читается он один раз.
pub type Reads = Shared<()>;
pub fn reads() -> Arc<Reads> {
    Shared::new(Duration::ZERO, Duration::ZERO, Duration::from_secs(1), 1000)
}

/// Заносит файлы раздачи в каталог. `title` — тайтл, со страницы которого пришли: имена файлов ему не указ.
pub async fn register(st: &AppState, download: Uuid, title: Option<Uuid>, season: Option<i32>) -> anyhow::Result<Option<Uuid>> {
    let (hash, source, wanted, library, kind): (String, Vec<u8>, Option<Vec<i32>>, Uuid, String) = sqlx::query_as(
        "SELECT d.info_hash, d.source, d.files, d.library_id, l.kind FROM downloads d JOIN libraries l ON l.id = d.library_id WHERE d.id = $1",
    )
    .bind(download)
    .fetch_one(&st.db)
    .await?;
    let info = dalycinema_torrents::parse(&source)?;
    let hint = scan::hint(&kind);
    let dict = scan::studio_dict(&st.db).await?;
    for (i, f) in info.files.iter().enumerate() {
        let i = i as i32;
        if wanted.as_ref().is_some_and(|w| !w.contains(&i)) {
            continue;
        }
        let (kind, codec) = match file_kind(&f.path) {
            FileKind::Video => ("video", None),
            FileKind::Audio => ("audio", None),
            FileKind::Subtitle => ("subtitle", text_codec(&f.path)),
            FileKind::Other => continue,
        };
        // Имя раздачи — то, чем при скачивании станет папка: в нём бывает название, которого нет у файлов
        let rel = if info.files.len() > 1 { format!("{}/{}", info.name, f.path) } else { f.path.clone() };
        let Some(guess) = scan::guess(&rel, hint, &dict) else { continue };
        let label = [guess["height"].as_i64().map(|h| format!("{h}p")), guess["source"].as_str().map(str::to_string)];
        let path = torrents::path(&hash, &f.path);
        let id: Option<Uuid> = sqlx::query_scalar(
            "INSERT INTO files (library_id, path, kind, size_bytes, mtime, guess, label, torrent_id, torrent_index, probed)
             VALUES ($1,$2,$3,$4,now(),$5,$6,$7,$8,$9) ON CONFLICT DO NOTHING RETURNING id",
        )
        .bind(library)
        .bind(&path)
        .bind(kind)
        .bind(f.size as i64)
        .bind(&guess)
        .bind(label.into_iter().flatten().collect::<Vec<_>>().join(" "))
        .bind(download)
        .bind(i)
        .bind(codec.is_some())
        .fetch_optional(&st.db)
        .await?;
        // Про отдельный файл субтитров всё ясно из имени: ради заголовка его не открываем
        if let (Some(id), Some(codec)) = (id, codec) {
            let s = Stream { kind: "subtitle", codec: codec.into(), ..Stream::default() };
            scan::put_tracks(st, &mut *st.db.acquire().await?, id, kind, &path, &[s], &guess, &dict).await?;
        }
    }
    let title = match title {
        Some(t) => {
            assign(st, download, t, season).await?;
            Some(t)
        }
        None => None,
    };
    // Остальное — как в медиатеке; корень выше раздачи, чтобы озвучка нашла видео и в самой верхней папке
    let mut touched = matching::run(st, library, Some(download), hint, &[]).await?;
    touched.extend(title);
    touched.sort_unstable();
    touched.dedup();
    for t in &touched {
        let stale: bool = sqlx::query_scalar(
            "SELECT metadata_at IS NULL OR EXISTS (SELECT 1 FROM episodes e WHERE e.title_id = t.id AND e.title IS NULL) FROM titles t WHERE id = $1",
        )
        .bind(t)
        .fetch_one(&st.db)
        .await?;
        if stale {
            queue_metadata(&st.db, *t, json!({})).await?;
        }
    }
    let main = title.or_else(|| touched.first().copied());
    sqlx::query("UPDATE downloads SET title_id = $2 WHERE id = $1").bind(download).bind(main).execute(&st.db).await?;
    st.taste.reset();
    Ok(main)
}

fn text_codec(path: &str) -> Option<&'static str> {
    match Path::new(path).extension()?.to_str()?.to_lowercase().as_str() {
        "ass" | "ssa" => Some("ass"),
        "srt" => Some("subrip"),
        "vtt" => Some("webvtt"),
        _ => None,
    }
}

/// Сезон и серии файла раздачи. `season` — тот, за которым пришли: в имени файла его может не быть.
pub fn spot(g: &matching::Guess, season: Option<i32>, seasons: &[matching::Season]) -> Option<(i32, Vec<i32>)> {
    let first = g.episodes.first()?;
    // «Серия 27» в раздаче второго сезона из 25 серий — сквозной номер, а не его серия
    let fits = |s: &i32| seasons.iter().find(|c| c.0 == *s).is_none_or(|c| (c.1..=c.2).contains(first));
    Some((g.season.or(season.filter(fits)).unwrap_or(if g.special.is_some() { 0 } else { 1 }), g.episodes.clone()))
}

/// Привязывает видео раздачи к выбранному тайтлу.
async fn assign(st: &AppState, download: Uuid, title: Uuid, season: Option<i32>) -> anyhow::Result<()> {
    let (kind, names): (String, Vec<String>) =
        sqlx::query_as("SELECT kind, search_names FROM titles WHERE id = $1").bind(title).fetch_one(&st.db).await?;
    let videos: Vec<(Uuid, i64, Value)> = sqlx::query_as(
        "SELECT id, size_bytes, guess FROM files WHERE torrent_id = $1 AND kind = 'video' AND NOT manual AND title_id IS NULL ORDER BY path",
    )
    .bind(download)
    .fetch_all(&st.db)
    .await?;
    if kind == "movie" {
        let own = |g: &Value| {
            let g: matching::Guess = serde_json::from_value(g.clone()).unwrap_or_default();
            matching::names(&g).iter().any(|a| names.iter().any(|b| similarity(a, b) > 0.85))
        };
        // В сборнике фильм узнаём по названию, иначе фильм — самый большой файл
        let main = videos.iter().max_by_key(|v| (own(&v.2), v.1)).map(|v| v.0);
        for (id, ..) in &videos {
            let state = if Some(*id) == main { "matched" } else { "ignored" };
            matching::mark(&st.db, *id, state, (Some(*id) == main).then_some(title)).await?;
        }
        return Ok(());
    }
    let seasons = matching::seasons(&st.db, title).await?;
    for (id, _, g) in videos {
        let g: matching::Guess = serde_json::from_value(g).unwrap_or_default();
        let Some((season, numbers)) = spot(&g, season, &seasons) else {
            matching::mark(&st.db, id, "uncertain", None).await?;
            continue;
        };
        matching::link(&st.db, id, title, Some((season, numbers)), g.episode_title.as_deref()).await?;
        matching::mark(&st.db, id, "matched", Some(title)).await?;
    }
    matching::resolve_absolute(&st.db, title, &seasons).await?;
    Ok(())
}

// ─── Дорожки ───

/// Читает заголовок файла: дорожки, длительность, ключевые кадры, главы.
pub async fn probe_file(st: &AppState, id: Uuid) -> anyhow::Result<()> {
    let (path, kind, guess): (String, String, Value) =
        sqlx::query_as("SELECT path, kind, guess FROM files WHERE id = $1").bind(id).fetch_one(&st.db).await?;
    let p = probe::probe(Path::new(&path)).await?;
    let dict = scan::studio_dict(&st.db).await?;
    let mut tx = st.db.begin().await?;
    save(&mut tx, id, &p, &scan::label(&p, &guess)).await?;
    scan::put_tracks(st, &mut tx, id, &kind, &path, &p.streams, &guess, &dict).await?;
    tx.commit().await?;
    if kind == "video" {
        match analyze::indexed(st, Path::new(&path), p.start_ms).await {
            Ok(k) => {
                sqlx::query("UPDATE files SET keyframes = $2 WHERE id = $1").bind(id).bind(k).execute(&st.db).await?;
            }
            Err(e) => tracing::info!(path, error = format!("{e:#}"), "no usable index, video will be transcoded until it is downloaded"),
        }
        if !p.chapters.is_empty() && st.settings().await.is_ok_and(|s| s.markers_enabled) {
            markers::from_file(st, id, p.chapters, p.duration_ms).await?;
        }
    }
    Ok(())
}
/// Читает заголовок в фоне, один раз для всех, кто просит.
fn read(st: &AppState, id: Uuid) -> Ticket<()> {
    let s = st.clone();
    let work = move || {
        let work = async move {
            // Оглавление нужно сразу после заголовка. Просим оба конца вместе: у раздач с большими кусками это вдвое быстрее
            let tail = async {
                let row: Option<(String, i64)> =
                    sqlx::query_as("SELECT path, size_bytes FROM files WHERE id = $1 AND kind = 'video' AND size_bytes > $2")
                        .bind(id)
                        .bind(TAIL)
                        .fetch_optional(&s.db)
                        .await
                        .ok()
                        .flatten();
                if let Some((path, size)) = row {
                    let _ = s.torrents.read(Path::new(&path), (size - TAIL) as u64, TAIL as u64).await;
                }
                std::future::pending().await
            };
            let all = async {
                tokio::select! { r = probe_file(&s, id) => r, r = tail => r }
            };
            match tokio::time::timeout(READING, all).await {
                Ok(r) => r.map_err(|e| format!("{e:#}")),
                Err(_) => Err("участники раздачи не прислали начало файла".to_string()),
            }
        };
        Box::pin(work) as BoxFuture<'static, _>
    };
    st.reads.ask(id.to_string(), work)
}
async fn save(db: &mut sqlx::PgConnection, id: Uuid, p: &Probe, label: &str) -> sqlx::Result<()> {
    sqlx::query(
        "UPDATE files SET container = $2, duration_ms = $3, start_ms = $4, bitrate = $5, chapters = $6, label = $7, probed = true, probe_error = NULL WHERE id = $1",
    )
    .bind(id).bind(&p.container).bind((p.duration_ms > 0).then_some(p.duration_ms)).bind(p.start_ms).bind(p.bitrate)
    .bind(sqlx::types::Json(&p.chapters)).bind(label)
    .execute(db).await?;
    Ok(())
}

/// Читает по одному файлу из каждой папки, а соседям до их открытия приписывает те же дорожки: у серий
/// одного релиза они одинаковые, а скачивать начало каждой ради списка озвучек слишком дорого.
/// `wanted` — сезон и серия, ради которых раздачу открыли: читается именно она.
pub fn peek(st: AppState, download: Uuid, wanted: Wanted) {
    tokio::spawn(async move {
        for attempt in 0..6 {
            match peek_once(&st, download, wanted).await {
                Ok(()) => return,
                Err(e) => tracing::info!(%download, attempt, error = format!("{e:#}"), "torrent files are not readable yet"),
            }
            tokio::time::sleep(Duration::from_secs(20)).await;
        }
    });
}
type Wanted = Option<(Option<i32>, i32)>;

#[derive(sqlx::FromRow)]
struct Part {
    id: Uuid,
    path: String,
    kind: String,
    probed: bool,
    torrent_index: i32,
}
impl Part {
    /// Файлы одной папки сделаны одинаково
    fn group(&self) -> (&str, Option<PathBuf>) {
        (&self.kind, Path::new(&self.path).parent().map(Path::to_path_buf))
    }
}
pub async fn peek_once(st: &AppState, download: Uuid, wanted: Wanted) -> anyhow::Result<()> {
    // Прочитанный файл впереди: соседям хватит его. Дальше — серия, за которой пришли
    let files: Vec<Part> = sqlx::query_as(
        "SELECT f.id, f.path, f.kind, f.probed, f.torrent_index FROM files f
         WHERE f.torrent_id = $1 AND f.state = 'matched' AND f.kind <> 'subtitle'
         ORDER BY f.kind = 'video' DESC, f.probed DESC,
             EXISTS (SELECT 1 FROM file_episodes fe JOIN episodes e ON e.id = fe.episode_id
                     WHERE fe.file_id = f.id AND e.number = $3 AND ($2::int IS NULL OR e.season = $2)) DESC, f.path",
    )
    .bind(download)
    .bind(wanted.and_then(|w| w.0))
    .bind(wanted.map(|w| w.1))
    .fetch_all(&st.db)
    .await?;
    let mut seen = HashSet::new();
    for f in &files {
        let same: Vec<Uuid> = files.iter().filter(|x| x.id != f.id && !x.probed && x.group() == f.group()).map(|x| x.id).collect();
        if !seen.insert(f.group()) || f.probed && same.is_empty() {
            continue;
        }
        if !f.probed {
            let mut reading = read(st, f.id);
            tokio::select! {
                r = reading.get() => { r.map_err(anyhow::Error::msg)?; }
                r = someone_else(st, download, f.torrent_index as usize) => r?,
            }
        }
        let id = f.id;
        let mut tx = st.db.begin().await?;
        // Пока читали этот, соседа могли открыть: его настоящие дорожки не трогаем
        sqlx::query(
            "INSERT INTO tracks (file_id, idx, kind, codec, profile, lang, title, studio_id, dub_type, channels, sample_rate, bitrate, start_ms, width, height, fps, pix_fmt, hdr, level, is_default, forced, sdh, commentary)
             SELECT f.id, t.idx, t.kind, t.codec, t.profile, t.lang, t.title, t.studio_id, t.dub_type, t.channels, t.sample_rate, t.bitrate, t.start_ms, t.width, t.height, t.fps, t.pix_fmt, t.hdr, t.level, t.is_default, t.forced, t.sdh, t.commentary
             FROM tracks t, files f WHERE t.file_id = $1 AND f.id = ANY($2) AND NOT f.probed AND NOT t.uploaded ON CONFLICT DO NOTHING",
        )
        .bind(id).bind(&same).execute(&mut *tx).await?;
        sqlx::query(
            "UPDATE files f SET container = x.container, duration_ms = x.duration_ms, label = x.label FROM files x WHERE x.id = $1 AND f.id = ANY($2) AND NOT f.probed",
        )
        .bind(id)
        .bind(&same)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
    }
    Ok(())
}

// ─── Просмотр ───

/// Файл раздачи, который смотрят.
#[derive(Clone, Debug)]
pub struct Open {
    pub hash: String,
    /// Номера в раздаче: видео и его отдельные озвучки и субтитры
    pub files: Vec<usize>,
    pub video: usize,
    /// Скачан не весь
    pub partial: bool,
    /// Дорожки прочитаны только что: прежний список мог отличаться
    pub fresh: bool,
}

/// Ждёт, пока из этой раздачи не начнут смотреть другой файл. Разведка тогда уступает: вся скорость — зрителю,
/// а дорожки она потом возьмёт у его файла.
async fn someone_else(st: &AppState, download: Uuid, file: usize) -> anyhow::Result<()> {
    let hash: String = sqlx::query_scalar("SELECT info_hash FROM downloads WHERE id = $1").bind(download).fetch_one(&st.db).await?;
    loop {
        if let Ok(s) = st.torrents.status(&hash).await
            && s.files.iter().enumerate().any(|(i, f)| i != file && f.active)
        {
            anyhow::bail!("из неё уже смотрят другую серию");
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

/// Просит сервис качать эти файлы. Забытую им раздачу заводит снова.
async fn touch(st: &AppState, hash: &str, files: &[usize]) -> AppResult<()> {
    match st.torrents.watch(hash, files).await {
        Err(AppError::NotFound) => {
            let source: Vec<u8> =
                sqlx::query_scalar("SELECT source FROM downloads WHERE info_hash = $1").bind(hash).fetch_one(&st.db).await?;
            st.torrents.add(&source, vec![]).await?;
            st.torrents.watch(hash, files).await
        }
        r => r,
    }
}

/// Файлы раздач без загрузок не открыть: каталог их прячет, а включённый снова модуль — возвращает.
pub async fn shown(db: &sqlx::PgPool, on: bool) -> sqlx::Result<()> {
    sqlx::query("UPDATE files SET missing = NOT $1 WHERE torrent_id IS NOT NULL AND missing = $1").bind(on).execute(db).await?;
    Ok(())
}

/// Готовит файл раздачи к просмотру. None — это обычный файл.
pub async fn open(st: &AppState, file: Uuid) -> AppResult<Option<Open>> {
    let Some((hash, download, video)): Option<(String, Uuid, i32)> =
        sqlx::query_as("SELECT d.info_hash, d.id, f.torrent_index FROM files f JOIN downloads d ON d.id = f.torrent_id WHERE f.id = $1")
            .bind(file)
            .fetch_optional(&st.db)
            .await?
    else {
        return Ok(None);
    };
    let parts: Vec<(Uuid, i32, bool)> = sqlx::query_as(
        "SELECT s.id, s.torrent_index, s.probed FROM files s JOIN files f ON f.id = $1
         WHERE s.id = f.id OR s.torrent_id = $2 AND s.kind <> 'video' AND s.state = 'matched' AND s.title_id = f.title_id
             AND (NOT EXISTS (SELECT 1 FROM file_episodes WHERE file_id = f.id)
                  OR EXISTS (SELECT 1 FROM file_episodes a JOIN file_episodes b USING (episode_id) WHERE a.file_id = f.id AND b.file_id = s.id))",
    )
    .bind(file)
    .bind(download)
    .fetch_all(&st.db)
    .await?;
    let files: Vec<usize> = parts.iter().map(|p| p.1 as usize).collect();
    touch(st, &hash, &files).await?;
    let unknown: Vec<Uuid> = parts.iter().filter(|p| !p.2).map(|p| p.0).collect();
    let fresh = !unknown.is_empty();
    if fresh {
        let read = join_all(unknown.iter().map(|id| async move {
            let mut reading = read(st, *id);
            let done = tokio::time::timeout(PATIENCE, reading.get()).await.map(|r| r.map(|_| ()));
            // Начатое не бросаем: человек сейчас попросит снова
            if done.is_err() {
                reading.leave();
            }
            (*id, done)
        }))
        .await;
        // Без внешней озвучки смотреть можно, без самого видео — нет
        if let Some((_, r)) = read.into_iter().find(|(id, r)| *id == file && !matches!(r, Ok(Ok(())))) {
            let s = st.torrents.status(&hash).await?;
            return Err(match r {
                _ if s.error.is_some() => AppError::Unavailable(format!("раздача остановилась: {}", s.error.unwrap_or_default())),
                Ok(Err(e)) => {
                    tracing::warn!(%file, error = e, "cannot read a torrent file");
                    AppError::Unavailable("не получилось прочитать этот файл раздачи".into())
                }
                _ => {
                    let f = s.files.get(video as usize).copied().unwrap_or_default();
                    tracing::info!(%file, peers = s.peers, down_bps = s.down_bps, done = f.done, "a torrent is slow to start");
                    let message = if s.peers == 0 {
                        "никто из участников раздачи пока не ответил"
                    } else {
                        "раздача отвечает слишком медленно"
                    };
                    AppError::Slow {
                        message: message.into(),
                        details: json!({"peers": s.peers, "downBps": s.down_bps, "doneBytes": f.done}),
                    }
                }
            });
        }
    }
    let status = st.torrents.status(&hash).await?;
    let video = video as usize;
    Ok(Some(Open { hash, files, video, fresh, partial: status.files.get(video).is_none_or(|f| !f.complete) }))
}

/// Видео серии или фильма в этой раздаче, прочитано оно или ещё нет.
pub async fn file_of(st: &AppState, download: Uuid, title: Uuid, episode: Option<Uuid>) -> AppResult<Option<Uuid>> {
    Ok(sqlx::query_scalar(
        "SELECT f.id FROM files f WHERE f.torrent_id = $1 AND f.title_id = $2 AND f.kind = 'video' AND f.state = 'matched' AND NOT f.missing AND f.probe_error IS NULL
             AND ($3::uuid IS NULL OR EXISTS (SELECT 1 FROM file_episodes fe WHERE fe.file_id = f.id AND fe.episode_id = $3)) ORDER BY f.size_bytes DESC LIMIT 1",
    )
    .bind(download)
    .bind(title)
    .bind(episode)
    .fetch_optional(&st.db)
    .await?)
}

/// У серии ещё не прочитан ни один файл — читает первый из раздачи, чтобы было из чего выбирать.
pub async fn open_any(st: &AppState, title: Uuid, episode: Option<Uuid>) -> AppResult<bool> {
    let first: Option<Uuid> = sqlx::query_scalar(
        "SELECT f.id FROM files f WHERE f.title_id = $1 AND f.kind = 'video' AND f.state = 'matched' AND f.torrent_id IS NOT NULL AND NOT f.probed
             AND ($2::uuid IS NULL OR EXISTS (SELECT 1 FROM file_episodes fe WHERE fe.file_id = f.id AND fe.episode_id = $2)) ORDER BY f.added_at DESC LIMIT 1",
    )
    .bind(title)
    .bind(episode)
    .fetch_optional(&st.db)
    .await?;
    match first {
        Some(id) => Ok(open(st, id).await?.is_some()),
        None => Ok(false),
    }
}

/// Как идёт раздача, из которой серию или фильм сейчас открывают: сеанса просмотра ещё нет.
pub async fn progress(st: &AppState, title: Uuid, episode: Option<Uuid>) -> AppResult<Value> {
    let files: Vec<(String, i32, i64)> = sqlx::query_as(
        "SELECT d.info_hash, f.torrent_index, f.size_bytes FROM files f JOIN downloads d ON d.id = f.torrent_id
         WHERE f.title_id = $1 AND f.kind = 'video' AND f.state = 'matched'
             AND ($2::uuid IS NULL OR EXISTS (SELECT 1 FROM file_episodes fe WHERE fe.file_id = f.id AND fe.episode_id = $2))
         ORDER BY f.added_at DESC LIMIT 5",
    )
    .bind(title)
    .bind(episode)
    .fetch_all(&st.db)
    .await?;
    let mut best = None;
    for (hash, index, size) in files {
        let now = st.torrents.status(&hash).await?;
        let f = now.files.get(index as usize).copied().unwrap_or_default();
        if best.is_none() || f.active {
            best = Some(status(&now, index as usize, size));
        }
        if f.active {
            break;
        }
    }
    best.ok_or(AppError::NotFound)
}
/// Строка для плеера: как идёт файл раздачи.
pub fn status(s: &dalycinema_torrents::engine::Status, file: usize, size: i64) -> Value {
    let f = s.files.get(file).copied().unwrap_or_default();
    json!({"peers": s.peers, "downBps": s.down_bps, "doneBytes": f.done, "sizeBytes": size, "complete": f.complete})
}

/// Пока идёт просмотр, раздача качается; ближе к концу серии начинается следующая.
pub async fn keep_alive(st: &AppState) {
    if let Ok(s) = st.settings().await {
        let _ = st.torrents.set_limits(&s).await;
    }
    for s in st.sessions.live() {
        let Some(t) = &s.torrent else { continue };
        if let Err(e) = touch(st, &t.hash, &t.files).await {
            tracing::warn!(error = %e, "cannot keep a torrent alive");
            continue;
        }
        if s.partial.load(Ordering::Relaxed) {
            let (st, s) = (st.clone(), s.clone());
            tokio::spawn(async move { super::frames::fill(&st, s).await });
        }
        if s.partial.load(Ordering::Relaxed)
            && let Ok(status) = st.torrents.status(&t.hash).await
            && status.files.get(t.video).is_some_and(|f| f.complete)
        {
            s.partial.store(false, Ordering::Relaxed);
            let bare: Result<Option<String>, _> = sqlx::query_scalar("SELECT path FROM files WHERE id = $1 AND analyzed_at IS NULL")
                .bind(s.file_id)
                .fetch_optional(&st.db)
                .await;
            if let Ok(Some(path)) = bare {
                let _ = queue_prepare(&st.db, s.file_id, super::file_name(&path)).await;
            }
        }
        if s.position_ms.load(Ordering::Relaxed) * 10 > s.plan.duration_ms * 7
            && let Ok(Some(next)) = next(st, s.file_id).await
        {
            let st = st.clone();
            tokio::spawn(async move {
                if let Err(e) = open(&st, next).await {
                    tracing::info!(error = %e, "the next episode is not ready yet");
                }
            });
        }
    }
}
async fn next(st: &AppState, file: Uuid) -> sqlx::Result<Option<Uuid>> {
    sqlx::query_scalar(
        "SELECT n.id FROM files f JOIN file_episodes fe ON fe.file_id = f.id JOIN episodes e ON e.id = fe.episode_id
         JOIN episodes ne ON ne.title_id = e.title_id AND (ne.season, ne.number) > (e.season, e.number) AND ne.season > 0
         JOIN file_episodes nf ON nf.episode_id = ne.id JOIN files n ON n.id = nf.file_id AND n.kind = 'video' AND n.torrent_id = f.torrent_id AND n.id <> f.id
         WHERE f.id = $1 ORDER BY ne.season, ne.number LIMIT 1",
    )
    .bind(file)
    .fetch_optional(&st.db)
    .await
}

/// Медиатека, куда ляжет скачанное: по виду тайтла, иначе по именам файлов.
pub async fn library_for(st: &AppState, title: Option<Uuid>, files: &[dalycinema_torrents::engine::FileInfo]) -> AppResult<Uuid> {
    let known: Option<String> = match title {
        Some(t) => {
            sqlx::query_scalar(
                "SELECT CASE WHEN kind = 'movie' THEN 'movies' WHEN anime THEN 'anime' ELSE 'series' END FROM titles WHERE id = $1",
            )
            .bind(t)
            .fetch_optional(&st.db)
            .await?
        }
        None => None,
    };
    let kind = known.unwrap_or_else(|| {
        let numbered = |f: &&dalycinema_torrents::engine::FileInfo| {
            file_kind(&f.path) == FileKind::Video && !dalycinema_naming::parse(&f.path, Hint::Series).episodes.is_empty()
        };
        if files.iter().any(|f| numbered(&f)) { "series" } else { "movies" }.into()
    });
    sqlx::query_scalar(
        "SELECT id FROM libraries WHERE enabled ORDER BY kind = $1 DESC, (kind = 'movies') = ($1 = 'movies') DESC, name LIMIT 1",
    )
    .bind(kind)
    .fetch_optional(&st.db)
    .await?
    .ok_or_else(|| crate::error::bad("сначала добавьте медиатеку в настройках"))
}
