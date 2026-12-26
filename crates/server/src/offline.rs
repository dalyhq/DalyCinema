//! Копии для просмотра без сети: приложение качает один файл MP4 и хранит его у себя.
//!
//! Исходник, который устройство играет само, отдаётся как есть. Остальное готовит очередь задач: перепаковка идёт сразу,
//! перекодирование уступает зрителям — пока кому-то нужен кодировщик, оно стоит.

use std::{
    collections::HashSet,
    path::PathBuf,
    process::Stdio,
    time::{Duration, Instant},
};

use anyhow::{Context, bail};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::types::Json as Db;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use uuid::Uuid;

use crate::{
    AppState,
    auth::User,
    crypto::sha256,
    error::{AppError, AppResult},
    jobs::{self, Job, New},
    library::free_space,
    media::{
        decide::{self, Caps, Decision, How},
        play::{Plan, VideoPlan},
        whole,
    },
    routes::{
        playback::{Ask as Want, decide_plan},
        tracks::{self, Set, Version},
    },
};

pub const KIND: &str = "offline";
/// Столько копия ждёт, пока её заберут
const KEEP: &str = "3 days";
/// Место, которое копии не занимают никогда
const RESERVE: u64 = 5 << 30;
/// ffmpeg молчит дольше — завис
const SILENCE: Duration = Duration::from_secs(300);

/// Из чего готовить копию.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Ask {
    pub caps: Caps,
    pub quality: String,
    pub audio: Option<Uuid>,
    pub burn: Option<i32>,
}

pub fn dir(st: &AppState) -> PathBuf {
    st.config.data_dir.join("offline")
}
pub fn path(st: &AppState, key: &str) -> PathBuf {
    dir(st).join(format!("{key}.mp4"))
}

/// Версии, из которых копию можно сделать сейчас: раздача сперва должна докачаться.
pub async fn versions(st: &AppState, u: &User, title: Uuid, episode: Option<Uuid>) -> AppResult<Set> {
    let mut set = tracks::load(&st.db, u, title, episode).await?;
    // Файл раздачи может быть ещё не прочитан: версией он тогда не считается
    let any: bool = !set.versions.is_empty()
        || sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM files f WHERE f.title_id = $1 AND f.torrent_id IS NOT NULL AND NOT f.missing
                AND ($2::uuid IS NULL OR EXISTS (SELECT 1 FROM file_episodes WHERE file_id = f.id AND episode_id = $2)))",
        )
        .bind(title)
        .bind(episode)
        .fetch_one(&st.db)
        .await?;
    set.versions.retain(|v| !v.streaming);
    match (set.versions.is_empty(), any) {
        (false, _) => Ok(set),
        (true, true) => Err(AppError::Conflict {
            code: "offline_torrent",
            message: "этого видео на сервере ещё нет целиком: скачать его себе можно, когда оно там докачается".into(),
        }),
        (true, false) => Err(AppError::Missing("этого видео на сервере нет")),
    }
}

pub async fn recipe(st: &AppState, u: &User, v: &Version, ask: &Ask) -> AppResult<(Decision, Plan)> {
    let limits = u.limits();
    let want = Want { quality: &ask.quality, audio: ask.audio, burn: ask.burn, bitrate: None, limits: &limits, whole: true };
    let (decision, mut plan) = decide_plan(st, v, &ask.caps, want).await?;
    plan.selected_audio = ask.audio;
    Ok((decision, plan))
}

/// Имя файла — отпечаток всего, что влияет на результат. None — годится сам исходник.
pub fn key(v: &Version, decision: &Decision, plan: &Plan) -> Option<String> {
    if decision.video == How::Direct {
        return None;
    }
    let audio = plan.audio.iter().find(|a| Some(a.track_id) == plan.selected_audio);
    let hash = sha256(format!("{} {} {:?} {audio:?}", v.id, v.size_bytes, plan.video));
    Some(hash[..16].iter().map(|b| format!("{b:02x}")).collect())
}

/// Сколько займёт копия, примерно.
pub fn estimate(v: &Version, plan: &Plan) -> i64 {
    let bytes = |bps: i64| bps * v.duration_ms / 8000;
    match &plan.video {
        VideoPlan::Copy { .. } => {
            let extra = v.audio.iter().filter(|a| !a.external && Some(a.id) != plan.selected_audio).filter_map(|a| a.bitrate).sum();
            (v.size_bytes - bytes(extra)).max(v.size_bytes / 2)
        }
        VideoPlan::Transcode { kbps, .. } => {
            // Оригинал меньшего битрейта больше не станет
            let video = (i64::from(*kbps) * 1000).min(v.bitrate.unwrap_or(i64::MAX));
            bytes(video + 192_000)
        }
    }
}

