//! Смотреть вместе: комнаты и связь с ними.

use std::{collections::HashSet, sync::Arc, time::Duration};

use axum::{
    Json, Router,
    extract::{
        Path, State,
        ws::{Message, WebSocket, WebSocketUpgrade, rejection::WebSocketUpgradeRejection},
    },
    http::{HeaderMap, StatusCode},
    response::Response,
    routing::get,
};
use chrono::DateTime;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::{
    sync::broadcast::error::RecvError,
    time::{Instant, MissedTickBehavior, interval, sleep, timeout},
};
use uuid::Uuid;

use super::{
    catalog::{self, cards},
    friends::PRIVATE,
    safety, stickers, tracks,
};
use crate::{
    AppState, access,
    auth::{User, Viewer, check_live},
    error::{AppError, AppResult, Body, bad},
    media::play::now_ms,
    rooms::{Breath, Command, Joined, Line, Room, Said, Sound, View},
    words,
};

const BEAT: Duration = Duration::from_secs(10);
/// Пропал без закрытия: молчит даже на пинги
const SILENCE: Duration = Duration::from_secs(30);
/// Не принимает сообщение дольше — считаем пропавшим
const SLOW: Duration = Duration::from_secs(10);

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/rooms", get(list).post(create))
        .route("/api/rooms/{id}", get(one).delete(close))
        .route("/api/rooms/{id}/live", get(live))
}

/// Тайтл и серия глазами одного человека: в них его отметки.
struct Own {
    title: Value,
    episode: Value,
    /// Для какой серии и какой проверки прав собрано
    of: (Option<Uuid>, u32),
}
impl Own {
    async fn load(st: &AppState, u: &User, room: &Room, v: &View) -> AppResult<Self> {
        let title = cards(&st.db, u, &[room.title_id]).await?.pop().ok_or(AppError::NotFound)?;
        let episode = match v.episode_id {
            Some(e) => json!(catalog::episode(&st.db, u.id, e).await?),
            None => Value::Null,
        };
        Ok(Self { title: json!(title), episode, of: (v.episode_id, v.checks) })
    }
    fn json(&self, room: &Room, v: &View) -> Value {
        json!({
            "id": room.id, "title": self.title, "episode": self.episode, "host": {"id": room.host.0, "name": room.host.1},
            "people": v.people.iter().map(|p| json!({"id": p.id, "name": p.name, "avatarUrl": p.avatar_url, "ready": p.ready})).collect::<Vec<_>>(),
            "state": if v.playing { "playing" } else { "paused" }, "positionMs": v.position_ms, "at": time(v.at), "audio": v.sound,
            "rate": v.rate, "rateBy": v.rate_by,
        })
    }
}
fn time(ms: i64) -> Value {
    json!(DateTime::from_timestamp_millis(ms))
}
async fn view(st: &AppState, u: &User, room: &Room) -> AppResult<Value> {
    shown(st, u, room, room.view()).await
}
async fn shown(st: &AppState, u: &User, room: &Room, v: Arc<View>) -> AppResult<Value> {
    Ok(Own::load(st, u, room, &v).await?.json(room, &v))
}

/// Открыт ли вход: гости и настоящие люди в одной комнате не встречаются, а заблокированного хозяин к себе не пустит.
pub(super) async fn enter(st: &AppState, u: &User, room: &Room) -> AppResult<()> {
    let mine = room.host.0 == u.id;
    if room.guest != u.guest || !mine && safety::blocked(&st.db, room.host.0, u.id).await? {
        return Err(AppError::NotFound);
    }
    access::title(&st.db, u, room.title_id).await
}

