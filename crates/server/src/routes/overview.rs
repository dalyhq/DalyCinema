//! Обзор: что требует внимания, кто смотрит, сколько места. Страницу открывают часто, поэтому всё здесь дёшево.

use std::{
    path::Path as FsPath,
    time::{Duration, Instant},
};

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    routing::{delete, get, post},
};
use chrono::{DateTime, NaiveDate, TimeDelta, Utc};
use futures_util::{FutureExt, future::BoxFuture};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{catalog, like, people::STATUS, remote, stats};
use crate::{
    AppState, audit,
    auth::Admin,
    backup,
    error::{AppError, AppResult, Body, field},
    images,
    notices::LOW_SPACE,
    playing::{self, NowPlaying},
    say::{Lang, lang},
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/admin/overview", get(overview))
        .route("/api/admin/search", get(search))
        .route("/api/admin/playing/{id}", delete(stop))
        .route("/api/admin/playing/{id}/message", post(message))
}

// ─── Требует внимания ───

#[derive(Serialize)]
struct Attention {
    key: String,
    level: &'static str,
    kind: &'static str,
    count: i64,
    text: String,
    link: String,
    /// Адрес картинки того, о ком речь
    icon: Option<String>,
}
type Found = AppResult<Vec<Attention>>;
type Collector = for<'a> fn(&'a AppState, Lang) -> BoxFuture<'a, Found>;
/// Кто сообщает о делах. Новый сборщик — функция и строка здесь; сообщать стоит только о том, с чем можно что-то сделать.
const COLLECTORS: &[Collector] = &[
    |st, l| waiting(st, l).boxed(),
    |st, l| reports(st, l).boxed(),
    |st, l| problems(st, l).boxed(),
    |st, l| requests(st, l).boxed(),
    |st, l| space(st, l).boxed(),
    |st, l| jobs(st, l).boxed(),
    |st, l| sources(st, l).boxed(),
    |st, l| changed(st, l).boxed(),
    |st, l| broken_plugins(st, l).boxed(),
    |st, l| no_agent(st, l).boxed(),
    |st, l| unmatched(st, l).boxed(),
    |st, l| lost(st, l).boxed(),
    |st, l| stale_backup(st, l).boxed(),
    |st, l| no_tmdb(st, l).boxed(),
    |st, l| new_version(st, l).boxed(),
];

/// Одна строка, если есть о чём.
fn some(level: &'static str, kind: &'static str, count: i64, text: String, link: &str) -> Vec<Attention> {
    if count == 0 { vec![] } else { vec![Attention { key: kind.into(), level, kind, count, text, link: link.into(), icon: None }] }
}
async fn count(st: &AppState, sql: &str) -> sqlx::Result<i64> {
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_string())).fetch_one(&st.db).await
}

