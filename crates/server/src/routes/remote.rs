//! Пульт и живая связь: свои открытые устройства, команды им и новости с сервера.

use std::time::Duration;

use axum::{
    Json, Router,
    extract::{
        Path, State,
        ws::{Message, WebSocket, WebSocketUpgrade, rejection::WebSocketUpgradeRejection},
    },
    http::{HeaderMap, StatusCode},
    response::Response,
    routing::{get, post},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::atomic::Ordering;
use tokio::time::{Instant, MissedTickBehavior, interval, timeout};
use uuid::Uuid;

use super::notifications;
use crate::{
    AppState, access, audit,
    auth::{User, Viewer, check_live},
    error::{AppError, AppResult, Body, bad, field},
    live::Seat,
    media::play::{End, Session, now_ms},
    say::{Lang, lang},
};

const BEAT: Duration = Duration::from_secs(10);
/// Пропал без закрытия: молчит даже на пинги
const SILENCE: Duration = Duration::from_secs(30);
const SLOW: Duration = Duration::from_secs(10);
/// Плеер отчитывается каждые несколько секунд; дольше молчит — место само не идёт
const REPORTS: i64 = 30_000;
const MESSAGE: usize = 500;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/devices/players", get(players))
        .route("/api/devices/{id}/command", post(command))
        .route("/api/me/live", get(live))
        .route("/api/me/changes", get(changes))
}

// ─── Устройства ───

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Playing {
    title_id: Uuid,
    title: String,
    position_ms: i64,
    duration_ms: i64,
    paused: bool,
}
impl From<&Session> for Playing {
    fn from(s: &Session) -> Self {
        let paused = !s.playing.load(Ordering::Relaxed);
        let since = if paused { 0 } else { (now_ms() - s.reported_at.load(Ordering::Relaxed)).clamp(0, REPORTS) };
        let position_ms = (s.position_ms.load(Ordering::Relaxed) + since).min(s.plan.duration_ms);
        Self { title_id: s.title_id, title: s.shown(), position_ms, duration_ms: s.plan.duration_ms, paused }
    }
}
#[derive(sqlx::FromRow)]
struct Device {
    id: Uuid,
    name: String,
    platform: String,
}
/// Только свои — и у администратора тоже: кто что смотрит, видно в управлении, если это разрешено.
async fn players(State(st): State<AppState>, Viewer(u): Viewer) -> AppResult<Json<Vec<Value>>> {
    let rows: Vec<Device> = sqlx::query_as(
        "SELECT id, name, platform FROM sessions WHERE id = ANY($1) AND user_id = $2 AND expires_at > now() ORDER BY id = $3 DESC, name, id",
    )
    .bind(st.live.devices(u.id))
    .bind(u.id)
    .bind(u.session_id)
    .fetch_all(&st.db)
    .await?;
    let sessions = st.sessions.live();
    let one = |d: Device| {
        let playing = sessions.iter().filter(|s| s.login == d.id).max_by_key(|s| s.reported_at.load(Ordering::Relaxed));
        json!({"id": d.id, "name": d.name, "platform": d.platform, "current": d.id == u.session_id, "playing": playing.map(|s| Playing::from(&**s))})
    };
    Ok(Json(rows.into_iter().map(one).collect()))
}

