//! Кадры для перемотки, пока листов ещё нет: раздача качается или очередь до файла не дошла.
//!
//! Навели на полосу — кадр берётся из самого файла. Нужного куска раздачи ещё нет — движок скачает его первым,
//! и перемотка в это место тоже станет быстрее. Скачанные части нарезаются заранее, не дожидаясь вопроса.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use anyhow::{Context, ensure};
use serde_json::{Value, json};
use tokio::{fs, sync::Semaphore};
use uuid::Uuid;

use crate::{
    AppState,
    error::{AppError, AppResult},
    media::{
        dovi,
        play::{Plan, Session},
        probe::{command, input, run},
    },
};

/// Столько ждём кадр из места, которое ещё не скачано.
const PATIENCE: Duration = Duration::from_secs(12);
/// Столько кадров нарезается за один запуск ffmpeg.
const RUN: i64 = 12;
/// Быстрое движение по полосе спрашивает десятки кадров: старшие вопросы уже никому не нужны.
const FRESH: u64 = 4;

/// Нарезка одна на весь сервер: просмотр важнее.
static CUTTING: Semaphore = Semaphore::const_new(1);
static BUSY: LazyLock<Mutex<HashSet<Uuid>>> = LazyLock::new(Mutex::default);

/// Очередь вопросов одного сеанса.
pub struct Asked {
    seats: Semaphore,
    last: AtomicU64,
}
impl Default for Asked {
    fn default() -> Self {
        Self { seats: Semaphore::new(2), last: AtomicU64::new(0) }
    }
}

/// Размер кадра и шаг: одинаковые у листов и у отдельных кадров.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spec {
    pub width: i32,
    pub height: i32,
    pub interval_ms: i64,
    pub duration_ms: i64,
}
impl Spec {
    pub fn new(trick: (i64, i32), duration_ms: i64, w: i32, h: i32) -> Option<Self> {
        if duration_ms <= 20_000 || w <= 0 || h <= 0 {
            return None;
        }
        let width = trick.1 / 2 * 2;
        // У коротких роликов обычный шаг оставил бы пару картинок на весь таймлайн
        let interval_ms = if duration_ms < 600_000 { trick.0.min(5000) } else { trick.0 };
        Some(Self { width, height: (h * width / w).max(2) / 2 * 2, interval_ms, duration_ms })
    }
    pub fn count(&self) -> i64 {
        self.duration_ms / self.interval_ms + 1
    }
    pub fn board(&self, columns: i32, rows: i32) -> Value {
        json!({"width": self.width, "height": self.height, "columns": columns, "rows": rows, "intervalMs": self.interval_ms, "count": self.count()})
    }
}

pub async fn spec(st: &AppState, file: Uuid) -> anyhow::Result<Option<Spec>> {
    let found: Option<(Option<i64>, Option<i32>, Option<i32>)> = sqlx::query_as(
        "SELECT f.duration_ms::bigint, t.width, t.height FROM files f JOIN tracks t ON t.file_id = f.id AND t.kind = 'video' WHERE f.id = $1 ORDER BY t.idx LIMIT 1",
    )
    .bind(file)
    .fetch_optional(&st.db)
    .await?;
    let t = st.settings().await?.trickplay;
    Ok(found.and_then(|(d, w, h)| Spec::new((t.interval_ms, t.width), d?, w?, h?)))
}

pub fn dir(st: &AppState, file: Uuid) -> PathBuf {
    st.config.data_dir.join("boards").join(file.to_string())
}
fn place(st: &AppState, file: Uuid, n: i64) -> PathBuf {
    dir(st, file).join("live").join(format!("{n}.jpg"))
}

/// Кадр номер `n`: готовый, вырезанный из листа или снятый с файла.
pub async fn one(st: &AppState, s: &Session, n: i64) -> AppResult<PathBuf> {
    let to = place(st, s.file_id, n);
    if fs::try_exists(&to).await.unwrap_or(false) {
        return Ok(to);
    }
    let spec = spec(st, s.file_id).await?.filter(|x| (0..x.count()).contains(&n)).ok_or(AppError::NotFound)?;
    let late = || AppError::Unavailable("этот кадр ещё не скачан".into());
    let turn = s.asked.last.fetch_add(1, Ordering::Relaxed) + 1;
    let _seat = s.asked.seats.acquire().await.map_err(|_| late())?;
    if s.asked.last.load(Ordering::Relaxed) - turn > FRESH {
        return Err(late());
    }
    fs::create_dir_all(to.parent().unwrap_or(&to)).await.map_err(anyhow::Error::from)?;
    if !from_sheet(st, s.file_id, spec, n, &to).await.unwrap_or(false) {
        shoot(&s.plan, spec, n, &to).await.map_err(|e| {
            tracing::debug!(n, error = format!("{e:#}"), "no preview frame");
            late()
        })?;
    }
    Ok(to)
}