async fn waiting(st: &AppState, l: Lang) -> Found {
    let n = count(st, &format!("SELECT count(*) FROM users u WHERE {STATUS} = 'waiting'")).await?;
    Ok(some("warn", "people", n, l.fill("attention.people", &[("n", &n)]), "/admin/people?status=waiting"))
}
async fn reports(st: &AppState, l: Lang) -> Found {
    let n = count(st, "SELECT count(*) FROM reports WHERE resolved_at IS NULL").await?;
    Ok(some("warn", "reports", n, l.fill("attention.reports", &[("n", &n)]), "/admin/reports"))
}
async fn problems(st: &AppState, l: Lang) -> Found {
    let n = count(st, "SELECT count(*) FROM problems WHERE resolved_at IS NULL").await?;
    Ok(some("info", "problems", n, l.fill("attention.problems", &[("n", &n)]), "/admin/problems"))
}
async fn requests(st: &AppState, l: Lang) -> Found {
    if !st.config.requests {
        return Ok(vec![]);
    }
    let n = count(st, "SELECT count(*) FROM requests WHERE state = 'pending'").await?;
    Ok(some("info", "requests", n, l.fill("attention.requests", &[("n", &n)]), "/requests"))
}
async fn space(st: &AppState, l: Lang) -> Found {
    let n = disks(st).await?.iter().filter(|d| d.free_bytes < LOW_SPACE).count() as i64;
    Ok(some("error", "space", n, l.fill("attention.space", &[("n", &n)]), "/admin/system"))
}
async fn jobs(st: &AppState, l: Lang) -> Found {
    let n = count(st, "SELECT count(*) FROM jobs WHERE state = 'failed'").await?;
    Ok(some("warn", "jobs", n, l.fill("attention.jobs", &[("n", &n)]), "/admin/jobs"))
}
async fn sources(st: &AppState, l: Lang) -> Found {
    if !st.config.downloads {
        return Ok(vec![]);
    }
    let n = count(st, "SELECT count(*) FROM indexers WHERE enabled AND streak >= 5 AND (plugin_id IS NULL OR plugin_id IN (SELECT id FROM plugins WHERE owner_id IS NULL))").await?;
    Ok(some("warn", "sources", n, l.fill("attention.sources", &[("n", &n)]), "/admin/sources"))
}
/// Источники, у которых изменился сайт. Один назовём по имени и поведём сразу к нему.
async fn changed(st: &AppState, l: Lang) -> Found {
    if !st.config.downloads {
        return Ok(vec![]);
    }
    let all: Vec<(String, Option<Uuid>, Option<String>)> = sqlx::query_as(
        "SELECT i.name, p.id, p.about->>'icon' FROM indexers i LEFT JOIN plugins p ON p.id = i.plugin_id
         WHERE i.enabled AND i.changed_at IS NOT NULL AND p.owner_id IS NULL AND (p.id IS NULL OR p.enabled) ORDER BY 1",
    )
    .fetch_all(&st.db)
    .await?;
    if let [(name, plugin, icon)] = &all[..] {
        let link = plugin.map_or("/admin/sources".into(), |id| format!("/admin/plugins/{id}"));
        let mut found = some("warn", "changed", 1, l.fill("attention.changedOne", &[("name", name)]), &link);
        found.iter_mut().for_each(|a| a.icon.clone_from(icon));
        return Ok(found);
    }
    let n = all.len() as i64;
    Ok(some("warn", "changed", n, l.fill("attention.changed", &[("n", &n)]), "/admin/sources"))
}
async fn broken_plugins(st: &AppState, l: Lang) -> Found {
    let broken: Vec<(Uuid, String, Option<String>)> = sqlx::query_as(
        "SELECT id, coalesce(about->>'name', key), about->>'icon' FROM plugins WHERE enabled AND owner_id IS NULL AND last_error IS NOT NULL ORDER BY 2",
    )
    .fetch_all(&st.db)
    .await?;
    // Один — назовём по имени и поведём сразу к нему
    if let [(id, name, icon)] = &broken[..] {
        let text = l.fill("attention.plugin", &[("name", name)]);
        let mut found = some("warn", "plugins", 1, text, &format!("/admin/plugins/{id}"));
        found.iter_mut().for_each(|a| a.icon.clone_from(icon));
        return Ok(found);
    }
    let n = broken.len() as i64;
    Ok(some("warn", "plugins", n, l.fill("attention.plugins", &[("n", &n)]), "/admin/plugins"))
}
/// Агента нет, а его ждут включённые источники или плагины.
async fn no_agent(st: &AppState, l: Lang) -> Found {
    if st.shared_agent_ready().await {
        return Ok(vec![]);
    }
    let n = count(
        st,
        "SELECT (SELECT count(*) FROM indexers WHERE enabled AND plugin_id IS NULL AND via_agent) + (SELECT count(*) FROM plugins WHERE enabled AND via_agent)",
    )
    .await?;
    let n = if st.config.downloads {
        n
    } else {
        count(st, "SELECT count(*) FROM plugins WHERE enabled AND via_agent AND NOT about->'provides' ? 'indexer'").await?
    };
    Ok(some("warn", "agent", n, l.fill("attention.agent", &[("n", &n)]), "/admin/agent"))
}
async fn unmatched(st: &AppState, l: Lang) -> Found {
    let n = count(st, "SELECT count(*) FROM files WHERE kind = 'video' AND state IN ('unmatched', 'uncertain') AND NOT missing").await?;
    Ok(some("info", "files", n, l.fill("attention.files", &[("n", &n)]), "/admin/files"))
}
/// Давно вышло, а раздачи нет: об этом уже сказало уведомление, и пока беда не прошла, ключ у него на месте.
async fn lost(st: &AppState, l: Lang) -> Found {
    if !st.config.downloads {
        return Ok(vec![]);
    }
    let n =
        count(st, "SELECT count(DISTINCT n.key) FROM notifications n JOIN follows f ON f.title_id = n.title_id WHERE n.key LIKE 'lost:%'")
            .await?;
    Ok(some("info", "follow", n, l.fill("attention.follow", &[("n", &n)]), "/admin/missing"))
}
async fn stale_backup(st: &AppState, l: Lang) -> Found {
    let b = backup::state(st).await?;
    let old = b.at.is_some_and(|t| Utc::now() - t > TimeDelta::days(3));
    let text = match b.state {
        "error" => l.say("attention.backupFailed"),
        _ => l.say("attention.backupOld"),
    };
    Ok(some("warn", "backup", i64::from(b.state == "error" || b.state == "ok" && old), text.into(), "/admin/backup"))
}
async fn no_tmdb(st: &AppState, l: Lang) -> Found {
    let bare = st.settings().await?.tmdb().is_none();
    Ok(some("info", "tmdb", i64::from(bare), l.say("attention.tmdb").into(), "/admin/settings/info"))
}

