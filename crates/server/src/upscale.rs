//! Готовый 4K: администратор просит — сервер заранее дорисовывает аниме или мультфильм вдвое, и новая версия ложится рядом
//! с исходной. Её играет любое устройство; главный путь — улучшение на самом устройстве — сюда не заходит.
//!
//! Работа идёт кусками по полминуты: остановленный сервер продолжает с того же места. Каждый кусок делает отдельный процесс
//! (`dalycinema upscale`, крейт `dalycinema-upscale`): он уступает процессор всем и стоит, пока кто-то смотрит.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        LazyLock, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use anyhow::{Context, bail, ensure};
use chrono::{DateTime, Utc};
use dalycinema_upscale::work::Task;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgPool, types::Json as Db};
use tokio::{
    fs,
    io::{AsyncBufReadExt, AsyncReadExt, BufReader},
};
use uuid::Uuid;

use crate::{
    AppState,
    auth::merge,
    jobs::{self, Job, New},
    library::{
        self, disk, frames, free_space, options,
        scan::{self, put_tracks, studio_dict},
    },
    media::{
        decide,
        probe::{self, command, input},
    },
    torrents::is_torrent,
};

pub const KIND: &str = "upscale";
pub const NETS: [&str; 4] = ["fine", "fine-clean", "max", "max-clean"];
/// Пометка внутри файла: по ней он узнаётся и там, где о нём забыла база
pub const TAG: &str = "DALYCINEMA_UPSCALE";
/// Чем кончается имя готового файла
const MARK: &str = " [Upscaled].mkv";
/// Крупнее не делаем и из такого не делаем
const LARGE: i32 = 1440;
const MOST: (i32, i32) = (3840, 2160);
const CHUNK_MS: i64 = 30_000;
/// На 4K из рисованного видео «fast» от «medium» глазом не отличить, а ждать меньше
const PRESET: &str = "fast";
const CRF: u32 = 20;
/// Место, которое не занимаем никогда
pub const RESERVE: u64 = 5 << 30;
/// Ни одного кадра за столько — процесс завис
const SILENCE: Duration = Duration::from_secs(600);

/// Работа стоит: кому-то нужен процессор
static HELD: AtomicBool = AtomicBool::new(false);
pub fn held() -> bool {
    HELD.load(Ordering::Relaxed)
}

/// Этот процесс и всё, что он запустит, работают, когда процессор больше никому не нужен.
pub fn quietly() {
    #[cfg(unix)]
    let _ = rustix::process::setpriority_process(None, 15);
}

// ─── Что можно улучшить ───

/// Тайтл целиком, его сезон или одна серия.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Scope {
    pub title_id: Uuid,
    pub season: Option<i32>,
    pub episode_id: Option<Uuid>,
}

#[derive(Clone, Debug, Default, sqlx::FromRow)]
pub struct Video {
    pub id: Uuid,
    pub path: String,
    pub size_bytes: i64,
    pub duration_ms: i64,
    pub bitrate: i64,
    /// Эту версию сделали мы
    pub made: bool,
    pub queued: bool,
    pub width: i32,
    pub height: i32,
    pub fps: f32,
    pub hdr: Option<String>,
    pub episodes: Vec<Uuid>,
    pub season: Option<i32>,
    pub number: Option<i32>,
}
impl Video {
    fn quality(&self) -> i32 {
        decide::step(decide::frame(self.width, self.height))
    }
    /// Почему из этого файла 4K не сделать.
    fn unfit(&self) -> Option<&'static str> {
        if is_torrent(Path::new(&self.path)) {
            Some("видео ещё не скачано целиком")
        } else if self.hdr.is_some() {
            Some("HDR не улучшаем: сети учились на обычной картинке")
        } else if self.quality() >= LARGE {
            Some("картинка и так крупная")
        } else if self.width < 2 || self.height < 2 || self.duration_ms <= 0 {
            Some("файл не прочитан")
        } else {
            None
        }
    }
    /// Кадров, примерно.
    fn frames(&self) -> f64 {
        self.duration_ms as f64 / 1000.0 * f64::from(if self.fps > 1.0 { self.fps } else { 24.0 })
    }
    /// Миллионов точек во всех кадрах.
    fn mpx(&self) -> f64 {
        self.frames() * f64::from(self.width) * f64::from(self.height) / 1e6
    }
}

/// Размер готового кадра: вдвое, но не крупнее 4K.
fn target(w: i32, h: i32) -> (i32, i32) {
    let (tw, th) = (w * 2, h * 2);
    let k = (f64::from(MOST.0) / f64::from(tw)).min(f64::from(MOST.1) / f64::from(th));
    if k >= 1.0 {
        return (tw, th);
    }
    let even = |v: i32| ((f64::from(v) * k / 2.0).round() as i32 * 2).max(2);
    (even(tw), even(th))
}

