//! Домашний агент: кто сейчас на связи и как через него уходит один шаг запроса.
//!
//! Договор о сообщениях — [`dalycinema_indexers::wire`]. Агент подключается сам. Общий — один на сервер, его подключает
//! администратор. Личные — у каждого человека свои ([`crate::routes::own_agents`]), и служат они только ему: ни чужие, ни общие
//! запросы туда не попадают. По одному токену соединение одно, и новое вытесняет прежнее.
//! Переадресации, cookie и разбор ответа остаются на сервере: см. `dalycinema_indexers::Access`.

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, MutexGuard, OnceLock,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};

use anyhow::Result;
use axum::extract::ws::{CloseFrame, Message, WebSocket};
use bytes::Bytes;
use chrono::{DateTime, Utc};
use dalycinema_indexers::{
    net::{Carrier, Errand, Fault, Home, Offline, Reply, Zone, plainly_home},
    wire::{self, Ask, CHUNK, Down, PING, Up, close, pack, unpack},
};
use futures_util::{SinkExt, StreamExt, future::BoxFuture, stream::SplitSink};
use reqwest::header::HeaderMap;
use serde::Serialize;
use tokio::{
    sync::{OnceCell, Semaphore, mpsc, oneshot},
    time::{MissedTickBehavior, interval, timeout},
};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::{
    AppState,
    auth::User,
    crypto::{random_token, sha256},
    error::{AppError, AppResult},
    hub::agent::{Courier, Door},
};

/// Код ошибки для сайта и приложений: по нему, а не по тексту видно, что дело в агенте
pub const OFFLINE: &str = "agent_offline";
/// То же о компьютере самого человека
pub const OWN_OFFLINE: &str = "own_agent_offline";
pub const OWN_OFFLINE_TEXT: &str = "Ваш компьютер не на связи: включите агента";

/// Столько молчит — связи нет: на каждый ping агент отвечает сразу
const SILENCE: Duration = Duration::from_secs(8);
/// Агент сам следит за сроком; это — если он о нём забыл
const GRACE: Duration = Duration::from_secs(1);
/// Чтобы ответ агента «не успел» не считался пропажей, места ждут не дольше срока самого запроса
const AT_ONCE: usize = 64;
/// Отметка «был на связи» — не чаще
const SEEN: Duration = Duration::from_secs(60);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

// ─── Соединение ───

/// Кто на связи, по id токена.
#[derive(Default)]
pub struct Hub(Mutex<HashMap<Uuid, Arc<Link>>>);

/// Чей это токен.
#[derive(Clone, Copy)]
pub struct Badge {
    pub id: Uuid,
    /// `None` — общий агент
    pub owner: Option<Uuid>,
}

/// Кто подключился.
struct About {
    host: String,
    version: String,
    os: String,
    home_network: bool,
    this_computer: bool,
}
struct Link {
    badge: Badge,
    /// Человек выбрал его основным
    main: AtomicBool,
    about: About,
    since: DateTime<Utc>,
    started: Instant,
    /// Просьбы обгоняют куски тел, а куски разных запросов идут вперемежку
    first: mpsc::UnboundedSender<Message>,
    data: mpsc::Sender<Message>,
    asks: Mutex<HashMap<u32, Slot>>,
    next: AtomicU32,
    seats: Semaphore,
    /// Миллисекунды до агента и обратно; `u32::MAX` — ещё не знаем
    ping: AtomicU32,
    gone: CancellationToken,
    why: OnceLock<u16>,
}
/// Ответ, который собирается из кусков.
struct Slot {
    head: Option<(u16, HeaderMap)>,
    body: Vec<u8>,
    max: usize,
    tell: oneshot::Sender<Result<Reply, Fault>>,
}
impl Link {
    fn took(&self) -> Option<u32> {
        Some(self.ping.load(Ordering::Relaxed)).filter(|ms| *ms != u32::MAX)
    }
    fn end(&self, why: u16) {
        let _ = self.why.set(why);
        self.gone.cancel();
    }
    fn say(&self, m: &Down) {
        let _ = self.first.send(Message::Text(serde_json::to_string(m).unwrap_or_default().into()));
    }

