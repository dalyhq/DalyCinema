//! Вход: OpenID Connect, аварийный пароль, код для телевизора и приложений. Роли и сессии.

use std::{
    collections::HashMap,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    sync::Mutex,
    time::{Duration, Instant},
};

use axum::{
    Json, Router,
    extract::{ConnectInfo, FromRef, FromRequestParts, Path, Query, State},
    http::{HeaderMap, Method, StatusCode, header, request::Parts},
    response::{IntoResponse, Redirect, Response},
    routing::{delete, get, patch, post},
};
use axum_extra::extract::cookie::{Cookie, CookieJar, PrivateCookieJar, SameSite};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    AppState, access, accounts, audit,
    config::downloads_off,
    crypto::{b64, pkce_challenge, random_bytes, random_token, secrets_match, sha256},
    error::{AppError, AppResult, Body, bad, field},
    hub,
    limits::Limits,
    oidc::{Identity, Oidc, OidcError},
    routes::{account, invites, keys},
    settings,
};

const SESSION_COOKIE: &str = "dc_session";
const FLOW_COOKIE: &str = "dc_oidc";
const SESSION_DAYS: i64 = 90;
const FLOW_TTL_S: i64 = 600;
const DEVICE_TTL_S: i64 = 900;
/// Код на экране сайт меняет сам, поэтому живёт он недолго: снимок экрана скоро станет бесполезен
const OFFER_TTL_S: i64 = 180;
/// Буквы без похожих на цифры: код диктуют с телевизора
const CODE_ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
pub fn short_code() -> AppResult<String> {
    Ok(random_bytes::<8>()?.iter().map(|b| CODE_ALPHABET[*b as usize % CODE_ALPHABET.len()] as char).collect())
}

/// `finder` сам выбирает раздачу и сразу смотрит, `downloader` ещё и оставляет её на сервере, `approver` решает чужие заявки.
pub const ROLES: [&str; 5] = ["viewer", "finder", "downloader", "approver", "admin"];

// ─── Кто пришёл ───

#[derive(Clone, Debug, Default, sqlx::FromRow)]
pub struct User {
    pub id: Uuid,
    pub name: String,
    pub email: Option<String>,
    pub avatar_url: Option<String>,
    pub roles: Vec<String>,
    pub idp_admin: bool,
    pub settings: Value,
    /// Наибольший возраст тайтлов; None — любой. Что из этого следует, решает `access`
    pub max_age: Option<i32>,
    /// Открытые медиатеки; None — все
    pub library_ids: Option<Vec<Uuid>>,
    pub blocked: bool,
    pub access_until: Option<DateTime<Utc>>,
    /// Временный: вошёл сам на сутки, и настоящих людей сервера не видит
    pub guest: bool,
    #[sqlx(json, rename = "limits")]
    /// Как записано; действующие — в [`User::limits`]
    pub own_limits: Limits,
    pub session_id: Uuid,
    /// Название ключа API: запрос прислала программа, а не человек
    #[sqlx(default)]
    pub key: Option<String>,
}
/// Столбцы человека для [`User`]; таблица users — `u`.
pub const USER: &str = "u.id, u.name, u.email, u.avatar_url, u.roles, u.idp_admin, u.settings, least(u.max_age, u.hub_max_age) AS max_age, u.library_ids, (u.blocked_at IS NOT NULL OR u.hub_closed) AS blocked, u.access_until, u.guest, u.limits";

