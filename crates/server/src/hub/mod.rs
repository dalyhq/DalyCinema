//! DalyHub — общий дом сервисов Daly: через него входят, там живут друзья, и туда сервер рассказывает, что у него нового.
//!
//! Подключение одно: из окружения или по коду, который администратор взял в Хабе. Меняется оно на ходу, поэтому
//! действующего провайдера входа спрашивают у [`AppState::oidc`], а сам Хаб — у [`Hub::link`]. Без Хаба всё живёт как раньше.
//!
//! - здесь — подключение, разговор с Хабом и люди, пришедшие оттуда;
//! - [`outbox`] — о чём сервер сообщает сам;
//! - [`agent`] — домашний агент, до которого можно дотянуться через Хаб;
//! - `routes/bridge.rs` — что Хаб спрашивает у сервера.

pub mod agent;
pub mod links;
pub mod outbox;

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard, RwLock},
    time::{Duration, Instant},
};

use anyhow::Context;
use axum::http::StatusCode;
use chrono::{DateTime, Utc};
use dalyhub_protocol::{
    Kind,
    agent::Ready,
    bridge::{self, Manifest, SUBS, Subs},
    pair,
};
use reqwest::Method;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::{
    AppState, Config, access,
    auth::at_home,
    config::{HubConfig, OidcConfig},
    crypto::{Vault, secrets_match},
    error::{AppError, AppResult},
    logs,
    oidc::{Identity, Oidc},
};

/// Куда Хаб возвращает человека после входа
pub const CALLBACK: &str = "/api/auth/oidc/callback";
/// Дольше страница Хаба не ждёт; агента и подключение ждём отдельно
const WAIT: Duration = Duration::from_secs(8);
const PAIR_WAIT: Duration = Duration::from_secs(15);
/// Экран не должен ждать Хаб
pub const GLANCE: Duration = Duration::from_secs(1);
/// Сколько помним, на связи ли компьютер
const READY: Duration = Duration::from_secs(10);
/// Как часто смотрим, не подключили ли Хаб командой
const LOOK: Duration = Duration::from_secs(3);

const SECRET: &str = "hub:secret";
const TOKEN: &str = "hub:token";

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

// ─── Адреса ───

/// Адрес, который ввёл человек: «hub.example.com» тоже годится. Открытый http — только внутри дома.
pub fn address(text: &str) -> Option<String> {
    let text = text.trim();
    let near = |u: &url::Url| match u.host() {
        Some(url::Host::Domain(d)) => !d.contains('.') || d.ends_with(".localhost"),
        Some(url::Host::Ipv4(ip)) => at_home(ip.into()),
        Some(url::Host::Ipv6(ip)) => at_home(ip.into()),
        None => false,
    };
    let url = if text.contains("://") {
        url::Url::parse(text).ok()?
    } else {
        let u = url::Url::parse(&format!("https://{text}")).ok()?;
        if near(&u) { url::Url::parse(&format!("http://{text}")).ok()? } else { u }
    };
    let plain = url.username().is_empty() && url.password().is_none() && url.query().is_none() && url.fragment().is_none();
    let open = url.scheme() == "https" || url.scheme() == "http" && near(&url);
    (plain && open && url.path() == "/" && url.host().is_some()).then(|| url.origin().ascii_serialization())
}

// ─── Подключение ───

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Ok,
    /// Не отвечает
    Silent,
    /// Не узнаёт этот сервер: подключение на той стороне отменили
    Denied,
}
struct Talk {
    seen: Option<DateTime<Utc>>,
    state: State,
}

/// Почему Хаб не помог.
#[derive(Debug, thiserror::Error)]
pub enum Trouble {
    #[error("the hub does not know this server")]
    Denied,
    #[error("the hub is silent: {0}")]
    Silent(String),
    #[error("the hub answered {0} {1}")]
    Answered(StatusCode, String),
}
impl From<Trouble> for AppError {
    fn from(e: Trouble) -> Self {
        tracing::warn!(error = %e, "the hub did not help");
        unreachable()
    }
}
pub fn unreachable() -> AppError {
    AppError::Hub {
        status: StatusCode::BAD_GATEWAY, code: "hub_unreachable", message: "DalyHub не отвечает, попробуйте чуть позже"
    }
}
pub fn no_hub() -> AppError {
    AppError::Conflict { code: "no_hub", message: "сервер не подключён к DalyHub".into() }
}
fn wrong(code: &'static str, message: &'static str) -> AppError {
    AppError::Hub { status: StatusCode::BAD_REQUEST, code, message }
}
fn bad_url() -> AppError {
    wrong("bad_url", "нужен адрес вида https://hub.example.com")
}
fn by_env() -> AppError {
    AppError::Conflict {
        code: "hub_by_env", message: "DalyHub подключён настройками сервера: менять его нужно там".into()
    }
}

/// Что известно о компьютерах. `Err` — ответа нет, а `true` в нём — что спросить об этом старый Хаб не умеет.
type Known = Result<Ready, bool>;