    fn hear(&self, up: Up) {
        match up {
            Up::Head { id, status, headers } => {
                if let Some(slot) = lock(&self.asks).get_mut(&id) {
                    slot.head = Some((status, wire::header_map(&headers)));
                }
            }
            Up::End { id } => {
                let Some(slot) = lock(&self.asks).remove(&id) else { return };
                let done = slot.head.map(|(status, headers)| Reply { status, headers, body: slot.body });
                let _ = slot.tell.send(done.ok_or(Fault::Other));
            }
            Up::Fault { id, fault } => {
                if let Some(slot) = lock(&self.asks).remove(&id) {
                    let _ = slot.tell.send(Err(fault));
                }
            }
            Up::Hello { .. } | Up::Other => {}
        }
    }
    fn hear_part(&self, frame: Bytes) {
        let Some((id, part)) = unpack(frame) else { return };
        let mut asks = lock(&self.asks);
        let Some(slot) = asks.get_mut(&id) else { return };
        if slot.body.len() + part.len() <= slot.max {
            return slot.body.extend_from_slice(&part);
        }
        // Предел агент знает сам, но верить ему на слово незачем
        if let Some(slot) = asks.remove(&id) {
            let _ = slot.tell.send(Err(Fault::TooBig { mb: slot.max >> 20 }));
            self.say(&Down::Stop { id });
        }
    }

    async fn carry(&self, source: &str, mut e: Errand) -> Result<Reply> {
        let deadline = Instant::now() + e.left;
        let Ok(seat) = timeout(e.left, self.seats.acquire()).await else { return Err(Fault::Busy.into()) };
        let _seat = seat.map_err(|_| Offline)?;
        e.left = deadline.saturating_duration_since(Instant::now());
        let (id, body) = (self.next.fetch_add(1, Ordering::Relaxed), e.step.body.clone());
        let (tell, done) = oneshot::channel();
        lock(&self.asks).insert(id, Slot { head: None, body: vec![], max: e.max, tell });
        // Бросили ждать — агент бросит и запрос
        let _stop = Stop { link: self, id };
        self.say(&Down::Ask(Ask::new(id, source, &e)));
        for part in body.iter().flat_map(|b| b.chunks(CHUNK)) {
            let _ = self.data.send(Message::Binary(pack(id, part))).await;
        }
        match timeout(e.left + GRACE, done).await {
            Ok(Ok(reply)) => Ok(reply?),
            Ok(Err(_)) => Err(Offline.into()),
            Err(_) => Err(Fault::Late.into()),
        }
    }
}
struct Stop<'a> {
    link: &'a Link,
    id: u32,
}
impl Drop for Stop<'_> {
    fn drop(&mut self) {
        if lock(&self.link.asks).remove(&self.id).is_some() {
            self.link.say(&Down::Stop { id: self.id });
        }
    }
}

impl Hub {
    fn all(&self) -> Vec<Arc<Link>> {
        lock(&self.0).values().filter(|l| !l.gone.is_cancelled()).cloned().collect()
    }
    fn link(&self, id: Uuid) -> Option<Arc<Link>> {
        lock(&self.0).get(&id).filter(|l| !l.gone.is_cancelled()).cloned()
    }
    fn shared(&self) -> Option<Arc<Link>> {
        self.all().into_iter().find(|l| l.badge.owner.is_none())
    }
    /// На связи ли общий агент.
    pub fn online(&self) -> bool {
        self.shared().is_some()
    }
    /// Этим доступ закрыт: связь рвётся сразу.
    fn kick(&self, whom: impl Fn(&Badge) -> bool) {
        lock(&self.0).retain(|_, l| {
            let out = whom(&l.badge);
            if out {
                l.end(close::REVOKED);
            }
            !out
        });
    }
    pub fn kick_one(&self, id: Uuid) {
        self.kick(|b| b.id == id);
    }
    /// Основной у человека теперь этот; `None` — никакой.
    pub fn set_main(&self, user: Uuid, id: Option<Uuid>) {
        for l in self.all().iter().filter(|l| l.badge.owner == Some(user)) {
            l.main.store(id == Some(l.badge.id), Ordering::Relaxed);
        }
    }
    /// Когда подключился и сколько до него миллисекунд.
    pub fn pulse(&self, id: Uuid) -> Option<(DateTime<Utc>, Option<u32>)> {
        self.link(id).map(|l| (l.since, l.took()))
    }