async fn list(State(st): State<AppState>, Viewer(u): Viewer) -> AppResult<Json<Vec<Value>>> {
    let mut out = Vec::new();
    let apart = safety::strangers(&st.db, u.id).await?;
    let rooms: Vec<_> = st.rooms.all().into_iter().map(|r| (r.view(), r)).collect();
    let quiet: Vec<Uuid> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT u.id FROM users u WHERE u.id = ANY($1) AND {PRIVATE}")))
        .bind(rooms.iter().flat_map(|(v, r)| v.people.iter().map(|p| p.id).chain([r.host.0])).collect::<Vec<_>>())
        .fetch_all(&st.db)
        .await?;
    for (mut v, room) in rooms {
        // Гости друг друга не знают: чужая комната у них только по ссылке
        if room.guest != u.guest || u.guest && room.host.0 != u.id || apart.contains(&room.host.0) {
            continue;
        }
        // Кто смотрит в приватной сессии, тот виден только тем, кто с ним в комнате
        if room.host.0 != u.id && !v.people.iter().any(|p| p.id == u.id) {
            let some = !v.people.is_empty();
            Arc::make_mut(&mut v).people.retain(|p| !quiet.contains(&p.id));
            if quiet.contains(&room.host.0) || some && v.people.is_empty() {
                continue;
            }
        }
        match shown(&st, &u, &room, v).await {
            Ok(v) => out.push(v),
            Err(AppError::NotFound) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(Json(out))
}
async fn one(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>) -> AppResult<Json<Value>> {
    let room = st.rooms.get(id)?;
    enter(&st, &u, &room).await?;
    Ok(Json(view(&st, &u, &room).await?))
}

/// Серия этого тайтла, которую есть чем показать.
async fn playable(st: &AppState, u: &User, title: Uuid, episode: Uuid) -> AppResult<catalog::Episode> {
    let e = catalog::episode(&st.db, u.id, episode).await?;
    if e.title_id != title {
        Err(AppError::NotFound)
    } else if !e.available {
        Err(bad("этой серии на сервере нет"))
    } else {
        Ok(e)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct NewRoom {
    title_id: Uuid,
    episode_id: Option<Uuid>,
}
async fn create(State(st): State<AppState>, Viewer(u): Viewer, Body(b): Body<NewRoom>) -> AppResult<Json<Value>> {
    access::title(&st.db, &u, b.title_id).await?;
    let target = catalog::target(&st.db, u.id, b.title_id).await?.ok_or_else(|| bad("этого на сервере пока нет"))?;
    // У фильма серий нет, что бы ни прислали
    let (episode, duration, position) = match b.episode_id.filter(|_| target.episode_id.is_some()) {
        Some(e) => {
            let e = playable(&st, &u, b.title_id, e).await?;
            (Some(e.id), e.duration_ms.unwrap_or(0), e.position_ms)
        }
        None => (target.episode_id, target.duration_ms, target.position_ms),
    };
    let room = st.rooms.open(&u, b.title_id, episode, duration, position);
    Ok(Json(view(&st, &u, &room).await?))
}
async fn close(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    let room = st.rooms.get(id)?;
    access::title(&st.db, &u, room.title_id).await?;
    if room.host.0 != u.id {
        return Err(AppError::Forbidden("закрыть комнату может тот, кто её открыл"));
    }
    st.rooms.close(id);
    Ok(StatusCode::NO_CONTENT)
}

// ─── Связь ───

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase", rename_all_fields = "camelCase")]
enum Ask {
    Play {
        position_ms: i64,
    },
    Pause {
        position_ms: i64,
    },
    Seek {
        position_ms: i64,
    },
    Ready {
        ready: bool,
    },
    Episode {
        episode_id: Uuid,
    },
    Audio {
        audio_track_id: Uuid,
    },
    Rate {
        rate: f64,
    },
    Chat {
        text: String,
    },
    React {
        emoji: String,
    },
    Sticker {
        sticker: String,
        #[serde(flatten)]
        at: crate::rooms::Spot,
    },
    Gif {
        gif: stickers::Gif,
        #[serde(flatten)]
        at: crate::rooms::Spot,
    },
    Ping {
        t: Value,
    },
}

async fn live(
    State(st): State<AppState>,
    Viewer(u): Viewer,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
    ws: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> AppResult<Response> {
    check_live(&headers, &st)?;
    let room = st.rooms.get(id)?;
    enter(&st, &u, &room).await?;
    let ws = ws.map_err(|_| bad("здесь отвечают только по WebSocket"))?;
    Ok(ws.max_message_size(4096).max_frame_size(4096).on_upgrade(move |socket| async move {
        if let Ok(seat) = room.join(&u) {
            // Связь кончилась по любой причине — место освобождается само
            let _ = talk(&st, u, &seat, socket).await;
        }
    }))
}

/// Человека могли заблокировать, разлогинить или закрыть ему этот тайтл.
async fn still_allowed(st: &AppState, u: &User, room: &Room) -> AppResult<User> {
    let now = u.still(st).await?;
    enter(st, &now, room).await?;
    Ok(now)
}

/// `hidden` — кого человек заблокировал: их слов он не увидит.
async fn lines(socket: &mut WebSocket, lines: &[Line], hidden: &HashSet<Uuid>) -> AppResult<()> {
    let lines: Vec<Value> = lines
        .iter()
        .filter(|l| !hidden.contains(&l.by))
        .map(|l| json!({"id": l.id, "by": l.by, "name": l.name, "avatarUrl": l.avatar_url, "text": l.text, "at": time(l.at)}))
        .collect();
    say(socket, Message::Text(json!({"type": "chat", "messages": lines}).to_string().into())).await
}

async fn say(socket: &mut WebSocket, m: Message) -> AppResult<()> {
    match timeout(SLOW, socket.send(m)).await {
        Ok(Ok(())) => Ok(()),
        _ => Err(AppError::NotFound),
    }
}

/// Ошибка здесь значит одно: связь пора закончить.
async fn talk(st: &AppState, mut u: User, seat: &Joined, mut socket: WebSocket) -> AppResult<()> {
    let room: &Arc<Room> = &seat.room;
    let mut news = room.watch();
    news.mark_changed();
    // Слушаем раньше запросов к базе: сказанное, пока они идут, не потеряется
    let (before, mut said) = room.listen();
    let mut own = Own::load(st, &u, room, &room.view()).await?;
    let mut hidden = safety::hidden(&st.db, u.id).await?;
    lines(&mut socket, &before, &hidden).await?;
    let (mut breath, mut faces, mut throws) = (Breath::new(8, 10_000), Breath::new(12, 5000), Breath::new(6, 6000));
    let mut beat = interval(BEAT);
    beat.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let (mut heard, mut beats) = (Instant::now(), 0u32);
    loop {
        let end = u.until().map(|t| (t - chrono::Utc::now()).to_std().unwrap_or_default());
        let hold = news.borrow().hold.map(|t| Duration::from_millis(u64::try_from(t - now_ms()).unwrap_or(0)));
        tokio::select! {
            message = socket.recv() => {
                heard = Instant::now();
                match message {
                    Some(Ok(Message::Text(text))) => {
                        // Незнакомое пропускаем: клиент может быть новее сервера
                        match serde_json::from_str(&text) {
                            Ok(Ask::Chat { text }) => {
                                if breath.take(now_ms()) {
                                    room.write(&u, &words::clean(&text, &st.settings().await?.chat_words));
                                } else {
                                    // Слова не пропали: клиент вернёт их в поле
                                    say(&mut socket, Message::Text(json!({"type": "hush", "text": text}).to_string().into())).await?;
                                }
                            }
                            Ok(Ask::React { emoji }) => {
                                if faces.take(now_ms()) {
                                    room.react(u.id, &emoji);
                                }
                            }
                            Ok(Ask::Sticker { sticker, at }) => {
                                if throws.take(now_ms())
                                    && let Some(s) = stickers::known(st, &u, &sticker).await?
                                {
                                    room.throw(&u, s, at);
                                }
                            }
                            Ok(Ask::Gif { gif, at }) => {
                                if throws.take(now_ms())
                                    && let Some(s) = stickers::gif(st, &u, gif).await?
                                {
                                    room.throw(&u, s, at);
                                }
                            }
                            Ok(ask) => answer(st, &u, seat, &mut socket, ask).await?,
                            Err(_) => {}
                        }
                    }
                    Some(Ok(Message::Close(_)) | Err(_)) | None => return Ok(()),
                    Some(Ok(_)) => {}
                }
            }
            _ = news.changed() => {
                let v = news.borrow_and_update().clone();
                if v.closed {
                    return say(&mut socket, Message::Close(None)).await;
                }
                if own.of != (v.episode_id, v.checks) {
                    u = still_allowed(st, &u, room).await?;
                    own = Own::load(st, &u, room, &v).await?;
                    let now = safety::hidden(&st.db, u.id).await?;
                    // Разблокировал — сказанное тем человеком возвращается; повторы клиент узнает по id
                    if !hidden.is_subset(&now) {
                        lines(&mut socket, &room.listen().0, &now).await?;
                    }
                    hidden = now;
                }
                let text = json!({"type": "room", "room": own.json(room, &v)}).to_string();
                say(&mut socket, Message::Text(text.into())).await?;
            }
            heard = said.recv() => match heard {
                Ok(Said::Line(l)) if hidden.contains(&l.by) => {}
                Ok(Said::Reaction(by, _)) if hidden.contains(&by) => {}
                Ok(Said::Sticker(t)) if hidden.contains(&t.by) => {}
                Ok(Said::Line(l)) => lines(&mut socket, &[l], &hidden).await?,
                Ok(Said::Reaction(by, emoji)) => {
                    say(&mut socket, Message::Text(json!({"type": "react", "by": by, "emoji": emoji}).to_string().into())).await?;
                }
                Ok(Said::Sticker(t)) => {
                    let mut m = json!(*t);
                    m["type"] = "sticker".into();
                    say(&mut socket, Message::Text(m.to_string().into())).await?;
                }
                // Отстал — получает разговор целиком
                Err(RecvError::Lagged(_)) => {
                    let (all, next) = room.listen();
                    said = next;
                    lines(&mut socket, &all, &hidden).await?;
                }
                Err(RecvError::Closed) => return Ok(()),
            },
            _ = beat.tick() => {
                if heard.elapsed() > SILENCE {
                    return Ok(());
                }
                beats = beats.wrapping_add(1);
                if beats.is_multiple_of(3) {
                    u = still_allowed(st, &u, room).await?;
                }
                say(&mut socket, Message::Ping(vec![].into())).await?;
            }
            () = sleep(end.unwrap_or_default()), if end.is_some() => {
                u = still_allowed(st, &u, room).await?;
            }
            () = sleep(hold.unwrap_or_default()), if hold.is_some() => room.tick(),
        }
    }
}

async fn answer(st: &AppState, u: &User, seat: &Joined, socket: &mut WebSocket, ask: Ask) -> AppResult<()> {
    let command = match ask {
        Ask::Play { position_ms } => Command::Play(position_ms),
        Ask::Pause { position_ms } => Command::Pause(position_ms),
        Ask::Seek { position_ms } => Command::Seek(position_ms),
        Ask::Ready { ready } => Command::Ready(ready),
        Ask::Rate { rate } => Command::Rate(rate),
        Ask::Chat { .. } | Ask::React { .. } | Ask::Sticker { .. } | Ask::Gif { .. } => return Ok(()),
        Ask::Ping { t } => {
            let pong = json!({"type": "pong", "t": t, "now": time(now_ms())}).to_string();
            return say(socket, Message::Text(pong.into())).await;
        }
        Ask::Audio { audio_track_id } => {
            let u = still_allowed(st, u, &seat.room).await?;
            let set = tracks::load(&st.db, &u, seat.room.title_id, seat.room.view().episode_id).await?;
            // Дорожки другой серии: человек ещё не успел перейти на новую
            if let Some(a) = set.versions.into_iter().flat_map(|v| v.audio).find(|a| a.id == audio_track_id) {
                seat.room.sound(Sound { id: a.id, lang: a.lang, studio: a.studio, dub_type: a.dub_type, by: u.name });
            }
            return Ok(());
        }
        Ask::Episode { episode_id } => {
            let u = still_allowed(st, u, &seat.room).await?;
            // Серии нет или она из другого сериала: просьбу пропускаем, связь остаётся
            if let Ok(e) = playable(st, &u, seat.room.title_id, episode_id).await {
                seat.room.episode(e.id, e.duration_ms.unwrap_or(0));
            }
            return Ok(());
        }
    };
    seat.room.command(seat.id, command);
    Ok(())
}
