//! Настройки из окружения (`DALYCINEMA_*`). Пустая переменная равна отсутствующей.

use std::{
    net::SocketAddr,
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

use anyhow::{Context, bail, ensure};
use dalycinema_torrents::GUEST;

use crate::crypto::Password;

/// Способ предъявить секрет клиента в token endpoint (RFC 6749 2.3.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClientAuth {
    Basic,
    Post,
}

#[derive(Clone, Debug)]
pub struct OidcConfig {
    pub id: String,
    pub issuer: String,
    pub client_id: String,
    /// `None` — публичный клиент: только PKCE.
    pub client_secret: Option<String>,
    pub title: String,
    pub scopes: String,
    pub admin_claim: Option<String>,
    pub admin_values: Vec<String>,
    pub client_auth: Option<ClientAuth>,
    /// Адрес провайдера для самого сервера, если он не тот, что у людей: соседний контейнер
    pub base: Option<String>,
    /// Где у провайдера друзья, если сам он об этом не объявил
    pub friends_endpoint: Option<String>,
}

/// DalyHub, подключённый переменными. Вход при этом — из `DALYCINEMA_OIDC_*`.
#[derive(Clone)]
pub struct HubConfig {
    pub url: String,
    pub token: String,
}
impl std::fmt::Debug for HubConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HubConfig").field("url", &self.url).finish_non_exhaustive()
    }
}

/// Зритель, который входит по имени и паролю. Сам пароль нигде не остаётся.
#[derive(Clone, Debug)]
pub struct Local {
    pub login: String,
    pub password: Password,
}

/// Раздачи выключены на весь процесс: права спрашивают там, где состояния сервера нет.
static NO_DOWNLOADS: AtomicBool = AtomicBool::new(false);
pub fn downloads_off() -> bool {
    NO_DOWNLOADS.load(Ordering::Relaxed)
}
pub fn turn_downloads(on: bool) {
    NO_DOWNLOADS.store(!on, Ordering::Relaxed);
}

#[derive(Clone, Debug)]
pub struct Config {
    pub database_url: String,
    pub public_url: String,
    pub listen: SocketAddr,
    pub secret_key: Vec<u8>,
    pub static_dir: Option<PathBuf>,
    /// Картинки, субтитры, спрайты, сегменты, незавершённые загрузки.
    pub data_dir: PathBuf,
    /// Медиатеки можно создавать только внутри этих папок.
    pub media_roots: Vec<PathBuf>,
    pub oidc: Option<OidcConfig>,
    pub hub: Option<HubConfig>,
    pub admin_password: Option<String>,
    /// Поиск раздач, загрузки, слежение и источники. Нет — сервер только показывает то, что лежит на диске
    pub downloads: bool,
    /// Заявки «Попросить»
    pub requests: bool,
    /// TMDB, AniList, Jikan и TVmaze. Нет — сервер никого из них не спрашивает и показывает только свои медиатеки
    pub catalogs: bool,
    /// Войти временным гостем может каждый
    pub demo: bool,
    /// Чьи списки, оценки и места просмотра достаются гостю: почта или имя входа
    pub demo_like: Option<String>,
    pub local: Option<Local>,
    /// Свои аккаунты: имя и пароль на этом сервере. Включены, когда провайдера входа нет; иначе — только явно
    pub accounts: bool,
    pub tmdb_key: Option<String>,
    pub torrent_port: Option<u16>,
    /// Сколько живёт раздача, в которую только заглянули
    pub torrent_guest: Duration,
    /// Адрес отдельного торрент-сервиса и его токен. Нет — сервис работает внутри сервера.
    pub torrents: Option<(String, String)>,
    pub follow: Pace,
    /// Вебхуки могут вести в домашнюю сеть и на http: по умолчанию нельзя
    pub webhooks_home: bool,
    /// То же для адресов уведомлений на устройства: нужно только проверкам
    pub push_home: bool,
    /// Через сколько повторить неушедшее уведомление; дальше — вчетверо реже
    pub push_retry: Duration,
    /// Файлы плагинов и каталоги можно брать по http и из домашней сети
    pub plugins_home: bool,
    /// Папка с плагинами, приехавшими вместе с сервером
    pub plugins_dir: Option<PathBuf>,
    /// Каталог плагинов DalyCinema: подключён всегда. Нет — сервер живёт без интернета
    pub plugins_catalog: Option<String>,
    /// Папка с готовыми программами домашнего агента для разных систем
    pub agents_dir: PathBuf,
    /// Папка с готовыми приложениями: apk, exe и dmg
    pub apps_dir: PathBuf,
    /// Страница приложения в App Store. Нет — для iPhone, iPad и Apple TV сайт ничего не предлагает
    pub app_store: Option<String>,
    /// Своя страница не вписана — предложим нашу, когда приложение там появится
    pub own_store: Option<String>,
    /// Откуда брать новые версии: «владелец/репозиторий» на GitHub. `None` — ниоткуда
    pub releases: Option<String>,
    /// Sentry для сообщений о проблемах. Нет — их видит только администратор
    pub problems: Option<crate::problems::Dsn>,
    /// Папка с готовой моделью смысла. Нет — сервер скачает её сам, когда попросит администратор
    pub models_dir: Option<PathBuf>,
    pub hosts: Hosts,
}