/// Действующее подключение.
pub struct Link {
    pub by_env: bool,
    pub name: String,
    /// Адрес для людей
    pub url: String,
    /// Адрес для самого сервера
    base: String,
    token: String,
    /// Каким адресом сервер назвался при подключении
    known_as: Option<String>,
    pub paired_at: Option<DateTime<Utc>>,
    pub oidc: Arc<Oidc>,
    http: reqwest::Client,
    talk: Mutex<Talk>,
    ready: Mutex<HashMap<Option<Uuid>, (Instant, Known)>>,
}

impl Link {
    fn new(oidc: OidcConfig, url: String, base: String, token: String) -> anyhow::Result<Self> {
        // Переадресация унесла бы токен моста на чужой сайт
        let http = reqwest::Client::builder()
            .user_agent(concat!("DalyCinema/", env!("CARGO_PKG_VERSION")))
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(4))
            .build()?;
        logs::hide_more([Some(token.clone()), oidc.client_secret.clone()].into_iter().flatten());
        let inside = OidcConfig { base: (base != oidc.issuer).then(|| base.clone()), ..oidc };
        Ok(Self {
            by_env: false,
            name: inside.title.clone(),
            url,
            base,
            token,
            known_as: None,
            paired_at: None,
            oidc: Arc::new(Oidc::new(inside, http.clone())),
            http,
            talk: Mutex::new(Talk { seen: None, state: State::Silent }),
            ready: Mutex::default(),
        })
    }
    fn from_env(hub: &HubConfig, oidc: &OidcConfig) -> anyhow::Result<Self> {
        let url = address(&oidc.issuer).unwrap_or_else(|| hub.url.clone());
        let link = Self::new(oidc.clone(), url, hub.url.clone(), hub.token.clone())?;
        Ok(Self { by_env: true, ..link })
    }
    fn from_row(r: Row, vault: &Vault) -> anyhow::Result<Self> {
        let (Some(secret), Some(token)) = (vault.open(SECRET, &r.client_secret), vault.open(TOKEN, &r.token)) else {
            anyhow::bail!("the keys of the hub cannot be read: pair again");
        };
        let link = Self::new(provider(&r.name, &r.issuer, r.client_id, secret, r.friends_endpoint), r.url, r.base, token)?;
        Ok(Self { known_as: Some(r.public_url), paired_at: Some(r.paired_at), ..link })
    }

    pub fn issuer(&self) -> &str {
        &self.oidc.config.issuer
    }
    /// Тот ли это Хаб. Верный токен заодно значит, что о нас там помнят.
    pub fn recognizes(&self, token: &str) -> bool {
        let ours = secrets_match(&self.token, token);
        if ours {
            self.heard();
        }
        ours
    }
    fn heard(&self) {
        *lock(&self.talk) = Talk { seen: Some(Utc::now()), state: State::Ok };
    }
    fn failed(&self, state: State) {
        lock(&self.talk).state = state;
    }
    pub fn state(&self) -> State {
        lock(&self.talk).state
    }
    pub fn seen(&self) -> Option<DateTime<Utc>> {
        lock(&self.talk).seen
    }

    fn request(&self, method: Method, path: &str) -> reqwest::RequestBuilder {
        self.http.request(method, format!("{}{path}", self.base)).bearer_auth(&self.token)
    }
    /// Отправляет запрос и запоминает, чем кончилось. Ответ с ошибкой — тоже ответ: Хаб жив.
    async fn talk(&self, req: reqwest::RequestBuilder) -> Result<reqwest::Response, Trouble> {
        if self.state() == State::Denied {
            return Err(Trouble::Denied);
        }
        let res = match req.send().await {
            Ok(r) => r,
            Err(e) => {
                self.failed(State::Silent);
                return Err(Trouble::Silent(format!("{:#}", anyhow::Error::from(e.without_url()))));
            }
        };
        match res.status() {
            StatusCode::UNAUTHORIZED => {
                self.failed(State::Denied);
                Err(Trouble::Denied)
            }
            // За Хабом стоит прокси: это он говорит, что Хаба нет
            s @ (StatusCode::SERVICE_UNAVAILABLE | StatusCode::GATEWAY_TIMEOUT) => {
                self.failed(State::Silent);
                Err(Trouble::Silent(s.to_string()))
            }
            _ => {
                self.heard();
                Ok(res)
            }
        }
    }
    async fn asked(&self, req: reqwest::RequestBuilder) -> Result<reqwest::Response, Trouble> {
        let res = self.talk(req).await?;
        let status = res.status();
        if status.is_success() {
            return Ok(res);
        }
        let v: Value = res.json().await.unwrap_or_default();
        Err(Trouble::Answered(status, v["error"]["code"].as_str().unwrap_or_default().into()))
    }
    async fn json<T: DeserializeOwned>(&self, req: reqwest::RequestBuilder) -> Result<T, Trouble> {
        self.asked(req).await?.json().await.map_err(|e| Trouble::Silent(e.without_url().to_string()))
    }
    pub async fn get<T: DeserializeOwned>(&self, path: &str, query: &[(&str, String)], wait: Duration) -> Result<T, Trouble> {
        let mut url = url::Url::parse(&format!("{}{path}", self.base)).map_err(|e| Trouble::Silent(e.to_string()))?;
        if !query.is_empty() {
            url.query_pairs_mut().extend_pairs(query);
        }
        self.json(self.http.get(url).bearer_auth(&self.token).timeout(wait)).await
    }
    pub async fn post<T: DeserializeOwned>(&self, path: &str, body: &impl Serialize) -> Result<T, Trouble> {
        self.json(self.request(Method::POST, path).json(body).timeout(WAIT)).await
    }
    /// Ответа не ждём, важен только успех.
    async fn tell(&self, path: &str, body: &Value) -> Result<(), Trouble> {
        self.asked(self.request(Method::POST, path).json(body).timeout(WAIT)).await.map(drop)
    }

    async fn computers(&self, sub: Option<Uuid>, wait: Duration) -> Known {
        if let Some((at, ready)) = lock(&self.ready).get(&sub)
            && at.elapsed() < READY
        {
            return ready.clone();
        }
        let query: Vec<(&str, String)> = sub.iter().map(|s| ("sub", s.to_string())).collect();
        let ready = self.get("/api/bridge/agent/status", &query, wait).await;
        let ready = ready.map_err(|e| matches!(e, Trouble::Answered(StatusCode::NOT_FOUND | StatusCode::METHOD_NOT_ALLOWED, _)));
        let mut all = lock(&self.ready);
        all.retain(|_, (at, _)| at.elapsed() < READY);
        all.insert(sub, (Instant::now(), ready.clone()));
        ready
    }
    /// Кто из компьютеров готов: свой у человека и общий. Хаб промолчал — `None`.
    pub async fn ready(&self, sub: Option<Uuid>, wait: Duration) -> Option<Ready> {
        self.computers(sub, wait).await.ok()
    }
    /// Стоит ли просить: компьютер этого человека (без `sub` — общий) на связи.
    pub async fn can_go(&self, sub: Option<Uuid>, wait: Duration) -> bool {
        match self.computers(sub, wait).await {
            Ok(r) => if sub.is_some() { r.own } else { r.shared }.is_some_and(|c| c.online),
            Err(worth) => worth,
        }
    }
    /// Запрос руками домашнего агента. Срок у него свой, за ним следит тот, кто просит.
    async fn fetch(&self, f: &dalyhub_protocol::agent::Fetch) -> Result<reqwest::Response, Trouble> {
        self.talk(self.request(Method::POST, "/api/bridge/agent/fetch").json(f)).await
    }
    pub fn forget_ready(&self) {
        lock(&self.ready).clear();
    }

    /// Кого из этих людей Хаб знает. `None` — Хаб для такого вопроса слишком старый.
    async fn known(&self, subs: &[Uuid]) -> Result<Option<Vec<Uuid>>, Trouble> {
        let mut known = Vec::new();
        for part in subs.chunks(SUBS) {
            match self.post::<Subs>("/api/bridge/people/known", &Subs { subs: part.to_vec() }).await {
                Ok(s) => known.extend(s.subs.into_iter().filter(|s| part.contains(s))),
                Err(Trouble::Answered(StatusCode::NOT_FOUND | StatusCode::METHOD_NOT_ALLOWED, _)) => return Ok(None),
                Err(e) => return Err(e),
            }
        }
        Ok(Some(known))
    }
}

