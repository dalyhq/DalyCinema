//! Дела плагинов по расписанию и обновления, которые ставятся сами.

use std::{collections::HashSet, time::Instant};

use chrono::{DateTime, TimeDelta, Utc};
use dalycinema_plugin::{Can, Code, Error, MetaQuery, Query, Result, SubQuery, Tick, wire::Call};
use serde_json::Value;
use uuid::Uuid;

use super::{Plugin, about::EVERY, call, call_as, catalog, compare, install, lock, one, quiet, resting, working};
use crate::{
    AppState,
    error::{AppError, AppResult},
    say::Lang,
    schedule::Row,
};

/// Идущие сейчас: плагин и ключ дела.
pub type Running = HashSet<(Uuid, String)>;

type Last = (Uuid, String, DateTime<Utc>, i64, Option<String>);
async fn lasts(st: &AppState) -> sqlx::Result<Vec<Last>> {
    sqlx::query_as("SELECT plugin_id, key, last_at, last_ms::bigint, error FROM plugin_ticks").fetch_all(&st.db).await
}
fn every(t: &Tick) -> TimeDelta {
    TimeDelta::minutes(t.every.max(EVERY).into())
}
/// Дела плагинов строками «Расписания».
pub async fn list(st: &AppState, lang: Lang) -> sqlx::Result<Vec<Row>> {
    let (plugins, lasts) = (working(&st.db, Can::Schedule, None).await?, lasts(st).await?);
    let running = lock(&st.plugins.ticking).clone();
    let row = |p: &Plugin, t: &Tick| {
        let last = lasts.iter().find(|l| l.0 == p.id && l.1 == t.key);
        let runs = running.contains(&(p.id, t.key.clone()));
        Row {
            key: format!("{}:{}", p.name(), t.key),
            name: t.name.clone(),
            note: lang.fill("schedule.plugin", &[("name", &p.about.name)]),
            icon: p.about.icon.clone(),
            plugin_id: Some(p.id),
            every_ms: every(t).num_milliseconds() as u64,
            last_at: last.map(|l| l.2),
            last_ms: last.map(|l| l.3),
            last_error: last.and_then(|l| l.4.clone()),
            next_at: (!runs).then(|| last.map_or_else(Utc::now, |l| (l.2 + every(t)).max(Utc::now()))),
            running: runs,
        }
    };
    Ok(plugins.iter().flat_map(|p| p.about.schedule.iter().map(move |t| (p, t))).map(|(p, t)| row(p, t)).collect())
}
/// Просит выполнить дело сейчас и возвращает его название. `key` — из [`list`].
pub async fn run(st: &AppState, key: &str) -> AppResult<String> {
    let found = working(&st.db, Can::Schedule, None).await?.into_iter().find_map(|p| {
        let t = key.strip_prefix(&format!("{}:", p.name()))?;
        let t = p.about.schedule.iter().find(|x| x.key == t)?.clone();
        Some((p, t))
    });
    let (p, t) = found.ok_or(AppError::Missing("такого дела в расписании нет"))?;
    call::wake(st, &p).await;
    start(st, p, t.key);
    Ok(t.name)
}
/// Уже идущее второй раз не запускается.
fn start(st: &AppState, p: Plugin, key: String) {
    let mark = (p.id, key);
    if !lock(&st.plugins.ticking).insert(mark.clone()) {
        return;
    }
    let st = st.clone();
    tokio::spawn(async move {
        let started = Instant::now();
        let done = call::<Value>(&st, &p, Call::Tick(mark.1.clone())).await;
        let saved = sqlx::query(
            "INSERT INTO plugin_ticks (plugin_id, key, last_at, last_ms, error) SELECT id, $2, now(), $3, $4 FROM plugins WHERE id = $1
             ON CONFLICT (plugin_id, key) DO UPDATE
                SET last_at = CASE WHEN $5 THEN plugin_ticks.last_at ELSE now() END, last_ms = $3, error = $4",
        )
        .bind(mark.0)
        .bind(&mark.1)
        .bind(started.elapsed().as_millis() as i32)
        .bind(done.as_ref().err().map(|e| e.text.clone()))
        // Агент пропал посреди дела — оно повторится, как только он вернётся
        .bind(matches!(&done, Err(Error { code: Some(Code::Offline), .. })));
        if let Err(e) = saved.execute(&st.db).await {
            tracing::error!(error = %e, "cannot save a plugin tick");
        }
        lock(&st.plugins.ticking).remove(&mark);
    });
}
/// Запускает то, чему пора.
pub async fn round(st: &AppState) -> sqlx::Result<()> {
    let plugins = working(&st.db, Can::Schedule, None).await?;
    if plugins.is_empty() {
        return Ok(());
    }
    let lasts = lasts(st).await?;
    // Без домашнего агента дело только отметилось бы неудачей: оно подождёт его возвращения
    let here = plugins.iter().any(|p| p.via_agent) && st.shared_agent_ready().await;
    let away = |p: &Plugin| p.via_agent && !here;
    for p in plugins.into_iter().filter(|p| p.missing(st).is_none() && resting(st, p).is_none() && !away(p)) {
        for t in &p.about.schedule {
            let last = lasts.iter().find(|l| l.0 == p.id && l.1 == t.key);
            if last.is_none_or(|l| Utc::now() - l.2 >= every(t)) {
                start(st, p.clone(), t.key.clone());
            }
        }
    }
    Ok(())
}