pub async fn videos(db: &PgPool, s: &Scope) -> sqlx::Result<Vec<Video>> {
    sqlx::query_as(
        "SELECT f.id, f.path, f.size_bytes, coalesce(f.duration_ms, 0) AS duration_ms, coalesce(f.bitrate, 0) AS bitrate, f.upscaled IS NOT NULL AS made,
                EXISTS (SELECT 1 FROM jobs j WHERE j.kind = 'upscale' AND j.key = f.id::text AND j.state <> 'failed') AS queued,
                coalesce(v.width, 0) AS width, coalesce(v.height, 0) AS height, coalesce(v.fps, 0) AS fps, v.hdr, x.episodes, x.season, x.number
         FROM files f
         LEFT JOIN LATERAL (SELECT width, height, fps, hdr FROM tracks WHERE file_id = f.id AND kind = 'video' ORDER BY idx LIMIT 1) v ON true
         CROSS JOIN LATERAL (SELECT coalesce(array_agg(e.id ORDER BY e.id), '{}') AS episodes, min(e.season) AS season, min(e.number) AS number, coalesce(bool_or(e.season = $2), false) AS here
            FROM file_episodes fe JOIN episodes e ON e.id = fe.episode_id WHERE fe.file_id = f.id) x
         WHERE f.title_id = $1 AND f.kind = 'video' AND f.state = 'matched' AND NOT f.missing AND f.probe_error IS NULL
            AND ($2::int IS NULL OR x.here) AND ($3::uuid IS NULL OR $3 = ANY(x.episodes))
         ORDER BY x.season, x.number, f.path",
    )
    .bind(s.title_id)
    .bind(s.season)
    .bind(s.episode_id)
    .fetch_all(db)
    .await
}

/// Видео, разложенные по тому, что с ними делать.
#[derive(Debug, Default)]
pub struct Sorted {
    pub todo: Vec<Video>,
    pub queued: Vec<Video>,
    pub ready: Vec<Video>,
    /// Почему делать нечего
    pub reason: Option<&'static str>,
}
/// Из версий одной серии берётся лучшая: улучшать 480p, когда рядом лежит 1080p, незачем.
pub fn sort(all: Vec<Video>) -> Sorted {
    let mut out = Sorted::default();
    let mut groups: Vec<Vec<Video>> = Vec::new();
    for v in all {
        match groups.iter_mut().find(|g| g[0].episodes == v.episodes) {
            Some(g) => g.push(v),
            None => groups.push(vec![v]),
        }
    }
    let mut why = None;
    for g in groups {
        let (made, own): (Vec<Video>, Vec<Video>) = g.into_iter().partition(|v| v.made);
        if !made.is_empty() {
            out.ready.extend(made);
            continue;
        }
        if let Some(q) = own.iter().find(|v| v.queued) {
            out.queued.push(q.clone());
            continue;
        }
        let Some(best) = own.into_iter().max_by_key(|v| (v.quality(), v.bitrate)) else { continue };
        match best.unfit() {
            Some(w) => why = why.or(Some(w)),
            None => out.todo.push(best),
        }
    }
    if out.todo.is_empty() && out.queued.is_empty() && out.ready.is_empty() {
        out.reason = why.or(Some("этого видео на сервере нет"));
    }
    out
}

pub async fn queue(db: &PgPool, title: &str, v: &Video, net: &str) -> sqlx::Result<()> {
    let label = match (v.season, v.number) {
        (Some(s), Some(n)) => format!("Готовим 4K: {title}, S{s}E{n}"),
        _ => format!("Готовим 4K: {title}"),
    };
    jobs::enqueue(db, New { kind: KIND, key: v.id.to_string(), label, priority: 0, payload: json!({"net": net, "path": v.path}) }).await
}

#[derive(Debug, Deserialize)]
struct Ask {
    net: String,
    path: String,
}

/// Убирает работы вместе со сделанными кусками. Идущая заметит это сама. Отдаёт, сколько убрали.
pub async fn cancel(st: &AppState, files: &[Uuid]) -> anyhow::Result<usize> {
    let keys: Vec<String> = files.iter().map(Uuid::to_string).collect();
    let gone: Vec<(String, Db<Ask>, String)> =
        sqlx::query_as("DELETE FROM jobs WHERE kind = 'upscale' AND key = ANY($1) RETURNING key, payload, state")
            .bind(keys)
            .fetch_all(&st.db)
            .await?;
    for (key, Db(ask), state) in &gone {
        if state != "running"
            && let Ok(id) = key.parse()
        {
            let _ = fs::remove_dir_all(room(&ask.path, id)).await;
        }
    }
    Ok(gone.len())
}

/// Улучшенные версии этого файла.
pub async fn made_of(db: &PgPool, file: Uuid) -> sqlx::Result<Vec<(Uuid, String)>> {
    sqlx::query_as("SELECT id, path FROM files WHERE made_from = $1").bind(file).fetch_all(db).await
}

/// Удаляет готовые версии с диска и из каталога.
pub async fn erase(st: &AppState, files: &[(Uuid, String)]) -> anyhow::Result<()> {
    for (id, path) in files {
        let library: Uuid = sqlx::query_scalar("SELECT library_id FROM files WHERE id = $1").bind(id).fetch_one(&st.db).await?;
        disk::erase(st, path, &options::folders(&st.db, library).await?).await?;
    }
    st.taste.reset();
    Ok(())
}

/// После потери базы файл снова находит свою исходную версию: они лежат рядом и отличаются только концом имени.
pub async fn relink(db: &PgPool, library: Uuid) -> sqlx::Result<()> {
    sqlx::query(
        "UPDATE files u SET made_from = o.id FROM files o
         WHERE u.library_id = $1 AND o.library_id = $1 AND u.upscaled IS NOT NULL AND u.made_from IS NULL AND o.upscaled IS NULL AND o.kind = 'video'
            AND regexp_replace(o.path, '\\.[^./]+$', '') || $2 = u.path",
    )
    .bind(library)
    .bind(MARK)
    .execute(db)
    .await?;
    Ok(())
}
/// Как версия называется в плеере.
pub fn label(width: i32, height: i32) -> String {
    format!("{}p · улучшено", decide::step(decide::frame(width, height)))
}
/// Пометка внутри файла → то, что лежит в базе.
pub fn from_tag(tag: &str) -> Option<Value> {
    let (net, from) = tag.split_once(' ')?;
    Some(json!({"net": net, "from": from.parse::<i32>().ok()?}))
}