/// Качества, которые есть смысл предлагать, и сколько каждое займёт. Место под оригинал, 720p и так далее — от большего к меньшему.
pub async fn choices(st: &AppState, u: &User, v: &Version, ask: &Ask) -> AppResult<Vec<(&'static str, i32, i64)>> {
    let mut out = Vec::new();
    for q in decide::qualities(v.quality) {
        // Предел человека проверит само решение: «оригинал» выше предела — это уже он, ужатый
        let step = decide::quality_height(q).unwrap_or(v.quality).min(ask.caps.max_height.unwrap_or(i32::MAX));
        match recipe(st, u, v, &Ask { quality: q.into(), ..ask.clone() }).await {
            Ok((_, plan)) => out.push((q, step, estimate(v, &plan))),
            // Перекодирование человеку закрыто: остаётся то, что можно отдать без него
            Err(AppError::Conflict { .. }) => {}
            Err(e) => return Err(e),
        }
    }
    out.dedup_by_key(|x| x.1);
    Ok(out)
}

pub async fn queue(st: &AppState, key: &str, label: String, heavy: bool) -> sqlx::Result<()> {
    // Человек ждёт: раньше подготовки новых файлов, но после того, без чего их не видно в каталоге
    jobs::enqueue(&st.db, New { kind: KIND, key: key.into(), label, priority: 6, payload: json!({"heavy": heavy}) }).await
}

/// Копию больше никто не ждёт: файл и задача ни к чему.
pub async fn forget(st: &AppState, key: &str) -> AppResult<()> {
    let wanted: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM offline WHERE key = $1)").bind(key).fetch_one(&st.db).await?;
    if !wanted {
        // Идущая задача заметит это сама
        sqlx::query("DELETE FROM jobs WHERE kind = $1 AND key = $2 AND state <> 'running'").bind(KIND).bind(key).execute(&st.db).await?;
        let _ = tokio::fs::remove_file(path(st, key)).await;
    }
    Ok(())
}

/// Убирает копии, за которыми не пришли, и файлы, о которых никто не помнит.
pub async fn clean(st: &AppState) -> anyhow::Result<()> {
    sqlx::query("DELETE FROM offline WHERE used_at < now() - $1::interval").bind(KEEP).execute(&st.db).await?;
    let known: HashSet<String> =
        sqlx::query_scalar("SELECT DISTINCT key FROM offline WHERE key IS NOT NULL").fetch_all(&st.db).await?.into_iter().collect();
    let mut files = tokio::fs::read_dir(dir(st)).await?;
    while let Some(f) = files.next_entry().await? {
        let name = f.file_name();
        if name.to_str().and_then(|n| n.split('.').next()).is_none_or(|k| !known.contains(k)) {
            let _ = tokio::fs::remove_file(f.path()).await;
        }
    }
    sqlx::query("DELETE FROM jobs j WHERE kind = $1 AND state <> 'running' AND NOT EXISTS (SELECT 1 FROM offline o WHERE o.key = j.key)")
        .bind(KIND)
        .execute(&st.db)
        .await?;
    Ok(())
}

// ─── Подготовка ───

async fn done(st: &AppState, key: &str, bytes: u64) -> sqlx::Result<()> {
    sqlx::query("UPDATE offline SET ready = true, size_bytes = $2, used_at = now() WHERE key = $1")
        .bind(key)
        .bind(i64::try_from(bytes).unwrap_or(i64::MAX))
        .execute(&st.db)
        .await?;
    Ok(())
}

pub async fn make(st: &AppState, job: &Job) -> anyhow::Result<()> {
    type Row = (Uuid, Uuid, Option<Uuid>, Uuid, Db<Ask>);
    let row: Option<Row> = sqlx::query_as(
        "SELECT s.user_id, o.title_id, o.episode_id, o.file_id, o.ask FROM offline o JOIN sessions s ON s.id = o.session_id WHERE o.key = $1 LIMIT 1",
    )
    .bind(&job.key)
    .fetch_optional(&st.db)
    .await?;
    let Some((user, title, episode, file, Db(ask))) = row else { return Ok(()) };
    let to = path(st, &job.key);
    if let Ok(m) = tokio::fs::metadata(&to).await {
        return Ok(done(st, &job.key, m.len()).await?);
    }
    let u = User::load(&st.db, &[user]).await?.pop().context("the person is gone")?;
    let set = tracks::load(&st.db, &u, title, episode).await?;
    let version = set.version(file)?;
    let (decision, plan) = recipe(st, &u, version, &ask).await?;
    let need = u64::try_from(estimate(version, &plan)).unwrap_or(0);
    if free_space(vec![dir(st)]).await?.is_some_and(|f| f < need + RESERVE) {
        bail!("на сервере не хватает места для копии");
    }
    let tmp = to.with_extension("tmp");
    let made = run(st, job, &plan, decision.video == How::Transcode, &tmp).await;
    if !matches!(made, Ok(true)) {
        let _ = tokio::fs::remove_file(&tmp).await;
        return made.map(|_| ());
    }
    tokio::fs::rename(&tmp, &to).await?;
    done(st, &job.key, tokio::fs::metadata(&to).await?.len()).await?;
    // Пока готовили, просьбу могли отменить
    Ok(forget(st, &job.key).await?)
}