fn provider(name: &str, issuer: &str, client_id: String, secret: String, friends: String) -> OidcConfig {
    OidcConfig {
        id: "hub".into(),
        issuer: issuer.into(),
        client_id,
        client_secret: Some(secret),
        title: name.into(),
        scopes: "openid email profile".into(),
        admin_claim: Some("roles".into()),
        admin_values: vec!["admin".into()],
        client_auth: None,
        base: None,
        friends_endpoint: Some(friends),
    }
}

#[derive(Default)]
pub struct Hub {
    link: RwLock<Option<Arc<Link>>>,
    /// Какую строку таблицы уже прочли
    rev: Mutex<Option<Uuid>>,
    /// Подключение меняют по одному
    changing: tokio::sync::Mutex<()>,
    pub outbox: outbox::Outbox,
    pub soundtracks: crate::routes::hub::Soundtracks,
    pub disks: crate::routes::bridge::Shelf,
}
impl Hub {
    pub fn from_env(config: &Config) -> anyhow::Result<Self> {
        let link = match (&config.hub, &config.oidc) {
            (Some(hub), Some(oidc)) => Some(Arc::new(Link::from_env(hub, oidc)?)),
            _ => None,
        };
        Ok(Self { link: RwLock::new(link), ..Self::default() })
    }
    pub fn link(&self) -> Option<Arc<Link>> {
        self.link.read().unwrap_or_else(|e| e.into_inner()).clone()
    }
    /// У этих людей поменялось, что смотреть дальше.
    pub fn shelves(&self, people: &[Uuid]) {
        if self.link().is_some() {
            people.iter().for_each(|p| self.outbox.shelf(*p));
        }
    }
    fn set(&self, link: Option<Arc<Link>>) {
        *self.link.write().unwrap_or_else(|e| e.into_inner()) = link;
    }
}