/// Листы появились посреди просмотра: плеер о них не знает и просит кадры по одному.
async fn from_sheet(st: &AppState, file: Uuid, spec: Spec, n: i64, to: &Path) -> anyhow::Result<bool> {
    let board: Option<Value> = sqlx::query_scalar("SELECT storyboard FROM files WHERE id = $1").bind(file).fetch_one(&st.db).await?;
    let Some(b) = board else { return Ok(false) };
    let get = |k: &str| b[k].as_i64().unwrap_or(0);
    let (columns, per) = (get("columns"), get("columns") * get("rows"));
    if per == 0 || get("intervalMs") != spec.interval_ms || get("width") != i64::from(spec.width) || get("height") != i64::from(spec.height)
    {
        return Ok(false);
    }
    let sheet = fs::read(dir(st, file).join(format!("{}.jpg", n / per))).await?;
    let (x, y) = ((n % per % columns) as u32 * spec.width as u32, (n % per / columns) as u32 * spec.height as u32);
    let (w, h) = (spec.width as u32, spec.height as u32);
    let data = tokio::task::spawn_blocking(move || -> anyhow::Result<Vec<u8>> {
        let image = image::load_from_memory(&sheet)?;
        ensure!(x + w <= image.width() && y + h <= image.height(), "the sheet is too small");
        let mut out = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 85).encode_image(&image.crop_imm(x, y, w, h))?;
        Ok(out)
    })
    .await??;
    settle(to, &data).await?;
    Ok(true)
}

/// Два одинаковых вопроса не должны увидеть файл, записанный наполовину.
async fn settle(to: &Path, data: &[u8]) -> anyhow::Result<()> {
    let tmp = to.with_extension(format!("{}.part", Uuid::new_v4().simple()));
    fs::write(&tmp, data).await?;
    fs::rename(&tmp, to).await?;
    Ok(())
}

fn sec(ms: i64) -> String {
    format!("{:.3}", ms as f64 / 1000.0)
}

/// Ближайший ключевой кадр перед нужным местом: читается один короткий кусок файла.
async fn shoot(plan: &Plan, spec: Spec, n: i64, to: &Path) -> anyhow::Result<()> {
    let at = (n * spec.interval_ms).min(spec.duration_ms - 1000).max(0);
    let mut c = command("ffmpeg");
    c.args(["-v", "error", "-skip_frame", "nokey", "-threads", "1", "-noaccurate_seek", "-ss", &sec(at)]).arg("-i").arg(input(&plan.path));
    let colors = dovi::still(&mut c, &plan.path, at, plan.hdr.as_deref())?;
    let filter = format!("scale={}:{},{colors}format=yuvj420p", spec.width, spec.height);
    dovi::picture(&mut c, &filter);
    c.args(["-an", "-sn", "-frames:v", "1"]);
    c.args(["-q:v", "5", "-f", "mjpeg", "-"]);
    let data = run(c, PATIENCE).await?;
    ensure!(!data.is_empty(), "no frame here");
    settle(to, &data).await
}

/// Нарезает впрок то, что раздача уже скачала, начиная с места, где смотрят.
pub async fn fill(st: &AppState, s: Arc<Session>) {
    let Some(t) = &s.torrent else { return };
    if !BUSY.lock().unwrap_or_else(|e| e.into_inner()).insert(s.file_id) {
        return;
    }
    if let Err(e) = cut_ready(st, &s, &t.hash, t.video).await {
        tracing::debug!(error = format!("{e:#}"), "cannot cut preview frames");
    }
    BUSY.lock().unwrap_or_else(|e| e.into_inner()).remove(&s.file_id);
}