impl User {
    /// Люди вне запроса: для уведомлений и проверки начатых просмотров. Входа у них нет.
    pub async fn load(db: impl sqlx::PgExecutor<'_>, ids: &[Uuid]) -> sqlx::Result<Vec<Self>> {
        sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT {USER}, '{}'::uuid AS session_id FROM users u WHERE u.id = ANY($1)",
            Uuid::nil()
        )))
        .bind(ids)
        .fetch_all(db)
        .await
    }
    pub fn is_admin(&self) -> bool {
        self.idp_admin || self.roles.iter().any(|r| r == "admin")
    }
    /// Закрыт ли доступ совсем. Права от провайдера снимает только он сам, поэтому его администратору не закрыть.
    pub fn barred(&self) -> AppResult<()> {
        if self.blocked && !self.idp_admin {
            return Err(AppError::Closed {
                code: "blocked", message: "администратор закрыл вам доступ".into()
            });
        }
        match self.until() {
            Some(t) if t <= Utc::now() => Err(AppError::Closed {
                code: "access_expired",
                message: format!("срок доступа вышел {}", t.format("%d.%m.%Y")),
            }),
            _ => Ok(()),
        }
    }
    /// Когда доступ кончится сам.
    pub fn until(&self) -> Option<DateTime<Utc>> {
        self.access_until.filter(|_| !self.idp_admin)
    }
    /// Пределы этого человека; у администраторов их нет.
    pub fn limits(&self) -> Limits {
        if self.is_admin() { Limits::default() } else { self.own_limits.clone() }
    }
    /// Права на раздачи при выключенных загрузках есть только у администратора: свои субтитры он добавляет и без них.
    pub fn has(&self, role: &str) -> bool {
        let off = matches!(role, "finder" | "downloader") && downloads_off();
        self.is_admin() || !off && self.roles.iter().any(|r| r == role || role == "finder" && r == "downloader")
    }
    /// Тот же человек сейчас, если вход ещё действует и смотреть ему можно: у открытой связи заголовков уже нет.
    pub async fn still(&self, st: &AppState) -> AppResult<Self> {
        let session: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM sessions WHERE id = $1 AND expires_at > now())")
            .bind(self.session_id)
            .fetch_one(&st.db)
            .await?;
        let mut now = Self::load(&st.db, &[self.id]).await?.pop().filter(|_| session).ok_or(AppError::Unauthorized)?;
        now.session_id = self.session_id;
        now.barred()?;
        if !now.is_admin() && now.roles.is_empty() {
            return Err(AppError::NoAccess);
        }
        Ok(now)
    }
    /// Может сохранить себе файл такой высоты: предел качества действует и здесь.
    pub fn can_save(&self, height: i32) -> bool {
        let l = self.limits();
        (l.download || self.has("downloader")) && l.height.is_none_or(|h| height <= h)
    }
    /// Может ли подключить свой компьютер: через него ходят только его собственные запросы.
    pub fn may_own_agent(&self) -> bool {
        !downloads_off()
            && self.barred().is_ok()
            && (self.is_admin() || !self.roles.is_empty() && self.limits().own_agent.unwrap_or(self.has("finder")))
    }
    /// Может ли ставить плагины из каталога себе. Не решали — можно всем, кого не ограничивали: гостю и ребёнку нельзя.
    pub fn may_own_plugins(&self) -> bool {
        let free = !self.guest && self.max_age.is_none();
        self.barred().is_ok() && (self.is_admin() || !self.roles.is_empty() && self.limits().own_plugins.unwrap_or(free))
    }
    /// Можно ли брать копии на устройство для просмотра без сети. Не решали — открыто тем, кто смотрит без ограничений:
    /// скачанное потом не ограничить ни числом экранов, ни возрастом.
    pub fn can_offline(&self) -> bool {
        let l = self.limits();
        let free = self.is_admin()
            || self.max_age.is_none() && self.library_ids.is_none() && l.streams.is_none() && l.height.is_none() && l.transcode;
        l.offline.unwrap_or(free || self.can_save(0))
    }
    pub fn all_roles(&self) -> Vec<String> {
        let mut roles = self.roles.clone();
        if self.idp_admin && !roles.iter().any(|r| r == "admin") {
            roles.push("admin".into());
        }
        if downloads_off() && !roles.is_empty() {
            roles.retain(|r| r != "finder" && r != "downloader");
            // Смотреть загрузчик мог и без роли зрителя
            if roles.is_empty() {
                roles.push("viewer".into());
            }
        }
        roles
    }
    pub fn settings(&self) -> Settings {
        serde_json::from_value(self.settings.clone()).unwrap_or_default()
    }
}

/// Вошёл, но доступ может быть закрыт: выйти можно всегда.
struct Known(User);
/// Вошёл, но ролей может не быть.
pub struct AnyUser(pub User);
/// Может смотреть. Админ и загрузчик смотреть тоже могут.
pub struct Viewer(pub User);
/// Сам выбирает раздачу и смотрит, без заявок. Загрузчик это тоже умеет.
pub struct Finder(pub User);
pub struct Downloader(pub User);
/// Решает заявки других.
pub struct Approver(pub User);
pub struct Admin(pub User);

async fn user_from(parts: &Parts, st: &AppState) -> AppResult<User> {
    let bearer =
        parts.headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Bearer ")).map(str::to_string);
    let from_cookie = bearer.is_none();
    let token = match bearer {
        Some(t) => t,
        None => CookieJar::from_headers(&parts.headers).get(SESSION_COOKIE).map(|c| c.value().to_string()).ok_or(AppError::Unauthorized)?,
    };
    if !from_cookie && keys::is_key(&token) {
        return keys::user(st, &token, parts).await;
    }
    // Cookie браузер шлёт сам, поэтому изменяющий запрос обязан прийти с нашей страницы
    if from_cookie && !matches!(parts.method, Method::GET | Method::HEAD) {
        check_origin(&parts.headers, st)?;
    }
    let user: User = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {USER}, s.id AS session_id FROM sessions s JOIN users u ON u.id = s.user_id WHERE s.token_hash = $1 AND s.expires_at > now()"
    )))
    .bind(sha256(&token).to_vec())
    .fetch_optional(&st.db)
    .await?
    .ok_or(AppError::Unauthorized)?;
    // Отметка «был в сети» — не чаще раза в пять минут, чтобы не писать на каждый запрос
    sqlx::query(
        "WITH s AS (UPDATE sessions SET last_seen_at = now(), expires_at = now() + make_interval(days => $2)
                    WHERE id = $1 AND last_seen_at < now() - interval '5 minutes' RETURNING user_id)
         UPDATE users SET last_seen_at = now() WHERE id IN (SELECT user_id FROM s)",
    )
    .bind(user.session_id)
    .bind(SESSION_DAYS as i32)
    .execute(&st.db)
    .await?;
    Ok(user)
}

/// WebSocket открывается запросом GET, и cookie браузер пришлёт даже с чужой страницы: Origin проверяется отдельно.
pub fn check_live(headers: &HeaderMap, st: &AppState) -> AppResult<()> {
    if headers.contains_key(header::AUTHORIZATION) { Ok(()) } else { check_origin(headers, st) }
}

/// Для входа без cookie: приложение Origin не шлёт, а чужая страница послала бы.
pub fn check_foreign(headers: &HeaderMap, st: &AppState) -> AppResult<()> {
    if headers.contains_key(header::ORIGIN) { check_origin(headers, st) } else { Ok(()) }
}

fn check_origin(headers: &HeaderMap, st: &AppState) -> AppResult<()> {
    let origin = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok());
    if origin == Some(st.config.public_url.as_str()) {
        return Ok(());
    }
    // Сайт открыт по другому адресу того же сервера (IP в домашней сети): Origin совпадает с Host
    let host = headers.get(header::HOST).and_then(|v| v.to_str().ok());
    match (origin.and_then(|o| o.split_once("://")), host) {
        (Some((_, o)), Some(h)) if o == h => Ok(()),
        _ => Err(AppError::BadOrigin),
    }
}