async fn new_version(st: &AppState, l: Lang) -> Found {
    let new = st.releases.update();
    Ok(new.map_or_else(Vec::new, |u| some("info", "update", 1, l.fill("attention.update", &[("version", &u.version)]), "/admin/system")))
}

// ─── Диски ───

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Disk {
    pub path: String,
    pub free_bytes: u64,
    pub total_bytes: u64,
    /// Номер файловой системы: у соседних контейнеров он один и тот же
    #[serde(skip)]
    pub volume: Option<String>,
    /// Всё наше, что лежит на этом диске
    #[serde(skip)]
    pub roots: Vec<String>,
}
#[cfg(unix)]
fn volume(path: &str) -> Option<String> {
    rustix::fs::statvfs(path).ok().map(|v| format!("{:x}", v.f_fsid))
}
#[cfg(not(unix))]
fn volume(_: &str) -> Option<String> {
    None
}
/// Опрос дисков будит спящие и на сетевых идёт секунды, а меняется место медленно
static DISKS: tokio::sync::Mutex<Option<(Instant, Vec<Disk>)>> = tokio::sync::Mutex::const_new(None);
const FRESH: Duration = Duration::from_secs(30);

pub(super) async fn disks(st: &AppState) -> AppResult<Vec<Disk>> {
    let mut kept = DISKS.lock().await;
    if let Some((at, disks)) = &*kept
        && at.elapsed() < FRESH
    {
        return Ok(disks.clone());
    }
    // Диск подписан корнем медиа, а не случайной медиатекой на нём
    let mut paths: Vec<String> = Vec::new();
    for root in st.config.media_roots.iter().chain([&st.config.data_dir]) {
        if let Ok(p) = tokio::fs::canonicalize(root).await {
            paths.push(p.to_string_lossy().into_owned());
        }
    }
    let disks = tokio::task::spawn_blocking(move || {
        let Ok(all) = sysinfo::Disks::new_with_refreshed_list() else { return vec![] };
        let mut seen = Vec::new();
        let mut out: Vec<Disk> = Vec::new();
        for path in paths {
            // Диск пути — точка монтирования с самым длинным совпадением; несколько библиотек на одном диске показываем раз
            let own = all.iter().filter(|d| FsPath::new(&path).starts_with(d.mount_point()));
            let Some(d) = own.max_by_key(|d| d.mount_point().as_os_str().len()) else { continue };
            if let Some(i) = seen.iter().position(|s| *s == d.mount_point()) {
                out[i].roots.push(path);
                continue;
            }
            seen.push(d.mount_point());
            let (free_bytes, total_bytes, volume) = (d.available_space(), d.total_space(), volume(&path));
            out.push(Disk { roots: vec![path.clone()], path, free_bytes, total_bytes, volume });
        }
        out
    })
    .await
    .map_err(anyhow::Error::from)?;
    *kept = Some((Instant::now(), disks.clone()));
    Ok(disks)
}

// ─── Обзор ───

