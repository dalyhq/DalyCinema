//! Очередь фоновых задач в Postgres. Одна задача на пару (вид, ключ): повторная просьба не плодит копий.

use std::time::Duration;

use serde_json::Value;
use sqlx::PgPool;
use tokio::task::JoinHandle;
use uuid::Uuid;

use crate::{AppState, library, upscale};

const WORKERS: usize = 3;
const MAX_ATTEMPTS: i32 = 3;

#[derive(Clone, Debug, sqlx::FromRow)]
pub struct Job {
    pub id: Uuid,
    pub kind: String,
    pub key: String,
    pub payload: Value,
    pub attempts: i32,
}

pub struct New<'a> {
    pub kind: &'a str,
    pub key: String,
    pub label: String,
    pub priority: i32,
    pub payload: Value,
}

/// Просьба без подробностей не стирает подробную: в ней может быть выбор человека.
pub async fn enqueue(db: &PgPool, job: New<'_>) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO jobs (kind, key, label, priority, payload) VALUES ($1,$2,$3,$4,$5)
         ON CONFLICT (kind, key) DO UPDATE SET payload = CASE WHEN $5 = '{}'::jsonb THEN jobs.payload ELSE $5 END, label = $3, priority = greatest(jobs.priority, $4),
             again = jobs.state = 'running', state = CASE WHEN jobs.state = 'running' THEN 'running' ELSE 'queued' END,
             attempts = CASE WHEN jobs.state = 'failed' THEN 0 ELSE jobs.attempts END, run_at = least(jobs.run_at, now())",
    )
    .bind(job.kind)
    .bind(job.key)
    .bind(job.label)
    .bind(job.priority)
    .bind(job.payload)
    .execute(db)
    .await?;
    Ok(())
}

pub async fn progress(db: &PgPool, id: Uuid, value: f32) {
    let _ = sqlx::query("UPDATE jobs SET progress = $2 WHERE id = $1").bind(id).bind(value).execute(db).await;
}

pub fn spawn(st: AppState) -> JoinHandle<()> {
    tokio::spawn(async move {
        // Сервер остановили на середине: незаконченное начинается заново
        if let Err(e) = sqlx::query("UPDATE jobs SET state = 'queued', progress = NULL WHERE state = 'running'").execute(&st.db).await {
            tracing::error!(error = %e, "cannot requeue jobs");
        }
        let mut set = tokio::task::JoinSet::new();
        for _ in 0..WORKERS {
            set.spawn(worker(st.clone(), false));
        }
        // Работа на часы: общих исполнителей она не занимает и идёт по одной
        set.spawn(worker(st.clone(), true));
        while set.join_next().await.is_some() {}
    })
}

async fn worker(st: AppState, long: bool) {
    loop {
        match claim(&st, long).await {
            Ok(Some(job)) => run(&st, job).await,
            Ok(None) => tokio::time::sleep(Duration::from_secs(1)).await,
            Err(e) => {
                tracing::error!(error = %e, "job queue");
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
        }
    }
}

/// `long` — задачи вида [`upscale::KIND`], иначе все остальные.
async fn claim(st: &AppState, long: bool) -> sqlx::Result<Option<Job>> {
    // Пока кто-то смотрит с перекодированием, тяжёлый анализ ждёт: процессор нужен зрителю.
    // Копии для устройств готовятся по одной: сезон не должен занять всех исполнителей
    let busy = st.sessions.transcodes() > 0;
    sqlx::query_as(
        "UPDATE jobs SET state = 'running', started_at = now(), attempts = attempts + 1, again = false, progress = NULL, error = NULL
         WHERE id = (SELECT id FROM jobs WHERE state = 'queued' AND run_at <= now() AND (kind = $2) = $3 AND NOT ($1 AND (kind IN ('storyboard', 'fingerprint', 'chapters') OR payload->>'heavy' IS NOT DISTINCT FROM 'true'))
                         AND NOT (kind = 'offline' AND EXISTS (SELECT 1 FROM jobs r WHERE r.kind = 'offline' AND r.state = 'running' AND r.payload = jobs.payload))
                     ORDER BY priority DESC, run_at, id LIMIT 1 FOR UPDATE SKIP LOCKED)
         RETURNING id, kind, key, payload, attempts",
    )
    .bind(busy)
    .bind(upscale::KIND)
    .bind(long)
    .fetch_optional(&st.db)
    .await
}

async fn run(st: &AppState, job: Job) {
    let started = std::time::Instant::now();
    // Паника в одной задаче не должна уносить с собой весь обработчик
    let task = tokio::spawn({
        let (st, job) = (st.clone(), job.clone());
        async move { library::run_job(&st, &job).await }
    });
    let result = task.await.unwrap_or_else(|e| Err(anyhow::anyhow!("job crashed: {e}")));
    let done = match result {
        Ok(()) => {
            tracing::info!(kind = job.kind, key = job.key, ms = started.elapsed().as_millis() as u64, "job done");
            sqlx::query("WITH d AS (DELETE FROM jobs WHERE id = $1 AND NOT again) UPDATE jobs SET state = 'queued', attempts = 0, again = false, progress = NULL WHERE id = $1 AND again")
                .bind(job.id).execute(&st.db).await
        }
        Err(e) => {
            let text = format!("{e:#}");
            tracing::warn!(kind = job.kind, key = job.key, attempt = job.attempts, error = text, "job failed");
            sqlx::query("UPDATE jobs SET state = CASE WHEN $2 >= $3 AND NOT again THEN 'failed' ELSE 'queued' END, error = $4, progress = NULL, run_at = now() + make_interval(secs => 30 * $2 * $2) WHERE id = $1")
                .bind(job.id).bind(job.attempts).bind(MAX_ATTEMPTS).bind(text).execute(&st.db).await
        }
    };
    if let Err(e) = done {
        tracing::error!(error = %e, "cannot finish job");
    }
}