impl AppState {
    /// Действующий провайдер входа: Хаб, а без него — тот, что в настройках сервера.
    pub fn oidc(&self) -> Option<Arc<Oidc>> {
        self.hub.link().map(|l| l.oidc.clone()).or_else(|| self.provider.clone())
    }
    fn desk(&self) -> Desk<'_> {
        Desk { db: &self.db, config: &self.config, vault: &self.vault }
    }
}

#[derive(sqlx::FromRow)]
struct Row {
    rev: Uuid,
    url: String,
    base: String,
    name: String,
    issuer: String,
    client_id: String,
    client_secret: String,
    token: String,
    friends_endpoint: String,
    public_url: String,
    paired_at: DateTime<Utc>,
}
const ROW: &str = "SELECT rev, url, base, name, issuer, client_id, client_secret, token, friends_endpoint, public_url, paired_at FROM hub";

/// Читает подключение из базы, если оно поменялось. `true` — поменялось.
pub async fn load(st: &AppState) -> anyhow::Result<bool> {
    if st.config.hub.is_some() {
        return Ok(false);
    }
    let rev: Option<Uuid> = sqlx::query_scalar("SELECT rev FROM hub").fetch_optional(&st.db).await?;
    if *lock(&st.hub.rev) == rev {
        return Ok(false);
    }
    let row: Option<Row> = sqlx::query_as(ROW).fetch_optional(&st.db).await?;
    let rev = row.as_ref().map(|r| r.rev);
    let link = row.map(|r| Link::from_row(r, &st.vault)).transpose().unwrap_or_else(|e| {
        tracing::error!(error = %e, "DalyHub is not connected");
        None
    });
    st.hub.outbox.clear();
    st.hub.soundtracks.clear();
    st.friends.forget_all();
    st.hub.set(link.map(Arc::new));
    *lock(&st.hub.rev) = rev;
    greet(st);
    Ok(true)
}
/// Первые слова: где сервер живёт и что у него есть.
fn greet(st: &AppState) {
    let Some(link) = st.hub.link() else { return };
    tracing::info!(hub = link.url, "DalyHub is connected");
    if link.known_as.as_ref() != Some(&st.config.public_url) {
        st.hub.outbox.address(&st.config.public_url);
    }
    st.hub.outbox.changed(&[bridge::Part::Manifest], &[]);
}
pub fn spawn(st: &AppState) -> Vec<tokio::task::JoinHandle<()>> {
    greet(st);
    let look = st.clone();
    let look = tokio::spawn(async move {
        let mut tick = tokio::time::interval(LOOK);
        loop {
            tick.tick().await;
            if let Err(e) = load(&look).await {
                tracing::error!(error = %e, "cannot read how the hub is connected");
            }
        }
    });
    let mut all = outbox::spawn(st);
    all.push(look);
    all
}

// ─── Подключить и отключить ───

/// Всё, что нужно для подключения: команде весь сервер ни к чему.
pub struct Desk<'a> {
    pub db: &'a PgPool,
    pub config: &'a Config,
    pub vault: &'a Vault,
}
impl Desk<'_> {
    /// Действующее подключение; для команды — прямо из базы.
    async fn link(&self) -> AppResult<Link> {
        if let (Some(hub), Some(oidc)) = (&self.config.hub, &self.config.oidc) {
            return Ok(Link::from_env(hub, oidc)?);
        }
        let row: Row = sqlx::query_as(ROW).fetch_optional(self.db).await?.ok_or_else(no_hub)?;
        Ok(Link::from_row(row, self.vault)?)
    }
}

/// Кто этот сервер, без подробностей: остальное Хаб спросит сам.
pub async fn introduce(db: &PgPool, config: &Config) -> sqlx::Result<Manifest> {
    let name: Option<String> = sqlx::query_scalar("SELECT data->>'serverName' FROM server_settings").fetch_one(db).await?;
    Ok(Manifest {
        protocol: bridge::VERSION,
        kind: Kind::Cinema,
        name: name.filter(|n| !n.trim().is_empty()),
        version: env!("CARGO_PKG_VERSION").into(),
        public_url: config.public_url.clone(),
        builds: vec![],
        health: vec![],
        disks: vec![],
        load: None,
        abilities: vec![],
    })
}