/// Первые шаги. `None` — всё обязательное сделано или их спрятали.
async fn setup(st: &AppState) -> AppResult<Option<Value>> {
    let s = st.settings().await?;
    if s.setup_hidden {
        return Ok(None);
    }
    let (library, source, people): (bool, bool, bool) = sqlx::query_as(
        "SELECT EXISTS (SELECT 1 FROM libraries), EXISTS (SELECT 1 FROM indexers WHERE enabled), (SELECT count(*) FROM users WHERE NOT guest) > 1 OR EXISTS (SELECT 1 FROM invites)",
    )
    .fetch_one(&st.db)
    .await?;
    let mut steps =
        vec![("library", library, false), ("tmdb", s.tmdb().is_some(), false), ("source", source, true), ("people", people, true)];
    steps.retain(|s| st.config.downloads || s.0 != "source");
    if steps.iter().all(|(_, done, optional)| *done || *optional) {
        return Ok(None);
    }
    Ok(Some(steps.iter().map(|(key, done, optional)| json!({"key": key, "done": done, "optional": optional})).collect()))
}

#[derive(Serialize)]
struct Day {
    date: NaiveDate,
    ms: i64,
    people: i64,
}
#[derive(Deserialize)]
struct Zone {
    tz: Option<String>,
}
async fn overview(State(st): State<AppState>, Admin(_): Admin, Query(q): Query<Zone>, h: HeaderMap) -> AppResult<Json<Value>> {
    let lang = lang(&h);
    let mut attention = Vec::new();
    for found in futures_util::future::try_join_all(COLLECTORS.iter().map(|c| c(&st, lang))).await? {
        attention.extend(found);
    }
    let rank = |l: &str| ["error", "warn", "info"].iter().position(|x| *x == l);
    attention.sort_by_key(|a| rank(a.level));
    let tz = stats::zone(&st.db, q.tz).await?;
    let days: Vec<(NaiveDate, i64, i64)> = sqlx::query_as(
        "SELECT d::date, coalesce(sum(l.watched_ms), 0)::bigint, count(DISTINCT l.user_id) FROM generate_series((now() AT TIME ZONE $1)::date - 13, (now() AT TIME ZONE $1)::date, '1 day') d
         LEFT JOIN watch_log l ON l.watched_ms > 0 AND l.started_at > now() - interval '16 days' AND (l.started_at AT TIME ZONE $1)::date = d GROUP BY d ORDER BY d",
    )
    .bind(tz)
    .fetch_all(&st.db)
    .await?;
    let (movies, series, episodes, people, waiting): (i64, i64, i64, i64, i64) = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT (SELECT count(*) FROM titles t WHERE t.kind = 'movie' AND {0}), (SELECT count(*) FROM titles t WHERE t.kind = 'series' AND {0}),
                (SELECT count(DISTINCT fe.episode_id) FROM file_episodes fe JOIN files f ON f.id = fe.file_id AND f.kind = 'video' AND NOT f.missing),
                (SELECT count(*) FROM users WHERE NOT guest), (SELECT count(*) FROM users u WHERE {STATUS} = 'waiting')",
        catalog::VISIBLE
    )))
    .fetch_one(&st.db)
    .await?;
    let recent: Vec<(Uuid, String, Option<Uuid>, DateTime<Utc>)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT t.id, t.title, t.poster_id, t.added_at FROM titles t WHERE {} ORDER BY t.added_at DESC, t.id LIMIT 12",
        catalog::VISIBLE
    )))
    .fetch_all(&st.db)
    .await?;
    let now: Vec<NowPlaying> = playing::list(&st, st.sessions.live()).await?;
    Ok(Json(json!({
        "attention": attention, "playing": now,
        "activity": days.into_iter().map(|(date, ms, people)| Day { date, ms, people }).collect::<Vec<_>>(),
        "storage": disks(&st).await?,
        "counts": {"movies": movies, "series": series, "episodes": episodes, "people": people, "waiting": waiting},
        "recent": recent.into_iter().map(|(id, title, poster, at)| json!({"titleId": id, "title": title, "posterUrl": images::url(poster), "addedAt": at})).collect::<Vec<_>>(),
        "setup": setup(&st).await?,
    })))
}

// ─── Чужой просмотр ───

const MESSAGE: usize = 300;
fn said(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| text.chars().take(MESSAGE).collect())
}