    fn open(self: &Arc<Self>, own: Option<Uuid>, lane: String, name: &str) -> Arc<Line> {
        self.by(None, own, lane, name)
    }
    fn by(self: &Arc<Self>, door: Option<Door>, own: Option<Uuid>, lane: String, name: &str) -> Arc<Line> {
        Arc::new(Line { hub: self.clone(), door, way: OnceCell::new(), own, lane, name: name.into(), lost: AtomicBool::new(false) })
    }
    /// Дорога через общего агента для одного обращения источника или плагина.
    pub fn line(self: &Arc<Self>, name: &str) -> Arc<Line> {
        self.open(None, String::new(), name)
    }
    /// Через компьютер самого человека; `None` — ни один не на связи.
    ///
    /// Cookie привязаны к адресу, поэтому порядок постоянный: основной, затем тот, что подключён раньше остальных. Не на связи —
    /// следующий, вернулся — снова он.
    fn own_line(self: &Arc<Self>, user: Uuid, name: &str) -> Option<Arc<Line>> {
        // id растут со временем
        let id = self.own_id(user)?;
        Some(self.open(Some(id), user.to_string(), name))
    }
    fn own_id(&self, user: Uuid) -> Option<Uuid> {
        let mine = self.all().into_iter().filter(|l| l.badge.owner == Some(user));
        mine.min_by_key(|l| (!l.main.load(Ordering::Relaxed), l.badge.id)).map(|l| l.badge.id)
    }
    pub fn own_online(&self, user: Uuid) -> bool {
        self.all().iter().any(|l| l.badge.owner == Some(user))
    }
    /// Какой дорогой идёт один вызов от имени человека: через его компьютер, иначе через общий, если тот включён у источника или
    /// плагина (`shared`), иначе — `None` — сервер ходит сам. Кто просил «только через мой компьютер», тому запасного пути нет.
    ///
    /// Спрашивать на каждый вызов заново. Внутри вызова компьютер не меняется: пропал — вызов кончается ошибкой.
    /// С [`Line::is_own`] ответы нельзя класть в общую память: хозяин компьютера мог их подменить.
    pub fn route(self: &Arc<Self>, user: &User, name: &str, shared: bool) -> AppResult<Option<Arc<Line>>> {
        match self.own_line(user.id, name) {
            Some(line) => Ok(Some(line)),
            None if user.settings().only_own_agent => Err(own_offline()),
            None => Ok(shared.then(|| self.line(name))),
        }
    }
}
pub fn own_offline() -> AppError {
    AppError::Conflict { code: OWN_OFFLINE, message: OWN_OFFLINE_TEXT.into() }
}

/// Своих агентов сервер держит сам, но компьютер может быть подключён и к DalyHub — тогда сначала просим там.
impl AppState {
    fn door(&self, user: Option<Uuid>) -> Option<Door> {
        self.hub.link().map(|_| Door { hub: self.hub.clone(), db: self.db.clone(), user })
    }
    /// Дорога через общего агента для одного обращения источника или плагина.
    pub fn shared_agent(&self, name: &str) -> Arc<Line> {
        self.agent.by(self.door(None), None, String::new(), name)
    }
    /// Только через компьютер самого человека.
    pub fn own_agent(&self, user: Uuid, name: &str) -> Arc<Line> {
        let own = self.agent.own_id(user).unwrap_or(Uuid::nil());
        self.agent.by(self.door(Some(user)), Some(own), user.to_string(), name)
    }
    /// На связи ли общий агент, чей бы он ни был.
    pub async fn shared_agent_ready(&self) -> bool {
        self.agent.online() || self.beyond(None).await
    }
    pub async fn own_agent_ready(&self, user: Uuid) -> bool {
        self.agent.own_online(user) || self.beyond(Some(user)).await
    }
    async fn beyond(&self, user: Option<Uuid>) -> bool {
        match self.door(user) {
            Some(d) => d.open().await.is_some(),
            None => false,
        }
    }
}