async fn connect(d: &Desk<'_>, url: &str, code: &str, internal: Option<&str>) -> AppResult<()> {
    if d.config.hub.is_some() {
        return Err(by_env());
    }
    let base = address(url).ok_or_else(bad_url)?;
    let internal = internal.filter(|u| !u.trim().is_empty()).map(|u| address(u).ok_or_else(bad_url)).transpose()?;
    let bad_code = || wrong("bad_code", "код не подошёл: возьмите в DalyHub новый");
    let code = pair::normalize(code).ok_or_else(bad_code)?;
    let ask = pair::Request {
        code,
        manifest: introduce(d.db, d.config).await?,
        redirect_uris: vec![format!("{}{CALLBACK}", d.config.public_url)],
        internal_url: internal.clone(),
    };
    let http =
        reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).timeout(PAIR_WAIT).build().map_err(anyhow::Error::from)?;
    let silent = |why: String| {
        tracing::warn!(error = why, "cannot pair with the hub");
        AppError::Hub {
            status: StatusCode::BAD_GATEWAY, code: "hub_unreachable", message: "по этому адресу DalyHub не отвечает"
        }
    };
    let res = http.post(format!("{base}{}", pair::PATH)).json(&ask).send().await.map_err(|e| silent(e.without_url().to_string()))?;
    let status = res.status();
    let v: Value = res.json().await.map_err(|e| silent(format!("{status}: {}", e.without_url())))?;
    if !status.is_success() {
        return Err(match (status, v["error"]["code"].as_str().unwrap_or_default()) {
            (StatusCode::TOO_MANY_REQUESTS, _) => AppError::TooManyRequests,
            (StatusCode::BAD_REQUEST, "bad_address" | "bad_redirect") => {
                wrong("bad_url", "DalyHub не принял адрес этого сервера: проверьте DALYCINEMA_PUBLIC_URL")
            }
            (StatusCode::BAD_REQUEST, "other_kind") => wrong("bad_code", "этот код выдан для другого сервиса"),
            (StatusCode::BAD_REQUEST, "bad_code") => bad_code(),
            (_, code) => silent(format!("{status} {code}")),
        });
    }
    let r: pair::Response = serde_json::from_value(v).map_err(|e| silent(e.to_string()))?;
    let odd = || silent("the hub sent an odd address".into());
    let issuer = address(&r.oidc_issuer).ok_or_else(odd)?;
    let mut url = address(&r.hub_url).ok_or_else(odd)?;
    let mut friends = r.friends_endpoint;
    // Хаб постарше принимает `internalUrl` за собственный адрес и возвращает его же: люди по нему не попадут никуда
    if let Some(ours) = internal.filter(|i| *i == url) {
        url.clone_from(&issuer);
        friends = friends.strip_prefix(&ours).map_or(friends.clone(), |rest| format!("{base}{rest}"));
    }
    let name = Some(r.hub_name.trim()).filter(|n| !n.is_empty()).unwrap_or("DalyHub").chars().take(80).collect::<String>();

    let mut tx = d.db.begin().await?;
    let before: Option<String> = sqlx::query_scalar("SELECT issuer FROM hub FOR UPDATE").fetch_optional(&mut *tx).await?;
    if let Some(before) = before.filter(|b| *b != issuer) {
        part(&mut tx, &before, false).await?;
    }
    sqlx::query(
        "INSERT INTO hub (url, base, name, service_id, issuer, client_id, client_secret, token, friends_endpoint, public_url) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)
         ON CONFLICT (id) DO UPDATE SET rev = uuidv7(), url = $1, base = $2, name = $3, service_id = $4, issuer = $5, client_id = $6, client_secret = $7, token = $8,
             friends_endpoint = $9, public_url = $10, paired_at = now()",
    )
    .bind(url)
    .bind(base)
    .bind(name)
    .bind(r.service_id)
    .bind(issuer)
    .bind(r.oidc_client_id)
    .bind(d.vault.seal(SECRET, &r.oidc_client_secret)?)
    .bind(d.vault.seal(TOKEN, &r.bridge_token)?)
    .bind(friends)
    .bind(&d.config.public_url)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Хаба больше нет. Что он запретил, остаётся в силе, но решает это теперь здешний администратор.