// ─── Команды ───

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Do {
    /// С тайтлом — открыть и играть, без него — продолжить
    Play,
    Pause,
    Seek,
    Stop,
    Volume,
    Message,
    Open,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Command {
    #[serde(rename = "type")]
    what: Do,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    title_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    episode_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    position_ms: Option<i64>,
    /// 0…1
    #[serde(default, skip_serializing_if = "Option::is_none")]
    volume: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    text: Option<String>,
}
impl Command {
    fn simple(what: Do, text: Option<String>) -> Self {
        Self { what, title_id: None, episode_id: None, position_ms: None, volume: None, text }
    }
    /// Чего команде не хватает и что в ней лишнее.
    fn check(self) -> AppResult<Self> {
        let Self { what, title_id, episode_id, position_ms, volume, text } = self;
        if position_ms.is_some_and(|p| p < 0) || what == Do::Seek && position_ms.is_none() {
            return Err(field("positionMs", "нужно место — от нуля"));
        }
        if what == Do::Volume && !volume.is_some_and(|v| (0.0..=1.0).contains(&v)) {
            return Err(field("volume", "громкость — от 0 до 1"));
        }
        if what == Do::Open && title_id.is_none() {
            return Err(field("titleId", "что открыть?"));
        }
        let text = text.map(|t| t.trim().chars().take(MESSAGE).collect::<String>()).filter(|t| !t.is_empty());
        if what == Do::Message && text.is_none() {
            return Err(field("text", "напишите сообщение"));
        }
        let opens = matches!(what, Do::Play | Do::Open) && title_id.is_some();
        Ok(Self {
            what,
            title_id: title_id.filter(|_| opens),
            episode_id: episode_id.filter(|_| opens),
            position_ms: position_ms.filter(|_| what == Do::Seek || what == Do::Play && opens),
            volume: volume.filter(|_| what == Do::Volume),
            text: text.filter(|_| matches!(what, Do::Message | Do::Stop)),
        })
    }
    fn say(&self, from: &str) -> Value {
        json!({"type": "command", "command": self, "from": from})
    }
}

async fn command(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>, Body(c): Body<Command>) -> AppResult<StatusCode> {
    let (owner, owner_name): (Uuid, String) = sqlx::query_as(
        "SELECT s.user_id, u.name FROM sessions s JOIN users u ON u.id = s.user_id WHERE s.id = $1 AND s.expires_at > now()",
    )
    .bind(id)
    .fetch_one(&st.db)
    .await?;
    let foreign = owner != u.id;
    if foreign && !u.is_admin() {
        return Err(AppError::NotFound);
    }
    if foreign && !matches!(c.what, Do::Stop | Do::Message) {
        return Err(AppError::Forbidden("чужое устройство можно только остановить или написать на него"));
    }
    let c = c.check()?;
    if let Some(title) = c.title_id {
        access::title(&st.db, &u, title).await?;
        if let Some(e) = c.episode_id {
            sqlx::query("SELECT 1 FROM episodes WHERE id = $1 AND title_id = $2").bind(e).bind(title).fetch_one(&st.db).await?;
        }
    }
    let from = if foreign {
        u.name.clone()
    } else {
        sqlx::query_scalar("SELECT name FROM sessions WHERE id = $1").bind(u.session_id).fetch_one(&st.db).await?
    };
    let done = match c.what {
        Do::Stop if foreign => {
            let text = c.text.clone().unwrap_or_else(|| "администратор остановил просмотр".into());
            let here: Vec<_> = st.sessions.live().into_iter().filter(|s| s.login == id).collect();
            here.iter().for_each(|s| halt(&st, s, &text, &from));
            !here.is_empty()
        }
        Do::Message if foreign => match st.sessions.live().into_iter().find(|s| s.login == id) {
            Some(s) => {
                message(&st, &s, &c.text.unwrap_or_default(), &from);
                true
            }
            None => st.live.send(id, &c.say(&from)),
        },
        _ if c.title_id.is_some() => st.live.send_one(id, &c.say(&from)),
        _ => st.live.send(id, &c.say(&from)),
    };
    if !done {
        return Err(AppError::Conflict {
            code: "device_offline", message: "это устройство сейчас не на связи".into()
        });
    }
    if foreign {
        let kind = if c.what == Do::Stop { "device.stop" } else { "device.message" };
        audit::write(&st.db, &u, kind, Some(&owner_name), Some(owner), vec![]).await;
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Администратор останавливает просмотр: плеер узнаёт сразу, а не из ответа на следующий отчёт.
pub(super) fn halt(st: &AppState, s: &Session, text: &str, from: &str) {
    st.sessions.end(s.id, End::Stopped("playback_stopped", text.into()));
    st.live.send(s.login, &Command::simple(Do::Message, Some(text.into())).say(from));
    st.live.send(s.login, &Command::simple(Do::Stop, Some(text.into())).say(from));
}
/// Слова администратора зрителю. Клиент без живой связи получит их в ответ на отчёт.
pub(super) fn message(st: &AppState, s: &Session, text: &str, from: &str) {
    if !st.live.send(s.login, &Command::simple(Do::Message, Some(text.into())).say(from)) {
        *s.message.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(text.into());
    }
}

// ─── Живая связь ───

type Upgrade = Result<WebSocketUpgrade, WebSocketUpgradeRejection>;
async fn live(State(st): State<AppState>, Viewer(u): Viewer, headers: HeaderMap, ws: Upgrade) -> AppResult<Response> {
    join(st, u, headers, ws, false).await
}
/// То же для приложений: настройки, озвучка и конец доступа. Пультом такое устройство не управляется.
async fn changes(State(st): State<AppState>, Viewer(u): Viewer, headers: HeaderMap, ws: Upgrade) -> AppResult<Response> {
    join(st, u, headers, ws, true).await
}
async fn join(st: AppState, u: User, headers: HeaderMap, ws: Upgrade, quiet: bool) -> AppResult<Response> {
    check_live(&headers, &st)?;
    let ws = ws.map_err(|_| bad("здесь отвечают только по WebSocket"))?;
    let lang = lang(&headers);
    // До ответа: то, что случится сразу после подключения, уже не пропустим
    let from: DateTime<Utc> = sqlx::query_scalar("SELECT now()").fetch_one(&st.db).await?;
    let seat = if quiet { st.live.listen(u.id, u.session_id) } else { st.live.join(u.id, u.session_id) };
    Ok(ws.max_message_size(4096).max_frame_size(4096).on_upgrade(move |socket| async move {
        let _ = talk(&st, u, seat, socket, lang, from, quiet).await;
    }))
}

async fn say(socket: &mut WebSocket, m: Message) -> AppResult<()> {
    match timeout(SLOW, socket.send(m)).await {
        Ok(Ok(())) => Ok(()),
        _ => Err(AppError::NotFound),
    }
}

/// Ошибка здесь значит одно: связь пора закончить.
async fn talk(
    st: &AppState,
    mut u: User,
    mut seat: Seat,
    mut socket: WebSocket,
    lang: Lang,
    from: DateTime<Utc>,
    quiet: bool,
) -> AppResult<()> {
    let mut told: Vec<(Uuid, DateTime<Utc>)> = Vec::new();
    let mut beat = interval(BEAT);
    beat.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let (mut heard, mut beats) = (Instant::now(), 0u32);
    loop {
        let check = tokio::select! {
            message = socket.recv() => {
                heard = Instant::now();
                match message {
                    // Любые слова клиента значат одно: этим окном пользуются
                    Some(Ok(Message::Text(_))) => seat.touch(),
                    Some(Ok(Message::Close(_)) | Err(_)) | None => return Ok(()),
                    Some(Ok(_)) => {}
                }
                false
            }
            text = seat.inbox.recv() => {
                let Some(text) = text else { return say(&mut socket, Message::Close(None)).await };
                say(&mut socket, Message::Text(text.into())).await?;
                false
            }
            _ = seat.pulse.changed() => true,
            _ = beat.tick() => {
                if heard.elapsed() > SILENCE {
                    return Ok(());
                }
                beats = beats.wrapping_add(1);
                say(&mut socket, Message::Ping(vec![].into())).await?;
                beats.is_multiple_of(3)
            }
        };
        if !check {
            continue;
        }
        u = match u.still(st).await {
            Ok(u) => u,
            Err(e @ AppError::Internal(_)) => return Err(e),
            Err(e) => {
                let (code, message) = match e {
                    AppError::Unauthorized => ("session_closed", "вход на этом устройстве закрыт".into()),
                    e => (e.code(), e.to_string()),
                };
                let message = crate::tell::phrase(&message, lang).unwrap_or(message);
                let text = json!({"type": "access", "code": code, "message": message}).to_string();
                say(&mut socket, Message::Text(text.into())).await?;
                return say(&mut socket, Message::Close(None)).await;
            }
        };
        // Об уведомлениях приложению скажет система
        if quiet {
            continue;
        }
        for (id, at, notice) in notifications::news(st, &u, lang, from).await? {
            // Уведомление, которое дополнили, — новость ещё раз
            if told.contains(&(id, at)) {
                continue;
            }
            told.push((id, at));
            let text = json!({"type": "notice", "notice": notice}).to_string();
            say(&mut socket, Message::Text(text.into())).await?;
        }
        // Помним ровно столько, сколько может вернуть следующий запрос
        let edge = Utc::now() - chrono::Duration::minutes(10);
        told.retain(|t| t.1 > edge);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_are_checked_and_trimmed() {
        let parse = |v: Value| serde_json::from_value::<Command>(v).unwrap().check();
        let at = |v: Value| match parse(v).unwrap_err() {
            AppError::Field { field, .. } => field,
            e => panic!("{e:?}"),
        };
        assert_eq!(at(json!({"type": "seek"})), "positionMs");
        assert_eq!(at(json!({"type": "play", "positionMs": -1})), "positionMs");
        assert_eq!(at(json!({"type": "volume", "volume": 1.5})), "volume");
        assert_eq!(at(json!({"type": "open"})), "titleId");
        assert_eq!(at(json!({"type": "message", "text": "  "})), "text");
        assert!(serde_json::from_value::<Command>(json!({"type": "format"})).is_err());
        let c = parse(json!({"type": "pause", "titleId": Uuid::nil(), "positionMs": 5, "text": "x"})).unwrap();
        assert_eq!(c.say("Телефон"), json!({"type": "command", "command": {"type": "pause"}, "from": "Телефон"}));
    }
}
