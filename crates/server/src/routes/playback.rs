//! Воспроизведение: подготовка сеанса, выдача видео и отчёты о просмотре.

use std::{
    collections::HashMap,
    path::{Path as FsPath, PathBuf},
    sync::{Arc, atomic::Ordering},
    time::Duration,
};

use axum::{
    Json, Router,
    body::Bytes,
    extract::{Path, Query, Request, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{delete, get, post, put},
};
use futures_util::StreamExt;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::types::Json as Db;
use tower::ServiceExt;
use tower_http::services::ServeFile;
use uuid::Uuid;

use super::{
    catalog::{self, cards},
    double, files,
    tracks::{self, Set, Version},
};
use crate::{
    AppState,
    auth::{Admin, ClientIp, Settings, User, Viewer, at_home, merge},
    error::{AppError, AppResult, Body, bad},
    flow::{Health, Trouble},
    images,
    library::{analyze, analyze::subs_dir, frames, streaming, subs_auto},
    limits::Limits,
    media::{
        decide::{self, Caps, Decision, How},
        hw,
        play::{AHEAD, AudioPlan, BUSY, Caption, NewSession, Plan, SUB_PART_MS, Session, VideoPlan, now_ms},
        probe::Chapter,
    },
    playing, plugins,
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/playback", post(create))
        .route("/api/playback/{id}", delete(stop))
        .route("/api/playback/{id}/progress", post(progress))
        .route("/api/playback/{id}/stop", post(beacon))
        .route("/api/playback/{id}/torrent", get(torrent))
        .route("/api/titles/{id}/torrent", get(torrent_of))
        .route("/api/versions/{id}/audio-offset", put(audio_offset))
        .route("/api/versions/{id}/markers", put(set_markers))
}
/// Адреса для плеера: ключ — случайный id сеанса, потому что `<video>` и AVPlayer не шлют заголовков.
pub fn media() -> Router<AppState> {
    Router::new()
        .route("/api/playback/{id}/file", get(file))
        .route("/api/playback/{id}/hls/master.m3u8", get(master))
        .route("/api/playback/{id}/hls/{rendition}/{part}", get(hls))
        .route("/api/playback/{id}/subs/{name}", get(subtitle))
        .route("/api/playback/{id}/fonts/{name}", get(font))
        .route("/api/playback/{id}/board/{n}", get(board))
        .route("/api/playback/{id}/frame/{n}", get(frame))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateBody {
    title_id: Uuid,
    episode_id: Option<Uuid>,
    /// Трейлер или другой бонус тайтла вместо него самого
    extra_id: Option<Uuid>,
    version_id: Option<Uuid>,
    /// Раздача, которую только что выбрали: играет её файл, даже если он ещё не прочитан
    release_id: Option<Uuid>,
    audio_track_id: Option<Uuid>,
    #[serde(default, deserialize_with = "double")]
    subtitle_track_id: Option<Option<Uuid>>,
    quality: Option<String>,
    caps: Caps,
}

async fn create(
    State(st): State<AppState>,
    Viewer(u): Viewer,
    ClientIp(ip): ClientIp,
    Body(b): Body<CreateBody>,
) -> AppResult<Json<Value>> {
    let card = cards(&st.db, &u, &[b.title_id]).await?.pop().ok_or(AppError::NotFound)?;
    let _seat = match st.sessions.reserve(&u) {
        Ok(seat) => seat,
        Err(busy) => {
            let playing = playing::list(&st, busy).await?;
            let limit = u.limits().streams;
            return Err(AppError::Limit {
                code: "streams_limit",
                message: "предел одновременных просмотров: остановите что-нибудь на другом устройстве".into(),
                details: json!({"limit": limit, "playing": playing}),
            });
        }
    };
    let limits = u.limits();
    // Предел качества — это как экран поменьше: версия подбирается и ужимается по тем же правилам
    let mut caps = b.caps.clone();
    caps.max_height = limits.height.into_iter().chain(caps.max_height).min();
    let episode_id = match (card.kind.as_str(), b.episode_id) {
        ("movie", _) => None,
        _ if b.extra_id.is_some() => None,
        (_, Some(e)) => Some(e),
        _ => catalog::target(&st.db, u.id, b.title_id).await?.and_then(|t| t.episode_id),
    };
    let extra = match b.extra_id {
        Some(x) => Some(files::extras(&st.db, &u, b.title_id).await?.into_iter().find(|e| e.id == x).ok_or(AppError::NotFound)?),
        None => None,
    };
    let mut set = match &extra {
        Some(x) => tracks::of_extra(&st.db, &u, b.title_id, x.id).await?,
        None => tracks::load(&st.db, &u, b.title_id, episode_id).await?,
    };
    // Раздачу выбрали сейчас или раньше для других серий. Её файл мог быть ещё не прочитан: тогда среди версий его нет
    let mut chosen = None;
    if let Some(release) = b.release_id.or(set.prefs.release).filter(|_| extra.is_none() && b.version_id.is_none())
        && let Some(file) = streaming::file_of(&st, release, b.title_id, episode_id).await?
    {
        if set.version(file).is_err() {
            match streaming::open(&st, file).await {
                Ok(_) => set = tracks::load(&st.db, &u, b.title_id, episode_id).await?,
                // Просили именно её — так и говорим. Помним с прошлых серий — есть из чего играть и без неё
                Err(e) if b.release_id.is_some() || set.versions.is_empty() => return Err(e),
                Err(e) => tracing::info!(%file, error = ?e, "the chosen release does not answer, another version plays"),
            }
        }
        chosen = b.release_id.is_some().then_some(file).filter(|f| set.version(*f).is_ok());
    }
    if set.versions.is_empty() && streaming::open_any(&st, b.title_id, episode_id).await? {
        set = tracks::load(&st.db, &u, b.title_id, episode_id).await?;
    }
    let auto = set.select(&u, Some(&caps));
    let version_id = b.version_id.filter(|_| extra.is_none()).or(chosen).or(auto.version_id).ok_or(AppError::NotFound)?;
    set.version(version_id)?;
    let torrent = streaming::open(&st, version_id).await?;
    if torrent.as_ref().is_some_and(|t| t.fresh) {
        set = tracks::load(&st.db, &u, b.title_id, episode_id).await?;
    }
    let version = set.version(version_id)?.clone();
    let settings = u.settings();

    // Дорожки: выбранные явно, иначе по настройкам для этой версии
    let own = tracks::pick_audio(&version, &settings, &set.prefs, set.original_lang.as_deref());
    let audio = match b.audio_track_id {
        Some(id) => version.audio.iter().find(|a| a.id == id).or(own),
        None => own,
    };
    let audio_id = audio.map(|a| a.id);
    let subtitle_id = match b.subtitle_track_id {
        Some(Some(id)) => version.subtitles.iter().find(|s| s.id == id).map(|s| s.id),
        Some(None) => None,
        None => tracks::pick_subtitle(&version, &settings, &set.prefs, audio),
    };
    // Основная для всего тайтла — выбранная человеком, а не подобранная
    let audio_kept = set.prefs.audio_index.is_some() && own.is_some_and(|o| audio_id == Some(o.id) && tracks::is_kept(&set.prefs, o));
    // Озвучка трейлера о вкусах не говорит
    if extra.is_none() {
        remember(
            &st,
            &u,
            b.title_id,
            &set,
            &version,
            b.audio_track_id.filter(|a| own.map(|o| o.id) != Some(*a)),
            b.subtitle_track_id.filter(|s| *s != tracks::pick_subtitle(&version, &settings, &set.prefs, audio)),
        )
        .await?;
        if chosen.is_some() || b.version_id.is_some_and(|v| Some(v) != auto.version_id) {
            let patch = json!({"versionHeight": version.height, "release": version.release});
            catalog::save_prefs(&st.db, u.id, b.title_id, patch).await?;
        }
    }

    st.sessions.release(u.session_id);
    let quality = b.quality.clone().unwrap_or_else(|| settings.quality.clone());
    if !["original", "1080", "720", "480"].contains(&quality.as_str()) {
        return Err(bad("неизвестное качество"));
    }
    let burn = subtitle_id.and_then(|id| version.subtitles.iter().find(|s| s.id == id)).filter(|s| s.format == "bitmap");
    if burn.is_some_and(|s| s.external) {
        return Err(bad("графические субтитры отдельным файлом пока не поддерживаются"));
    }
    let own = &settings.player.max_bitrate;
    let bitrate = if at_home(ip) { own.home } else { own.away };
    let ask = Ask { quality: &quality, audio: audio_id, burn: burn.map(|s| s.idx), bitrate, limits: &limits, whole: false };
    let (decision, mut plan) = decide_plan(&st, &version, &caps, ask).await?;
    // Пропавший диск лучше заметить сейчас, чем показать крутящийся кружок
    if torrent.is_none() {
        tokio::fs::metadata(&version_path(&version))
            .await
            .map_err(|_| AppError::Unavailable("файл сейчас недоступен: диск отключён?".into()))?;
    }
    plan.selected_audio = audio_id;

    let markers = if extra.is_some() { vec![] } else { markers(&st, version.id).await? };
    let credits_ms = markers
        .iter()
        .filter(|m| matches!(m["type"].as_str(), Some("ending" | "credits")))
        .filter_map(|m| m["startMs"].as_i64())
        .filter(|s| *s > version.duration_ms * 7 / 10)
        .min();
    let episode = match episode_id {
        Some(e) => Some(catalog::episode(&st.db, u.id, e).await?),
        None => None,
    };
    let (prev, next) = match episode_id {
        Some(e) => catalog::neighbours(&st.db, u.id, e, b.title_id, version.id).await?,
        None => (None, None),
    };
    let position_ms = match &episode {
        Some(e) => e.position_ms,
        None if extra.is_some() => 0,
        None => film_place(&st.db, u.id, b.title_id).await?,
    };
    let position_ms = if position_ms > version.duration_ms - 5000 { 0 } else { position_ms };

    // Шрифты нужны только ASS и только тем, кто рисует его сам
    let fonts: Vec<(Uuid, Option<String>)> = if b.caps.ass && version.subtitles.iter().any(|s| s.format == "ass") {
        sqlx::query_as("SELECT id, title FROM tracks WHERE file_id = $1 AND kind = 'attachment' ORDER BY idx")
            .bind(version.id)
            .fetch_all(&st.db)
            .await?
            .into_iter()
            .filter(|f: &(Uuid, Option<String>)| analyze::is_font(f.1.as_deref()))
            .collect()
    } else {
        vec![]
    };
    let texts: HashMap<Uuid, Uuid> = version
        .subtitles
        .iter()
        .filter(|s| s.format != "bitmap")
        .map(|s| (s.id, s.file_id))
        .chain(fonts.iter().map(|f| (f.0, version.id)))
        .collect();

    let captions = version
        .subtitles
        .iter()
        .filter(|s| s.format != "bitmap")
        .map(|s| Caption {
            track_id: s.id,
            name: s.title.as_ref().map_or_else(|| s.lang_name.clone(), |t| format!("{} · {t}", s.lang_name)),
            lang: s.lang.clone(),
        })
        .collect();

    let direct = decision.video == How::Direct;
    let log_id = sqlx::query_scalar(
        "SELECT id FROM watch_log WHERE user_id = $1 AND title_id = $2 AND episode_id IS NOT DISTINCT FROM $3 AND NOT completed AND ended_at > now() - interval '3 hours' ORDER BY ended_at DESC LIMIT 1",
    )
    .bind(u.id)
    .bind(b.title_id)
    .bind(episode_id)
    .fetch_optional(&st.db)
    .await?;
    let session = Session::new(
        NewSession {
            log_id,
            login: u.session_id,
            user_id: u.id,
            user_name: u.name.clone(),
            title_id: b.title_id,
            title: card.title.clone(),
            episode_id,
            episode: extra.as_ref().map(|x| x.title.clone()).or_else(|| episode.as_ref().map(|e| format!("S{}E{}", e.season, e.number))),
            extra: extra.is_some(),
            file_id: version.id,
            platform: b.caps.platform.clone(),
            decision: decision.clone(),
            plan,
            subtitle: subtitle_id,
            texts,
            torrent,
            captions,
            credits_ms,
            position_ms,
        },
        &st.config.data_dir.join("play"),
    );
    session.obey(&u);
    let session = st.sessions.insert(session);
    let base = format!("/api/playback/{}", session.id);
    let subtitles: Vec<Value> = version.subtitles.iter().map(|s| {
        let mut v = json!(s);
        let text = s.format != "bitmap";
        merge(&mut v, json!({"partMs": session.in_parts(s.id).then_some(SUB_PART_MS), "vttUrl": text.then(|| format!("{base}/subs/{}.vtt", s.id)), "assUrl": (s.format == "ass").then(|| format!("{base}/subs/{}.ass", s.id))}));
        v
    }).collect();
    let (storyboard, Db(chapters), pictures): (Option<Value>, Db<Vec<Chapter>>, Vec<Uuid>) =
        sqlx::query_as("SELECT storyboard, chapters, chapter_images FROM files WHERE id = $1").bind(version.id).fetch_one(&st.db).await?;
    let storyboard = match storyboard {
        Some(mut s) => {
            merge(&mut s, json!({"url": format!("{base}/board/{{n}}.jpg")}));
            Some(s)
        }
        // Листов ещё нет: каждый кадр — свой лист, и сервер снимает его по вопросу
        None if st.settings().await?.storyboards_enabled => frames::spec(&st, version.id).await?.map(|x| {
            let mut s = x.board(1, 1);
            merge(&mut s, json!({"url": format!("{base}/frame/{{n}}.jpg")}));
            s
        }),
        None => None,
    };
    // Одна глава на весь фильм ничего не делит
    let chapters: Vec<Value> = if chapters.len() < 2 || extra.is_some() {
        vec![]
    } else {
        let title = |c: &Chapter| Some(c.title.trim().to_string()).filter(|t| !t.is_empty());
        let each =
            |(i, c): (usize, &Chapter)| json!({"startMs": c.start_ms, "title": title(c), "image": images::url(pictures.get(i).copied())});
        chapters.iter().enumerate().map(each).collect()
    };
    let skip = skips(&settings, &set.prefs);
    let versions = tracks::for_user(set.versions, &u);
    // Нужных субтитров нет вовсе — поищем, пока человек смотрит
    if extra.is_none()
        && let Some(lang) = tracks::lacks_subtitle(&version, &settings, &set.prefs, audio).filter(|_| b.subtitle_track_id != Some(None))
        && st.settings().await?.auto_subtitles
        && plugins::finds_subtitles(&st.db).await?
    {
        subs_auto::look(&st, &u, session.clone(), lang);
    }
    let find_subtitles = extra.is_none() && u.has("downloader") && plugins::finds_subtitles(&st.db).await?;
    Ok(Json(json!({
        "id": session.id, "title": card, "episode": episode, "next": next, "prev": prev,
        "streaming": session.torrent.is_some(), "mode": if direct { "direct" } else { "hls" },
        "url": if direct { format!("{base}/file") } else { format!("{base}/hls/master.m3u8") },
        "decision": decision, "quality": quality, "qualities": decide::qualities(version.quality).into_iter().filter(|q| decide::quality_height(q).is_none_or(|h| limits.height.is_none_or(|l| h <= l))).collect::<Vec<_>>(), "durationMs": version.duration_ms, "positionMs": position_ms,
        "version": versions.iter().find(|v| v.id == version.id), "versions": versions,
        "selection": {"versionId": version.id, "audioTrackId": audio_id, "subtitleTrackId": subtitle_id}, "audioKept": audio_kept,
        "subtitles": subtitles, "findSubtitles": find_subtitles, "fonts": fonts.iter().map(|f| format!("{base}/fonts/{}.ttf", f.0)).collect::<Vec<_>>(),
        "burnedSubtitleId": burn.map(|s| s.id), "markers": markers, "chapters": chapters, "skip": skip,
        "extra": extra.map(|x| json!({"id": x.id, "title": x.title, "kind": x.kind})),
        "storyboard": storyboard,
    })))
}

pub async fn film_place(db: &sqlx::PgPool, user: Uuid, title: Uuid) -> sqlx::Result<i64> {
    let at = sqlx::query_scalar("SELECT position_ms FROM watch_state WHERE user_id = $1 AND title_id = $2 AND episode_id IS NULL");
    Ok(at.bind(user).bind(title).fetch_optional(db).await?.unwrap_or(0))
}
/// Что пропускать: общие настройки, а поверх — выбранное для этого тайтла.
pub fn skips(settings: &Settings, prefs: &tracks::Prefs) -> Value {
    let mut skip = json!(settings.skip);
    if let Some(Value::Object(own)) = prefs.skip.clone() {
        merge(&mut skip, Value::Object(own.into_iter().filter(|(_, v)| !v.is_null()).collect()));
    }
    skip
}

fn version_path(v: &Version) -> PathBuf {
    PathBuf::from(v.path.as_deref().unwrap_or_default())
}

/// Чего хочет человек.
pub struct Ask<'a> {
    pub quality: &'a str,
    pub audio: Option<Uuid>,
    pub burn: Option<i32>,
    /// Его предел, бит/с; предел сервера — отдельно
    pub bitrate: Option<i64>,
    pub limits: &'a Limits,
    /// Файл целиком, а не сейчас и по кускам: границы кусков не нужны, а занятый сервер — не отказ
    pub whole: bool,
}
pub async fn decide_plan(st: &AppState, v: &Version, caps: &Caps, ask: Ask<'_>) -> AppResult<(Decision, Plan)> {
    let Ask { quality, audio, burn, bitrate, limits, whole } = ask;
    let s = st.settings().await?;
    let limit = bitrate.into_iter().chain(s.playback.max_bitrate).min();
    let path = version_path(v);
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    let target = decide::quality_height(quality);
    let over = limits.height.filter(|h| *h < v.quality);
    let mut blocker =
        over.map(|h| format!("вам открыто качество до {h}p")).or_else(|| decide::video_blocker(&v.input, caps, target, burn.is_some()));
    if blocker.is_none() && limit.is_some_and(|l| v.bitrate.is_some_and(|b| b > l)) {
        blocker = Some("битрейт файла выше разрешённого".into());
    }
    let own_audio = v.audio.iter().find(|a| Some(a.id) == audio);
    let copied = |a: &tracks::Audio| decide::audio_copy(&a.codec, a.channels, a.external, caps);
    let audio_how = match own_audio {
        Some(a) if copied(a) => How::Copy,
        Some(_) => How::Transcode,
        None => How::Copy,
    };
    let mut plan = Plan {
        path,
        start_ms: v.start_ms,
        duration_ms: v.duration_ms,
        width: v.width,
        height: v.height,
        fps: v.fps,
        hdr: v.hdr.clone(),
        bitrate: v.bitrate,
        video: VideoPlan::Copy { hevc: v.codec == "hevc", keyframes: vec![] },
        audio: v
            .audio
            .iter()
            .map(|a| AudioPlan {
                boost: if !copied(a) && a.channels > 2 && caps.max_channels.unwrap_or(2) <= 2 { s.playback.stereo_boost } else { 1.0 },
                track_id: a.id,
                path: a.path.clone().into(),
                stream: a.idx,
                start_ms: a.start_ms,
                offset_ms: a.offset_ms,
                copy: copied(a),
                codec: a.codec.clone(),
                channels: if copied(a) { a.channels } else { a.channels.clamp(1, caps.max_channels.unwrap_or(2).clamp(2, 6)) },
                lang: a.lang.clone(),
                name: a
                    .studio
                    .clone()
                    .or_else(|| a.title.clone())
                    .map_or_else(|| a.lang_name.clone(), |n| format!("{} · {n}", a.lang_name)),
            })
            .collect(),
        selected_audio: audio,
        max_transcodes: 0,
        // Без ограничения сервер готовит всё сразу, и место на диске под это нужно
        ahead: if s.playback.throttle { AHEAD } else { usize::MAX / 2 },
    };
    let audio_plays =
        own_audio.is_none_or(|a| !a.external && caps.audio.contains(&a.codec) && a.channels <= caps.max_channels.unwrap_or(2).max(2));
    if blocker.is_none() && audio_plays && decide::direct_ok(&v.input, &ext, caps) {
        return Ok((Decision { video: How::Direct, audio: How::Direct, reason: None }, plan));
    }
    if blocker.is_none() && !whole {
        let mut keyframes: Vec<i32> = sqlx::query_scalar::<_, Option<Vec<i32>>>("SELECT keyframes FROM files WHERE id = $1")
            .bind(v.id)
            .fetch_one(&st.db)
            .await?
            .unwrap_or_default();
        if keyframes.is_empty() {
            // Файл только что добавлен: считаем сейчас, но человека долго не держим
            // Файл раздачи целиком не прочитать: есть только оглавление
            let found = async {
                if v.streaming {
                    analyze::indexed(st, &plan.path, v.start_ms).await
                } else {
                    analyze::keyframes(st, &plan.path, v.start_ms).await
                }
            };
            if let Ok(Ok(k)) = tokio::time::timeout(Duration::from_secs(8), found).await {
                sqlx::query("UPDATE files SET keyframes = $2 WHERE id = $1").bind(v.id).bind(&k).execute(&st.db).await?;
                keyframes = k;
            }
        }
        if keyframes.is_empty() {
            blocker = Some(
                if v.streaming {
                    "в файле раздачи нет оглавления"
                } else {
                    "файл ещё готовится, поэтому пока перекодируется"
                }
                .into(),
            );
        } else {
            plan.video = VideoPlan::Copy { hevc: v.codec == "hevc", keyframes };
        }
    }
    let reason = match (&blocker, own_audio) {
        (Some(b), _) => Some(b.clone()),
        (None, Some(a)) if audio_how == How::Transcode && a.external => Some("озвучка из отдельного файла".into()),
        (None, Some(a)) if audio_how == How::Transcode => Some(format!(
            "звук {} {}",
            a.codec.to_uppercase(),
            if caps.audio.contains(&a.codec) {
                "сводится под ваши колонки"
            } else {
                "не поддерживается устройством"
            }
        )),
        _ => None,
    };
    let video = if let Some(why) = &blocker {
        if !limits.transcode {
            return Err(AppError::Conflict {
                code: "transcode_off",
                message: format!("этот файл пришлось бы перекодировать ({why}), а вам это закрыто: выберите другую версию или устройство"),
            });
        }
        plan.max_transcodes = s.max_transcodes.max(1);
        if !whole && st.sessions.transcodes() >= plan.max_transcodes {
            return Err(AppError::Unavailable(BUSY.into()));
        }
        // Без явного выбора 4K не перекодируем в 4K: это не по силам домашнему серверу
        let highest = v.quality.min(target.unwrap_or(1080)).min(caps.max_height.unwrap_or(i32::MAX));
        let (step, kbps) = decide::fit(highest, limit);
        // «720p» широкого кадра — 1280×536, а не 1720×720
        let frame = decide::frame(v.width, v.height);
        let height = if step < frame { v.height * step / frame } else { v.height };
        plan.video = VideoPlan::Transcode {
            height: height / 2 * 2,
            source_height: v.height,
            // Dolby Vision без пересчёта смотреть нельзя вовсе: здесь настройка выбирает только способ
            tone: (v.hdr.is_some() && (s.playback.tone_mapping == "auto" || v.hdr.as_deref() == Some("dv")))
                .then(|| s.playback.tone_mapping_algorithm.clone()),
            burn,
            encoder: hw::pick(&s.hwaccel).await,
            kbps,
            tune: hw::Tune { hevc: s.playback.hevc_output && caps.video.iter().any(|c| c == "hevc"), ..(&s.playback).into() },
        };
        How::Transcode
    } else {
        How::Copy
    };
    Ok((Decision { video, audio: audio_how, reason }, plan))
}

/// Явный выбор дорожек запоминается для тайтла: следующая серия начнётся так же.
async fn remember(
    st: &AppState,
    u: &User,
    title: Uuid,
    set: &Set,
    v: &Version,
    audio: Option<Uuid>,
    subtitle: Option<Option<Uuid>>,
) -> AppResult<()> {
    let mut patch = json!({});
    if let Some(a) = audio.and_then(|id| v.audio.iter().find(|a| a.id == id)) {
        merge(&mut patch, tracks::audio_prefs(v, a));
    }
    match subtitle {
        Some(None) => merge(&mut patch, json!({"subtitleMode": "off"})),
        Some(Some(id)) => {
            if let Some(s) = v.subtitles.iter().find(|s| s.id == id) {
                merge(&mut patch, json!({"subtitleLang": s.lang, "subtitleMode": if s.forced { "forced" } else { "always" }}));
            }
        }
        None => {}
    }
    if patch != json!({}) && patch != json!(set.prefs) {
        catalog::save_prefs(&st.db, u.id, title, patch).await?;
    }
    Ok(())
}

type MarkerRow = (Uuid, String, i64, i64, f32, String);
pub async fn markers(st: &AppState, file: Uuid) -> AppResult<Vec<Value>> {
    let rows: Vec<MarkerRow> =
        sqlx::query_as("SELECT id, type, start_ms, end_ms, confidence, source FROM markers WHERE file_id = (SELECT coalesce(made_from, id) FROM files WHERE id = $1) ORDER BY start_ms")
            .bind(file)
            .fetch_all(&st.db)
            .await?;
    Ok(rows.into_iter().map(|(id, kind, start, end, confidence, source)| json!({"id": id, "type": kind, "startMs": start, "endMs": end, "confidence": confidence, "verified": source == "manual", "source": source})).collect())
}

// ─── Отчёты ───

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Report {
    position_ms: i64,
    state: String,
    audio_track_id: Option<Uuid>,
    #[serde(deserialize_with = "double")]
    subtitle_track_id: Option<Option<Uuid>>,
    /// Для журнала передачи: как шло видео с прошлого отчёта и — один раз — что это за устройство
    health: Option<Health>,
    about: Option<Value>,
}

/// Наибольший промежуток между отчётами, который ещё считается просмотром: клиенты шлют их раз в 10 секунд.
const MAX_GAP_MS: i64 = 30_000;

async fn report(st: &AppState, s: &Session, r: &Report) -> AppResult<()> {
    let position = r.position_ms.clamp(0, s.plan.duration_ms.max(0));
    let now = now_ms();
    let gap = now - s.reported_at.swap(now, Ordering::Relaxed);
    let plays = r.state == "playing";
    let was_playing = s.playing.swap(plays, Ordering::Relaxed);
    s.position_ms.store(position, Ordering::Relaxed);
    if plays != was_playing {
        st.hub.outbox.look();
    }
    // Просмотр трейлера — не просмотр фильма
    if s.extra {
        return Ok(());
    }
    let watched_ms = if was_playing { gap.clamp(0, MAX_GAP_MS) } else { 0 };
    let rules = st.settings().await?.playback;
    let done = r.state == "ended" || rules.done(position, s.plan.duration_ms) || s.credits_ms.is_some_and(|c| position >= c);
    if watched_ms > 0 || done {
        sqlx::query(
            "INSERT INTO watch_log (id, user_id, title_id, episode_id, file_id, audio_track_id, platform, watched_ms, completed, beside, started_at) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,now() - make_interval(secs => $8 / 1000.0))
             ON CONFLICT (id) DO UPDATE SET watched_ms = watch_log.watched_ms + $8, completed = watch_log.completed OR $9, ended_at = now(), audio_track_id = coalesce($6, watch_log.audio_track_id),
                beside = ARRAY(SELECT DISTINCT unnest(watch_log.beside || excluded.beside))",
        ).bind(s.log_id.unwrap_or(s.id)).bind(s.user_id).bind(s.title_id).bind(s.episode_id).bind(s.file_id).bind(r.audio_track_id.or(s.plan.selected_audio)).bind(&s.platform).bind(watched_ms).bind(done).bind(st.rooms.beside(s.user_id, s.title_id)).execute(&st.db).await?;
    }
    if done || plays != was_playing {
        st.hub.shelves(&[s.user_id]);
    }
    // Открыли и тут же закрыли — это ещё не «начал смотреть»
    if position < 5_000 && !done && watched_ms == 0 {
        return Ok(());
    }
    // Самое начало не запоминается. Кто вернулся к началу уже начатого, тот начнёт сначала
    if !done && rules.too_early(position, s.plan.duration_ms) {
        sqlx::query(sqlx::AssertSqlSafe(format!("UPDATE watch_state SET position_ms = 0, private = private OR {PRIVATE}, updated_at = now() WHERE user_id = $1 AND title_id = $2 AND episode_id IS NOT DISTINCT FROM $3 AND position_ms > 0")))
            .bind(s.user_id).bind(s.title_id).bind(s.episode_id).execute(&st.db).await?;
        return Ok(());
    }
    let of = (s.user_id, s.title_id, s.episode_id);
    Ok(stopped(&st.db, of, s.file_id, (position, s.plan.duration_ms), done, 0).await?)
}
/// Приватная ли сейчас сессия у человека `$1`: просмотренное в ней друзья не увидят.
pub const PRIVATE: &str = "coalesce((SELECT (settings->>'privateSession')::boolean FROM users WHERE id = $1), false)";

/// Где остановились `ago_ms` назад. Место, поставленное с тех пор на другом устройстве, свежее и остаётся; досмотренное — досмотрено.
pub async fn stopped(
    db: &sqlx::PgPool,
    (user, title, episode): (Uuid, Uuid, Option<Uuid>),
    file: Uuid,
    (position, duration): (i64, i64),
    done: bool,
    ago_ms: i64,
) -> sqlx::Result<()> {
    // Две серии в одном файле досматриваются вместе
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "INSERT INTO watch_state (user_id, title_id, episode_id, position_ms, duration_ms, watched, plays, updated_at, private)
         SELECT $1, $2, x.id, CASE WHEN $6 THEN 0 ELSE $4 END, $5, $6, $6::int, now() - make_interval(secs => $8 / 1000.0), {PRIVATE}
         FROM (SELECT $3::uuid AS id UNION SELECT fe.episode_id FROM file_episodes fe WHERE $6 AND $3 IS NOT NULL AND fe.file_id = $7) x
         ON CONFLICT (user_id, title_id, episode_id) DO UPDATE SET
             position_ms = CASE WHEN excluded.updated_at >= watch_state.updated_at THEN excluded.position_ms ELSE watch_state.position_ms END,
             private = CASE WHEN excluded.updated_at >= watch_state.updated_at THEN excluded.private ELSE watch_state.private END,
             duration_ms = excluded.duration_ms, plays = watch_state.plays + ($6 AND (NOT watch_state.watched OR watch_state.position_ms > 0))::int,
             watched = watch_state.watched OR $6, updated_at = greatest(excluded.updated_at, watch_state.updated_at)"
    )))
    .bind(user)
    .bind(title)
    .bind(episode)
    .bind(position)
    .bind(duration)
    .bind(done)
    .bind(file)
    .bind(ago_ms)
    .execute(db)
    .await?;
    sqlx::query("UPDATE user_titles SET hidden = false WHERE user_id = $1 AND title_id = $2 AND hidden")
        .bind(user)
        .bind(title)
        .execute(db)
        .await?;
    Ok(())
}