// ─── Оценка ───

/// На миллион точек исходной картинки.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pace {
    pub ms: f64,
    pub bytes: f64,
}
static PACE: LazyLock<Mutex<HashMap<String, Pace>>> = LazyLock::new(Mutex::default);

fn learn(net: &str, p: Pace) {
    PACE.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(net.into(), p);
}
/// Как быстро этот сервер работал в последний раз.
async fn known(db: &PgPool, net: &str) -> sqlx::Result<Option<Pace>> {
    if let Some(p) = PACE.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(net) {
        return Ok(Some(*p));
    }
    let row: (Option<f64>, Option<f64>) = sqlx::query_as(
        "SELECT sum((u->>'ms')::float8) / nullif(sum((u->>'mpx')::float8), 0), sum((u->>'bytes')::float8) / nullif(sum((u->>'mpx')::float8), 0)
         FROM (SELECT upscaled AS u FROM files WHERE upscaled->>'net' = $1 AND upscaled ? 'mpx' ORDER BY added_at DESC LIMIT 5) x",
    )
    .bind(net)
    .fetch_one(db)
    .await?;
    Ok(row.0.zip(row.1).map(|(ms, bytes)| Pace { ms, bytes }))
}
/// Не мерили и сейчас не время: место считаем по обычному битрейту рисованного 4K, около 16 Мбит/с.
const USUAL_BYTES: f64 = 40_000.0;

/// Сколько уйдёт времени (если уже понятно) и места.
pub fn estimate(videos: &[Video], pace: Option<Pace>) -> (Option<i64>, i64) {
    let mpx: f64 = videos.iter().map(Video::mpx).sum();
    // Озвучки и субтитры переезжают как есть; сколько в исходном занимало само видео, неизвестно — берём с запасом
    let rest: f64 = videos.iter().map(|v| v.size_bytes as f64 * 0.2).sum();
    (pace.map(|p| (p.ms * mpx) as i64), (pace.map_or(USUAL_BYTES, |p| p.bytes) * mpx + rest) as i64)
}

/// Одна проба за раз
static TRIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Скорость сервера с этой сетью. Ещё не работал — пробует себя на двух секундах из середины видео.
pub async fn pace(st: &AppState, net: &str, v: &Video) -> anyhow::Result<Option<Pace>> {
    if let Some(p) = known(&st.db, net).await? {
        return Ok(Some(p));
    }
    let _one = TRIAL.lock().await;
    if let Some(p) = known(&st.db, net).await? {
        return Ok(Some(p));
    }
    // На занятом сервере проба соврёт, а зрителю помешает
    let working: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM jobs WHERE kind = 'upscale' AND state = 'running')").fetch_one(&st.db).await?;
    if working || busy(st).await? {
        return Ok(None);
    }
    let dir = st.config.data_dir.join("tmp").join(Uuid::new_v4().to_string());
    fs::create_dir_all(&dir).await?;
    let made = async {
        let mut t = task(Path::new(&v.path), v, net).await?;
        t.from = Some(start(Path::new(&v.path)).await? + v.duration_ms / 2);
        t.most = Some(if net.starts_with("max") { 24 } else { 48 });
        t.out = text(&dir.join("trial.mkv"))?;
        let began = Instant::now();
        let mut child = Child::start(&t)?;
        let done = tokio::time::timeout(Duration::from_secs(180), child.wait(|_| ())).await.context("the trial takes too long")??;
        let mpx = done.0 as f64 * f64::from(v.width) * f64::from(v.height) / 1e6;
        ensure!(mpx > 0.0, "no frames");
        Ok(Pace { ms: began.elapsed().as_millis() as f64 / mpx, bytes: fs::metadata(&t.out).await?.len() as f64 / mpx })
    }
    .await;
    let _ = fs::remove_dir_all(&dir).await;
    made.inspect(|p| learn(net, *p)).map(Some)
}

/// Процессор нужен другим: кто-то смотрит или для кого-то готовится копия.
async fn busy(st: &AppState) -> sqlx::Result<bool> {
    if !st.sessions.live().is_empty() {
        return Ok(true);
    }
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM jobs WHERE kind = 'offline' AND state = 'running' AND payload->>'heavy' = 'true')")
        .fetch_one(&st.db)
        .await
}

// ─── Работа ───

/// Скрытая папка рядом с исходным файлом: обход медиатеки в такие не заглядывает, а готовое переносится мгновенно.
fn room(path: &str, id: Uuid) -> PathBuf {
    Path::new(path).with_file_name(format!(".dalycinema-4k-{id}"))
}
fn text(p: &Path) -> anyhow::Result<String> {
    Ok(p.to_str().context("the path is not UTF-8")?.to_string())
}
async fn start(path: &Path) -> anyhow::Result<i64> {
    let mut c = command("ffprobe");
    c.args(["-v", "error", "-show_entries", "format=start_time", "-of", "csv=p=0"]).arg(input(path));
    let out = probe::run(c, Duration::from_secs(60)).await?;
    Ok(String::from_utf8_lossy(&out).trim().parse::<f64>().map_or(0, |s| (s * 1000.0).round() as i64))
}