// ─── Обновления ───

/// Работает ли плагин: самый простой вопрос по его части. Событий не шлём: их увидели бы люди.
async fn works(st: &AppState, p: &Plugin) -> Result<()> {
    if let Some((_, label)) = p.missing(st) {
        return dalycinema_plugin::fail(format!("нужна новая настройка «{label}»"));
    }
    call::wake(st, p).await;
    let what = if p.can(Can::Indexer) {
        Call::Search(Query { words: vec!["film".into()], ..Query::default() })
    } else if p.can(Can::Metadata) {
        Call::Find(MetaQuery { kind: "movie".into(), title: "film".into(), lang: "ru".into(), ..MetaQuery::default() })
    } else if p.can(Can::Subtitles) {
        Call::FindSubtitles(SubQuery { title: "film".into(), file: "film.mkv".into(), ..SubQuery::default() })
    } else if p.can(Can::Shelves) {
        Call::Shelves
    } else {
        Call::CheckSettings
    };
    match quiet::<Value>(call_as(st, p, p.owner_id, what).await) {
        // Общего аккаунта нет, и у прежней версии его тоже не было
        Err(Error { code: Some(Code::Account), .. }) => Ok(()),
        done => done.map(drop),
    }
}
/// Ставит новые версии тем, кому это разрешили. Новые адреса или доступы ждут согласия человека, а версия, с которой
/// плагин перестал работать, снимается сама и второй раз не ставится.
pub async fn update(st: &AppState) -> anyhow::Result<()> {
    let Ok(_one) = st.plugins.updating.try_lock() else { return Ok(()) };
    let sql = format!("SELECT {} FROM plugins WHERE auto_update ORDER BY id", super::COLUMNS);
    let all: Vec<Plugin> = sqlx::query_as(sqlx::AssertSqlSafe(sql)).fetch_all(&st.db).await?;
    let here = all.iter().any(|p| p.via_agent) && st.shared_agent_ready().await;
    let plugins: Vec<Plugin> = all
        .into_iter()
        .filter(|p| p.enabled && p.auto_update && (st.config.downloads || !p.can(Can::Indexer)))
        // Работает ли новая версия, без домашнего агента не узнать
        .filter(|p| !p.via_agent || here)
        .collect();
    if plugins.is_empty() {
        return Ok(());
    }
    catalog::refresh(st).await?;
    let available = catalog::available(st, None).await?;
    for p in plugins {
        let newer = |a: &&catalog::Available| a.key == p.about.key && compare(&p.about.version, &a.version).is_lt();
        let Some(a) = available.iter().find(newer).filter(|a| p.refused.as_ref() != Some(&a.version)) else { continue };
        if let Err(e) = renew(st, &p, a).await {
            tracing::warn!(plugin = p.about.key, version = a.version, error = %e, "cannot update a plugin");
        }
    }
    Ok(())
}
async fn renew(st: &AppState, p: &Plugin, a: &catalog::Available) -> AppResult<()> {
    let wasm = catalog::file(st, &a.url, Some(&a.sha256)).await?;
    let offer = install::inspect(st, wasm, p.owner_id).await?;
    if !offer.new_hosts.is_empty() || !offer.new_access.is_empty() || offer.replaces.as_ref() != Some(&p.about.version) {
        install::drop_offer(st, &offer.token);
        return Ok(());
    }
    // Не работал и раньше — значит, дело не в новой версии
    let before = works(st, p).await.is_ok();
    install::install(st, &offer.token, p.owner_id).await?;
    let now = one(&st.db, p.id).await?;
    let Err(e) = works(st, &now).await else {
        tracing::info!(plugin = p.about.key, version = a.version, "plugin updated");
        record(st, p.id, "info", format!("Сервер сам обновил плагин: {} → {}", p.about.version, a.version)).await?;
        return Ok(());
    };
    if before && e.code != Some(Code::Offline) {
        install::rollback(st, p.id, &p.about.version).await?;
        let why = format!("Версия {} не заработала, сервер вернул {}: {}", a.version, p.about.version, e.text);
        sqlx::query("UPDATE plugins SET refused = $2 WHERE id = $1").bind(p.id).bind(&a.version).execute(&st.db).await?;
        sqlx::query("INSERT INTO plugin_log (plugin_id, level, text) VALUES ($1, 'error', $2)")
            .bind(p.id)
            .bind(why)
            .execute(&st.db)
            .await?;
    }
    Ok(())
}
async fn record(st: &AppState, id: Uuid, level: &str, text: String) -> sqlx::Result<()> {
    let line = "INSERT INTO plugin_log (plugin_id, level, text) VALUES ($1, $2, $3)";
    sqlx::query(line).bind(id).bind(level).bind(text).execute(&st.db).await?;
    Ok(())
}