async fn cut_ready(st: &AppState, s: &Session, hash: &str, video: usize) -> anyhow::Result<()> {
    if !st.settings().await?.storyboards_enabled {
        return Ok(());
    }
    let Some(spec) = spec(st, s.file_id).await? else { return Ok(()) };
    let have = st.torrents.have(hash, video).await?;
    let here = s.position_ms.load(Ordering::Relaxed) / (RUN * spec.interval_ms);
    for run_no in order(spec.count(), here) {
        let (from, to) = (run_no * RUN, ((run_no + 1) * RUN).min(spec.count()));
        if !covered(&have.ranges, have.size, spec, from, to) {
            continue;
        }
        let mut missing = false;
        for n in from..to {
            missing |= !fs::try_exists(place(st, s.file_id, n)).await.unwrap_or(false);
        }
        if missing {
            let _one = CUTTING.acquire().await?;
            // Одна неудача не повод бросать остальное: оглавление в таком файле могло указать не туда
            if let Err(e) = cut(st, s, spec, from, to).await {
                tracing::debug!(from, error = format!("{e:#}"), "preview frames are not ready");
            }
        }
    }
    Ok(())
}

/// Куски по порядку: от места просмотра до конца, потом начало.
fn order(count: i64, here: i64) -> impl Iterator<Item = i64> {
    let runs = (count + RUN - 1) / RUN;
    let here = here.clamp(0, (runs - 1).max(0));
    (here..runs).chain(0..here)
}

/// Скачана ли эта часть. Битрейт гуляет, поэтому места берётся с запасом.
fn covered(ranges: &[(u64, u64)], size: u64, spec: Spec, from: i64, to: i64) -> bool {
    let at = |ms: i64| ms as f64 / spec.duration_ms as f64;
    let a = (at(from * spec.interval_ms) - 0.04).max(0.0) * size as f64;
    let b = (at(to * spec.interval_ms) + 0.04).min(1.0) * size as f64;
    ranges.iter().any(|(x, y)| *x as f64 <= a && b <= *y as f64)
}

async fn cut(st: &AppState, s: &Session, spec: Spec, from: i64, to: i64) -> anyhow::Result<()> {
    let tmp = dir(st, s.file_id).join(format!("cut-{}", Uuid::new_v4().simple()));
    fs::create_dir_all(&tmp).await?;
    let result = async {
        let mut c = command("ffmpeg");
        c.args(["-v", "error", "-y", "-skip_frame", "nokey", "-threads", "2", "-ss", &sec(from * spec.interval_ms)]);
        c.args(["-t", &sec((to - from) * spec.interval_ms)]).arg("-i").arg(input(&s.plan.path));
        let colors = dovi::still(&mut c, &s.plan.path, from * spec.interval_ms, s.plan.hdr.as_deref())?;
        let filter =
            format!("fps=1000/{}:start_time=0:round=up,scale={}:{},{colors}format=yuvj420p", spec.interval_ms, spec.width, spec.height);
        dovi::picture(&mut c, &filter);
        c.args(["-an", "-sn", "-q:v", "5", "-start_number", &from.to_string()]).arg(tmp.join("%d.jpg"));
        run(c, Duration::from_secs(60)).await.context("preview frames")?;
        fs::create_dir_all(dir(st, s.file_id).join("live")).await?;
        for n in from..to {
            let ready = tmp.join(format!("{n}.jpg"));
            if fs::try_exists(&ready).await? {
                fs::rename(ready, place(st, s.file_id, n)).await?;
            }
        }
        Ok(())
    }
    .await;
    let _ = fs::remove_dir_all(&tmp).await;
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn film() -> Spec {
        Spec::new((10_000, 320), 7_200_000, 1920, 804).unwrap()
    }

    #[test]
    fn size_and_step() {
        assert_eq!(film(), Spec { width: 320, height: 134, interval_ms: 10_000, duration_ms: 7_200_000 });
        assert_eq!(film().count(), 721);
        assert_eq!(Spec::new((10_000, 320), 300_000, 1280, 720).unwrap().interval_ms, 5000);
        assert!(Spec::new((10_000, 320), 15_000, 1280, 720).is_none());
        assert!(Spec::new((10_000, 320), 300_000, 0, 0).is_none());
    }

    #[test]
    fn starts_where_people_watch() {
        assert_eq!(order(40, 2).collect::<Vec<_>>(), [2, 3, 0, 1]);
        assert_eq!(order(40, 90).collect::<Vec<_>>(), [3, 0, 1, 2]);
        assert_eq!(order(1, 0).collect::<Vec<_>>(), [0]);
    }

    #[test]
    fn only_downloaded_parts() {
        let half = [(0, 500), (900, 1000)];
        assert!(covered(&half, 1000, film(), 0, 30));
        assert!(covered(&half, 1000, film(), 300, 330));
        assert!(!covered(&half, 1000, film(), 330, 360), "запас заходит на нескачанное");
        assert!(!covered(&half, 1000, film(), 600, 630));
        assert!(covered(&[(0, 1000)], 1000, film(), 690, 721));
    }
}