/// Просьба к сети без границ куска: что за картинка и какой ей быть.
async fn task(path: &Path, v: &Video, net: &str) -> anyhow::Result<Task> {
    let mut c = command("ffprobe");
    c.args(["-v", "error", "-select_streams", "V:0", "-show_streams", "-of", "json"]).arg(input(path));
    let raw: Value = serde_json::from_slice(&probe::run(c, Duration::from_secs(60)).await?)?;
    picture(&raw["streams"][0], v, net)
}
fn picture(s: &Value, v: &Video, net: &str) -> anyhow::Result<Task> {
    let word = |k: &str| s[k].as_str().filter(|x| !["unknown", "reserved", "unspecified", "N/A"].contains(x)).map(str::to_string);
    let pix = s["pix_fmt"].as_str().unwrap_or("");
    ensure!(
        word("color_space").as_deref() != Some("gbr") && !pix.contains("rgb") && !pix.starts_with("gbr"),
        "картинка не в YUV: такую не улучшаем"
    );
    // Матрицу SD-видео без пометки плееры угадывают по размеру кадра. Кадр вырос — догадка стала бы другой
    let matrix = word("color_space").unwrap_or_else(|| if v.height <= 576 { "smpte170m" } else { "bt709" }.into());
    let big = target(v.width, v.height);
    Ok(Task {
        source: v.path.clone(),
        net: net.into(),
        width: v.width.try_into()?,
        height: v.height.try_into()?,
        fit: (big != (v.width * 2, v.height * 2)).then_some((big.0.unsigned_abs() as usize, big.1.unsigned_abs() as usize)),
        fps: f64::from(v.fps),
        full_range: word("color_range").as_deref() == Some("pc") || pix.starts_with("yuvj"),
        centred: word("chroma_location").as_deref() == Some("center"),
        interlaced: word("field_order").is_some_and(|f| f != "progressive"),
        colour: [word("color_primaries"), word("color_transfer"), Some(matrix)],
        pixel_shape: word("sample_aspect_ratio").filter(|r| r != "0:1"),
        preset: PRESET.into(),
        crf: CRF,
        ..Task::default()
    })
}

/// Готовый кусок: номер, время первого кадра и сколько их. Всё это — в имени файла.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Piece {
    n: i64,
    first: i64,
    frames: usize,
}
impl Piece {
    fn name(&self) -> String {
        format!("{}_{}_{}.mkv", self.n, self.first, self.frames)
    }
    fn parse(name: &str) -> Option<Self> {
        let mut p = name.strip_suffix(".mkv")?.splitn(3, '_');
        Some(Self { n: p.next()?.parse().ok()?, first: p.next()?.parse().ok()?, frames: p.next()?.parse().ok()? })
    }
}

/// Процесс куска вместе с его ffmpeg.
#[derive(Clone, Copy)]
struct Group(Option<u32>);
impl Group {
    #[cfg(unix)]
    fn signal(self, s: rustix::process::Signal) {
        if let Some(pid) = self.0.and_then(|p| rustix::process::Pid::from_raw(p.cast_signed())) {
            let _ = rustix::process::kill_process_group(pid, s);
        }
    }
    fn hold(self, on: bool) {
        #[cfg(unix)]
        self.signal(if on { rustix::process::Signal::STOP } else { rustix::process::Signal::CONT });
        #[cfg(not(unix))]
        let _ = on;
    }
}

/// Один кусок в своём процессе. Бросили — процесс и его ffmpeg не остаются работать впустую.
struct Child {
    child: tokio::process::Child,
    group: Group,
}
impl Child {
    fn start(t: &Task) -> anyhow::Result<Self> {
        let mut c = command(std::env::current_exe()?.to_str().context("the path is not UTF-8")?);
        c.arg("upscale").arg(serde_json::to_string(t)?).stdout(Stdio::piped()).stderr(Stdio::piped());
        // Секреты сервера чужим программам ни к чему
        c.env_clear().envs(["PATH", "HOME", "TMPDIR", "SYSTEMROOT", "TEMP"].into_iter().filter_map(|k| Some((k, std::env::var_os(k)?))));
        #[cfg(unix)]
        c.process_group(0);
        let child = c.spawn().context("cannot start itself")?;
        Ok(Self { group: Group(child.id()), child })
    }
    /// Ждёт конца; `heard` слышит число готовых кадров. Отдаёт кадры и время первого.
    async fn wait(&mut self, mut heard: impl FnMut(usize)) -> anyhow::Result<(usize, Option<i64>)> {
        let mut lines = BufReader::new(self.child.stdout.take().context("no stdout")?).lines();
        let mut done = None;
        while let Some(l) = lines.next_line().await? {
            if let Some(n) = l.strip_prefix("frame ").and_then(|n| n.parse().ok()) {
                heard(n);
            } else if let Some(d) = l.strip_prefix("done ") {
                let mut d = d.split(' ');
                done = Some((d.next().and_then(|n| n.parse().ok()).unwrap_or(0), d.next().and_then(|n| n.parse().ok())));
            }
        }
        let mut said = String::new();
        if let Some(mut e) = self.child.stderr.take() {
            let _ = e.read_to_string(&mut said).await;
        }
        let status = self.child.wait().await?;
        ensure!(status.success(), "{status}: {}", said.trim());
        done.context("the piece is not finished")
    }
}
impl Drop for Child {
    fn drop(&mut self) {
        // Вышел сам — его номер уже мог достаться другому
        #[cfg(unix)]
        if self.child.id().is_some() {
            self.group.signal(rustix::process::Signal::KILL);
        }
    }
}

