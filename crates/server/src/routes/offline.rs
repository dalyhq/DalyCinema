//! Скачивание для просмотра без сети: только приложениям. Что и как готовится — `src/offline.rs`.
//!
//! Все адреса здесь требуют входа: фоновая загрузка Apple шлёт заголовки, и ключу в адресе быть незачем.

use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

use axum::{
    Json, Router,
    body::Bytes,
    extract::{Path, Request, State},
    http::StatusCode,
    response::Response,
    routing::{get, post},
};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::types::Json as Db;
use uuid::Uuid;

use super::{
    catalog::{self, cards},
    files::resumable,
    playback::{film_place, markers, serve_file, sheet, skips, stopped, text},
    tracks::{self, Prefs, Set, Version},
};
use crate::{
    AppState, access,
    auth::{ClientIp, User, Viewer, at_home, merge},
    error::{AppError, AppResult, Body, bad},
    media::decide::{self, Caps, How},
    offline::{self, Ask},
};

/// Столько копий одного устройства ждут на сервере: остальное приложение держит в своей очереди
const PENDING: i64 = 10;
/// Столько запрос файла ждёт, пока копия готовится
const WAIT: Duration = Duration::from_secs(25);
/// Пока кто-то смотрит, копия уходит наружу не быстрее, байт/с: канал нужен зрителям
const PACE: f64 = 2_500_000.0;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/offline", get(list).post(create))
        .route("/api/offline/options", post(options))
        .route("/api/offline/sync", post(sync))
        .route("/api/offline/{id}", get(one).delete(remove))
}
/// Отдельно от остальных: видео не сжимается.
pub fn media() -> Router<AppState> {
    Router::new()
        .route("/api/offline/{id}/file", get(file))
        .route("/api/offline/{id}/subs/{name}", get(subtitle))
        .route("/api/offline/{id}/board/{n}", get(board))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Order {
    title_id: Uuid,
    episode_id: Option<Uuid>,
    /// Озвучка другой серии тоже годится: подберётся такая же
    audio_track_id: Option<Uuid>,
    #[serde(default = "original")]
    quality: String,
    caps: Caps,
}
fn original() -> String {
    "original".into()
}

/// Что получит человек: версия, дорожки и чего он хочет.
struct Choice {
    card: catalog::Card,
    set: Set,
    version: Version,
    audio: Option<Uuid>,
    subtitle: Option<Uuid>,
    ask: Ask,
}
async fn choose(st: &AppState, u: &User, b: &Order) -> AppResult<Choice> {
    if !u.can_offline() {
        return Err(AppError::Forbidden("скачивать на устройство вам не открыто: это решает администратор"));
    }
    let card = cards(&st.db, u, &[b.title_id]).await?.pop().ok_or(AppError::NotFound)?;
    if !["original", "1080", "720", "480"].contains(&b.quality.as_str()) {
        return Err(bad("неизвестное качество"));
    }
    let target = decide::quality_height(&b.quality);
    let mut caps = b.caps.clone();
    // Своих шрифтов у приложений нет
    caps.ass = false;
    caps.max_height = u.limits().height.into_iter().chain(caps.max_height).min();
    if target.is_some_and(|t| t <= 720) {
        // Просят поменьше — лишние каналы звука ни к чему
        caps.max_channels = Some(2);
    }
    let mut set = offline::versions(st, u, b.title_id, b.episode_id).await?;
    if let Some(id) = b.audio_track_id {
        let own = set.versions.iter().find_map(|v| Some((v, v.audio.iter().find(|a| a.id == id)?))).map(|(v, a)| tracks::audio_prefs(v, a));
        let like = match own {
            Some(p) => Some(p),
            None => like(st, u, b.title_id, id).await?,
        };
        if let Some(like) = like {
            let mut all = json!(set.prefs);
            merge(&mut all, like);
            set.prefs = serde_json::from_value::<Prefs>(all).map_err(anyhow::Error::from)?;
        }
    }
    let at = Caps { max_height: target.into_iter().chain(caps.max_height).min(), ..caps.clone() };
    let version = set.version(set.select(u, Some(&at)).version_id.ok_or(AppError::NotFound)?)?.clone();
    let settings = u.settings();
    let audio = version
        .audio
        .iter()
        .find(|a| Some(a.id) == b.audio_track_id)
        .or_else(|| tracks::pick_audio(&version, &settings, &set.prefs, set.original_lang.as_deref()));
    let subtitle = tracks::pick_subtitle(&version, &settings, &set.prefs, audio);
    // Картинки вместо текста можно только впечатать в кадр; отдельным файлом — уже нет
    let drawn = version.subtitles.iter().find(|s| Some(s.id) == subtitle && s.format == "bitmap");
    let burn = drawn.filter(|s| !s.external).map(|s| s.idx);
    let subtitle = subtitle.filter(|_| drawn.is_none() || burn.is_some());
    let audio = audio.map(|a| a.id);
    let ask = Ask { caps, quality: b.quality.clone(), audio, burn };
    Ok(Choice { card, version, audio, subtitle, ask, set })
}
/// Чем отличается эта озвучка — чтобы найти такую же в другой серии.
async fn like(st: &AppState, u: &User, title: Uuid, track: Uuid) -> AppResult<Option<Value>> {
    let episode: Option<Uuid> = sqlx::query_scalar(
        "SELECT fe.episode_id FROM tracks t JOIN files f ON f.id = t.file_id AND f.title_id = $2 JOIN file_episodes fe ON fe.file_id = f.id WHERE t.id = $1 LIMIT 1",
    )
    .bind(track)
    .bind(title)
    .fetch_optional(&st.db)
    .await?;
    let Some(episode) = episode else { return Ok(None) };
    let set = tracks::load(&st.db, u, title, Some(episode)).await?;
    Ok(set.versions.iter().find_map(|v| Some(tracks::audio_prefs(v, v.audio.iter().find(|a| a.id == track)?))))
}

/// Что предложить перед скачиванием.
async fn options(State(st): State<AppState>, Viewer(u): Viewer, Body(b): Body<Order>) -> AppResult<Json<Value>> {
    let c = choose(&st, &u, &b).await?;
    let sizes = offline::choices(&st, &u, &c.version, &c.ask).await?;
    if sizes.is_empty() {
        return Err(AppError::Conflict {
            code: "transcode_off",
            message: "этот файл пришлось бы перекодировать, а вам это закрыто".into(),
        });
    }
    let qualities: Vec<Value> =
        sizes.into_iter().map(|(q, height, bytes)| json!({"quality": q, "height": height, "sizeBytes": bytes})).collect();
    Ok(Json(json!({"audio": c.version.audio, "audioTrackId": c.audio, "qualities": qualities, "durationMs": c.version.duration_ms})))
}

#[derive(Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
struct Copy {
    id: Uuid,
    title_id: Uuid,
    episode_id: Option<Uuid>,
    /// queued | preparing | ready | failed
    state: String,
    progress: Option<f32>,
    size_bytes: i64,
}
const COPY: &str = "SELECT o.id, o.title_id, o.episode_id, o.size_bytes, j.progress,
        CASE WHEN o.ready THEN 'ready' WHEN j.state = 'running' THEN 'preparing' WHEN j.state = 'queued' THEN 'queued' ELSE 'failed' END AS state
     FROM offline o LEFT JOIN jobs j ON j.kind = 'offline' AND j.key = o.key";

async fn copy(st: &AppState, u: &User, id: Uuid) -> AppResult<Copy> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!("{COPY} WHERE o.id = $1 AND o.session_id = $2")))
        .bind(id)
        .bind(u.session_id)
        .fetch_one(&st.db)
        .await?)
}
async fn list(State(st): State<AppState>, Viewer(u): Viewer) -> AppResult<Json<Vec<Copy>>> {
    let sql = format!("{COPY} WHERE o.session_id = $1 ORDER BY o.created_at, o.id");
    Ok(Json(sqlx::query_as(sqlx::AssertSqlSafe(sql)).bind(u.session_id).fetch_all(&st.db).await?))
}
async fn one(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>) -> AppResult<Json<Copy>> {
    sqlx::query("UPDATE offline SET used_at = now() WHERE id = $1 AND session_id = $2").bind(id).bind(u.session_id).execute(&st.db).await?;
    Ok(Json(copy(&st, &u, id).await?))
}