/// Дорога через агента. Помнит, пропадал ли он: плагин мог завернуть эту ошибку в свои слова или вовсе её проглотить.
pub struct Line {
    hub: Arc<Hub>,
    door: Option<Door>,
    /// Кого выбрал первый запрос: внутри вызова компьютер не меняется. `None` — подключённого сюда
    way: OnceCell<Option<Courier>>,
    /// Компьютер человека; `None` — общий агент
    own: Option<Uuid>,
    lane: String,
    name: String,
    lost: AtomicBool,
}
impl Line {
    pub fn lost(&self) -> bool {
        self.lost.load(Ordering::Relaxed)
    }
    pub fn is_own(&self) -> bool {
        self.own.is_some()
    }
    /// Код ошибки, если агент пропал.
    pub fn code(&self) -> &'static str {
        if self.is_own() { OWN_OFFLINE } else { OFFLINE }
    }
    fn offline(&self) -> anyhow::Error {
        self.lost.store(true, Ordering::Relaxed);
        let e = anyhow::Error::from(Offline);
        if self.is_own() { e.context(OWN_OFFLINE_TEXT) } else { e }
    }
}
/// В квартиру человека сервер не ходит, что бы ни было открыто источнику, плагину и самому агенту.
fn never_home(e: &mut Errand) -> Result<(), Fault> {
    // Пароль без шифрования разрешён только внутри дома, а туда нельзя
    if e.home == Home::Only {
        return Err(Fault::Closed { zone: Zone::Public });
    }
    e.home = Home::No;
    let name = e.step.url.domain().unwrap_or_default().trim_end_matches('.');
    let inner = !name.contains('.') || [".localhost", ".local", ".lan", ".internal", ".arpa"].iter().any(|z| name.ends_with(z));
    if plainly_home(&e.step.url).unwrap_or(inner) {
        return Err(Fault::Closed { zone: Zone::Home });
    }
    Ok(())
}
impl Carrier for Line {
    fn carry(&self, mut errand: Errand) -> BoxFuture<'_, Result<Reply>> {
        Box::pin(async move {
            if self.is_own() {
                never_home(&mut errand)?;
            }
            let way = self.way.get_or_init(async || match &self.door {
                Some(d) => d.open().await,
                None => None,
            });
            if let Some(courier) = way.await {
                return courier.carry(&self.name, errand).await.map_err(|e| if e.is::<Offline>() { self.offline() } else { e });
            }
            let link = self.own.map_or_else(|| self.hub.shared(), |id| self.hub.link(id));
            let Some(link) = link else { return Err(self.offline()) };
            let done = tokio::select! {
                done = link.carry(&self.name, errand) => done,
                () = link.gone.cancelled() => Err(Offline.into()),
            };
            done.map_err(|e| if e.is::<Offline>() { self.offline() } else { e })
        })
    }
    fn lane(&self) -> &str {
        &self.lane
    }
}

async fn send(sink: &mut SplitSink<WebSocket, Message>, m: Message) -> bool {
    matches!(timeout(SILENCE, sink.send(m)).await, Ok(Ok(())))
}
async fn refuse(sink: &mut SplitSink<WebSocket, Message>, code: u16) {
    send(sink, Message::Close(Some(CloseFrame { code, reason: "".into() }))).await;
}