macro_rules! extractor {
    ($name:ident, $check:expr) => {
        impl FromRequestParts<AppState> for $name {
            type Rejection = AppError;
            async fn from_request_parts(parts: &mut Parts, st: &AppState) -> Result<Self, AppError> {
                let user = user_from(parts, st).await?;
                let check: fn(&User) -> AppResult<()> = $check;
                check(&user)?;
                audit::sign(parts, &user);
                Ok(Self(user))
            }
        }
    };
}
extractor!(Known, |_| Ok(()));
extractor!(AnyUser, User::barred);
extractor!(Viewer, |u| {
    u.barred()?;
    if u.is_admin() || !u.roles.is_empty() { Ok(()) } else { Err(AppError::NoAccess) }
});
extractor!(Finder, |u| {
    u.barred()?;
    if u.has("finder") { Ok(()) } else { Err(AppError::Forbidden("нужно право выбирать раздачи")) }
});
extractor!(Downloader, |u| {
    u.barred()?;
    if u.has("downloader") { Ok(()) } else { Err(AppError::Forbidden("нужна роль «Загрузки»")) }
});
extractor!(Approver, |u| {
    u.barred()?;
    if u.has("approver") { Ok(()) } else { Err(AppError::Forbidden("нужно право решать заявки")) }
});
extractor!(Admin, |u| {
    u.barred()?;
    if u.is_admin() { Ok(()) } else { Err(AppError::Forbidden("нужны права администратора")) }
});

/// Адрес домашней сети.
pub fn at_home(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => v.is_private() || v.is_loopback() || v.is_link_local(),
        IpAddr::V6(v) => v.is_loopback() || v.is_unique_local(),
    }
}
/// Адрес клиента. Заголовкам прокси верим, только если запрос пришёл из частной сети.
pub struct ClientIp(pub IpAddr);
impl<S: Send + Sync> FromRequestParts<S> for ClientIp {
    type Rejection = std::convert::Infallible;
    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        let peer = parts.extensions.get::<ConnectInfo<SocketAddr>>().map_or(IpAddr::V4(Ipv4Addr::LOCALHOST), |c| c.0.ip().to_canonical());
        let private = at_home(peer);
        let forwarded = |name: &str| {
            let v = parts.headers.get(name)?.to_str().ok()?;
            v.split(',').next()?.trim().parse::<IpAddr>().ok()
        };
        Ok(Self(if private { forwarded("cf-connecting-ip").or_else(|| forwarded("x-forwarded-for")).unwrap_or(peer) } else { peer }))
    }
}

/// Попытки входа: не больше N за минуту с адреса.
#[derive(Default)]
pub struct RateLimiter(Mutex<HashMap<(IpAddr, &'static str), Vec<Instant>>>);
impl RateLimiter {
    pub fn check(&self, ip: IpAddr, what: &'static str, limit: usize) -> AppResult<()> {
        let mut map = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let minute = Duration::from_secs(60);
        if map.len() > 10_000 {
            map.retain(|_, v| v.last().is_some_and(|t| t.elapsed() < minute));
        }
        let hits = map.entry((ip, what)).or_default();
        hits.retain(|t| t.elapsed() < minute);
        if hits.len() >= limit {
            return Err(AppError::TooManyRequests);
        }
        hits.push(Instant::now());
        Ok(())
    }
    /// То же для человека, откуда бы он ни пришёл: его id занимает место адреса.
    pub fn person(&self, id: Uuid, what: &'static str, limit: usize) -> AppResult<()> {
        self.check(IpAddr::V6(id.as_u128().into()), what, limit)
    }
}

// ─── Настройки человека ───

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Skip {
    pub recap: String,
    pub opening: String,
    pub ending: String,
    pub credits: String,
}
impl Default for Skip {
    fn default() -> Self {
        let ask = || "ask".to_string();
        Self { recap: ask(), opening: ask(), ending: ask(), credits: ask() }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub audio_langs: Vec<String>,
    pub audio_studios: Vec<Uuid>,
    /// Предлагали в любимые, а он отказался
    pub dubs_declined: Vec<Uuid>,
    pub subtitle_lang: Option<String>,
    pub subtitle_mode: String,
    pub skip: Skip,
    pub autoplay_next: bool,
    pub quality: String,
    pub home: settings::Home,
    pub catalog: settings::CatalogView,
    pub subtitle_style: settings::SubtitleStyle,
    pub player: settings::Player,
    pub upscale: settings::Upscale,
    pub together: settings::Together,
    pub dates: String,
    pub reduce_motion: bool,
    /// Другим можно подбирать кино вместе с ним
    pub companions: bool,
    /// Друзья видят, что он в сети, что смотрит и что посмотрел
    pub friends_see: bool,
    /// Приватная сессия: друзья не видят, чем он занят сейчас, и увиденное сейчас останется только у него
    pub private_session: bool,
    /// Кадр, название и описание непросмотренных серий прячут сами клиенты
    pub no_spoilers: bool,
    /// Что присылать на устройства и когда молчать
    pub notify: crate::push::Notify,
    /// Его запросы идут только через его компьютер: нет на связи — лучше никак, чем другим адресом
    pub only_own_agent: bool,
    /// Его «Сообщить о проблеме» уходит и разработчикам, а не только администратору
    pub share_problems: bool,
    /// За какой год уже видел итоги: больше не зовём
    pub recap_seen: i32,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            audio_langs: vec!["ru".into(), "orig".into()],
            audio_studios: vec![],
            dubs_declined: vec![],
            subtitle_lang: Some("ru".into()),
            subtitle_mode: "auto".into(),
            skip: Skip::default(),
            autoplay_next: true,
            quality: "original".into(),
            home: settings::Home::default(),
            catalog: settings::CatalogView::default(),
            subtitle_style: settings::SubtitleStyle::default(),
            player: settings::Player::default(),
            upscale: settings::Upscale::default(),
            together: settings::Together::default(),
            dates: "auto".into(),
            reduce_motion: false,
            companions: false,
            friends_see: true,
            private_session: false,
            no_spoilers: false,
            notify: crate::push::Notify::default(),
            only_own_agent: false,
            share_problems: true,
            recap_seen: 0,
        }
    }
}
impl Settings {
    fn validate(&self) -> AppResult<()> {
        let one_of = |v: &str, all: &[&str], what: &str| {
            if all.contains(&v) { Ok(()) } else { Err(field(what, format!("неизвестное значение {v}"))) }
        };
        one_of(&self.subtitle_mode, &["off", "forced", "auto", "always"], "subtitleMode")?;
        one_of(&self.quality, &["original", "1080", "720", "480"], "quality")?;
        for s in [&self.skip.recap, &self.skip.opening, &self.skip.ending, &self.skip.credits] {
            one_of(s, &["ask", "auto", "never"], "skip")?;
        }
        if self.audio_langs.len() > 20 || self.audio_studios.len() > 100 || self.dubs_declined.len() > 100 {
            return Err(bad("слишком длинный список"));
        }
        self.home.validate()?;
        self.catalog.validate()?;
        self.subtitle_style.validate()?;
        self.player.validate()?;
        self.upscale.validate()?;
        self.notify.validate()?;
        settings::dates(&self.dates)
    }
}

/// Частичное обновление JSON: объекты сливаются, остальное заменяется.
pub fn merge(into: &mut Value, patch: Value) {
    match (into, patch) {
        (Value::Object(a), Value::Object(b)) => {
            for (k, v) in b {
                merge(a.entry(k).or_insert(Value::Null), v);
            }
        }
        (a, b) => *a = b,
    }
}

// ─── Маршруты ───

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/auth/methods", get(methods))
        .route("/api/auth/oidc/login", get(oidc_login))
        .route("/api/auth/oidc/callback", get(oidc_callback))
        .route("/api/auth/password", post(password))
        .route("/api/auth/logout", post(logout))
        .route("/api/auth/device/start", post(device_start))
        .route("/api/auth/device/poll", post(device_poll))
        .route("/api/auth/device/offer", post(offer))
        .route("/api/auth/device/offer/{id}", get(offered).delete(withdraw))
        .route("/api/auth/device/accept", post(accept))
        .route("/api/auth/device/{code}", get(device_info))
        .route("/api/auth/device/{code}/approve", post(device_approve))
        .route("/api/me", get(me))
        .route("/api/me/settings", patch(patch_settings))
        .route("/api/me/devices", get(devices))
        .route("/api/me/devices/{id}", delete(remove_device))
}

