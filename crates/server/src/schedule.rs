//! Регулярные дела сервера: что, как часто и чем кончилось в прошлый раз. Новое дело — строка в [`tasks`].

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};

use chrono::{DateTime, Utc};
use futures_util::{FutureExt, future::BoxFuture};
use serde::Serialize;
use tokio::{sync::Notify, task::JoinHandle};
use uuid::Uuid;

use crate::{
    AppState, backup,
    error::{AppError, AppResult},
    library, notices, offline,
    plugins::{self, ticks},
    say::Lang,
};

/// Первый запуск после старта: сервер сперва поднимается, а потом берётся за тяжёлое
const LATER: Duration = Duration::from_secs(120);

const TICKS: &str = "plugin-ticks";
const FOLLOW: &str = "follow";

pub struct Task {
    /// Под ним же название и пояснение в словарях: `schedule.task.<ключ>`
    pub key: &'static str,
    pub every: Duration,
    /// Делать и при каждом запуске сервера
    pub at_start: bool,
    /// `true` — попросил человек
    run: fn(AppState, bool) -> BoxFuture<'static, anyhow::Result<()>>,
}

/// Название (`name`) или пояснение (`note`) дела.
pub fn word(key: &str, what: &str, lang: Lang) -> &'static str {
    lang.look(&format!("schedule.task.{key}.{what}")).unwrap_or_default()
}

pub fn tasks(st: &AppState) -> Vec<Task> {
    let mut all = every(st.config.follow.every);
    // Следить без загрузок не за чем
    all.retain(|t| st.config.downloads || t.key != FOLLOW);
    all
}
fn every(follow: Duration) -> Vec<Task> {
    vec![
        Task { key: "scan", every: Duration::from_secs(6 * 3600), at_start: true, run: |st, _| async move { scan(&st).await }.boxed() },
        Task {
            key: FOLLOW,
            every: follow.min(Duration::from_secs(60)),
            at_start: true,
            run: |st, asked| async move { library::follow::round(&st, asked).await }.boxed(),
        },
        Task {
            key: "space",
            every: Duration::from_secs(600),
            at_start: true,
            run: |st, _| async move { notices::check_space(&st).await }.boxed(),
        },
        Task {
            key: "cleanup",
            every: Duration::from_secs(6 * 3600),
            at_start: true,
            run: |st, _| {
                async move {
                    library::cleanup::run(&st).await?;
                    offline::clean(&st).await?;
                    plugins::clean(&st).await
                }
                .boxed()
            },
        },
        Task {
            key: "backup",
            every: Duration::from_secs(24 * 3600),
            at_start: false,
            run: |st, _| async move { backup::make(&st).await }.boxed(),
        },
        Task {
            key: "plugin-updates",
            every: Duration::from_secs(3600),
            at_start: false,
            run: |st, _| async move { ticks::update(&st).await }.boxed(),
        },
        Task {
            key: library::universe::TASK,
            every: Duration::from_secs(6 * 3600),
            at_start: true,
            run: |st, _| async move { library::universe::run(&st).await }.boxed(),
        },
        Task {
            key: library::network::TASK,
            every: Duration::from_secs(24 * 3600),
            at_start: false,
            run: |st, asked| {
                async move { if asked { library::network::train(&st).await } else { library::network::night(&st).await } }.boxed()
            },
        },
        Task {
            key: library::anime::TASK,
            every: Duration::from_secs(6 * 3600),
            at_start: true,
            run: |st, _| async move { library::anime::round(&st).await }.boxed(),
        },
        Task {
            key: library::watching::TASK,
            every: Duration::from_secs(6 * 3600),
            at_start: true,
            run: |st, _| async move { library::watching::round(&st).await }.boxed(),
        },
        Task {
            key: library::premieres::TASK,
            every: Duration::from_secs(6 * 3600),
            at_start: true,
            run: |st, _| async move { library::premieres::run(&st).await }.boxed(),
        },
        // Дела самих плагинов: каждое видно в расписании своей строкой, а эта — нет
        Task {
            key: TICKS,
            every: Duration::from_secs(30),
            at_start: true,
            run: |st, _| async move { Ok(ticks::round(&st).await?) }.boxed(),
        },
    ]
}

async fn scan(st: &AppState) -> anyhow::Result<()> {
    let ids: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM libraries WHERE enabled").fetch_all(&st.db).await?;
    for id in ids {
        library::queue_scan(&st.db, id).await?;
    }
    Ok(())
}

