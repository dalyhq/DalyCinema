//! Рассказ о просмотре плагинам, которым человек это разрешил. Очередь в базе наполняют триггеры миграции 0035: она
//! переживает перезапуск и просмотра не задерживает, а у каждого человека и плагина идёт сама по себе и по порядку.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, SecondsFormat, TimeDelta, Utc};
use dalycinema_plugin::{Code, Watched, WatchedKind, wire::Call};
use serde_json::Value;
use uuid::Uuid;

use super::{call::call_as, lock, one, titles};
use crate::AppState;

/// Через сколько минут пробовать ещё; дальше событие бросается
const AGAIN: [i64; 6] = [1, 5, 30, 120, 360, 1440];
/// Сайта, агента или входа нет: это не вина события, и попытки не тратятся
const WAIT: i64 = 15;
const KEEP_DAYS: i32 = 7;
/// Людей одного плагина сразу: остальные места заняты поиском и страницами
const LINES: usize = 2;

/// Чьи очереди сейчас отправляются.
pub type Sending = HashSet<(Uuid, Uuid)>;

pub fn kind(name: &str) -> WatchedKind {
    match name {
        "finished" => WatchedKind::Finished,
        "rated" => WatchedKind::Rated,
        "unrated" => WatchedKind::Unrated,
        "listed" => WatchedKind::Listed,
        "unlisted" => WatchedKind::Unlisted,
        _ => WatchedKind::Started,
    }
}

#[derive(sqlx::FromRow)]
struct Row {
    id: i64,
    event_id: Uuid,
    title_id: Uuid,
    episode_id: Option<Uuid>,
    kind: String,
    score: Option<i32>,
    at: DateTime<Utc>,
    tries: i32,
}

pub async fn round(st: &AppState) -> sqlx::Result<()> {
    // Первая в очереди ждёт своего часа — ждут и остальные: порядок важнее скорости
    let ready: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT q.plugin_id, q.user_id FROM (SELECT DISTINCT ON (plugin_id, user_id) plugin_id, user_id, next_at FROM plugin_watching
            WHERE done_at IS NULL ORDER BY plugin_id, user_id, id) q JOIN plugins p ON p.id = q.plugin_id AND p.enabled WHERE q.next_at <= now()",
    )
    .fetch_all(&st.db)
    .await?;
    for line in ready {
        {
            let mut sending = lock(&st.plugins.sending);
            let mut busy: HashMap<Uuid, usize> = HashMap::new();
            sending.iter().for_each(|(p, _)| *busy.entry(*p).or_default() += 1);
            if busy.get(&line.0).is_some_and(|n| *n >= LINES) || !sending.insert(line) {
                continue;
            }
        }
        let st = st.clone();
        tokio::spawn(async move {
            if let Err(e) = send(&st, line).await {
                tracing::error!(error = %e, "cannot tell a plugin what was watched");
            }
            lock(&st.plugins.sending).remove(&line);
        });
    }
    Ok(())
}
/// Отправляет очередь одного человека, пока она идёт.
async fn send(st: &AppState, (plugin, user): (Uuid, Uuid)) -> sqlx::Result<()> {
    loop {
        let next = "SELECT id, event_id, title_id, episode_id, kind, score, at, tries FROM plugin_watching
            WHERE plugin_id = $1 AND user_id = $2 AND done_at IS NULL ORDER BY id LIMIT 1";
        let Some(row) = sqlx::query_as::<_, Row>(next).bind(plugin).bind(user).fetch_optional(&st.db).await? else { return Ok(()) };
        let due: bool =
            sqlx::query_scalar("SELECT next_at <= now() FROM plugin_watching WHERE id = $1").bind(row.id).fetch_one(&st.db).await?;
        if !due {
            return Ok(());
        }
        let p = one(&st.db, plugin).await?;
        let resting = match st.plugins.live(st, &p).ride(st, &p, Some(user), true).await {
            Ok(ride) => ride.account.resting(),
            Err(_) => None,
        };
        if let Some(until) = resting {
            return later(st, row.id, until, 0).await;
        }
        let Some(title) = titles::one(&st.db, row.title_id, row.episode_id).await? else { return done(st, row.id).await };
        let what = Watched {
            id: row.event_id.to_string(),
            kind: kind(&row.kind),
            title,
            score: row.score,
            at: row.at.to_rfc3339_opts(SecondsFormat::Secs, true),
        };
        let Err(e) = call_as::<Value>(st, &p, Some(user), Call::Watched(what)).await else {
            done(st, row.id).await?;
            continue;
        };
        match e.code {
            // Плагин этого не умеет: повторять незачем
            Some(Code::Unsupported) => done(st, row.id).await?,
            Some(Code::Offline | Code::Account | Code::Login) => return later(st, row.id, Utc::now() + TimeDelta::minutes(WAIT), 0).await,
            _ => match AGAIN.get(row.tries as usize) {
                Some(minutes) => return later(st, row.id, Utc::now() + TimeDelta::minutes(*minutes), 1).await,
                None => done(st, row.id).await?,
            },
        }
    }
}
async fn done(st: &AppState, id: i64) -> sqlx::Result<()> {
    sqlx::query("UPDATE plugin_watching SET done_at = now() WHERE id = $1").bind(id).execute(&st.db).await.map(drop)
}
async fn later(st: &AppState, id: i64, at: DateTime<Utc>, tries: i32) -> sqlx::Result<()> {
    let sql = "UPDATE plugin_watching SET next_at = $2, tries = tries + $3 WHERE id = $1";
    sqlx::query(sql).bind(id).bind(at).bind(tries).execute(&st.db).await.map(drop)
}
pub async fn sweep(st: &AppState) -> sqlx::Result<()> {
    sqlx::query("DELETE FROM plugin_watching WHERE done_at < now() - interval '1 day' OR at < now() - make_interval(days => $1)")
        .bind(KEEP_DAYS)
        .execute(&st.db)
        .await
        .map(drop)
}