async fn methods(State(st): State<AppState>) -> AppResult<Json<Value>> {
    let s = st.settings().await?;
    Ok(Json(json!({
        "serverName": s.server_name,
        "branding": s.branding,
        "version": env!("CARGO_PKG_VERSION"),
        "oidc": st.oidc().map(|o| json!({"name": o.config.title})),
        // Вход через DalyHub: его кнопка первая, а телевизор входит шестью цифрами
        "hub": st.hub.link().map(|l| json!({"name": l.name, "url": l.url})),
        "password": st.config.admin_password.is_some(),
        "demo": st.config.demo,
        "local": st.config.local.is_some() || st.config.accounts,
        // Свои аккаунты: пришедший по приглашению придумает имя и пароль
        "accounts": st.config.accounts,
        "setup": accounts::empty(&st).await?,
        // На этом языке названия и описания: с ним совпадёт и язык сайта, если человек его знает
        "language": s.metadata_lang,
    })))
}

/// Путь на этом сайте: `//evil.example` и `/\evil` браузер счёл бы чужим адресом.
fn local_path(next: Option<&str>) -> &str {
    next.filter(|n| n.starts_with('/') && !n.starts_with("//") && !n.contains('\\') && !n.contains(char::is_control)).unwrap_or("/")
}

#[derive(Serialize, Deserialize)]
struct Flow {
    state: String,
    nonce: String,
    verifier: String,
    next: String,
    /// Код приглашения идёт через вход здесь, а не в адресах: они остаются в журналах и истории браузера
    #[serde(default)]
    invite: Option<String>,
}
#[derive(Deserialize)]
struct NextQuery {
    next: Option<String>,
    invite: Option<String>,
}

async fn oidc_login(State(st): State<AppState>, jar: PrivateCookieJar, Query(q): Query<NextQuery>) -> AppResult<Response> {
    let oidc = st.oidc().ok_or(AppError::NotFound)?;
    let doc = match oidc.discovery().await {
        Ok(doc) => doc,
        Err(e) => {
            tracing::warn!(error = %e, "OIDC discovery failed");
            return Ok(Redirect::to("/login?error=provider").into_response());
        }
    };
    let flow = Flow {
        state: random_token()?,
        nonce: random_token()?,
        verifier: random_token()?,
        next: local_path(q.next.as_deref()).to_string(),
        invite: q.invite.filter(|c| c.len() < 100),
    };
    let redirect = format!("{}/api/auth/oidc/callback", st.config.public_url);
    let to = oidc.authorize_url(&doc, &redirect, &flow.state, &flow.nonce, &pkce_challenge(&flow.verifier))?;
    let cookie = Cookie::build((FLOW_COOKIE, serde_json::to_string(&flow).map_err(anyhow::Error::from)?))
        .http_only(true)
        .secure(st.config.cookie_secure())
        .same_site(SameSite::Lax)
        .path("/api/auth/oidc")
        .max_age(time::Duration::seconds(FLOW_TTL_S))
        .build();
    Ok((jar.add(cookie), Redirect::to(&to)).into_response())
}