async fn create(State(st): State<AppState>, Viewer(u): Viewer, Body(b): Body<Order>) -> AppResult<Json<Value>> {
    let _turn = st.turns.take(u.id).await;
    let c = choose(&st, &u, &b).await?;
    let v = &c.version;
    let (decision, plan) = offline::recipe(&st, &u, v, &c.ask).await?;
    let key = offline::key(v, &decision, &plan);
    // Прежняя просьба о том же: другое качество или озвучка заменяют её
    let old: Option<Option<String>> =
        sqlx::query_scalar("SELECT key FROM offline WHERE session_id = $1 AND title_id = $2 AND episode_id IS NOT DISTINCT FROM $3")
            .bind(u.session_id)
            .bind(b.title_id)
            .bind(b.episode_id)
            .fetch_optional(&st.db)
            .await?;
    let waiting: i64 =
        sqlx::query_scalar("SELECT count(*) FROM offline WHERE session_id = $1").bind(u.session_id).fetch_one(&st.db).await?;
    if old.is_none() && waiting >= PENDING {
        return Err(AppError::Conflict {
            code: "offline_many",
            message: "сервер уже готовит для этого устройства достаточно, остальное — следом".into(),
        });
    }
    // Такой же файл мог остаться от другого устройства
    let have = match &key {
        Some(k) => tokio::fs::metadata(offline::path(&st, k)).await.ok().map(|m| m.len()),
        None => Some(
            tokio::fs::metadata(v.path.as_deref().unwrap_or_default())
                .await
                .map_err(|_| AppError::Unavailable("файл сейчас недоступен: диск отключён?".into()))?
                .len(),
        ),
    };
    let size = have.and_then(|b| i64::try_from(b).ok()).unwrap_or_else(|| offline::estimate(v, &plan));
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO offline (session_id, title_id, episode_id, file_id, key, ask, ready, size_bytes) VALUES ($1,$2,$3,$4,$5,$6,$7,$8)
         ON CONFLICT (session_id, title_id, episode_id) DO UPDATE SET file_id = $4, key = $5, ask = $6, ready = $7, size_bytes = $8, used_at = now() RETURNING id",
    )
    .bind(u.session_id)
    .bind(b.title_id)
    .bind(b.episode_id)
    .bind(v.id)
    .bind(&key)
    .bind(Db(&c.ask))
    .bind(have.is_some())
    .bind(size)
    .fetch_one(&st.db)
    .await?;
    if let Some(Some(old)) = old.filter(|o| *o != key) {
        offline::forget(&st, &old).await?;
    }
    let episode = match b.episode_id {
        Some(e) => Some(catalog::episode(&st.db, u.id, e).await?),
        None => None,
    };
    if let (Some(key), None) = (&key, have) {
        let name = episode.as_ref().map_or_else(|| c.card.title.clone(), |e| format!("{} · S{}E{}", c.card.title, e.season, e.number));
        offline::queue(&st, key, format!("Копия для устройства: {name}"), decision.video == How::Transcode).await?;
    }
    let state = json!(copy(&st, &u, id).await?);
    let session = pack(&st, &u, id, c, episode, json!(decision)).await?;
    let mut out = state;
    merge(&mut out, json!({"session": session}));
    Ok(Json(out))
}