/// Держит соединение, пока агент на связи.
pub async fn serve(st: AppState, badge: Badge, socket: WebSocket) {
    let (mut sink, mut stream) = socket.split();
    let hello = async {
        while let Some(Ok(m)) = stream.next().await {
            if let Message::Text(t) = m {
                return serde_json::from_str::<Up>(&t).ok();
            }
        }
        None
    };
    let Ok(Some(Up::Hello { protocol, version, name, os, home_network, this_computer, at_once, spare })) =
        timeout(Duration::from_secs(10), hello).await
    else {
        return;
    };
    if protocol < wire::VERSION {
        return refuse(&mut sink, close::OLD_AGENT).await;
    }
    let tidy = |s: String| s.chars().filter(|c| !c.is_control()).take(100).collect::<String>().trim().to_string();
    let about = About { host: tidy(name), version: tidy(version), os: tidy(os), home_network, this_computer };
    let ((first, mut firsts), (data, mut datas)) = (mpsc::unbounded_channel(), mpsc::channel(4));
    let link = Arc::new(Link {
        badge,
        main: AtomicBool::new(false),
        about,
        since: Utc::now(),
        started: Instant::now(),
        first,
        data,
        asks: Mutex::default(),
        next: AtomicU32::new(1),
        seats: Semaphore::new(at_once.clamp(1, AT_ONCE)),
        ping: AtomicU32::new(u32::MAX),
        gone: CancellationToken::new(),
        why: OnceLock::new(),
    });
    {
        let mut now = lock(&st.agent.0);
        let taken = now.get(&badge.id).is_some_and(|l| !l.gone.is_cancelled());
        if !(spare && taken) {
            link.say(&Down::Welcome { protocol: wire::VERSION, own: badge.owner.is_some() });
            if let Some(old) = now.insert(badge.id, link.clone()) {
                old.end(close::REPLACED);
            }
        } else {
            link.end(close::REPLACED);
        }
    }
    // Пока агент подключался, токен или право могли отозвать: отзыв видел ещё не это соединение
    if !link.gone.is_cancelled() && !seen(&st, &link).await {
        link.end(close::REVOKED);
    }
    if !link.gone.is_cancelled() {
        tracing::info!(own = badge.owner.is_some(), version = link.about.version, os = link.about.os, "home agent is online");
    }

    let write = async {
        let mut ping = interval(PING);
        ping.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            let m = tokio::select! {
                biased;
                () = link.gone.cancelled() => return,
                _ = ping.tick() => Message::Ping((link.started.elapsed().as_millis() as u64).to_be_bytes().to_vec().into()),
                Some(m) = firsts.recv() => m,
                Some(m) = datas.recv() => m,
            };
            if !send(&mut sink, m).await {
                return;
            }
        }
    };
    let read = async {
        while let Ok(Some(Ok(m))) = timeout(SILENCE, stream.next()).await {
            match m {
                Message::Text(t) => {
                    if let Ok(up) = serde_json::from_str(&t) {
                        link.hear(up);
                    }
                }
                Message::Binary(b) => link.hear_part(b),
                Message::Pong(b) => {
                    if let Ok(at) = b[..].try_into().map(u64::from_be_bytes) {
                        let took = (link.started.elapsed().as_millis() as u64).saturating_sub(at);
                        link.ping.store(took.min(u64::from(u32::MAX - 1)) as u32, Ordering::Relaxed);
                    }
                }
                Message::Close(_) => return,
                Message::Ping(_) => {}
            }
        }
    };
    let mark = async {
        loop {
            tokio::time::sleep(SEEN).await;
            if !seen(&st, &link).await {
                return link.end(close::REVOKED);
            }
        }
    };
    tokio::select! {
        () = write => {}
        () = read => {}
        () = mark => {}
    }
    link.gone.cancel();
    // Всё, что ждало ответа по этому соединению, узнаёт, что его не будет
    lock(&link.asks).clear();
    let mine = {
        let mut now = lock(&st.agent.0);
        let mine = now.get(&badge.id).is_some_and(|l| Arc::ptr_eq(l, &link));
        if mine {
            now.remove(&badge.id);
        }
        mine
    };
    if let Some(code) = link.why.get() {
        refuse(&mut sink, *code).await;
    }
    if mine {
        seen(&st, &link).await;
        tracing::info!(own = badge.owner.is_some(), "home agent is offline");
    }
}
/// `false` — токена уже нет или хозяину больше нельзя.
async fn seen(st: &AppState, link: &Link) -> bool {
    let a = &link.about;
    let mark = async {
        let main: Option<bool> = sqlx::query_scalar(
            "UPDATE home_agent SET last_seen_at = now(), host = $2, version = $3, os = $4 WHERE id = $1 RETURNING is_main",
        )
        .bind(link.badge.id)
        .bind(&a.host)
        .bind(&a.version)
        .bind(&a.os)
        .fetch_optional(&st.db)
        .await?;
        link.main.store(main == Some(true), Ordering::Relaxed);
        Ok::<_, sqlx::Error>(main.is_some() && may(st, link.badge.owner).await?)
    };
    mark.await.unwrap_or_else(|e| {
        tracing::error!(error = %e, "cannot mark the home agent");
        true
    })
}
/// Можно ли сейчас держать такого агента. Общий — всегда: его токен отзывает администратор.
async fn may(st: &AppState, owner: Option<Uuid>) -> sqlx::Result<bool> {
    let Some(user) = owner else { return Ok(true) };
    Ok(User::load(&st.db, &[user]).await?.iter().any(User::may_own_agent))
}
/// Человека отключили, удалили или забрали право — его компьютеры отключаются сразу.
pub async fn enforce(st: &AppState) -> sqlx::Result<()> {
    let owners: Vec<Uuid> = st.agent.all().iter().filter_map(|l| l.badge.owner).collect();
    if owners.is_empty() {
        return Ok(());
    }
    let good: Vec<Uuid> = User::load(&st.db, &owners).await?.iter().filter(|u| u.may_own_agent()).map(|u| u.id).collect();
    // Кто подключился, пока мы спрашивали базу, проверяет себя сам
    st.agent.kick(|b| b.owner.is_some_and(|o| owners.contains(&o) && !good.contains(&o)));
    Ok(())
}