pub const ANILIST: &str = "https://graphql.anilist.co";
pub const KLIPY: &str = "https://api.klipy.com";
/// Чужие службы. Другой адрес нужен там, где настоящий не открывается, и в проверках.
#[derive(Clone, Debug)]
pub struct Hosts {
    pub tmdb: String,
    pub anilist: String,
    /// Открытый посредник MyAnimeList: какие серии — филлеры
    pub jikan: String,
    /// Гифки для стикеров: сюда ходит не сервер, а сайт и приложения
    pub klipy: String,
    pub models: String,
    /// Выпуски сервера и приложений
    pub github: String,
    /// Справочник App Store: вышло ли там приложение
    pub itunes: String,
    /// Служба уведомлений Apple: обычная и для сборок разработчика
    pub apns: [String; 2],
}

/// Темп слежения за тайтлами.
#[derive(Clone, Copy, Debug)]
pub struct Pace {
    /// Как часто искать только что вышедшую серию; остальные — реже, кратно этому
    pub every: Duration,
    /// Сколько раздача может не присылать данных, прежде чем взять другую
    pub stall: Duration,
}

/// Где исходники и выпуски: адрес записан один раз, в `Cargo.toml`
const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");
/// Приложение для iPhone, iPad, Apple TV и Vision Pro. Сайт предложит его, когда оно выйдет
const APP_STORE: &str = "https://apps.apple.com/app/id6851250413";
/// Живёт в репозитории, сайт ему не нужен
const CATALOG: &str = "https://raw.githubusercontent.com/Dalynkaa/DalyCinema-plugins/main/catalog.json";

fn var(name: &str) -> Option<String> {
    std::env::var(format!("DALYCINEMA_{name}")).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

fn on(name: &str) -> bool {
    var(name).is_some_and(|v| v == "true")
}
/// Включено, пока не выключили.
fn unless_off(name: &str) -> bool {
    var(name).is_none_or(|v| v != "false")
}

/// Секунды, не меньше одной.
fn seconds(name: &str, default: u64) -> anyhow::Result<Duration> {
    let n = var(name).map(|v| v.parse()).transpose().with_context(|| format!("DALYCINEMA_{name}"))?.unwrap_or(default);
    Ok(Duration::from_secs(n.max(1)))
}

fn list(v: &str) -> Vec<String> {
    v.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
}

fn host(name: &str, default: &str) -> anyhow::Result<String> {
    let v = var(name).unwrap_or_else(|| default.into()).trim_end_matches('/').to_string();
    url::Url::parse(&v).with_context(|| format!("DALYCINEMA_{name} is not a URL"))?;
    Ok(v)
}

/// Адрес попадает на страницу, открытую всем: вести он может только в App Store.
fn app_store(v: String) -> anyhow::Result<String> {
    let u = url::Url::parse(&v)
        .ok()
        .filter(|u| u.origin().ascii_serialization() == "https://apps.apple.com" && u.username().is_empty() && u.path() != "/");
    Ok(u.context("DALYCINEMA_APP_STORE_URL must look like https://apps.apple.com/app/id0000000000")?.into())
}

/// Проект Sentry для «Сообщить о проблеме». Адрес открытый: по нему можно только прислать. Завалят спамом — заменить
const PROBLEMS_DSN: &str = "https://68c9362ef31ff08a4fdfc5836c10a501@o4507549996220416.ingest.de.sentry.io/4512693894119504";

fn problems(v: Option<String>) -> anyhow::Result<Option<crate::problems::Dsn>> {
    match v.as_deref().unwrap_or(PROBLEMS_DSN) {
        "" | "off" => Ok(None),
        dsn => crate::problems::Dsn::parse(dsn).context("DALYCINEMA_PROBLEMS_DSN").map(Some),
    }
}

/// `DALYCINEMA_RELEASES`: репозиторий форка или `off`.
fn releases(v: Option<String>) -> anyhow::Result<Option<String>> {
    let v = v.unwrap_or_else(|| REPOSITORY.trim_start_matches("https://github.com/").into());
    if v == "off" {
        return Ok(None);
    }
    let word = |s: &str| !s.is_empty() && s != "." && s != ".." && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b));
    anyhow::ensure!(
        v.split_once('/').is_some_and(|(o, r)| word(o) && word(r)),
        "DALYCINEMA_RELEASES must look like owner/repository or off"
    );
    Ok(Some(v))
}