/// Всё, что плеер спросил бы у сервера: та же форма, что у сеанса просмотра, но адреса — этой копии.
async fn pack(st: &AppState, u: &User, id: Uuid, c: Choice, episode: Option<catalog::Episode>, decision: Value) -> AppResult<Value> {
    let base = format!("/api/offline/{id}");
    let mut v = c.version;
    let (prev, next) = match &episode {
        Some(e) => catalog::neighbours(&st.db, u.id, e.id, c.card.id, v.id).await?,
        None => (None, None),
    };
    let position = match &episode {
        Some(e) => e.position_ms,
        None => film_place(&st.db, u.id, c.card.id).await?,
    };
    // В копии одна озвучка и только те субтитры, что текстом
    v.audio.retain(|a| Some(a.id) == c.audio);
    let burned = c.subtitle.filter(|_| c.ask.burn.is_some());
    v.subtitles.retain(|s| s.format != "bitmap" || Some(s.id) == burned);
    let subtitles: Vec<Value> = v
        .subtitles
        .iter()
        .map(|s| {
            let mut x = json!(s);
            merge(&mut x, json!({"vttUrl": (s.format != "bitmap").then(|| format!("{base}/subs/{}.vtt", s.id))}));
            x
        })
        .collect();
    let mut storyboard: Option<Value> =
        sqlx::query_scalar("SELECT storyboard FROM files WHERE id = $1").bind(v.id).fetch_one(&st.db).await?;
    if let Some(s) = &mut storyboard {
        merge(s, json!({"url": format!("{base}/board/{{n}}.jpg")}));
    }
    let (markers, skip) = (markers(st, v.id).await?, skips(&u.settings(), &c.set.prefs));
    let (version, duration) = (v.id, v.duration_ms);
    let versions = tracks::for_user(vec![v], u);
    Ok(json!({
        "id": id, "title": c.card, "episode": episode, "next": next, "prev": prev, "streaming": false, "mode": "direct", "url": format!("{base}/file"),
        "decision": decision, "quality": c.ask.quality, "qualities": [c.ask.quality], "durationMs": duration,
        "positionMs": if position > duration - 5000 { 0 } else { position }, "version": versions[0], "versions": versions,
        "selection": {"versionId": version, "audioTrackId": c.audio, "subtitleTrackId": c.subtitle}, "subtitles": subtitles, "fonts": [],
        "burnedSubtitleId": burned, "markers": markers, "skip": skip, "storyboard": storyboard,
    }))
}