// ─── Токен ───

pub fn new_token() -> AppResult<String> {
    Ok(format!("{}{}", wire::TOKEN, random_token()?))
}
/// Чей это токен. `None` — неверный, отозванный или хозяину больше нельзя.
pub async fn whose(st: &AppState, token: &str) -> sqlx::Result<Option<Badge>> {
    if !token.starts_with(wire::TOKEN) {
        return Ok(None);
    }
    let row: Option<(Uuid, Option<Uuid>)> = sqlx::query_as("SELECT id, user_id FROM home_agent WHERE token_hash = $1")
        .bind(sha256(token).to_vec())
        .fetch_optional(&st.db)
        .await?;
    match row {
        Some((id, owner)) if may(st, owner).await? => Ok(Some(Badge { id, owner })),
        _ => Ok(None),
    }
}
/// Новый токен общего агента. Прежний больше не действует, а подключённый по нему агент отключается.
pub async fn issue(st: &AppState) -> AppResult<(Uuid, String)> {
    let token = new_token()?;
    let id = sqlx::query_scalar(
        "INSERT INTO home_agent (token_hash) VALUES ($1) ON CONFLICT ((true)) WHERE user_id IS NULL DO UPDATE
            SET id = excluded.id, token_hash = excluded.token_hash, created_at = now(), last_seen_at = NULL, host = NULL, version = NULL, os = NULL
         RETURNING id",
    )
    .bind(sha256(&token).to_vec())
    .fetch_one(&st.db)
    .await?;
    st.agent.kick(|b| b.owner.is_none());
    Ok((id, token))
}
pub async fn revoke(st: &AppState) -> AppResult<()> {
    sqlx::query("DELETE FROM home_agent WHERE user_id IS NULL").execute(&st.db).await?;
    st.agent.kick(|b| b.owner.is_none());
    Ok(())
}

// ─── Для людей ───

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Token {
    id: Uuid,
    created_at: DateTime<Utc>,
    last_seen_at: Option<DateTime<Utc>>,
}
/// Не на связи — имя, версия и система последние известные.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    token: Option<Token>,
    online: bool,
    host: Option<String>,
    version: Option<String>,
    os: Option<String>,
    home_network: bool,
    this_computer: bool,
    since: Option<DateTime<Utc>>,
    /// Дорога до агента и обратно
    took_ms: Option<u32>,
}
/// `own` — личный агент, когда о себе спрашивает он сам; иначе общий.
pub async fn view(st: &AppState, own: Option<Uuid>) -> sqlx::Result<View> {
    type Row = (Uuid, DateTime<Utc>, Option<DateTime<Utc>>, Option<String>, Option<String>, Option<String>);
    let row: Option<Row> = sqlx::query_as(
        "SELECT id, created_at, last_seen_at, host, version, os FROM home_agent WHERE CASE WHEN $1::uuid IS NULL THEN user_id IS NULL ELSE id = $1 END",
    )
    .bind(own)
    .fetch_optional(&st.db)
    .await?;
    let link = own.map_or_else(|| st.agent.shared(), |id| st.agent.link(id));
    let live = link.as_deref();
    let (token, host, version, os) = match row {
        Some((id, created_at, last_seen_at, host, version, os)) => {
            // Отметка в базе отстаёт на минуту, а он на связи прямо сейчас
            let last_seen_at = if live.is_some() { Some(Utc::now()) } else { last_seen_at };
            (Some(Token { id, created_at, last_seen_at }), host, version, os)
        }
        None => (None, None, None, None),
    };
    Ok(View {
        token,
        online: live.is_some(),
        host: host.filter(|h| !h.is_empty()),
        version,
        os,
        home_network: live.is_some_and(|l| l.about.home_network),
        this_computer: live.is_some_and(|l| l.about.this_computer),
        since: live.map(|l| l.since),
        took_ms: live.and_then(Link::took),
    })
}