/// Работу отменили: задачи больше нет.
async fn wanted(st: &AppState, job: &Job) -> sqlx::Result<bool> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM jobs WHERE id = $1)").bind(job.id).fetch_one(&st.db).await
}

type Row = (String, i64, DateTime<Utc>, Option<Uuid>);

pub async fn make(st: &AppState, job: &Job) -> anyhow::Result<()> {
    let id: Uuid = job.key.parse().context("bad job key")?;
    let ask: Ask = serde_json::from_value(job.payload.clone())?;
    ensure!(NETS.contains(&ask.net.as_str()), "no such net");
    let row: Option<Row> = sqlx::query_as("SELECT path, size_bytes, mtime, title_id FROM files WHERE id = $1 AND NOT missing")
        .bind(id)
        .fetch_optional(&st.db)
        .await?;
    // Файла больше нет, или он переехал: старым кускам там делать нечего
    if row.as_ref().is_none_or(|r| r.0 != ask.path) {
        let _ = fs::remove_dir_all(room(&ask.path, id)).await;
    }
    let Some((path, size, mtime, Some(title))) = row else { return Ok(()) };
    let all = videos(&st.db, &Scope { title_id: title, season: None, episode_id: None }).await?;
    let Some(v) = all.iter().find(|v| v.id == id).cloned() else { return Ok(()) };
    // Пока ждали очереди, версия уже появилась
    if all.iter().any(|x| x.made && x.episodes == v.episodes) {
        return Ok(());
    }
    if let Some(why) = v.unfit() {
        bail!("{why}");
    }
    let source = PathBuf::from(&path);
    let dir = room(&path, id);
    if let Err(e) = fs::create_dir(&dir).await
        && e.kind() != std::io::ErrorKind::AlreadyExists
    {
        bail!("в папку с видео нельзя записать: {}: {e}", source.parent().unwrap_or(&source).display());
    }
    // Куски от другого файла, другой сети или прежних правил не годятся
    let plan = json!({"size": size, "mtime": mtime, "net": ask.net, "chunk": CHUNK_MS, "preset": PRESET, "crf": CRF});
    let note = dir.join("plan.json");
    if fs::read(&note).await.ok().and_then(|p| serde_json::from_slice::<Value>(&p).ok()).as_ref() != Some(&plan) {
        fs::remove_dir_all(&dir).await?;
        fs::create_dir(&dir).await?;
        fs::write(&note, plan.to_string()).await?;
    }
    let need = estimate(std::slice::from_ref(&v), known(&st.db, &ask.net).await?).1;
    // Готовое собирается из кусков: какое-то время на диске лежит и то и другое
    if free_space(vec![dir.clone()]).await?.is_some_and(|f| f < 2 * need.unsigned_abs() + RESERVE) {
        bail!("на диске не хватает места для готового 4K");
    }
    let base = task(&source, &v, &ask.net).await?;
    let made = work(st, job, &v, &base, &dir).await;
    HELD.store(false, Ordering::Relaxed);
    let Some((pieces, spent)) = made? else {
        let _ = fs::remove_dir_all(&dir).await;
        return Ok(());
    };
    let tmp = dir.join("whole.mkv");
    let from = v.quality();
    join(&dir, &pieces, &source, &tmp, &format!("{} {from}", ask.net)).await?;
    if !wanted(st, job).await? {
        let _ = fs::remove_dir_all(&dir).await;
        return Ok(());
    }
    let frames: usize = pieces.iter().map(|p| p.frames).sum();
    // Считанное до перезапуска по времени не известно: в расчёт идёт то, что сделано сейчас
    let mut about = json!({"net": ask.net, "from": from, "frames": frames});
    if spent.mpx > 0.0 {
        merge(&mut about, json!({"ms": spent.ms, "mpx": spent.mpx, "bytes": spent.bytes}));
    }
    let made = settle(st, &v, &tmp, &about).await?;
    let _ = fs::remove_dir_all(&dir).await;
    library::queue_prepare(&st.db, made.0, library::file_name(&made.1)).await?;
    st.taste.reset();
    Ok(())
}

/// Сколько сделано за этот запуск — без остановок.
#[derive(Clone, Copy, Debug, Default)]
struct Spent {
    ms: f64,
    mpx: f64,
    bytes: f64,
}
impl Spent {
    fn pace(&self) -> Option<Pace> {
        (self.mpx > 0.0).then(|| Pace { ms: self.ms / self.mpx, bytes: self.bytes / self.mpx })
    }
}