#[derive(Deserialize)]
struct CallbackQuery {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
}

async fn oidc_callback(
    State(st): State<AppState>,
    ClientIp(ip): ClientIp,
    headers: HeaderMap,
    jar: PrivateCookieJar,
    Query(q): Query<CallbackQuery>,
) -> AppResult<Response> {
    st.limiter.check(ip, "oidc", 30)?;
    let oidc = st.oidc().ok_or(AppError::NotFound)?;
    let flow: Option<Flow> = jar.get(FLOW_COOKIE).and_then(|c| serde_json::from_str(c.value()).ok());
    let jar = jar.remove(Cookie::build(FLOW_COOKIE).path("/api/auth/oidc"));
    let fail = |code: &str| Redirect::to(&format!("/login?error={code}")).into_response();
    let (Some(flow), Some(state)) = (flow, q.state) else {
        return Ok((jar, fail("expired")).into_response());
    };
    if !secrets_match(&flow.state, &state) {
        return Ok((jar, fail("expired")).into_response());
    }
    let Some(code) = q.code.filter(|_| q.error.is_none()) else {
        return Ok((jar, fail("denied")).into_response());
    };
    let redirect = format!("{}/api/auth/oidc/callback", st.config.public_url);
    let identity = match oidc.exchange(&code, &flow.verifier, &redirect, Some(&flow.nonce)).await {
        Ok(i) => i,
        Err(OidcError::Nonce) => return Ok((jar, fail("expired")).into_response()),
        Err(e) => {
            tracing::warn!(error = format!("{:#}", anyhow::Error::from(e)), "OIDC exchange failed");
            return Ok((jar, fail("provider")).into_response());
        }
    };
    let mut tx = st.db.begin().await?;
    // С приглашением доступ даёт оно: там и роли, и медиатеки, и возраст, а получившего роль раньше оно бы уже не ограничило
    let user = enter(&mut tx, &st, &oidc, &identity, flow.invite.is_none()).await?;
    // Негодное приглашение отменяет и вход: иначе человек увидел бы «ждём доступа» и не понял почему
    if let Some(code) = &flow.invite
        && !invites::accept(&mut tx, code, user).await?
    {
        return Ok((jar, fail("invite")).into_response());
    }
    tx.commit().await?;
    let cookie = new_session(&st, user, &device_name(&headers), "web").await?;
    Ok((jar, [(header::SET_COOKIE, cookie.to_string())], Redirect::to(&flow.next)).into_response())
}

/// Вошедший через провайдера: аккаунт, права администратора и то, что о нём знает Хаб. `welcome` — новому человеку,
/// которому этот сервис открыли в Хабе, смотреть можно сразу.
pub async fn enter(tx: &mut sqlx::PgConnection, st: &AppState, oidc: &Oidc, i: &Identity, welcome: bool) -> AppResult<Uuid> {
    let admin = i.roles.iter().any(|r| oidc.config.admin_values.contains(r));
    let from_hub = st.hub.link().is_some_and(|l| l.issuer() == oidc.config.issuer);
    let user = upsert_user(tx, i, admin, welcome && from_hub && i.member).await?;
    if from_hub {
        hub::admit(tx, user, i).await?;
    }
    Ok(user)
}

/// Человек ищется по (issuer, sub), затем по подтверждённой почте — но только среди тех,
/// кто ещё не связан с провайдером: иначе чужой issuer мог бы забрать аккаунт. `viewer` — только для нового: пустые роли
/// у прежнего — решение здешнего администратора.
async fn upsert_user(tx: &mut sqlx::PgConnection, i: &Identity, admin: bool, viewer: bool) -> AppResult<Uuid> {
    let name = i.name.clone().or_else(|| i.email.clone()).unwrap_or_else(|| "Без имени".into());
    let mut id: Option<Uuid> = sqlx::query_scalar("SELECT id FROM users WHERE issuer = $1 AND subject = $2")
        .bind(&i.issuer)
        .bind(&i.subject)
        .fetch_optional(&mut *tx)
        .await?;
    if id.is_none()
        && i.email_verified
        && let Some(email) = &i.email
    {
        id = sqlx::query_scalar("SELECT id FROM users WHERE lower(email) = lower($1) AND issuer IS NULL ORDER BY created_at LIMIT 1")
            .bind(email)
            .fetch_optional(&mut *tx)
            .await?;
    }
    let id: Uuid = match id {
        Some(id) => {
            sqlx::query("UPDATE users SET issuer = $2, subject = $3, email = coalesce($4, email), name = $5, avatar_url = $6, idp_admin = $7, last_seen_at = now() WHERE id = $1")
                .bind(id).bind(&i.issuer).bind(&i.subject).bind(&i.email).bind(&name).bind(&i.avatar_url).bind(admin)
                .execute(&mut *tx).await?;
            id
        }
        None => {
            let roles: &[&str] = if viewer { &["viewer"] } else { &[] };
            sqlx::query_scalar("INSERT INTO users (issuer, subject, email, name, avatar_url, idp_admin, roles, last_seen_at) VALUES ($1,$2,$3,$4,$5,$6,$7,now()) RETURNING id")
                .bind(&i.issuer).bind(&i.subject).bind(&i.email).bind(&name).bind(&i.avatar_url).bind(admin).bind(roles)
                .fetch_one(&mut *tx).await?
        }
    };
    Ok(id)
}