/// Приложение забрало копию или передумало.
async fn remove(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    let key: Option<Option<String>> = sqlx::query_scalar("DELETE FROM offline WHERE id = $1 AND session_id = $2 RETURNING key")
        .bind(id)
        .bind(u.session_id)
        .fetch_optional(&st.db)
        .await?;
    if let Some(Some(key)) = key {
        offline::forget(&st, &key).await?;
    }
    Ok(StatusCode::NO_CONTENT)
}

// ─── Выдача ───

struct Held {
    file: Uuid,
    /// None — ещё готовится
    path: Option<PathBuf>,
}
/// Права сверяются на каждом запросе: копию могли заказать раньше, чем доступ закрыли.
async fn held(st: &AppState, u: &User, id: Uuid) -> AppResult<Held> {
    if !u.can_offline() {
        return Err(AppError::Forbidden("скачивать на устройство вам не открыто: это решает администратор"));
    }
    type Row = (Uuid, Uuid, Option<String>, bool, String);
    let (title, file, key, ready, source): Row = sqlx::query_as(
        "UPDATE offline o SET used_at = now() FROM files f WHERE o.id = $1 AND o.session_id = $2 AND f.id = o.file_id RETURNING o.title_id, o.file_id, o.key, o.ready, f.path",
    )
    .bind(id)
    .bind(u.session_id)
    .fetch_one(&st.db)
    .await?;
    access::title(&st.db, u, title).await?;
    let path = ready.then(|| key.map_or_else(|| source.into(), |k| offline::path(st, &k)));
    Ok(Held { file, path })
}