#[derive(Clone, Default)]
struct Slot {
    running: bool,
    next: Option<DateTime<Utc>>,
    wake: Arc<Notify>,
}
#[derive(Default)]
pub struct Schedule(Mutex<HashMap<&'static str, Slot>>);
impl Schedule {
    fn slots(&self) -> MutexGuard<'_, HashMap<&'static str, Slot>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn running(&self, key: &str) -> bool {
        self.slots().get(key).is_some_and(|s| s.running)
    }
    /// Просит выполнить дело сейчас. Уже идущее второй раз не запускается.
    pub fn run(&self, key: &str) -> AppResult<()> {
        let mut slots = self.slots();
        let slot = slots.get_mut(key).ok_or(AppError::Missing("такого дела в расписании нет"))?;
        if !slot.running {
            // Отметка сразу: ответ на следующий запрос уже скажет «идёт»
            slot.running = true;
            slot.wake.notify_one();
        }
        Ok(())
    }
}

pub fn spawn(st: &AppState) -> Vec<JoinHandle<()>> {
    tasks(st).into_iter().map(|t| tokio::spawn(turn(st.clone(), t))).collect()
}

async fn turn(st: AppState, t: Task) {
    let wake = st.schedule.slots().entry(t.key).or_default().wake.clone();
    let last: Option<DateTime<Utc>> = sqlx::query_scalar("SELECT last_at FROM schedule WHERE key = $1")
        .bind(t.key)
        .fetch_optional(&st.db)
        .await
        .inspect_err(|e| tracing::error!(error = %e, task = t.key, "cannot read the schedule"))
        .ok()
        .flatten();
    let mut wait = match last {
        _ if t.key == library::network::TASK => library::network::until_night(),
        _ if t.at_start => Duration::ZERO,
        Some(at) => t.every.saturating_sub((Utc::now() - at).to_std().unwrap_or_default()).max(LATER),
        None => LATER,
    };
    loop {
        if let Some(s) = st.schedule.slots().get_mut(t.key) {
            s.next = chrono::Duration::from_std(wait).ok().map(|w| Utc::now() + w);
        }
        let asked = tokio::select! {
            () = tokio::time::sleep(wait) => false,
            () = wake.notified() => true,
        };
        if let Some(s) = st.schedule.slots().get_mut(t.key) {
            s.running = true;
        }
        let started = Instant::now();
        // Отдельной задачей: паника в деле не должна остановить расписание
        let done = tokio::spawn((t.run)(st.clone(), asked)).await.unwrap_or_else(|e| Err(anyhow::anyhow!("{e}")));
        if let Err(e) = &done {
            tracing::error!(task = t.key, error = format!("{e:#}"), "scheduled task failed");
        }
        let saved = sqlx::query(
            "INSERT INTO schedule (key, last_at, last_ms, last_error) VALUES ($1, now(), $2, $3) ON CONFLICT (key) DO UPDATE SET last_at = now(), last_ms = $2, last_error = $3",
        )
        .bind(t.key)
        .bind(started.elapsed().as_millis() as i64)
        .bind(done.err().map(|e| crate::logs::clean(&format!("{e:#}"))))
        .execute(&st.db);
        if let Err(e) = saved.await {
            tracing::error!(error = %e, task = t.key, "cannot save the schedule");
        }
        if let Some(s) = st.schedule.slots().get_mut(t.key) {
            s.running = false;
        }
        wait = if t.key == library::network::TASK { library::network::until_night() } else { t.every };
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    /// У дел плагинов — `plugin:<ключ плагина>:<ключ дела>`
    pub key: String,
    pub name: String,
    pub note: String,
    pub icon: Option<String>,
    pub plugin_id: Option<Uuid>,
    pub every_ms: u64,
    pub last_at: Option<DateTime<Utc>>,
    pub last_ms: Option<i64>,
    pub last_error: Option<String>,
    pub next_at: Option<DateTime<Utc>>,
    pub running: bool,
}
pub async fn list(st: &AppState, lang: Lang) -> sqlx::Result<Vec<Row>> {
    type Last = (String, DateTime<Utc>, i64, Option<String>);
    let done: Vec<Last> = sqlx::query_as("SELECT key, last_at, last_ms, last_error FROM schedule").fetch_all(&st.db).await?;
    let slots = st.schedule.slots().clone();
    let row = |t: Task| {
        let last = done.iter().find(|d| d.0 == t.key);
        let slot = slots.get(t.key);
        let running = slot.is_some_and(|s| s.running);
        Row {
            key: t.key.into(),
            name: word(t.key, "name", lang).into(),
            note: word(t.key, "note", lang).into(),
            icon: None,
            plugin_id: None,
            every_ms: t.every.as_millis() as u64,
            last_at: last.map(|l| l.1),
            last_ms: last.map(|l| l.2),
            last_error: last.and_then(|l| l.3.clone()),
            next_at: slot.and_then(|s| s.next).filter(|_| !running),
            running,
        }
    };
    let own = tasks(st).into_iter().filter(|t| t.key != TICKS).map(row);
    Ok(own.chain(ticks::list(st, lang).await?).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_task_has_words() {
        for t in every(Duration::ZERO) {
            assert!(!word(t.key, "name", Lang::RU).is_empty(), "{}", t.key);
            // Эту строку в расписании не показывают
            assert!(t.key == TICKS || !word(t.key, "note", Lang::RU).is_empty(), "{}", t.key);
        }
    }
}