async fn part(tx: &mut PgConnection, issuer: &str, back: bool) -> sqlx::Result<Vec<Uuid>> {
    let mut returned = Vec::new();
    if back {
        // Второй аккаунт с прежним входом мог появиться за это время: занятое место не отнимаем
        returned = sqlx::query_scalar(
            "UPDATE users u SET issuer = m.issuer FROM hub_moves m WHERE m.user_id = u.id AND m.to_issuer = $1 AND u.issuer = $1
                AND NOT EXISTS (SELECT 1 FROM users x WHERE x.issuer = m.issuer AND x.subject = u.subject) RETURNING u.id",
        )
        .bind(issuer)
        .fetch_all(&mut *tx)
        .await?;
        sqlx::query("DELETE FROM hub_moves WHERE user_id = ANY($1)").bind(&returned).execute(&mut *tx).await?;
        unshare(tx, &returned).await?;
    }
    sqlx::query("UPDATE users SET max_age = least(max_age, hub_max_age), hub_max_age = NULL WHERE hub_max_age IS NOT NULL")
        .execute(&mut *tx)
        .await?;
    sqlx::query("UPDATE users SET blocked_at = coalesce(blocked_at, now()), hub_closed = false WHERE hub_closed").execute(&mut *tx).await?;
    // Снять права, выданные Хабом, было бы уже некому
    sqlx::query(
        "UPDATE users SET idp_admin = false, roles = CASE WHEN 'admin' = ANY(roles) THEN roles ELSE roles || '{admin}'::text[] END WHERE idp_admin AND issuer = $1",
    )
    .bind(issuer)
    .execute(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM hub_people").execute(&mut *tx).await?;
    Ok(returned)
}
/// Дружбы сменивших центр: новый центр о них ещё не знает и не должен стереть их при первой сверке.
async fn unshare(tx: &mut PgConnection, people: &[Uuid]) -> sqlx::Result<()> {
    sqlx::query("UPDATE friendships SET shared = false WHERE shared AND (user_id = ANY($1) OR friend_id = ANY($1))")
        .bind(people)
        .execute(&mut *tx)
        .await?;
    sqlx::query("UPDATE friend_requests SET shared = false WHERE shared AND (from_id = ANY($1) OR to_id = ANY($1))")
        .bind(people)
        .execute(&mut *tx)
        .await?;
    Ok(())
}

async fn disconnect(d: &Desk<'_>, back: bool) -> AppResult<()> {
    if d.config.hub.is_some() {
        return Err(by_env());
    }
    let mut tx = d.db.begin().await?;
    let issuer: Option<String> = sqlx::query_scalar("DELETE FROM hub RETURNING issuer").fetch_optional(&mut *tx).await?;
    if let Some(issuer) = issuer {
        part(&mut tx, &issuer, back).await?;
    }
    tx.commit().await?;
    Ok(())
}

pub async fn pair(st: &AppState, url: &str, code: &str, internal: Option<&str>) -> AppResult<()> {
    let _turn = st.hub.changing.lock().await;
    connect(&st.desk(), url, code, internal).await?;
    load(st).await?;
    Ok(())
}
pub async fn unpair(st: &AppState, back: bool) -> AppResult<()> {
    let _turn = st.hub.changing.lock().await;
    disconnect(&st.desk(), back).await?;
    load(st).await?;
    access::enforce(st).await
}

// ─── Люди прежнего центра входа ───

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Moved {
    pub moved: usize,
    /// Хаб их не знает: войти через него они бы не смогли
    pub left: usize,
    /// У них здесь уже есть второй аккаунт, с входом через Хаб
    pub conflicts: usize,
}

/// Кто входит через этот центр: человек и его номер там. Чужой номер, не похожий на uuid, Хаб знать не может.
async fn people_of(db: &PgPool, issuer: &str) -> sqlx::Result<Vec<(Uuid, Option<Uuid>)>> {
    let rows: Vec<(Uuid, String)> = sqlx::query_as("SELECT id, subject FROM users WHERE issuer = $1 AND subject IS NOT NULL AND NOT guest")
        .bind(issuer)
        .fetch_all(db)
        .await?;
    // Только строчная запись с дефисами: в базе sub лежит дословно, и другой он после перевода не подошёл бы
    Ok(rows.into_iter().map(|(id, s)| (id, Uuid::parse_str(&s).ok().filter(|u| u.to_string() == s))).collect())
}

async fn relocate(d: &Desk<'_>, link: &Link, from: &str) -> AppResult<(Moved, Vec<Uuid>)> {
    if from == "local" || from == link.issuer() {
        return Err(wrong("bad_request", "этих людей переводить незачем"));
    }
    let people = people_of(d.db, from).await?;
    let subs: Vec<Uuid> = people.iter().filter_map(|p| p.1).collect();
    let known = link.known(&subs).await?.ok_or_else(|| AppError::Conflict {
        code: "hub_too_old",
        message: "DalyHub слишком старый: обновите его и попробуйте ещё раз".into(),
    })?;
    let ready: Vec<Uuid> = people.iter().filter(|p| p.1.is_some_and(|s| known.contains(&s))).map(|p| p.0).collect();
    let mut tx = d.db.begin().await?;
    let moved: Vec<Uuid> = sqlx::query_scalar(
        "UPDATE users u SET issuer = $3 WHERE u.id = ANY($1) AND u.issuer = $2
            AND NOT EXISTS (SELECT 1 FROM users x WHERE x.issuer = $3 AND x.subject = u.subject) RETURNING u.id",
    )
    .bind(&ready)
    .bind(from)
    .bind(link.issuer())
    .fetch_all(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO hub_moves (user_id, issuer, to_issuer) SELECT unnest($1::uuid[]), $2, $3
         ON CONFLICT (user_id) DO UPDATE SET issuer = $2, to_issuer = $3, at = now()",
    )
    .bind(&moved)
    .bind(from)
    .bind(link.issuer())
    .execute(&mut *tx)
    .await?;
    // О них Хаб рассказал сразу после подключения, когда здесь их ещё не узнавали. Доступ и права решит следующий вход
    sqlx::query("UPDATE users u SET hub_max_age = p.max_age FROM hub_people p WHERE u.id = ANY($1) AND u.subject = p.sub::text")
        .bind(&moved)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "UPDATE users u SET settings = jsonb_set(u.settings, '{privateSession}', to_jsonb(p.private_session)) FROM hub_people p
         WHERE u.id = ANY($1) AND u.subject = p.sub::text",
    )
    .bind(&moved)
    .execute(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM hub_people p USING users u WHERE u.id = ANY($1) AND u.subject = p.sub::text")
        .bind(&moved)
        .execute(&mut *tx)
        .await?;
    unshare(&mut tx, &moved).await?;
    tx.commit().await?;
    let n = Moved { moved: moved.len(), left: people.len() - ready.len(), conflicts: ready.len() - moved.len() };
    tracing::info!(from, moved = n.moved, left = n.left, conflicts = n.conflicts, "people moved to the hub");
    Ok((n, moved))
}

pub async fn move_people(st: &AppState, from: &str) -> AppResult<Moved> {
    let _turn = st.hub.changing.lock().await;
    let link = st.hub.link().ok_or_else(no_hub)?;
    let (n, people) = relocate(&st.desk(), &link, from).await?;
    st.friends.forget(&people);
    let subs = subs_of(&st.db, &link, &people).await?;
    if !subs.is_empty() {
        st.hub.outbox.changed(&[bridge::Part::Feed, bridge::Part::Rooms], &subs);
    }
    access::enforce(st).await?;
    Ok(n)
}

#[derive(Serialize)]
struct Former {
    issuer: String,
    people: usize,
    /// Сколько из них Хаб уже знает; `null` — спросить не вышло
    known: Option<usize>,
    /// Скольким из известных переезжать некуда: там уже их второй аккаунт
    conflicts: usize,
}
async fn former(st: &AppState, link: &Link) -> AppResult<Vec<Former>> {
    let issuers: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT issuer FROM users WHERE issuer IS NOT NULL AND subject IS NOT NULL AND issuer NOT IN ('local', $1) AND NOT guest ORDER BY 1",
    )
    .bind(link.issuer())
    .fetch_all(&st.db)
    .await?;
    let mut out = Vec::new();
    for issuer in issuers {
        let people = people_of(&st.db, &issuer).await?;
        let subs: Vec<Uuid> = people.iter().filter_map(|p| p.1).collect();
        let known = link.known(&subs).await.ok().flatten();
        let taken: i64 = sqlx::query_scalar("SELECT count(*) FROM users WHERE issuer = $1 AND subject = ANY($2)")
            .bind(link.issuer())
            .bind(known.iter().flatten().map(Uuid::to_string).collect::<Vec<_>>())
            .fetch_one(&st.db)
            .await?;
        out.push(Former { issuer, people: people.len(), known: known.map(|k| k.len()), conflicts: taken as usize });
    }
    Ok(out)
}