/// Файл целиком, прерванное продолжается по Range. Ещё не готов — немного ждёт и отвечает 503: приложение спросит снова.
async fn file(
    State(st): State<AppState>,
    Viewer(u): Viewer,
    ClientIp(ip): ClientIp,
    Path(id): Path<Uuid>,
    req: Request,
) -> AppResult<Response> {
    let until = Instant::now() + WAIT;
    let path = loop {
        if let Some(p) = held(&st, &u, id).await?.path {
            break p;
        }
        if copy(&st, &u, id).await?.state == "failed" {
            return Err(AppError::Conflict {
                code: "offline_failed", message: "сервер не смог подготовить это видео".into()
            });
        }
        if Instant::now() > until {
            return Err(AppError::Unavailable("копия ещё готовится".into()));
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    };
    let whole = resumable(&path, req, Some("video/mp4")).await?;
    if at_home(ip) {
        return Ok(whole);
    }
    let (mut free, mut asked, mut busy) = (Instant::now(), None::<Instant>, false);
    Ok(whole.map(|b| {
        axum::body::Body::from_stream(b.into_data_stream().then(move |chunk: Result<Bytes, _>| {
            let now = Instant::now();
            if asked.is_none_or(|t| t.elapsed() > Duration::from_secs(1)) {
                asked = Some(now);
                busy = !st.sessions.live().is_empty();
            }
            free = free.max(now);
            if let (true, Ok(c)) = (busy, &chunk) {
                free += Duration::from_secs_f64(c.len() as f64 / PACE);
            }
            let at = free;
            async move {
                tokio::time::sleep_until(at.into()).await;
                chunk
            }
        }))
    }))
}

async fn subtitle(
    State(st): State<AppState>,
    Viewer(u): Viewer,
    Path((id, name)): Path<(Uuid, String)>,
    req: Request,
) -> AppResult<Response> {
    let track: Uuid = name.strip_suffix(".vtt").and_then(|t| t.parse().ok()).ok_or(AppError::NotFound)?;
    held(&st, &u, id).await?;
    let (title, episode, file): (Uuid, Option<Uuid>, Uuid) =
        sqlx::query_as("SELECT title_id, episode_id, file_id FROM offline WHERE id = $1").bind(id).fetch_one(&st.db).await?;
    let set = tracks::load(&st.db, &u, title, episode).await?;
    let sub = set.version(file)?.subtitles.iter().find(|s| s.id == track && s.format != "bitmap").ok_or(AppError::NotFound)?;
    serve_file(&text(&st, sub.file_id, track, "vtt").await?, req, Some("text/vtt; charset=utf-8"), "private, no-cache").await
}
async fn board(State(st): State<AppState>, Viewer(u): Viewer, Path((id, n)): Path<(Uuid, String)>, req: Request) -> AppResult<Response> {
    let n: u32 = n.strip_suffix(".jpg").and_then(|n| n.parse().ok()).ok_or(AppError::NotFound)?;
    sheet(&st, held(&st, &u, id).await?.file, n, req).await
}

// ─── Место остановки ───

/// Просмотр без сети. Часы устройства могут врать, поэтому время — «столько назад».
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Seen {
    title_id: Uuid,
    episode_id: Option<Uuid>,
    /// Нет — ничего нового, только спрашивает, где остановились другие
    place: Option<Place>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Place {
    position_ms: i64,
    duration_ms: i64,
    #[serde(default)]
    watched: bool,
    ago_ms: i64,
    version_id: Uuid,
    /// Этот просмотр в журнале: повторная отправка его не удвоит
    log_id: Uuid,
    #[serde(default)]
    watched_ms: i64,
    #[serde(default)]
    platform: String,
}
#[derive(Deserialize)]
struct SyncBody {
    items: Vec<Seen>,
}
const DAY_MS: i64 = 24 * 3600 * 1000;

/// Принимает места, поставленные без сети, и отвечает, как обстоит дело теперь: свежее побеждает.
async fn sync(State(st): State<AppState>, Viewer(u): Viewer, Body(b): Body<SyncBody>) -> AppResult<Json<Vec<Value>>> {
    if b.items.len() > 1000 {
        return Err(bad("слишком много мест за раз"));
    }
    let rules = st.settings().await?.playback;
    let mut out = Vec::with_capacity(b.items.len());
    for s in b.items {
        let known: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM titles t WHERE t.id = $1 AND ($2::uuid IS NULL OR EXISTS (SELECT 1 FROM episodes e WHERE e.id = $2 AND e.title_id = t.id)))")
            .bind(s.title_id).bind(s.episode_id).fetch_one(&st.db).await?;
        let open = known && access::title(&st.db, &u, s.title_id).await.is_ok();
        let mut now = json!({"titleId": s.title_id, "episodeId": s.episode_id, "closed": known && !open});
        if open {
            if let Some(p) = &s.place {
                accept(&st, &u, &s, p, &rules).await?;
            }
            let state: Option<(i64, bool, i64)> = sqlx::query_as(
                "SELECT position_ms, watched, greatest(0, extract(epoch FROM now() - updated_at) * 1000)::bigint FROM watch_state WHERE user_id = $1 AND title_id = $2 AND episode_id IS NOT DISTINCT FROM $3",
            )
            .bind(u.id)
            .bind(s.title_id)
            .bind(s.episode_id)
            .fetch_optional(&st.db)
            .await?;
            if let Some((position, watched, ago)) = state {
                merge(&mut now, json!({"positionMs": position, "watched": watched, "agoMs": ago}));
            }
        }
        out.push(now);
    }
    Ok(Json(out))
}
async fn accept(st: &AppState, u: &User, s: &Seen, p: &Place, rules: &crate::settings::Playback) -> AppResult<()> {
    let duration = p.duration_ms.clamp(0, 7 * DAY_MS);
    let position = p.position_ms.clamp(0, duration);
    let (ago, watched) = (p.ago_ms.clamp(0, 365 * DAY_MS), p.watched_ms.clamp(0, DAY_MS));
    let done = p.watched || rules.done(position, duration);
    if done || !rules.too_early(position, duration) {
        stopped(&st.db, (u.id, s.title_id, s.episode_id), p.version_id, (position, duration), done, ago).await?;
        st.hub.shelves(&[u.id]);
    }
    if watched > 0 {
        let platform: String = p.platform.chars().filter(char::is_ascii_alphanumeric).take(20).collect();
        sqlx::query(
            "INSERT INTO watch_log (id, user_id, title_id, episode_id, file_id, platform, watched_ms, completed, started_at, ended_at)
             VALUES ($1, $2, $3, $4, (SELECT id FROM files WHERE id = $5), $6, $7, $8, now() - make_interval(secs => ($7 + $9) / 1000.0), now() - make_interval(secs => $9 / 1000.0))
             ON CONFLICT (id) DO UPDATE SET watched_ms = greatest(watch_log.watched_ms, $7), completed = watch_log.completed OR $8, ended_at = greatest(watch_log.ended_at, excluded.ended_at)
             WHERE watch_log.user_id = $2",
        )
        .bind(p.log_id)
        .bind(u.id)
        .bind(s.title_id)
        .bind(s.episode_id)
        .bind(p.version_id)
        .bind(platform)
        .bind(watched)
        .bind(done)
        .bind(ago)
        .execute(&st.db)
        .await?;
    }
    Ok(())
}