/// `false` — копия больше никому не нужна.
async fn run(st: &AppState, job: &Job, plan: &Plan, heavy: bool, to: &std::path::Path) -> anyhow::Result<bool> {
    let mut cmd = whole::make(plan, to).await?;
    tracing::debug!(command = ?cmd.as_std(), "ffmpeg");
    let mut child = cmd.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().context("cannot start ffmpeg")?;
    let process = Process(child.id());
    process.nice();
    let mut lines = BufReader::new(child.stdout.take().context("no stdout")?).lines();
    let mut err = child.stderr.take().context("no stderr")?;
    let log = tokio::spawn(async move {
        let mut text = Vec::new();
        let _ = err.read_to_end(&mut text).await;
        text
    });
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    let (mut held, mut heard, mut at, mut shown, mut n) = (false, Instant::now(), 0_i64, 0_i64, 0_u32);
    loop {
        tokio::select! {
            line = lines.next_line() => match line? {
                None => break,
                Some(l) => {
                    heard = Instant::now();
                    if let Some(us) = l.strip_prefix("out_time_us=").and_then(|v| v.parse::<i64>().ok()) {
                        at = us / 1000;
                    }
                }
            },
            _ = tick.tick() => {
                // Смотрят с перекодированием — кодировщик нужен зрителю
                let busy = heavy && st.sessions.transcodes() > 0;
                if busy != held {
                    process.hold(busy);
                    held = busy;
                    tracing::info!(key = job.key, held, "offline copy");
                }
                if held {
                    heard = Instant::now();
                }
                if heard.elapsed() > SILENCE {
                    bail!("ffmpeg is silent for too long");
                }
                if at != shown && plan.duration_ms > 0 {
                    shown = at;
                    jobs::progress(&st.db, job.id, (at as f32 / plan.duration_ms as f32).clamp(0.0, 1.0)).await;
                }
                n += 1;
                if n.is_multiple_of(3) {
                    let wanted: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM offline WHERE key = $1)").bind(&job.key).fetch_one(&st.db).await?;
                    if !wanted {
                        let _ = child.kill().await;
                        return Ok(false);
                    }
                }
            }
        }
    }
    let status = child.wait().await?;
    if !status.success() {
        let text = log.await.unwrap_or_default();
        let text = String::from_utf8_lossy(&text);
        bail!("{status}: {}", text.lines().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join(" | "));
    }
    Ok(true)
}

/// Свой ffmpeg: уступает процессор и встаёт по просьбе.
struct Process(Option<u32>);
impl Process {
    #[cfg(unix)]
    fn pid(&self) -> Option<rustix::process::Pid> {
        self.0.and_then(|p| rustix::process::Pid::from_raw(p.cast_signed()))
    }
    #[cfg(unix)]
    fn nice(&self) {
        let _ = rustix::process::setpriority_process(self.pid(), 15);
    }
    #[cfg(unix)]
    fn hold(&self, on: bool) {
        use rustix::process::{Signal, kill_process};
        if let Some(pid) = self.pid() {
            let _ = kill_process(pid, if on { Signal::STOP } else { Signal::CONT });
        }
    }
    #[cfg(not(unix))]
    fn nice(&self) {}
    #[cfg(not(unix))]
    fn hold(&self, _: bool) {}
}

#[cfg(test)]
mod tests {
    use crate::{auth::User, limits::Limits};

    #[test]
    fn copies_are_for_those_who_watch_freely() {
        let of = |l: Limits, age: Option<i32>, roles: &[&str]| {
            User { roles: roles.iter().map(ToString::to_string).collect(), max_age: age, own_limits: l, ..User::default() }.can_offline()
        };
        let free = Limits::default;
        assert!(of(free(), None, &["viewer"]));
        assert!(!of(free(), Some(12), &["viewer"]), "детский профиль");
        assert!(!of(Limits { streams: Some(1), ..free() }, None, &["viewer"]));
        assert!(!of(Limits { height: Some(1080), ..free() }, None, &["viewer"]));
        assert!(of(Limits { offline: Some(true), streams: Some(1), ..free() }, Some(12), &["viewer"]), "открыл администратор");
        assert!(!of(Limits { offline: Some(false), ..free() }, None, &["viewer", "downloader"]), "закрыл администратор");
        assert!(of(Limits { offline: Some(false), ..free() }, Some(0), &["admin"]), "на администраторов пределы не действуют");
        assert!(of(Limits { download: true, streams: Some(1), ..free() }, None, &["viewer"]), "кому открыты файлы, тому и копии");
    }
}