/// Что показать администратору.
pub async fn status(st: &AppState) -> AppResult<Value> {
    let Some(link) = st.hub.link() else {
        return Ok(json!({"connected": false, "source": null, "hub": null, "former": [], "moved": [], "agent": null}));
    };
    let agent = link.ready(None, Duration::from_secs(3)).await;
    let former = former(st, &link).await?;
    let moved: Vec<(String, i64, DateTime<Utc>)> =
        sqlx::query_as("SELECT issuer, count(*), max(at) FROM hub_moves WHERE to_issuer = $1 GROUP BY issuer ORDER BY 1")
            .bind(link.issuer())
            .fetch_all(&st.db)
            .await?;
    Ok(json!({
        "connected": true,
        "source": if link.by_env { "env" } else { "code" },
        "hub": {"name": link.name, "url": link.url, "pairedAt": link.paired_at, "lastSeenAt": link.seen(), "state": link.state()},
        "former": former,
        "moved": moved.into_iter().map(|(issuer, people, at)| json!({"issuer": issuer, "people": people, "at": at})).collect::<Vec<_>>(),
        "agent": agent,
    }))
}

/// Компьютер в Хабе вместо здешнего агента: общий или этого человека. Нет Хаба или человек вошёл не через него — `None`.
pub async fn computer(st: &AppState, user: Option<Uuid>) -> AppResult<Option<Value>> {
    let Some(link) = st.hub.link() else { return Ok(None) };
    let sub = match user {
        Some(u) => match sub(&st.db, &link, u).await? {
            None => return Ok(None),
            some => some,
        },
        None => None,
    };
    let ready = link.ready(sub, GLANCE).await;
    let known = ready.is_some();
    let computer = ready.and_then(|r| if sub.is_some() { r.own } else { r.shared });
    Ok(Some(json!({"name": link.name, "url": link.url, "known": known, "computer": computer})))
}

// ─── Люди Хаба ───

/// Номер человека в Хабе. Нет — вошёл не через Хаб.
pub async fn sub(db: &PgPool, link: &Link, user: Uuid) -> sqlx::Result<Option<Uuid>> {
    Ok(subs_of(db, link, &[user]).await?.pop())
}
pub async fn subs_of(db: &PgPool, link: &Link, people: &[Uuid]) -> sqlx::Result<Vec<Uuid>> {
    let subs: Vec<String> = sqlx::query_scalar("SELECT subject FROM users WHERE issuer = $1 AND id = ANY($2)")
        .bind(link.issuer())
        .bind(people)
        .fetch_all(db)
        .await?;
    Ok(subs.iter().filter_map(|s| Uuid::parse_str(s).ok()).collect())
}
pub async fn user_of(st: &AppState, link: &Link, sub: Uuid) -> sqlx::Result<Option<Uuid>> {
    sqlx::query_scalar("SELECT id FROM users WHERE issuer = $1 AND subject = $2")
        .bind(link.issuer())
        .bind(sub.to_string())
        .fetch_optional(&st.db)
        .await
}