/// В журнал — то, что прислал плеер, и состояние раздачи в эту минуту.
async fn watch_flow(st: &AppState, s: &Session, r: &mut Report) -> Option<Trouble> {
    if let Some(about) = r.about.take() {
        s.trace.about(about);
    }
    let health = r.health.take()?;
    let torrent = match &s.torrent {
        Some(t) => st.torrents.status(&t.hash).await.ok().map(|n| json!({"downBps": n.down_bps, "peers": n.peers})),
        None => None,
    };
    s.trace.health(health, r.position_ms, torrent)
}

/// Обычный ответ пустой. Есть слова администратора — они и будут ответом.
async fn progress(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>, Body(mut r): Body<Report>) -> AppResult<Response> {
    let s = st.sessions.get(id)?;
    if s.user_id != u.id {
        return Err(AppError::NotFound);
    }
    report(&st, &s, &r).await?;
    let slow = watch_flow(&st, &s, &mut r).await;
    // Дорожку сменили в плеере
    let (audio, subtitle) = {
        let was = s.chosen.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        (r.audio_track_id.filter(|a| Some(*a) != was.0), r.subtitle_track_id.filter(|x| *x != was.1))
    };
    if !s.extra && (audio.is_some() || subtitle.is_some()) {
        let set = tracks::load(&st.db, &u, s.title_id, s.episode_id).await?;
        let version = set.version(s.file_id)?;
        remember(&st, &u, s.title_id, &set, version, audio, subtitle).await?;
        let mut now = s.chosen.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if audio.is_some() {
            now.0 = audio;
        }
        if let Some(x) = subtitle {
            now.1 = x;
        }
    }
    let message = s.message.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take();
    let found: Vec<Value> = s.all_found().iter().map(|t| subs_auto::shown(&s, t)).collect();
    if message.is_none() && slow.is_none() && found.is_empty() {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    Ok(Json(json!({"message": message, "trouble": slow, "subtitles": found})).into_response())
}

async fn stop(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    if st.sessions.peek(id)?.user_id != u.id && !u.is_admin() {
        return Err(AppError::NotFound);
    }
    st.sessions.remove(id);
    Ok(StatusCode::NO_CONTENT)
}

/// Как идёт раздача: плеер показывает это, когда ждёт данные.
async fn torrent(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>) -> AppResult<Json<Value>> {
    let s = st.sessions.peek(id)?;
    let t = s.torrent.as_ref().filter(|_| s.user_id == u.id).ok_or(AppError::NotFound)?;
    let now = st.torrents.status(&t.hash).await?;
    let size: i64 = sqlx::query_scalar("SELECT size_bytes FROM files WHERE id = $1").bind(s.file_id).fetch_one(&st.db).await?;
    Ok(Json(streaming::status(&now, t.video, size)))
}
#[derive(Deserialize)]
struct OfEpisode {
    episode: Option<Uuid>,
}
/// То же, пока сеанса ещё нет: у медленной раздачи до него бывают минуты.
async fn torrent_of(
    State(st): State<AppState>,
    Viewer(u): Viewer,
    Path(id): Path<Uuid>,
    Query(q): Query<OfEpisode>,
) -> AppResult<Json<Value>> {
    crate::access::title(&st.db, &u, id).await?;
    Ok(Json(streaming::progress(&st, id, q.episode).await?))
}

/// Прощальный запрос закрывающейся вкладки. `sendBeacon` не умеет заголовков, поэтому хватает ключа сеанса.
async fn beacon(State(st): State<AppState>, Path(id): Path<Uuid>, body: Bytes) -> AppResult<StatusCode> {
    let s = st.sessions.peek(id)?;
    if let Ok(mut r) = serde_json::from_slice::<Report>(&body) {
        r.state = "paused".into();
        report(&st, &s, &r).await?;
        watch_flow(&st, &s, &mut r).await;
    }
    st.sessions.remove(id);
    Ok(StatusCode::NO_CONTENT)
}

// ─── Правки админа ───

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct OffsetBody {
    audio_track_id: Uuid,
    offset_ms: i32,
}
async fn audio_offset(
    State(st): State<AppState>,
    Admin(_): Admin,
    Path(id): Path<Uuid>,
    Body(b): Body<OffsetBody>,
) -> AppResult<StatusCode> {
    if b.offset_ms.abs() > 600_000 {
        return Err(bad("сдвиг — не больше десяти минут"));
    }
    sqlx::query("SELECT 1 FROM files WHERE id = $1 AND kind = 'video'").bind(id).fetch_one(&st.db).await?;
    sqlx::query("SELECT 1 FROM tracks WHERE id = $1 AND kind = 'audio'").bind(b.audio_track_id).fetch_one(&st.db).await?;
    sqlx::query("INSERT INTO audio_offsets (video_file_id, track_id, offset_ms) VALUES ($1,$2,$3) ON CONFLICT (video_file_id, track_id) DO UPDATE SET offset_ms = $3").bind(id).bind(b.audio_track_id).bind(b.offset_ms).execute(&st.db).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct NewMarker {
    #[serde(rename = "type")]
    kind: String,
    start_ms: i64,
    end_ms: i64,
}
#[derive(Deserialize)]
struct MarkersBody {
    markers: Vec<NewMarker>,
}
async fn set_markers(
    State(st): State<AppState>,
    Admin(_): Admin,
    Path(id): Path<Uuid>,
    Body(b): Body<MarkersBody>,
) -> AppResult<Json<Vec<Value>>> {
    // У улучшенной версии отметки те же, что у исходной
    let id: Uuid =
        sqlx::query_scalar("SELECT coalesce(made_from, id) FROM files WHERE id = $1 AND kind = 'video'").bind(id).fetch_one(&st.db).await?;
    let good = |m: &NewMarker| {
        m.start_ms >= 0 && m.end_ms > m.start_ms && ["recap", "opening", "ending", "preview", "credits"].contains(&m.kind.as_str())
    };
    if b.markers.len() > 20 || !b.markers.iter().all(good) {
        return Err(bad("неверные отметки"));
    }
    let mut tx = st.db.begin().await?;
    sqlx::query("DELETE FROM markers WHERE file_id = $1").bind(id).execute(&mut *tx).await?;
    sqlx::query("UPDATE files SET markers_checked = true WHERE id = $1").bind(id).execute(&mut *tx).await?;
    for m in b.markers {
        sqlx::query("INSERT INTO markers (file_id, type, start_ms, end_ms, confidence, source) VALUES ($1,$2,$3,$4,1,'manual')")
            .bind(id)
            .bind(m.kind)
            .bind(m.start_ms)
            .bind(m.end_ms)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(Json(markers(&st, id).await?))
}

// ─── Выдача ───

pub async fn serve_file(path: &FsPath, req: Request, mime: Option<&'static str>, cache: &'static str) -> AppResult<Response> {
    let Ok(res) = ServeFile::new(path).oneshot(req).await;
    if res.status() == StatusCode::NOT_FOUND {
        return Err(AppError::NotFound);
    }
    let mut res = res.into_response();
    if let Some(m) = mime {
        res.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static(m));
    }
    res.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
    Ok(res)
}

async fn file(State(st): State<AppState>, Path(id): Path<Uuid>, req: Request) -> AppResult<Response> {
    let s = st.sessions.get(id)?;
    let webm = s.plan.path.extension().is_some_and(|e| e.eq_ignore_ascii_case("webm"));
    let mime = if webm { "video/webm" } else { "video/mp4" };
    if s.torrent.is_none() {
        let whole = serve_file(&s.plan.path, req, Some(mime), "private, max-age=0").await?;
        return Ok(whole.map(|b| guarded(&st, s, b.into_data_stream())));
    }
    let from = st.torrents.open(&s.plan.path, req.headers().get(header::RANGE)).await?;
    let mut res = Response::builder().status(from.status());
    for h in [header::CONTENT_LENGTH, header::CONTENT_RANGE, header::ACCEPT_RANGES] {
        if let Some(v) = from.headers().get(&h) {
            res = res.header(h, v);
        }
    }
    let res = res.header(header::CONTENT_TYPE, mime).header(header::CACHE_CONTROL, "private, max-age=0");
    Ok(res.body(guarded(&st, s, from.bytes_stream())).map_err(anyhow::Error::from)?)
}

/// Файл целиком отдаётся часами одним ответом. Просмотр закончили — обрывается и он.
fn guarded<E: Into<axum::BoxError>>(
    st: &AppState,
    s: Arc<Session>,
    data: impl futures_util::Stream<Item = Result<Bytes, E>> + Send + 'static,
) -> axum::body::Body {
    let (sessions, mut seen) = (st.sessions.clone(), now_ms());
    axum::body::Body::from_stream(data.map(move |chunk| {
        // Пока данные идут, просмотр живой; права сверяются заодно
        if now_ms() - seen > 3_000 {
            seen = now_ms();
            sessions.get(s.id)?;
        }
        if s.is_closed() {
            return Err("playback is over".into());
        }
        chunk.map_err(Into::<axum::BoxError>::into)
    }))
}

fn playlist(text: String) -> Response {
    ([(header::CONTENT_TYPE, "application/vnd.apple.mpegurl"), (header::CACHE_CONTROL, "no-store")], text).into_response()
}
#[derive(Deserialize)]
struct MasterQuery {
    /// Плейлист для системного плеера Safari
    #[serde(default)]
    native: u8,
    /// Субтитры внутри плейлиста: приложения Apple показывают их в «картинке в картинке» и по AirPlay
    #[serde(default)]
    captions: u8,
}
async fn master(State(st): State<AppState>, Path(id): Path<Uuid>, Query(q): Query<MasterQuery>) -> AppResult<Response> {
    let master = st.sessions.get(id)?.master(q.native == 1, q.captions == 1).await;
    Ok(playlist(master.map_err(|e| st.sessions.explain(id, e))?))
}
async fn hls(State(st): State<AppState>, Path((id, rendition, part)): Path<(Uuid, String, String)>) -> AppResult<Response> {
    let s: Arc<Session> = st.sessions.get(id)?;
    if let Some(text) = s.caption_playlist(&rendition).filter(|_| part == "index.m3u8") {
        return Ok(playlist(text));
    }
    let r = s.rendition(&rendition)?;
    let mime = if rendition == "v" { "video/mp4" } else { "audio/mp4" };
    let from = std::time::Instant::now();
    let data = match part.as_str() {
        "index.m3u8" => return Ok(playlist(r.playlist())),
        "init.mp4" => r.init_any().await,
        p => r.segment(p.strip_suffix(".m4s").and_then(|n| n.parse().ok()).ok_or(AppError::NotFound)?).await,
    };
    // Перемотали мимо или закрыли вкладку — такой запрос обрывается раньше, и сюда не доходит
    let said = data.as_ref().map(axum::body::Bytes::len).map_err(ToString::to_string);
    s.trace.part(
        &format!("{}/{part}", if rendition == "v" { "v" } else { "a" }),
        from.elapsed(),
        said,
        s.position_ms.load(Ordering::Relaxed),
    );
    let data = data.map_err(|e| st.sessions.explain(id, e))?;
    Ok(([(header::CONTENT_TYPE, mime), (header::CACHE_CONTROL, "private, max-age=3600")], data).into_response())
}

/// Достаёт файл, который готовит анализ. Если анализ ещё не дошёл — готовит сейчас.
async fn prepared(st: &AppState, session: Uuid, track: &str, ext: &str) -> AppResult<PathBuf> {
    let track: Uuid = track.parse().map_err(|_| AppError::NotFound)?;
    let file = st.sessions.get(session)?.text(track).ok_or(AppError::NotFound)?;
    text(st, file, track, ext).await
}
pub async fn text(st: &AppState, file: Uuid, track: Uuid, ext: &str) -> AppResult<PathBuf> {
    let path = subs_dir(st, file).join(format!("{track}.{ext}"));
    if !tokio::fs::try_exists(&path).await? {
        analyze::extract(st, file, Some(track)).await?;
    }
    Ok(path)
}
#[derive(Deserialize)]
struct Part {
    part: Option<i64>,
}
/// Кусок захватывает столько прошлого: реплика могла начаться до него.
const SUB_BACK_MS: i64 = 6_000;

async fn subtitle(
    State(st): State<AppState>,
    Path((id, name)): Path<(Uuid, String)>,
    Query(q): Query<Part>,
    req: Request,
) -> AppResult<Response> {
    let (track, ext) = name.rsplit_once('.').filter(|(_, e)| matches!(*e, "vtt" | "ass")).ok_or(AppError::NotFound)?;
    let mime = if ext == "vtt" { "text/vtt; charset=utf-8" } else { "text/x-ssa; charset=utf-8" };
    let (s, key) = (st.sessions.get(id)?, track.parse().map_err(|_| AppError::NotFound)?);
    if s.in_parts(key) {
        let at = q.part.unwrap_or(0).clamp(0, s.plan.duration_ms / SUB_PART_MS) * SUB_PART_MS;
        let idx: i32 = sqlx::query_scalar("SELECT idx FROM tracks WHERE id = $1").bind(key).fetch_one(&st.db).await?;
        let span = ((at - SUB_BACK_MS).max(0), at + SUB_PART_MS);
        let text = analyze::window(&st, &s.plan.path, idx, s.plan.start_ms, span, ext == "ass").await.map_err(|e| {
            tracing::info!(part = q.part, error = format!("{e:#}"), "subtitles are not ready yet");
            AppError::Unavailable("субтитры ещё не скачались".into())
        })?;
        return Ok(([(header::CONTENT_TYPE, mime), (header::CACHE_CONTROL, "private, max-age=3600")], text).into_response());
    }
    serve_file(&prepared(&st, id, track, ext).await?, req, Some(mime), "private, max-age=3600").await
}
async fn font(State(st): State<AppState>, Path((id, name)): Path<(Uuid, String)>, req: Request) -> AppResult<Response> {
    let path = prepared(&st, id, name.trim_end_matches(".ttf"), "ttf").await?;
    serve_file(&path, req, Some("font/ttf"), "private, max-age=86400").await
}
async fn frame(State(st): State<AppState>, Path((id, n)): Path<(Uuid, String)>, req: Request) -> AppResult<Response> {
    let n: u32 = n.strip_suffix(".jpg").and_then(|n| n.parse().ok()).ok_or(AppError::NotFound)?;
    let s = st.sessions.get(id)?;
    let path = frames::one(&st, &s, n.into()).await.map_err(|e| st.sessions.explain(id, e))?;
    serve_file(&path, req, Some("image/jpeg"), "private, max-age=86400").await
}
async fn board(State(st): State<AppState>, Path((id, n)): Path<(Uuid, String)>, req: Request) -> AppResult<Response> {
    let n: u32 = n.strip_suffix(".jpg").and_then(|n| n.parse().ok()).ok_or(AppError::NotFound)?;
    let file = st.sessions.get(id)?.file_id;
    sheet(&st, file, n, req).await
}
pub async fn sheet(st: &AppState, file: Uuid, n: u32, req: Request) -> AppResult<Response> {
    serve_file(
        &st.config.data_dir.join("boards").join(file.to_string()).join(format!("{n}.jpg")),
        req,
        Some("image/jpeg"),
        "private, max-age=86400",
    )
    .await
}