impl Config {
    pub fn from_env() -> anyhow::Result<Self> {
        let public_url = var("PUBLIC_URL").unwrap_or_else(|| "http://localhost:3500".into()).trim_end_matches('/').to_string();
        url::Url::parse(&public_url).context("DALYCINEMA_PUBLIC_URL is not a URL")?;
        let data_dir = PathBuf::from(var("DATA_DIR").unwrap_or_else(|| "data".into()));
        let secret_key = match var("SECRET_KEY") {
            Some(hex_key) => {
                let key = hex::decode(&hex_key).context("DALYCINEMA_SECRET_KEY must be hex")?;
                ensure!(key.len() >= 32, "DALYCINEMA_SECRET_KEY must be 64 hex characters");
                key
            }
            None if public_url.starts_with("https://") => {
                bail!("DALYCINEMA_SECRET_KEY is required for https: openssl rand -hex 32")
            }
            None => crate::crypto::stored_key(&data_dir)?,
        };
        let oidc = match (var("OIDC_ISSUER"), var("OIDC_CLIENT_ID")) {
            (Some(issuer), Some(client_id)) => Some(OidcConfig {
                id: "oidc".into(),
                issuer: issuer.trim_end_matches('/').to_string(),
                client_id,
                client_secret: var("OIDC_CLIENT_SECRET"),
                title: var("OIDC_TITLE")
                    .unwrap_or_else(|| issuer.split("://").last().unwrap_or(&issuer).split('/').next().unwrap_or("OpenID").into()),
                scopes: var("OIDC_SCOPES").unwrap_or_else(|| "openid email profile".into()),
                admin_claim: Some(var("OIDC_ADMIN_CLAIM").unwrap_or_else(|| "roles".into())),
                admin_values: list(&var("OIDC_ADMIN_VALUES").unwrap_or_else(|| "admin".into())),
                client_auth: match var("OIDC_AUTH_METHOD").as_deref() {
                    Some("client_secret_post") => Some(ClientAuth::Post),
                    Some("client_secret_basic") => Some(ClientAuth::Basic),
                    None => None,
                    Some(other) => bail!("unknown DALYCINEMA_OIDC_AUTH_METHOD {other}"),
                },
                base: None,
                friends_endpoint: None,
            }),
            (None, None) => None,
            _ => bail!("set both DALYCINEMA_OIDC_ISSUER and DALYCINEMA_OIDC_CLIENT_ID"),
        };
        let hub = match (var("HUB_URL"), var("HUB_TOKEN")) {
            (Some(url), Some(token)) => {
                let url = crate::hub::address(&url).context("DALYCINEMA_HUB_URL must look like https://hub.example.com")?;
                // Хаб без входа через него — половина: люди были бы ему незнакомы
                ensure!(oidc.is_some(), "DALYCINEMA_HUB_URL needs DALYCINEMA_OIDC_ISSUER and DALYCINEMA_OIDC_CLIENT_ID of the same hub");
                Some(HubConfig { url, token })
            }
            (None, None) => None,
            _ => bail!("set both DALYCINEMA_HUB_URL and DALYCINEMA_HUB_TOKEN"),
        };
        let admin_password = var("ADMIN_PASSWORD");
        if let Some(p) = &admin_password {
            // Аварийный пароль — случайная строка, а не то, что помнят наизусть
            ensure!(p.len() >= 32, "DALYCINEMA_ADMIN_PASSWORD must be at least 32 characters");
        }
        let local = match (var("LOCAL_LOGIN"), var("LOCAL_PASSWORD")) {
            (Some(login), Some(password)) => {
                ensure!(password.chars().count() >= 12, "DALYCINEMA_LOCAL_PASSWORD must be at least 12 characters");
                Some(Local { login, password: Password::new(&password)? })
            }
            (None, None) => None,
            _ => bail!("set both DALYCINEMA_LOCAL_LOGIN and DALYCINEMA_LOCAL_PASSWORD"),
        };
        let torrents = match (var("TORRENTS_URL"), var("TORRENTS_TOKEN")) {
            (Some(url), Some(token)) => Some((url.trim_end_matches('/').to_string(), token)),
            (Some(_), None) => bail!("DALYCINEMA_TORRENTS_TOKEN is required with DALYCINEMA_TORRENTS_URL"),
            _ => None,
        };
        // У демонстрационного сервера вход свой: хозяином там никто становиться не должен
        let accounts = var("LOCAL_AUTH").map_or(oidc.is_none() && local.is_none() && !on("DEMO"), |v| v == "true");
        Ok(Self {
            torrents,
            database_url: var("DATABASE_URL").context("DALYCINEMA_DATABASE_URL is not set")?,
            listen: var("LISTEN").unwrap_or_else(|| "0.0.0.0:8500".into()).parse().context("DALYCINEMA_LISTEN")?,
            public_url,
            secret_key,
            static_dir: var("STATIC_DIR").map(PathBuf::from),
            agents_dir: var("AGENTS_DIR").map_or_else(|| data_dir.join("agents"), PathBuf::from),
            apps_dir: var("APPS_DIR").map_or_else(|| data_dir.join("apps"), PathBuf::from),
            app_store: var("APP_STORE_URL").filter(|v| v != "off").map(app_store).transpose()?,
            own_store: var("APP_STORE_URL").is_none().then(|| APP_STORE.into()),
            releases: releases(var("RELEASES"))?,
            problems: problems(var("PROBLEMS_DSN"))?,
            data_dir,
            media_roots: list(&var("MEDIA_ROOTS").unwrap_or_else(|| "/media".into())).into_iter().map(PathBuf::from).collect(),
            oidc,
            hub,
            admin_password,
            downloads: unless_off("DOWNLOADS"),
            requests: unless_off("REQUESTS"),
            catalogs: unless_off("CATALOGS"),
            demo: on("DEMO"),
            demo_like: var("DEMO_LIKE"),
            local,
            accounts,
            tmdb_key: var("TMDB_KEY"),
            follow: Pace { every: seconds("FOLLOW_EVERY", 1800)?, stall: seconds("FOLLOW_STALL", 6 * 3600)? },
            webhooks_home: on("WEBHOOKS_HOME"),
            push_home: on("PUSH_HOME"),
            push_retry: seconds("PUSH_RETRY", 30)?,
            plugins_home: on("PLUGINS_HOME"),
            plugins_dir: var("PLUGINS_DIR").map(PathBuf::from),
            plugins_catalog: Some(var("PLUGINS_CATALOG").unwrap_or_else(|| CATALOG.into())).filter(|u| u != "off"),
            models_dir: var("MODELS_DIR").map(PathBuf::from),
            hosts: Hosts {
                tmdb: host("TMDB_URL", "https://api.themoviedb.org/3")?,
                anilist: host("ANILIST_URL", ANILIST)?,
                klipy: host("KLIPY_URL", KLIPY)?,
                jikan: host("JIKAN_URL", "https://api.jikan.moe/v4")?,
                models: host("MODELS_URL", "https://huggingface.co")?,
                github: host("GITHUB_URL", "https://api.github.com")?,
                itunes: host("ITUNES_URL", "https://itunes.apple.com")?,
                apns: [host("APNS_URL", "https://api.push.apple.com")?, host("APNS_SANDBOX_URL", "https://api.sandbox.push.apple.com")?],
            },
            torrent_port: var("TORRENT_PORT").map(|p| p.parse()).transpose().context("DALYCINEMA_TORRENT_PORT")?,
            torrent_guest: seconds("TORRENT_GUEST", GUEST.as_secs())?,
        })
    }

    pub fn cookie_secure(&self) -> bool {
        self.public_url.starts_with("https://")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_store_link_leads_only_there() {
        assert!(app_store("https://apps.apple.com/us/app/dalycinema/id0000000001".into()).is_ok());
        for bad in [
            "http://apps.apple.com/app/id1",
            "https://apps.apple.com",
            "https://apps.apple.com.example.org/app/id1",
            "https://a@apps.apple.com/app/id1",
            "javascript:alert(1)",
            "id1",
        ] {
            assert!(app_store(bad.into()).is_err(), "{bad}");
        }
    }
}