#[derive(Default, Deserialize)]
struct StopBody {
    message: Option<String>,
}
/// В журнал идёт только имя: что человек смотрел — личное.
async fn stop(State(st): State<AppState>, Admin(me): Admin, Path(id): Path<Uuid>, body: axum::body::Bytes) -> AppResult<StatusCode> {
    let b: StopBody =
        if body.is_empty() { StopBody::default() } else { serde_json::from_slice(&body).map_err(|e| field("message", e.to_string()))? };
    let s = st.sessions.peek(id)?;
    let text = b.message.as_deref().and_then(said).unwrap_or_else(|| "администратор остановил просмотр".into());
    remote::halt(&st, &s, &text, &me.name);
    audit::write(&st.db, &me, "playing.stop", Some(&s.user_name), Some(s.user_id), vec![]).await;
    Ok(StatusCode::NO_CONTENT)
}
#[derive(Deserialize)]
struct Words {
    text: String,
}
async fn message(State(st): State<AppState>, Admin(me): Admin, Path(id): Path<Uuid>, Body(b): Body<Words>) -> AppResult<StatusCode> {
    let text = said(&b.text).ok_or_else(|| field("text", "напишите сообщение"))?;
    let s = st.sessions.peek(id)?;
    if !st.sessions.live().iter().any(|x| x.id == id) {
        return Err(AppError::Missing("этот просмотр уже закончился"));
    }
    remote::message(&st, &s, &text, &me.name);
    audit::write(&st.db, &me, "playing.message", Some(&s.user_name), Some(s.user_id), vec![]).await;
    Ok(StatusCode::NO_CONTENT)
}

// ─── Поиск по управлению ───

#[derive(Deserialize)]
struct SearchQuery {
    #[serde(default)]
    q: String,
}
async fn search(State(st): State<AppState>, Admin(_): Admin, Query(q): Query<SearchQuery>) -> AppResult<Json<Vec<Value>>> {
    if q.q.trim().is_empty() {
        return Ok(Json(vec![]));
    }
    // Начинается с искомого — ближе, чем содержит его где-то внутри
    type Row = (String, Uuid, String, Option<String>, Option<String>);
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT kind, id, name, note, icon FROM (
            SELECT *, row_number() OVER (PARTITION BY kind ORDER BY name ILIKE $2 DESC, lower(name), id) AS n FROM (
                SELECT 1 AS ord, 'person' AS kind, id, name, email AS note, NULL AS icon FROM users WHERE name ILIKE $1 OR email ILIKE $1
                UNION ALL SELECT 2, 'title', id, title, concat_ws(' · ', nullif(original_title, title), year), NULL FROM titles WHERE title ILIKE $1 OR original_title ILIKE $1
                UNION ALL SELECT 3, 'library', id, name, path, NULL FROM libraries WHERE name ILIKE $1 OR path ILIKE $1
                UNION ALL SELECT 4, 'source', id, name, kind, (SELECT p.about->>'icon' FROM plugins p WHERE p.id = plugin_id) FROM indexers WHERE name ILIKE $1 AND (plugin_id IS NULL OR plugin_id IN (SELECT id FROM plugins WHERE owner_id IS NULL))
                UNION ALL SELECT 5, 'plugin', id, coalesce(about->>'name', key), about->>'description', about->>'icon' FROM plugins WHERE owner_id IS NULL AND (about->>'name' ILIKE $1 OR key ILIKE $1)
            ) x) y WHERE n <= 8 ORDER BY ord, n",
    )
    .bind(like(&q.q))
    .bind(like(&q.q).trim_start_matches('%').to_string())
    .fetch_all(&st.db)
    .await?;
    let link = |kind: &str, id: Uuid| match kind {
        "title" => format!("/title/{id}"),
        "person" => format!("/admin/people/{id}"),
        "library" => format!("/admin/libraries/{id}"),
        "source" => format!("/admin/sources/{id}"),
        _ => format!("/admin/plugins/{id}"),
    };
    Ok(Json(
        rows.into_iter()
            .filter(|r| st.config.downloads || r.0 != "source")
            .map(|(kind, id, name, note, icon)| json!({"link": link(&kind, id), "kind": kind, "id": id, "name": name, "note": note.filter(|n| !n.is_empty()), "icon": icon}))
            .collect(),
    ))
}