/// Все куски по порядку. None — работу отменили.
async fn work(st: &AppState, job: &Job, v: &Video, base: &Task, dir: &Path) -> anyhow::Result<Option<(Vec<Piece>, Spent)>> {
    let mut have: HashMap<i64, Piece> = HashMap::new();
    let mut read = fs::read_dir(dir).await?;
    while let Some(e) = read.next_entry().await? {
        if let Some(p) = e.file_name().to_str().and_then(Piece::parse) {
            have.insert(p.n, p);
        }
    }
    let began = start(Path::new(&v.path)).await?;
    let count = ((v.duration_ms + CHUNK_MS - 1) / CHUNK_MS).max(1);
    let total = v.frames().max(1.0);
    let (mut pieces, mut spent) = (Vec::new(), Spent::default());
    for n in 0..count {
        let ready: usize = pieces.iter().map(|p: &Piece| p.frames).sum();
        if let Some(p) = have.remove(&n) {
            pieces.push(p);
            continue;
        }
        let part = dir.join("part");
        let task = Task {
            from: (n > 0).then_some(began + n * CHUNK_MS),
            to: (n + 1 < count).then_some(began + (n + 1) * CHUNK_MS),
            out: text(&part)?,
            ..base.clone()
        };
        let Some((frames, first, ms)) = piece(st, job, &task, ready, total).await? else { return Ok(None) };
        let p = Piece { n, first: first.unwrap_or(0), frames };
        let to = dir.join(p.name());
        if frames > 0 {
            fs::rename(&part, &to).await?;
            spent.ms += ms;
            spent.mpx += frames as f64 * f64::from(v.width) * f64::from(v.height) / 1e6;
            spent.bytes += fs::metadata(&to).await?.len() as f64;
            if let Some(p) = spent.pace() {
                learn(&base.net, p);
            }
        } else {
            // Дыра в видео — тоже ответ: второй раз искать в ней кадры незачем
            fs::write(&to, b"").await?;
        }
        pieces.push(p);
        // Дело двигается: прежние неудачи и перезапуски сервера больше не в счёт
        sqlx::query("UPDATE jobs SET attempts = 1 WHERE id = $1").bind(job.id).execute(&st.db).await?;
    }
    ensure!(pieces.iter().any(|p| p.frames > 0), "в видео нет ни одного кадра");
    Ok(Some((pieces, spent)))
}