#[cfg(test)]
mod tests {
    use dalycinema_indexers::net::Step;
    use reqwest::Method;

    use super::*;

    /// Агент, который записывает, о чём его просили, и на всё отвечает своим номером.
    struct Fake(Arc<Link>, Arc<Mutex<Vec<Ask>>>);
    fn join(hub: &Hub, owner: Option<&User>, id: u128) -> Fake {
        let ((first, mut asks), (data, _)) = (mpsc::unbounded_channel(), mpsc::channel(4));
        let about = About { host: String::new(), version: String::new(), os: String::new(), home_network: true, this_computer: true };
        let link = Arc::new(Link {
            badge: Badge { id: Uuid::from_u128(id), owner: owner.map(|u| u.id) },
            main: AtomicBool::new(false),
            about,
            since: Utc::now(),
            started: Instant::now(),
            first,
            data,
            asks: Mutex::default(),
            next: AtomicU32::new(1),
            seats: Semaphore::new(8),
            ping: AtomicU32::new(0),
            gone: CancellationToken::new(),
            why: OnceLock::new(),
        });
        lock(&hub.0).insert(link.badge.id, link.clone());
        let (heard, me) = (Arc::new(Mutex::new(Vec::new())), link.clone());
        let log = heard.clone();
        tokio::spawn(async move {
            while let Some(Message::Text(t)) = asks.recv().await {
                let Ok(Down::Ask(ask)) = serde_json::from_str(&t) else { continue };
                let n = ask.id;
                lock(&log).push(ask);
                me.hear(Up::Head { id: n, status: 200, headers: vec![] });
                me.hear_part(pack(n, id.to_string().as_bytes()));
                me.hear(Up::End { id: n });
            }
        });
        Fake(link, heard)
    }
    fn errand(url: &str, home: Home) -> Errand {
        let step = Step { method: Method::GET, url: url.parse().unwrap(), headers: HeaderMap::new(), body: None };
        Errand { step, hosts: vec!["*".into()], home, max: 100, left: Duration::from_secs(5) }
    }
    async fn through(line: &Line) -> Result<String> {
        line.carry(errand("https://a.example/", Home::No)).await.map(|r| String::from_utf8(r.body).unwrap())
    }
    fn person(id: u128, only: bool) -> User {
        User { id: Uuid::from_u128(id), settings: serde_json::json!({"onlyOwnAgent": only}), ..User::default() }
    }

    #[tokio::test]
    async fn everyone_goes_through_their_own() {
        let hub = Arc::new(Hub::default());
        let (anna, boris, clara) = (person(100, false), person(200, false), person(300, false));
        let shared = hub.line("Источник");
        // Общего нет, а личный на связи: общему запросу и чужому человеку он не достаётся
        let one = join(&hub, Some(&anna), 1);
        assert!(!hub.online() && through(&shared).await.unwrap_err().is::<Offline>() && shared.lost());
        assert!(hub.route(&boris, "x", false).unwrap().is_none(), "без агентов сервер ходит сам");
        let lost = hub.route(&boris, "x", true).unwrap().unwrap();
        assert!(!lost.is_own() && through(&lost).await.is_err() && lost.code() == OFFLINE, "общий обещан, но его нет");
        let two = join(&hub, Some(&boris), 2);
        let common = join(&hub, None, 3);
        for (user, answer) in [(&anna, "1"), (&boris, "2"), (&clara, "3")] {
            let line = hub.route(user, "Плагин", true).unwrap().unwrap();
            assert_eq!((through(&line).await.unwrap().as_str(), line.is_own()), (answer, answer != "3"));
        }
        assert_eq!(through(&shared).await.unwrap(), "3");
        assert_eq!([&one, &two, &common].map(|f| lock(&f.1).len()), [1, 1, 2]);
        assert_ne!(hub.own_line(anna.id, "x").unwrap().lane(), hub.own_line(boris.id, "x").unwrap().lane());
        assert!(shared.lane().is_empty());
    }