pub async fn new_token(db: &PgPool, user: Uuid, name: &str, platform: &str) -> AppResult<String> {
    let token = random_token()?;
    sqlx::query("DELETE FROM sessions WHERE expires_at < now()").execute(db).await?;
    sqlx::query(
        "INSERT INTO sessions (token_hash, user_id, name, platform, expires_at) VALUES ($1,$2,$3,$4, now() + make_interval(days => $5))",
    )
    .bind(sha256(&token).to_vec())
    .bind(user)
    .bind(name)
    .bind(platform)
    .bind(SESSION_DAYS as i32)
    .execute(db)
    .await?;
    Ok(token)
}

async fn new_session(st: &AppState, user: Uuid, name: &str, platform: &str) -> AppResult<Cookie<'static>> {
    Ok(session_cookie(st, new_token(&st.db, user, name, platform).await?))
}
pub fn session_cookie(st: &AppState, token: String) -> Cookie<'static> {
    Cookie::build((SESSION_COOKIE, token))
        .http_only(true)
        .secure(st.config.cookie_secure())
        .same_site(SameSite::Lax)
        .path("/")
        .max_age(time::Duration::days(SESSION_DAYS))
        .build()
}
/// Что стереть у вышедшего.
pub fn no_cookie() -> Cookie<'static> {
    Cookie::build(SESSION_COOKIE).path("/").into()
}

pub fn device_name(headers: &HeaderMap) -> String {
    let ua = headers.get(header::USER_AGENT).and_then(|v| v.to_str().ok()).unwrap_or("");
    let has = |s: &str| ua.contains(s);
    let browser = [
        ("Edg/", "Edge"),
        ("OPR/", "Opera"),
        ("YaBrowser", "Яндекс Браузер"),
        ("Firefox/", "Firefox"),
        ("Chrome/", "Chrome"),
        ("Safari/", "Safari"),
    ]
    .into_iter()
    .find(|(k, _)| has(k))
    .map_or("Браузер", |(_, v)| v);
    let os =
        [("iPhone", "iPhone"), ("iPad", "iPad"), ("Android", "Android"), ("Mac OS X", "Mac"), ("Windows", "Windows"), ("Linux", "Linux")]
            .into_iter()
            .find(|(k, _)| has(k))
            .map(|(_, v)| v);
    os.map_or(browser.to_string(), |os| format!("{browser}, {os}"))
}

#[derive(Deserialize)]
struct PasswordBody {
    password: String,
}
async fn password(
    State(st): State<AppState>,
    ClientIp(ip): ClientIp,
    headers: HeaderMap,
    Body(body): Body<PasswordBody>,
) -> AppResult<Response> {
    st.limiter.check(ip, "password", 5)?;
    check_origin(&headers, &st)?;
    let expected = st.config.admin_password.as_deref().ok_or(AppError::NotFound)?;
    if !secrets_match(expected, body.password.trim()) {
        return Err(AppError::WrongPassword);
    }
    // Аварийный вход — отдельный местный владелец: к чужому аккаунту провайдера он не привязан
    let id: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM users WHERE issuer = 'local' AND subject = 'owner'").fetch_optional(&st.db).await?;
    let id = match id {
        Some(id) => id,
        None => sqlx::query_scalar("INSERT INTO users (issuer, subject, name, roles) VALUES ('local', 'owner', $1, '{admin}') ON CONFLICT (issuer, subject) DO UPDATE SET name = users.name RETURNING id")
            .bind(crate::tell::say("Владелец")).fetch_one(&st.db).await?,
    };
    let cookie = new_session(&st, id, &device_name(&headers), "web").await?;
    Ok((StatusCode::NO_CONTENT, [(header::SET_COOKIE, cookie.to_string())]).into_response())
}

async fn logout(State(st): State<AppState>, Known(u): Known, jar: CookieJar) -> AppResult<Response> {
    sqlx::query("DELETE FROM sessions WHERE id = $1").bind(u.session_id).execute(&st.db).await?;
    access::enforce(&st).await?;
    Ok((jar.remove(no_cookie()), StatusCode::NO_CONTENT).into_response())
}

fn me_json(u: &User) -> Value {
    json!({"id": u.id, "name": u.name, "email": u.email, "avatarUrl": u.avatar_url, "roles": u.all_roles(), "settings": u.settings()})
}
async fn me(State(st): State<AppState>, AnyUser(u): AnyUser) -> AppResult<Json<Value>> {
    let mut v = me_json(&u);
    let s = st.settings().await?;
    let mut limits = u.limits();
    if !st.config.requests {
        // Приложения постарше узнают о выключенных заявках отсюда
        limits.requests_per_week = Some(0);
    }
    let can_delete = account::may_leave(&st.db, &u).await?;
    // Без внешних каталогов разделу «Аниме» есть что показать, только если оно лежит на сервере
    let anime = st.config.catalogs || sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM titles WHERE anime)").fetch_one(&st.db).await?;
    // Ставить плагины неоткуда — и раздела о них нет: строка в пустой экран никому не нужна
    let own_plugins = u.may_own_plugins()
        && (st.config.plugins_catalog.is_some()
            || sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM plugin_catalogs)").fetch_one(&st.db).await?);
    merge(
        &mut v,
        json!({"accessUntil": u.access_until, "limits": limits, "ownAgent": u.may_own_agent(), "ownPlugins": own_plugins, "offline": u.can_offline(), "privacy": {"adminsSeeHistory": s.admins_see_history},
            "features": {"downloads": st.config.downloads, "requests": st.config.requests, "catalogs": st.config.catalogs, "anime": anime}, "canDelete": can_delete, "safety": true, "problems": (!u.guest).then_some(if st.config.problems.is_some() && s.problems_to_developers { "developers" } else { "server" }), "errors": !u.guest && st.config.problems.is_some() && s.errors_to_developers, "guest": u.guest, "language": s.metadata_lang,
            "login": if st.config.accounts { accounts::login_of(&st.db, u.id).await? } else { None }}),
    );
    Ok(Json(v))
}
async fn patch_settings(State(st): State<AppState>, AnyUser(u): AnyUser, Body(p): Body<Value>) -> AppResult<Json<Settings>> {
    let mut tx = st.db.begin().await?;
    // Берём то, что лежит сейчас: другое устройство могло поменять своё мгновение назад
    let now: Value = sqlx::query_scalar("SELECT settings FROM users WHERE id = $1 FOR UPDATE").bind(u.id).fetch_one(&mut *tx).await?;
    let now: Settings = serde_json::from_value(now).unwrap_or_default();
    let mut v = serde_json::to_value(&now).map_err(anyhow::Error::from)?;
    merge(&mut v, p);
    let s: Settings = settings::parse(v)?;
    s.validate()?;
    sqlx::query("UPDATE users SET settings = $2 WHERE id = $1").bind(u.id).bind(sqlx::types::Json(&s)).execute(&mut *tx).await?;
    tx.commit().await?;
    if s != now {
        st.live.tell(u.id, &json!({"type": "settings", "settings": s}));
    }
    if s.private_session != now.private_session {
        hub::tell_private(&st, u.id, s.private_session).await?;
    }
    if s.only_own_agent != now.only_own_agent {
        st.plugins.forget_everywhere(u.id);
    }
    if s.notify != now.notify {
        crate::push::reconsider(&st, u.id).await?;
    }
    Ok(Json(s))
}