/// Один кусок: кадры, время первого и сколько работали. None — отменили.
async fn piece(st: &AppState, job: &Job, t: &Task, ready: usize, total: f64) -> anyhow::Result<Option<(usize, Option<i64>, f64)>> {
    // Занято ещё до начала — и процесс не запускаем: он держал бы память
    while busy(st).await? {
        HELD.store(true, Ordering::Relaxed);
        if !wanted(st, job).await? {
            return Ok(None);
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
    HELD.store(false, Ordering::Relaxed);
    let mut child = Child::start(t)?;
    let group = child.group;
    let frames = std::sync::atomic::AtomicUsize::new(0);
    let wait = child.wait(|n| frames.store(n, Ordering::Relaxed));
    tokio::pin!(wait);
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    let (mut last, mut worked, mut quiet, mut shown) = (Instant::now(), 0.0, Duration::ZERO, 0);
    loop {
        tokio::select! {
            done = &mut wait => {
                worked += last.elapsed().as_secs_f64() * 1000.0;
                let (n, first) = done?;
                return Ok(Some((n, first, worked)));
            }
            _ = tick.tick() => {
                let passed = last.elapsed();
                last = Instant::now();
                let held = HELD.load(Ordering::Relaxed);
                if !held {
                    worked += passed.as_secs_f64() * 1000.0;
                    quiet += passed;
                }
                let now = busy(st).await?;
                if now != held {
                    group.hold(now);
                    HELD.store(now, Ordering::Relaxed);
                    tracing::info!(key = job.key, held = now, "upscaling");
                }
                let n = frames.load(Ordering::Relaxed);
                if n != shown {
                    (shown, quiet) = (n, Duration::ZERO);
                    jobs::progress(&st.db, job.id, ((ready + n) as f64 / total).min(1.0) as f32).await;
                }
                if quiet > SILENCE {
                    bail!("the net is silent for too long");
                }
                if !wanted(st, job).await? {
                    return Ok(None);
                }
            }
        }
    }
}

/// Куски подряд: у каждого своё время первого кадра, и расстояние до следующего — его длительность.
fn list(pieces: &[Piece]) -> String {
    let full: Vec<&Piece> = pieces.iter().filter(|p| p.frames > 0).collect();
    let mut out = String::from("ffconcat version 1.0\n");
    for (i, p) in full.iter().enumerate() {
        out += &format!("file '{}'\n", p.name());
        if let Some(next) = full.get(i + 1) {
            out += &format!("duration {:.3}\n", (next.first - p.first) as f64 / 1000.0);
        }
    }
    out
}

/// Новая картинка и всё остальное из исходного файла: озвучки, субтитры, шрифты, обложки, главы.
async fn join(dir: &Path, pieces: &[Piece], source: &Path, to: &Path, tag: &str) -> anyhow::Result<()> {
    let names = dir.join("list.txt");
    fs::write(&names, list(pieces)).await?;
    let first = pieces.iter().find(|p| p.frames > 0).map_or(0, |p| p.first);
    let mut c = command("ffprobe");
    c.args(["-v", "error", "-show_entries", "stream=index,codec_type,codec_name:stream_disposition=attached_pic", "-of", "json"])
        .arg(input(source));
    let raw: Value = serde_json::from_slice(&probe::run(c, Duration::from_secs(60)).await?)?;
    let mut c = command("ffmpeg");
    c.args(["-v", "error", "-y", "-copyts", "-itsoffset", &format!("{:.3}", first as f64 / 1000.0), "-f", "concat", "-safe", "0"]);
    c.arg("-i").arg(input(&names)).arg("-i").arg(input(source));
    c.args(["-c", "copy", "-map", "0:v:0"]);
    let mut subs = 0;
    for s in raw["streams"].as_array().into_iter().flatten() {
        let kind = s["codec_type"].as_str().unwrap_or("");
        let cover = kind == "video" && s["disposition"]["attached_pic"] == 1;
        if !cover && !["audio", "subtitle", "attachment"].contains(&kind) {
            continue;
        }
        c.args(["-map", &format!("1:{}", s["index"])]);
        if kind == "subtitle" {
            // Субтитры MP4 в Matroska не ложатся: переписываем их простым текстом
            if s["codec_name"] == "mov_text" {
                c.args([&format!("-c:s:{subs}"), "srt"]);
            }
            subs += 1;
        }
    }
    c.args([
        "-map_metadata",
        "1",
        "-map_chapters",
        "1",
        "-metadata",
        &format!("{TAG}={tag}"),
        "-max_interleave_delta",
        "0",
        "-f",
        "matroska",
    ])
    .arg(input(to));
    probe::run(c, Duration::from_secs(3 * 3600)).await.context("join")?;
    // Прежде чем класть рядом с настоящим — все ли кадры на месте
    let mut c = command("ffprobe");
    c.args(["-v", "error", "-select_streams", "v:0", "-count_packets", "-show_entries", "stream=nb_read_packets", "-of", "csv=p=0"])
        .arg(input(to));
    let got = probe::run(c, Duration::from_secs(3600)).await?;
    let got: usize = String::from_utf8_lossy(&got).trim().trim_end_matches(',').parse().unwrap_or(0);
    let want: usize = pieces.iter().map(|p| p.frames).sum();
    ensure!(got == want, "{got} frames instead of {want}");
    Ok(())
}

/// Ставит готовое рядом с исходным и заводит версию. Отдаёт её и путь.
async fn settle(st: &AppState, v: &Video, tmp: &Path, about: &Value) -> anyhow::Result<(Uuid, String)> {
    let source = Path::new(&v.path);
    let stem = source.file_stem().and_then(|s| s.to_str()).context("the path is not UTF-8")?;
    let to = source.with_file_name(format!("{stem}{MARK}"));
    let path = text(&to)?;
    ensure!(!fs::try_exists(&to).await?, "рядом уже лежит файл «{}»", library::file_name(&path));
    fs::set_permissions(tmp, fs::metadata(source).await?.permissions()).await?;
    fs::File::open(tmp).await?.sync_all().await?;
    let p = probe::probe(tmp).await?;
    if (p.duration_ms - v.duration_ms).abs() > 2000 {
        tracing::warn!(path, was = v.duration_ms, now = p.duration_ms, "the upscaled version is of another length");
    }
    let (size, mtime) = scan::stamp(&fs::metadata(tmp).await?);
    let (w, h) = target(v.width, v.height);
    let dict = studio_dict(&st.db).await?;
    let id = Uuid::now_v7();
    let mut tx = st.db.begin().await?;
    let guess: Value = sqlx::query_scalar(
        "INSERT INTO files (id, library_id, path, kind, size_bytes, mtime, state, manual, title_id, guess, label, container, duration_ms, start_ms, bitrate, chapters, chapter_images, made_from, upscaled)
         SELECT $2, library_id, $3, 'video', $4, $5, state, manual, title_id, guess, $6, $7, $8, $9, $10, $11, CASE WHEN jsonb_array_length(chapters) = jsonb_array_length($11) THEN chapter_images ELSE '{}' END, id, $12
         FROM files WHERE id = $1 RETURNING guess",
    )
    .bind(v.id).bind(id).bind(&path).bind(size).bind(mtime).bind(label(w, h)).bind(&p.container).bind(p.duration_ms).bind(p.start_ms).bind(p.bitrate).bind(Db(&p.chapters)).bind(about)
    .fetch_one(&mut *tx).await?;
    sqlx::query("INSERT INTO file_episodes (file_id, episode_id) SELECT $2, episode_id FROM file_episodes WHERE file_id = $1")
        .bind(v.id)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    put_tracks(st, &mut tx, id, "video", &path, &p.streams, &guess, &dict).await?;
    // Что о дорожках исходного уже знают — от языка до студии, — верно и здесь: порядок у них тот же
    sqlx::query(
        "WITH t AS (SELECT *, row_number() OVER (PARTITION BY file_id, kind ORDER BY idx) AS n FROM tracks WHERE file_id IN ($1, $2) AND NOT uploaded)
         UPDATE tracks x SET lang = a.lang, title = a.title, studio_id = a.studio_id, dub_type = a.dub_type, forced = a.forced, sdh = a.sdh, commentary = a.commentary, is_default = a.is_default
         FROM t a JOIN t b ON b.kind = a.kind AND b.n = a.n AND b.file_id = $2 WHERE a.file_id = $1 AND a.kind IN ('audio', 'subtitle') AND x.id = b.id",
    )
    .bind(v.id).bind(id).execute(&mut *tx).await?;
    // Кадры для перемотки у обеих версий одни
    let board: Option<Value> = sqlx::query_scalar("SELECT storyboard FROM files WHERE id = $1").bind(v.id).fetch_one(&mut *tx).await?;
    if let Some(board) = board
        && copy_dir(&frames::dir(st, v.id), &frames::dir(st, id)).await.is_ok()
    {
        sqlx::query("UPDATE files SET storyboard = $2 WHERE id = $1").bind(id).bind(board).execute(&mut *tx).await?;
    }
    // Файл и запись о нём появляются вместе: обход медиатеки не успеет принять его за новый
    fs::rename(tmp, &to).await?;
    if let Err(e) = tx.commit().await {
        let _ = fs::remove_file(&to).await;
        return Err(e.into());
    }
    Ok((id, path))
}
async fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    fs::create_dir_all(to).await?;
    let mut read = fs::read_dir(from).await?;
    while let Some(e) = read.next_entry().await? {
        if e.file_type().await?.is_file() {
            fs::copy(e.path(), to.join(e.file_name())).await?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn video(ep: u128, height: i32) -> Video {
        Video {
            id: Uuid::now_v7(),
            path: "/m/Станция Сайто/07.mkv".into(),
            size_bytes: 1 << 30,
            duration_ms: 1_440_000,
            width: height * 16 / 9,
            height,
            fps: 23.976,
            episodes: vec![Uuid::from_u128(ep)],
            ..Video::default()
        }
    }

    #[test]
    fn best_version_of_each_episode() {
        let s = sort(vec![
            video(1, 480),
            video(1, 1080),
            video(2, 720),
            Video { made: true, ..video(3, 2160) },
            video(3, 1080),
            Video { queued: true, ..video(4, 720) },
        ]);
        assert_eq!(s.todo.iter().map(|v| v.height).collect::<Vec<_>>(), [1080, 720]);
        assert_eq!((s.ready.len(), s.queued.len(), s.reason), (1, 1, None));
        assert_eq!(sort(vec![video(1, 1080), video(1, 2160)]).reason, Some("картинка и так крупная"), "4K уже есть настоящий");
        assert!(sort(vec![Video { hdr: Some("hdr10".into()), ..video(1, 1080) }]).reason.unwrap().contains("HDR"));
        assert!(sort(vec![]).reason.is_some());
    }

    #[test]
    fn grows_twice_but_not_beyond_4k() {
        assert_eq!(
            [(1280, 720), (1920, 1080), (1920, 804), (1440, 1080), (720, 576)].map(|(w, h)| target(w, h)),
            [(2560, 1440), (3840, 2160), (3840, 1608), (2880, 2160), (1440, 1152)]
        );
        assert_eq!([target(1936, 1088), target(2048, 1152)], [(3840, 2158), (3840, 2160)]);
    }

    #[test]
    fn picture_keeps_its_colour() {
        let sd = picture(
            &json!({"pix_fmt": "yuv420p", "color_range": "tv", "field_order": "progressive", "sample_aspect_ratio": "64:45"}),
            &video(1, 576),
            "fine",
        )
        .unwrap();
        assert_eq!(
            (sd.colour[2].as_deref(), sd.pixel_shape.as_deref(), sd.full_range, sd.interlaced),
            (Some("smpte170m"), Some("64:45"), false, false)
        );
        let hd = picture(&json!({"pix_fmt": "yuvj420p", "color_space": "bt709", "color_primaries": "unknown", "chroma_location": "center", "field_order": "tt"}), &video(1, 1080), "max").unwrap();
        assert_eq!(
            (hd.colour, hd.full_range, hd.centred, hd.interlaced, hd.fit),
            ([None, None, Some("bt709".into())], true, true, true, None)
        );
        assert!(picture(&json!({"pix_fmt": "gbrp", "color_space": "gbr"}), &video(1, 1080), "max").is_err());
    }

    #[test]
    fn pieces_say_what_they_are() {
        let p = Piece { n: 3, first: -40, frames: 719 };
        assert_eq!(Piece::parse(&p.name()), Some(p.clone()));
        assert_eq!(Piece::parse("whole.mkv"), None);
        let l =
            list(&[Piece { n: 0, first: 80, frames: 2 }, Piece { n: 1, first: 0, frames: 0 }, Piece { n: 2, first: 60_122, frames: 5 }]);
        assert_eq!(l, "ffconcat version 1.0\nfile '0_80_2.mkv'\nduration 60.042\nfile '2_60122_5.mkv'\n");
    }

    #[test]
    fn estimate_is_about_the_picture() {
        let v = [video(1, 1080), video(2, 1080)];
        let (ms, bytes) = estimate(&v, Some(Pace { ms: 60.0, bytes: 40_000.0 }));
        // Две серии по 24 минуты: около 143 тысяч мегапикселей
        assert!((8_500_000..8_700_000).contains(&ms.unwrap()), "{ms:?}");
        assert!((5_900_000_000..6_300_000_000).contains(&bytes), "{bytes}");
        assert_eq!(estimate(&v, None).0, None);
    }

    #[test]
    fn made_file_is_known_by_its_tag_and_name() {
        assert_eq!(from_tag("fine-clean 1080"), Some(json!({"net": "fine-clean", "from": 1080})));
        assert_eq!(from_tag("что-то"), None);
        let g = |p: &str| scan::guess(p, dalycinema_naming::Hint::Anime, dalycinema_naming::StudioDict::builtin()).unwrap();
        for name in [
            "Станция Сайто/Станция Сайто S01E07 [1080p]",
            "Станция Сайто/[Group] Станция Сайто - 07",
            "Последний вагон (2021)/Последний вагон (2021)",
        ] {
            let (was, now) = (g(&format!("{name}.mkv")), g(&format!("{name}{MARK}")));
            assert_eq!(
                ["title", "season", "episodes", "year"].map(|k| &was[k]),
                ["title", "season", "episodes", "year"].map(|k| &now[k]),
                "{name}"
            );
        }
    }
}