    #[tokio::test]
    async fn one_computer_until_it_is_gone() {
        let hub = Arc::new(Hub::default());
        let (anna, strict) = (person(100, false), person(100, true));
        let now = async || through(&hub.route(&strict, "x", true).unwrap().unwrap()).await.unwrap();
        let (_common, second) = (join(&hub, None, 9), join(&hub, Some(&anna), 2));
        let first = join(&hub, Some(&anna), 1);
        assert_eq!((now().await, now().await), ("1".into(), "1".into()));
        // Пропал посреди вызова: этот вызов другим адресом не продолжается, следующий идёт через второй
        let line = hub.route(&anna, "x", true).unwrap().unwrap();
        hub.kick_one(first.0.badge.id);
        let e = through(&line).await.unwrap_err();
        assert!(e.is::<Offline>() && line.lost() && line.code() == OWN_OFFLINE && e.to_string() == OWN_OFFLINE_TEXT, "{e:#}");
        assert_eq!(now().await, "2");
        let first = join(&hub, Some(&anna), 1);
        assert_eq!(now().await, "1");
        hub.set_main(anna.id, Some(second.0.badge.id));
        assert_eq!(now().await, "2");
        hub.set_main(anna.id, None);
        assert_eq!(now().await, "1");
        // Не осталось ни одного: запасной путь — только тому, кто его разрешил
        for f in [first, second] {
            hub.kick_one(f.0.badge.id);
        }
        assert!(matches!(hub.route(&strict, "x", true), Err(AppError::Conflict { code: OWN_OFFLINE, .. })));
        assert_eq!(through(&hub.route(&anna, "x", true).unwrap().unwrap()).await.unwrap(), "9");
        assert!(hub.route(&anna, "x", false).unwrap().is_none());
    }

    #[tokio::test]
    async fn someone_elses_home_is_closed() {
        let hub = Arc::new(Hub::default());
        let user = person(100, false);
        let anna = join(&hub, Some(&user), 1);
        let line = hub.own_line(user.id, "x").unwrap();
        for url in [
            "http://192.168.0.1/",
            "http://10.0.0.1:8080/",
            "http://127.0.0.1/",
            "http://2130706433/",
            "http://[::1]/",
            "http://[::ffff:10.0.0.1]/",
            "http://169.254.169.254/",
            "http://localhost/",
            "http://localhost./",
            "http://router/",
            "http://nas.local/",
            "http://nas.home.arpa/",
        ] {
            for home in [Home::Yes, Home::No, Home::Like("a.example".into())] {
                let e = line.carry(errand(url, home)).await.unwrap_err();
                assert!(matches!(e.downcast_ref(), Some(Fault::Closed { zone: Zone::Home })), "{url}: {e:#}");
            }
        }
        // Пароль без шифрования пустили бы только домой, а туда нельзя
        assert!(line.carry(errand("http://a.example/", Home::Only)).await.is_err());
        assert!(lock(&anna.1).is_empty());
        // Обычный сайт открывается, но и агенту сказано: домой нельзя
        for home in [Home::Yes, Home::Like("192.168.0.1".into())] {
            line.carry(errand("https://a.example/", home)).await.unwrap();
        }
        assert!(lock(&anna.1).iter().all(|a| a.home == Home::No) && lock(&anna.1).len() == 2);
        // Общим агентом распоряжается администратор: для него всё по-прежнему
        let common = join(&hub, None, 2);
        hub.line("x").carry(errand("http://192.168.0.1/", Home::Yes)).await.unwrap();
        assert_eq!(lock(&common.1)[0].home, Home::Yes);
    }
}