/// Человек вошёл через Хаб: возраст и приватная сессия — как там. Раз Хаб его впустил, доступ открыт.
pub async fn admit(tx: &mut PgConnection, user: Uuid, i: &Identity) -> sqlx::Result<()> {
    sqlx::query(
        "UPDATE users SET hub_closed = false, hub_max_age = CASE WHEN $2 THEN $3 ELSE hub_max_age END,
             settings = CASE WHEN $4::boolean IS NULL THEN settings ELSE jsonb_set(settings, '{privateSession}', to_jsonb($4::boolean)) END WHERE id = $1",
    )
    .bind(user)
    .bind(i.max_age.is_some())
    .bind(i.max_age.flatten())
    .bind(i.private_session)
    .execute(&mut *tx)
    .await?;
    Ok(())
}

/// Хаб сказал, что у человека поменялось.
pub async fn person(st: &AppState, link: &Link, p: &bridge::Person) -> AppResult<()> {
    let max_age = p.max_age_rating.map(i32::from);
    let Some(user) = user_of(st, link, p.sub).await? else {
        sqlx::query("INSERT INTO hub_people (sub, max_age, private_session) VALUES ($1, $2, $3) ON CONFLICT (sub) DO UPDATE SET max_age = $2, private_session = $3, at = now()")
            .bind(p.sub)
            .bind(max_age)
            .bind(p.private_session)
            .execute(&st.db)
            .await?;
        return Ok(());
    };
    let mut tx = st.db.begin().await?;
    sqlx::query("UPDATE users SET idp_admin = $2, hub_max_age = $3, hub_closed = $4 WHERE id = $1")
        .bind(user)
        .bind(p.admin && p.access)
        .bind(max_age)
        .bind(!p.access)
        .execute(&mut *tx)
        .await?;
    if !p.access {
        sqlx::query("DELETE FROM sessions WHERE user_id = $1").bind(user).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    keep_private(st, user, p.private_session).await?;
    access::enforce(st).await
}
/// Приватная сессия, о которой сказал Хаб: своим устройствам — сразу, а обратно ему не повторяем.
async fn keep_private(st: &AppState, user: Uuid, on: bool) -> AppResult<()> {
    let new: Option<Value> = sqlx::query_scalar(
        "UPDATE users SET settings = jsonb_set(settings, '{privateSession}', to_jsonb($2::boolean))
         WHERE id = $1 AND coalesce((settings->>'privateSession')::boolean, false) <> $2 RETURNING settings",
    )
    .bind(user)
    .bind(on)
    .fetch_optional(&st.db)
    .await?;
    if let Some(v) = new {
        let s: crate::auth::Settings = serde_json::from_value(v).unwrap_or_default();
        st.live.tell(user, &json!({"type": "settings", "settings": s}));
        st.hub.outbox.look();
    }
    Ok(())
}
/// Человек переключил приватную сессию здесь.
pub async fn tell_private(st: &AppState, user: Uuid, on: bool) -> AppResult<()> {
    st.hub.outbox.look();
    if let Some(link) = st.hub.link()
        && let Some(sub) = sub(&st.db, &link, user).await?
    {
        st.hub.outbox.private(&bridge::Private { sub, on });
    }
    Ok(())
}

// ─── Команды ───

const PAIR_USAGE: &str = "dalycinema pair <hub url> <code> [--internal-url <url>] [--move-from <issuer>]";
const UNPAIR_USAGE: &str = "dalycinema unpair [--move-back]";

/// `dalycinema pair …` и `dalycinema unpair …`. Работающий сервер заметит перемену сам.
pub async fn command(db: &PgPool, config: &Config, args: &[String]) -> anyhow::Result<()> {
    let vault = Vault::new(&config.secret_key)?;
    let d = Desk { db, config, vault: &vault };
    let said = |e: AppError| anyhow::anyhow!("{e}");
    match args.split_first() {
        Some((what, rest)) if what == "pair" => {
            let (mut plain, mut internal, mut from) = (Vec::new(), None, None);
            let mut rest = rest.iter();
            while let Some(a) = rest.next() {
                match a.as_str() {
                    "--internal-url" => internal = Some(rest.next().context(PAIR_USAGE)?.as_str()),
                    "--move-from" => from = Some(rest.next().context(PAIR_USAGE)?.trim_end_matches('/')),
                    flag if flag.starts_with("--") => anyhow::bail!(PAIR_USAGE),
                    word => plain.push(word),
                }
            }
            let [url, code] = plain[..] else { anyhow::bail!(PAIR_USAGE) };
            connect(&d, url, code, internal).await.map_err(said)?;
            let link = d.link().await.map_err(said)?;
            println!("connected to {} ({})", link.name, link.url);
            if let Some(from) = from {
                let (n, _) = relocate(&d, &link, from).await.map_err(said)?;
                println!("moved: {}, left: {}, with a second account: {}", n.moved, n.left, n.conflicts);
            }
        }
        Some((_, rest)) => {
            let back = match rest {
                [] => false,
                [flag] if flag == "--move-back" => true,
                _ => anyhow::bail!(UNPAIR_USAGE),
            };
            disconnect(&d, back).await.map_err(said)?;
            println!("disconnected");
        }
        None => anyhow::bail!("{PAIR_USAGE}\n{UNPAIR_USAGE}"),
    }
    Ok(())
}

#[cfg(test)]
mod tests;