// ─── Вход по коду ───

/// Название и вид устройства, как их прислал клиент.
pub fn device_words(name: &str, platform: &str) -> (String, String) {
    (name.trim().chars().take(60).collect(), platform.chars().filter(char::is_ascii_alphanumeric).take(20).collect())
}

#[derive(Deserialize)]
struct DeviceStart {
    name: String,
    platform: String,
}
async fn device_start(State(st): State<AppState>, ClientIp(ip): ClientIp, Body(b): Body<DeviceStart>) -> AppResult<Json<Value>> {
    st.limiter.check(ip, "device", 10)?;
    sqlx::query("DELETE FROM device_codes WHERE expires_at < now()").execute(&st.db).await?;
    let (name, platform) = device_words(&b.name, &b.platform);
    let device = random_token()?;
    let code = short_code()?;
    sqlx::query("INSERT INTO device_codes (device_hash, user_code, name, platform, expires_at) VALUES ($1,$2,$3,$4, now() + make_interval(secs => $5))")
        .bind(sha256(&device).to_vec()).bind(&code).bind(if name.is_empty() { "Устройство" } else { &name }).bind(&platform).bind(DEVICE_TTL_S as f64)
        .execute(&st.db).await?;
    let shown = format!("{}-{}", &code[..4], &code[4..]);
    Ok(Json(json!({
        "deviceCode": device, "userCode": shown,
        "verifyUrl": format!("{}/link?code={shown}", st.config.public_url),
        "intervalMs": 2000, "expiresInMs": DEVICE_TTL_S * 1000,
    })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DevicePoll {
    device_code: String,
}
async fn device_poll(State(st): State<AppState>, ClientIp(ip): ClientIp, Body(b): Body<DevicePoll>) -> AppResult<Json<Value>> {
    st.limiter.check(ip, "poll", 120)?;
    let hash = sha256(&b.device_code).to_vec();
    let row: Option<(Option<Uuid>, String, String)> =
        sqlx::query_as("SELECT user_id, name, platform FROM device_codes WHERE device_hash = $1 AND expires_at > now()")
            .bind(&hash)
            .fetch_optional(&st.db)
            .await?;
    let (user, name, platform) = row.ok_or(AppError::NotFound)?;
    let Some(user) = user else { return Ok(Json(json!({"status": "pending"}))) };
    // Код меняется на токен ровно один раз
    if sqlx::query("DELETE FROM device_codes WHERE device_hash = $1").bind(&hash).execute(&st.db).await?.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    let token = new_token(&st.db, user, &name, &platform).await?;
    Ok(Json(json!({"status": "ok", "token": token})))
}

fn clean_code(code: &str) -> String {
    code.chars().filter(char::is_ascii_alphanumeric).map(|c| c.to_ascii_uppercase()).collect()
}
async fn device_info(
    State(st): State<AppState>,
    ClientIp(ip): ClientIp,
    AnyUser(_): AnyUser,
    Path(code): Path<String>,
) -> AppResult<Json<Value>> {
    st.limiter.check(ip, "code", 20)?;
    let (name, platform): (String, String) =
        sqlx::query_as("SELECT name, platform FROM device_codes WHERE user_code = $1 AND user_id IS NULL AND expires_at > now()")
            .bind(clean_code(&code))
            .fetch_one(&st.db)
            .await?;
    Ok(Json(json!({"name": name, "platform": platform})))
}
async fn device_approve(
    State(st): State<AppState>,
    ClientIp(ip): ClientIp,
    AnyUser(u): AnyUser,
    Path(code): Path<String>,
) -> AppResult<StatusCode> {
    st.limiter.check(ip, "code", 20)?;
    let done = sqlx::query("UPDATE device_codes SET user_id = $2 WHERE user_code = $1 AND user_id IS NULL AND expires_at > now()")
        .bind(clean_code(&code))
        .bind(u.id)
        .execute(&st.db)
        .await?
        .rows_affected();
    if done == 0 { Err(AppError::NotFound) } else { Ok(StatusCode::NO_CONTENT) }
}

// ─── Вход по QR-коду с сайта ───

/// Пропуск: адрес сервера и одноразовый ключ. Ключ стоит после «#», поэтому в журналы веб-серверов не попадает.
async fn offer(State(st): State<AppState>, ClientIp(ip): ClientIp, AnyUser(u): AnyUser) -> AppResult<Json<Value>> {
    st.limiter.check(ip, "offer", 30)?;
    sqlx::query("DELETE FROM device_offers WHERE expires_at < now()").execute(&st.db).await?;
    // 128 бит на три минуты достаточно, а код из короткой строки крупнее и считывается издалека
    let key = b64(random_bytes::<16>()?);
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO device_offers (key_hash, user_id, expires_at) VALUES ($1, $2, now() + make_interval(secs => $3)) RETURNING id",
    )
    .bind(sha256(&key).to_vec())
    .bind(u.id)
    .bind(OFFER_TTL_S as f64)
    .fetch_one(&st.db)
    .await?;
    Ok(Json(json!({"id": id, "url": format!("{}/link#{key}", st.config.public_url), "expiresInMs": OFFER_TTL_S * 1000})))
}
/// Вошёл ли кто-то по этому коду.
async fn offered(State(st): State<AppState>, AnyUser(u): AnyUser, Path(id): Path<Uuid>) -> AppResult<Json<Value>> {
    let device: Option<(Uuid, String, String)> = sqlx::query_as(
        "SELECT s.id, s.name, s.platform FROM device_offers o LEFT JOIN sessions s ON s.id = o.session_id
         WHERE o.id = $1 AND o.user_id = $2 AND o.expires_at > now()",
    )
    .bind(id)
    .bind(u.id)
    .fetch_optional(&st.db)
    .await?
    .map(|(id, name, platform): (Option<Uuid>, Option<String>, Option<String>)| {
        id.map(|id| (id, name.unwrap_or_default(), platform.unwrap_or_default()))
    })
    .ok_or(AppError::NotFound)?;
    Ok(Json(json!({"device": device.map(|(id, name, platform)| json!({"id": id, "name": name, "platform": platform}))})))
}
async fn withdraw(State(st): State<AppState>, AnyUser(u): AnyUser, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    sqlx::query("DELETE FROM device_offers WHERE id = $1 AND user_id = $2").bind(id).bind(u.id).execute(&st.db).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct Accept {
    key: String,
    name: String,
    platform: String,
}
async fn accept(State(st): State<AppState>, ClientIp(ip): ClientIp, headers: HeaderMap, Body(b): Body<Accept>) -> AppResult<Json<Value>> {
    st.limiter.check(ip, "accept", 20)?;
    check_foreign(&headers, &st)?;
    // Ключ меняется на токен ровно один раз
    let (offer, user): (Uuid, Uuid) = sqlx::query_as(
        "UPDATE device_offers SET taken = true WHERE key_hash = $1 AND NOT taken AND expires_at > now() RETURNING id, user_id",
    )
    .bind(sha256(&b.key).to_vec())
    .fetch_optional(&st.db)
    .await?
    .ok_or(AppError::NotFound)?;
    let (name, platform) = device_words(&b.name, &b.platform);
    let token = new_token(&st.db, user, if name.is_empty() { "Устройство" } else { &name }, &platform).await?;
    sqlx::query("UPDATE device_offers SET session_id = (SELECT id FROM sessions WHERE token_hash = $2) WHERE id = $1")
        .bind(offer)
        .bind(sha256(&token).to_vec())
        .execute(&st.db)
        .await?;
    Ok(Json(json!({"token": token})))
}

#[derive(Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
struct Device {
    id: Uuid,
    name: String,
    platform: String,
    current: bool,
    last_seen_at: DateTime<Utc>,
    created_at: DateTime<Utc>,
}
async fn devices(State(st): State<AppState>, AnyUser(u): AnyUser) -> AppResult<Json<Vec<Device>>> {
    Ok(Json(sqlx::query_as("SELECT id, name, platform, id = $2 AS current, last_seen_at, created_at FROM sessions WHERE user_id = $1 AND expires_at > now() ORDER BY last_seen_at DESC")
        .bind(u.id).bind(u.session_id).fetch_all(&st.db).await?))
}
async fn remove_device(State(st): State<AppState>, AnyUser(u): AnyUser, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    sqlx::query("DELETE FROM sessions WHERE id = $1 AND user_id = $2").bind(id).bind(u.id).execute(&st.db).await?;
    access::enforce(&st).await?;
    Ok(StatusCode::NO_CONTENT)
}

impl FromRef<AppState> for axum_extra::extract::cookie::Key {
    fn from_ref(st: &AppState) -> Self {
        st.cookie_key.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn next_stays_on_site() {
        assert_eq!(local_path(Some("/title/1?x=2")), "/title/1?x=2");
        for evil in ["//evil.example", "https://evil.example", "/\\evil.example", "/a\r\nb"] {
            assert_eq!(local_path(Some(evil)), "/", "{evil}");
        }
    }

    #[test]
    fn settings_merge_partially() {
        let mut v = serde_json::to_value(Settings::default()).unwrap();
        merge(&mut v, json!({"skip": {"opening": "auto"}, "audioLangs": ["en"]}));
        let s: Settings = serde_json::from_value(v).unwrap();
        assert_eq!((s.skip.opening.as_str(), s.skip.ending.as_str()), ("auto", "ask"));
        assert_eq!(s.audio_langs, ["en"]);
        assert!(s.validate().is_ok());
        assert!(Settings { quality: "9000".into(), ..s }.validate().is_err());
    }

    #[test]
    fn codes_are_cleaned() {
        assert_eq!(clean_code("abcd-ef23 "), "ABCDEF23");
    }
}
