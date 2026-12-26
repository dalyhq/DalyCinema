//! Плагины: файлы WebAssembly из базы, их запуск и то, что сервер у них просит.

mod about;
pub mod account;
pub mod art;
mod call;
pub mod catalog;
mod code;
pub mod connect;
mod desk;
mod icon;
pub mod info;
mod install;
mod marks;
pub mod menu;
pub mod oauth;
mod sandbox;
pub mod section;
pub mod ticks;
pub mod titles;
pub mod trial;
pub mod watching;

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};

use account::Eyes;
use call::{Live, Tally, call, call_as, call_seen};
use chrono::{DateTime, Utc};
use code::Code;
use dalycinema_indexers::{Item, Query as Words, Torrent, date};
use dalycinema_plugin::{
    About, Can, Code as ErrorCode, Contents, Error, Event, MetaHit, MetaQuery, Query, Release, Result, Shelf, SubFound, SubQuery, fail,
    wire::Call,
};
use futures_util::future::join_all;
use install::Offer;
use sandbox::{Ready, Sandbox};
use serde::Serialize;
use serde_json::{Map, Value};
use sqlx::{PgPool, types::Json};
use tokio::{
    sync::{OnceCell, Semaphore},
    task::JoinHandle,
};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

pub use about::{compare, whole};
pub use call::{flush, resting, wake};
pub use connect::failed;
pub use install::{Change, Shown, Version, change, inspect, install, remove, rollback, versions};
pub use marks::fill as fill_markers;

use crate::{
    AppState, Config,
    config::downloads_off,
    error::{AppError, AppResult},
    shared::Shared,
};

/// На весь вызов, со всеми его запросами в сеть
const TIME: Duration = Duration::from_secs(30);
/// Вызовов одного плагина сразу и всех вместе: каждый занимает поток и до 64 МБ
const SEATS: usize = 6;
const ALL_SEATS: usize = 24;
/// Больше ждущих событий у одного плагина не копим
const QUEUE: usize = 100;
const MAX_RELEASES: usize = 500;
const SHELVES: Duration = Duration::from_secs(3600);
const SHELVES_RETRY: Duration = Duration::from_secs(60);
/// Столько страница ждёт полок, которых ещё не видела
const SHELVES_WAIT: Duration = Duration::from_secs(5);

/// Плагин из базы, без самого файла.
#[derive(Clone, sqlx::FromRow)]
pub struct Plugin {
    pub id: Uuid,
    pub about: Json<About>,
    pub abi: i32,
    pub sha256: String,
    pub enabled: bool,
    pub home: bool,
    /// Ходит на свои сайты через домашнего агента
    pub via_agent: bool,
    pub settings: Json<Map<String, Value>>,
    secrets: Option<String>,
    cookies: Option<String>,
    pub last_error: Option<String>,
    /// Сайт просит войти, а сам плагин не умеет: войти может человек
    pub needs_login: bool,
    pub last_ok_at: Option<DateTime<Utc>>,
    pub calls: i64,
    pub failures: i64,
    pub total_ms: i64,
    pub last_ms: Option<i32>,
    pub resting_until: Option<DateTime<Utc>>,
    pub auto_update: bool,
    /// Вход, общий для всех, и приложение OAuth: зашифрованы
    account: Option<String>,
    oauth_app: Option<String>,
    /// Кто не подключил свой аккаунт, пользуется общим
    pub shared_account: bool,
    refused: Option<String>,
    pub installed_at: DateTime<Utc>,
    /// Чей он; без хозяина — общий
    pub owner_id: Option<Uuid>,
    /// Размер файла
    pub size: i64,
}
const COLUMNS: &str = "id, about, abi, sha256, enabled, home, via_agent, settings, secrets, cookies, last_error, needs_login, last_ok_at,
    calls, failures, total_ms, last_ms, resting_until, auto_update, account, oauth_app, shared_account, refused,
    installed_at, owner_id, octet_length(wasm)::bigint AS size";

impl Plugin {
    pub fn can(&self, what: Can) -> bool {
        self.about.provides.contains(&what)
    }
    /// Имя среди поставщиков описаний и источников.
    pub fn name(&self) -> String {
        format!("plugin:{}", self.about.key)
    }
    pub fn secrets(&self, st: &AppState) -> HashMap<String, String> {
        let text = self.secrets.as_ref().and_then(|s| st.vault.open(&format!("plugin:{}:secrets", self.id), s));
        text.and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }
    /// Каких обязательных настроек не хватает: ключ и подпись. Личные каждый заполняет сам, и без общих плагин работает.
    pub fn missing(&self, st: &AppState) -> Option<(String, String)> {
        let secrets = self.secrets(st);
        let empty = |s: &&dalycinema_plugin::Setting| {
            s.required && !s.personal && s.default.is_none() && !self.settings.contains_key(&s.key) && !secrets.contains_key(&s.key)
        };
        let shown = |s: &&dalycinema_plugin::Setting| about::shown(&self.about, &self.settings, s);
        self.about.settings.iter().filter(shown).find(empty).map(|s| (s.key.clone(), s.label.clone()))
    }
}

/// Общие плагины.
pub async fn all(db: &PgPool) -> sqlx::Result<Vec<Plugin>> {
    owned(db, None).await
}
/// Плагины одного хозяина, и выключенные тоже; без него — общие.
pub async fn owned(db: &PgPool, owner: Option<Uuid>) -> sqlx::Result<Vec<Plugin>> {
    let sql = format!("SELECT {COLUMNS} FROM plugins WHERE owner_id IS NOT DISTINCT FROM $1 ORDER BY about->>'name', key");
    sqlx::query_as(sqlx::AssertSqlSafe(sql)).bind(owner).fetch_all(db).await
}
pub async fn one(db: &PgPool, id: Uuid) -> sqlx::Result<Plugin> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT {COLUMNS} FROM plugins WHERE id = $1"))).bind(id).fetch_one(db).await
}
/// Включённые плагины, какими может пользоваться `person`; без него — в фоне, для всех. Кому какой плагин доступен,
/// решается только здесь. Личный виден одному хозяину, и такой же общий ему уступает.
pub async fn open_to(db: &PgPool, person: Option<Uuid>) -> sqlx::Result<Vec<Plugin>> {
    // Плагин-источник без загрузок не участвует ни в чём
    let sql = format!(
        "SELECT {COLUMNS} FROM plugins p WHERE enabled AND ($1 OR NOT about->'provides' ? 'indexer') AND (owner_id = $2 OR owner_id IS NULL
            AND NOT EXISTS (SELECT 1 FROM plugins o WHERE o.owner_id = $2 AND o.key = p.key AND o.enabled)) ORDER BY about->>'name', key"
    );
    sqlx::query_as(sqlx::AssertSqlSafe(sql)).bind(!downloads_off()).bind(person).fetch_all(db).await
}
/// Плагин по номеру, если он не чужой личный.
pub async fn seen(db: &PgPool, id: Uuid, person: Option<Uuid>) -> sqlx::Result<Option<Plugin>> {
    let sql = format!("SELECT {COLUMNS} FROM plugins WHERE id = $1 AND (owner_id IS NULL OR owner_id = $2)");
    sqlx::query_as(sqlx::AssertSqlSafe(sql)).bind(id).bind(person).fetch_optional(db).await
}
/// Общий плагин: личные администратор видит только в карточке их хозяина.
pub async fn common(db: &PgPool, id: Uuid) -> AppResult<Plugin> {
    seen(db, id, None).await?.ok_or(AppError::NotFound)
}
/// Те из них, что это умеют.
pub async fn working(db: &PgPool, what: Can, person: Option<Uuid>) -> sqlx::Result<Vec<Plugin>> {
    Ok(open_to(db, person).await?.into_iter().filter(|p| p.can(what)).collect())
}

pub struct Plugins {
    sandbox: Arc<Sandbox>,
    code: Arc<Code>,
    /// Готовые к запуску, по сумме файла. Настройки на них не влияют
    ready: Mutex<HashMap<String, Arc<OnceCell<Ready>>>>,
    live: Mutex<HashMap<Uuid, Arc<Live>>>,
    seats: Arc<Semaphore>,
    /// Компиляция занимает процессор целиком, поэтому идёт по одной
    compiling: tokio::sync::Mutex<()>,
    offers: Mutex<HashMap<String, Offer>>,
    /// Счёт вызовов, которого ещё нет в базе
    tally: Mutex<HashMap<Uuid, Tally>>,
    /// Плагины, приехавшие вместе с сервером
    builtin: Mutex<Vec<catalog::Builtin>>,
    ticking: Mutex<ticks::Running>,
    sending: Mutex<watching::Sending>,
    /// Сервер останавливается
    closing: CancellationToken,
    /// Картинки каталогов — по одной
    fetching: tokio::sync::Mutex<()>,
    updating: tokio::sync::Mutex<()>,
    /// Похожее, что советуют плагины
    advice: Arc<Shared<Vec<Uuid>>>,
    /// Что нашлось в последних поисках субтитров: при выборе приходит только номер
    subtitles: Mutex<Vec<(Uuid, SubFound)>>,
    /// Начатые входы OAuth и входы, которые ждут кода
    flows: oauth::Flows,
    waiting: connect::Waiting,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
fn broken(e: impl std::fmt::Display) -> Error {
    tracing::error!(error = %e, "plugins");
    Error::new("внутренняя ошибка сервера")
}

/// Уборка: номера и картинки, которые больше никому не нужны.
pub async fn clean(st: &AppState) -> anyhow::Result<()> {
    info::sweep(st).await?;
    watching::sweep(st).await?;
    let builtin: Vec<_> = lock(&st.plugins.builtin).iter().flat_map(catalog::Builtin::art).collect();
    Ok(art::sweep(st, &builtin).await?)
}

/// «Не умею» — не ошибка, а пустой ответ.
fn quiet<T: Default>(done: Result<(T, Vec<u8>)>) -> Result<T> {
    match done {
        Ok((v, _)) => Ok(v),
        Err(Error { code: Some(ErrorCode::Unsupported), .. }) => Ok(T::default()),
        Err(e) => Err(e),
    }
}

impl Plugins {
    pub fn new(config: &Config) -> anyhow::Result<Self> {
        // Одно место — запас: описание нового плагина читается вне общей очереди
        let sandbox = Sandbox::new(ALL_SEATS as u32 + 1)?;
        Ok(Self {
            code: Arc::new(Code::new(&config.data_dir, &config.secret_key, &sandbox)?),
            sandbox: Arc::new(sandbox),
            ready: Mutex::default(),
            live: Mutex::default(),
            seats: Arc::new(Semaphore::new(ALL_SEATS)),
            compiling: tokio::sync::Mutex::default(),
            offers: Mutex::default(),
            tally: Mutex::default(),
            builtin: Mutex::default(),
            ticking: Mutex::default(),
            sending: Mutex::default(),
            closing: CancellationToken::new(),
            fetching: Default::default(),
            updating: Default::default(),
            advice: Shared::new(Duration::from_secs(6 * 3600), Duration::from_secs(24 * 3600), Duration::ZERO, 500),
            subtitles: Mutex::default(),
            flows: Mutex::default(),
            waiting: Mutex::default(),
        })
    }

    fn live(&self, st: &AppState, p: &Plugin) -> Arc<Live> {
        lock(&self.live).entry(p.id).or_insert_with(|| Arc::new(Live::new(st, p))).clone()
    }
    /// Советы к тайтлу. Долго их не ждём: не успели — будут в следующий раз.
    pub async fn advised(&self, st: &AppState, title: Uuid) -> Vec<Uuid> {
        let later = st.clone();
        let mut ticket = self.advice.ask(title.to_string(), move || Box::pin(async move { Ok(info::recommend(&later, title).await) }));
        match tokio::time::timeout(Duration::from_secs(1), ticket.get()).await {
            Ok(done) => done.map(|v| v.to_vec()).unwrap_or_default(),
            Err(_) => {
                ticket.leave();
                vec![]
            }
        }
    }
    /// Прерывает все вызовы и новых не начинает.
    pub fn close(&self) {
        self.closing.cancel();
    }
    pub fn forget(&self, id: Uuid) {
        lock(&self.live).remove(&id);
    }
    pub fn forget_person(&self, id: Uuid, user: Uuid) {
        if let Some(live) = lock(&self.live).get(&id) {
            live.forget(user);
        }
    }
    /// То же во всех плагинах сразу: поменялось решение, общее для них.
    pub fn forget_everywhere(&self, user: Uuid) {
        lock(&self.live).values().for_each(|l| l.forget(user));
    }
    fn is_live(&self, id: Uuid, l: &Arc<Live>) -> bool {
        lock(&self.live).get(&id).is_some_and(|now| Arc::ptr_eq(now, l))
    }

    /// Плагин, готовый к запуску: из памяти, с диска или — в первый раз — из компилятора.
    async fn ready(&self, sha256: &str, wasm: impl AsyncFnOnce() -> Result<Vec<u8>>) -> Result<Ready> {
        let cell = lock(&self.ready).entry(sha256.to_string()).or_default().clone();
        let make = async {
            let (code, sandbox, sha) = (self.code.clone(), self.sandbox.clone(), sha256.to_string());
            if let Some(ready) = tokio::task::spawn_blocking(move || code.load(&sandbox, &sha)).await.map_err(broken)? {
                return Ok(ready);
            }
            let wasm = wasm().await?;
            let _one = self.compiling.lock().await;
            let (code, sandbox, sha) = (self.code.clone(), self.sandbox.clone(), sha256.to_string());
            let compile = move || {
                let ready = sandbox.compile(&wasm)?;
                if let Err(e) = code.save(&sandbox, &sha, &ready) {
                    tracing::warn!(error = format!("{e:#}"), "cannot keep a compiled plugin");
                }
                Ok(ready)
            };
            tokio::task::spawn_blocking(compile).await.map_err(broken)?
        };
        cell.get_or_try_init(|| make).await.cloned()
    }
    async fn module(&self, st: &AppState, p: &Plugin) -> Result<Ready> {
        let wasm = async || {
            let wasm = sqlx::query_scalar("SELECT wasm FROM plugins WHERE id = $1 AND sha256 = $2").bind(p.id).bind(&p.sha256);
            wasm.fetch_one(&st.db).await.map_err(broken)
        };
        self.ready(&p.sha256, wasm).await
    }
}

/// Забывает код плагинов, которых уже нет ни среди поставленных, ни среди предложений.
async fn sweep(st: &AppState) -> anyhow::Result<()> {
    let mut used: HashSet<String> = sqlx::query_scalar("SELECT sha256 FROM plugins UNION SELECT sha256 FROM plugin_versions")
        .fetch_all(&st.db)
        .await?
        .into_iter()
        .collect();
    used.extend(lock(&st.plugins.offers).values().map(|o| o.sha256.clone()));
    used.extend(lock(&st.plugins.builtin).iter().map(|b| b.sha256.clone()));
    lock(&st.plugins.ready).retain(|sha, _| used.contains(sha));
    let code = st.plugins.code.clone();
    tokio::task::spawn_blocking(move || code.sweep(&used)).await?
}

/// Фоновая жизнь плагинов: прогрев при запуске и счёт вызовов.
pub fn spawn(st: AppState) -> JoinHandle<()> {
    tokio::spawn(async move {
        let started = Instant::now();
        match all(&st.db).await {
            Ok(list) => {
                let on = list.iter().filter(|p| p.enabled);
                for p in on.clone() {
                    if let Err(e) = st.plugins.module(&st, p).await {
                        tracing::warn!(plugin = p.about.key, error = e.text, "cannot warm up a plugin");
                    }
                }
                tracing::info!(plugins = on.count(), ms = started.elapsed().as_millis() as u64, "plugins are ready");
            }
            Err(e) => tracing::error!(error = %e, "cannot list plugins"),
        }
        if let Err(e) = install::settle(&st).await {
            tracing::error!(error = %e, "cannot open plugin settings to people");
        }
        if let Err(e) = catalog::ensure(&st).await {
            tracing::error!(error = %e, "cannot add the DalyCinema plugin catalog");
        }
        catalog::builtin(&st).await;
        if let Err(e) = sweep(&st).await {
            tracing::warn!(error = format!("{e:#}"), "cannot clean compiled plugins");
        }
        let mut tick = tokio::time::interval(Duration::from_secs(5));
        loop {
            tick.tick().await;
            flush(&st).await;
            if let Err(e) = watching::round(&st).await {
                tracing::error!(error = %e, "cannot read what was watched");
            }
        }
    })
}

// ─── Источник раздач ───

/// Раздачи плагина от имени человека: под его аккаунтом, а если его нет — под общим, когда это разрешено. Иначе ошибка
/// с кодом [`ErrorCode::Account`]. Вместе с каждой раздачей — то, что плагин прислал: по нему он потом найдёт ссылку.
pub async fn search_as(st: &AppState, plugin: Uuid, person: Option<Uuid>, q: Query, eyes: Eyes) -> Result<Vec<(Item, Release)>> {
    Ok(ask_for(st, plugin, person, q, eyes).await?.into_iter().filter_map(item).take(MAX_RELEASES).collect())
}
/// То же, но всё, что плагин прислал: и то, что серверу не годится.
pub async fn ask_for(st: &AppState, plugin: Uuid, person: Option<Uuid>, q: Query, eyes: Eyes) -> Result<Vec<Release>> {
    let p = seen(&st.db, plugin, person).await.map_err(broken)?.ok_or_else(|| Error::new("этого плагина больше нет"))?;
    let words = q.words.clone();
    match call_seen(st, &p, person, Call::Search(q), eyes.clone()).await {
        Ok((found, _)) => Ok(found),
        // Искать плагин не умеет: выбираем из его ленты сами
        Err(Error { code: Some(ErrorCode::Unsupported), .. }) => {
            // Лента показывается только отобранной
            let eyes = Eyes { found: None, ..eyes };
            let (found, _): (Vec<Release>, _) = call_seen(st, &p, person, Call::Latest(1), eyes).await?;
            let words = Words { words: &words, ..Words::default() };
            Ok(found.into_iter().filter(|r| words.matches(&r.title)).collect())
        }
        Err(e) => Err(e),
    }
}
/// Убирает из текстов секреты плагина и того аккаунта, под которым идут вызовы.
pub async fn hide(st: &AppState, plugin: Uuid, person: Option<Uuid>, texts: Vec<String>) -> Vec<String> {
    let who = async {
        let p = seen(&st.db, plugin, person).await.ok()??;
        let ride = st.plugins.live(st, &p).ride(st, &p, person, false).await.ok()?;
        Some(call::who(st, &p, &ride))
    };
    // Нечем скрыть — лучше не показать
    match who.await {
        Some(who) => texts.iter().map(|t| who.hide(t)).collect(),
        None => vec![],
    }
}
/// `None` — без названия или без того, по чему раздачу открыть.
pub fn item(mut r: Release) -> Option<(Item, Release)> {
    let title: String = r.title.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(500).collect();
    let good = |l: &String| ["magnet:?", "http://", "https://"].iter().any(|s| l.starts_with(s));
    r.link = r.link.filter(good);
    if title.is_empty() || r.link.is_none() && r.id.is_none() {
        return None;
    }
    let i = Item {
        title,
        link: r.link.clone(),
        details: None,
        size_bytes: r.size_bytes.max(0),
        seeders: r.seeders.filter(|n| *n >= 0),
        leechers: r.leechers.filter(|n| *n >= 0),
        published_at: r.published.as_deref().and_then(date),
    };
    Some((i, r))
}

/// Что о раздаче говорит её страница. `None` — плагин туда не заглядывает.
pub async fn read_page(st: &AppState, plugin: Uuid, person: Option<Uuid>, r: Release) -> Result<Option<Contents>> {
    let p = seen(&st.db, plugin, person).await.map_err(broken)?.ok_or_else(|| Error::new("этого плагина больше нет"))?;
    match call_as(st, &p, person, Call::Inspect(r)).await {
        Ok((c, _)) => Ok(Some(c)),
        Err(Error { code: Some(ErrorCode::Unsupported), .. }) => Ok(None),
        Err(e) => Err(e),
    }
}

/// Раздача → magnet или файл .torrent от имени того, кто её нашёл: ссылка бывает выдана на его аккаунт.
pub async fn open_as(st: &AppState, plugin: Uuid, person: Option<Uuid>, r: Release) -> Result<Torrent> {
    #[derive(serde::Deserialize)]
    struct Found {
        magnet: Option<String>,
        url: Option<String>,
    }
    let p = seen(&st.db, plugin, person).await.map_err(broken)?.ok_or_else(|| Error::new("этого плагина больше нет"))?;
    let link = match r.link.clone() {
        Some(l) => l,
        None => {
            let (found, file): (Found, _) = call_as(st, &p, person, Call::Resolve(r)).await?;
            match (found.magnet, found.url) {
                (Some(m), _) if m.starts_with("magnet:?") => m,
                (_, Some(u)) => u,
                _ if file.starts_with(b"d") => return Ok(Torrent::File(file.into())),
                _ => return fail("плагин не дал ни magnet, ни файла .torrent"),
            }
        }
    };
    if link.starts_with("magnet:?") {
        return Ok(Torrent::Magnet(link));
    }
    // Файл сервер скачивает сам, но по правилам плагина: только его адреса и с его cookie
    let live = st.plugins.live(st, &p);
    let who = Arc::new(call::who(st, &p, &live.ride(st, &p, person, false).await?));
    oauth::ready(st, &p, &who).await?;
    let pass = who.pass();
    let file =
        who.guard(&pass).open(&link).await.map_err(|e| call::offline(&who).unwrap_or_else(|| Error::new(who.hide(&format!("{e:#}")))));
    if let Err(e) = call::keep(st, &live, &who, vec![]).await {
        tracing::error!(error = %e, "cannot save plugin cookies");
    }
    file
}

// ─── Субтитры ───

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FoundSubtitle {
    pub plugin_id: Uuid,
    /// Название плагина
    plugin: String,
    icon: Option<String>,
    pub id: String,
    name: String,
    pub lang: String,
    note: Option<String>,
    /// Сделаны для этого файла: можно ставить не спрашивая
    pub sure: bool,
}
pub async fn finds_subtitles(db: &PgPool) -> sqlx::Result<bool> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM plugins WHERE enabled AND owner_id IS NULL AND about->'provides' ? 'subtitles')")
        .fetch_one(db)
        .await
}
/// Спрашивает все плагины сразу. Ошибка — только если не ответил ни один.
pub async fn find_subtitles(st: &AppState, person: Option<Uuid>, q: &SubQuery) -> AppResult<Vec<FoundSubtitle>> {
    let plugins = working(&st.db, Can::Subtitles, person).await?;
    let answers =
        join_all(plugins.iter().map(|p| async move { (p, call_as::<Vec<SubFound>>(st, p, person, Call::FindSubtitles(q.clone())).await) }))
            .await;
    let (mut out, mut errors, mut account) = (Vec::new(), Vec::new(), false);
    for (p, found) in answers {
        let found = match found {
            Ok((found, _)) => found,
            Err(e) => {
                // Пока ничего другого не нашлось, человеку важнее узнать, что пора подключить аккаунт
                account |= e.code == Some(ErrorCode::Account);
                errors.push(format!("{}: {}", p.about.name, e.text));
                continue;
            }
        };
        let mut seen = lock(&st.plugins.subtitles);
        for mut s in found.into_iter().take(100) {
            let short = |s: &str, max: usize| s.trim().chars().take(max).collect::<String>();
            s.lang = dalycinema_naming::lang_code(s.lang.trim()).map_or_else(|| short(&s.lang, 20), str::to_string);
            s.name = short(&s.name, 200);
            if s.id.is_empty() || s.id.len() > 2000 || q.lang.as_ref().is_some_and(|l| !s.lang.is_empty() && *l != s.lang) {
                continue;
            }
            seen.retain(|(plugin, x)| (*plugin, &x.id) != (p.id, &s.id));
            seen.push((p.id, s.clone()));
            let sure = s.exact || s.confidence.is_some_and(|c| c >= SURE) || same_release(&q.file, &s.name);
            let (plugin, note) = (p.about.name.clone(), s.note.map(|n| short(&n, 200)));
            out.push(FoundSubtitle {
                plugin_id: p.id,
                plugin,
                icon: p.about.icon.clone(),
                id: s.id,
                name: s.name,
                lang: s.lang,
                note,
                sure,
            });
        }
        let extra = seen.len().saturating_sub(1000);
        seen.drain(..extra);
    }
    if out.is_empty() && !errors.is_empty() && errors.len() == plugins.len() {
        let message = errors.join("; ");
        return Err(if account { AppError::Conflict { code: "plugin_account", message } } else { AppError::Unavailable(message) });
    }
    Ok(out)
}
/// Насколько плагин должен быть уверен, чтобы субтитры встали сами
const SURE: f32 = 0.8;
/// Плагины договора 2 уверенность не называют: о ней говорит имя, в котором целиком есть имя файла.
fn same_release(file: &str, name: &str) -> bool {
    let words = |s: &str| s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
    let stem = words(file.rsplit_once('.').map_or(file, |(s, _)| s));
    // Короткое имя — «film.mkv» — есть в чём угодно
    stem.split(' ').count() >= 4 && words(name).contains(&stem)
}
/// Файл субтитров, его название и язык.
pub async fn take_subtitles(st: &AppState, plugin: Uuid, person: Option<Uuid>, id: &str) -> AppResult<(Vec<u8>, String, Option<String>)> {
    #[derive(serde::Deserialize)]
    struct Named {
        #[serde(default)]
        name: String,
    }
    let p = seen(&st.db, plugin, person).await?.ok_or(AppError::NotFound)?;
    if !p.enabled || !p.can(Can::Subtitles) {
        return Err(AppError::NotFound);
    }
    let (Named { name }, bytes) =
        call_as(st, &p, person, Call::GetSubtitles(id.into())).await.map_err(|e| AppError::Unavailable(e.text))?;
    let found = lock(&st.plugins.subtitles).iter().find(|(from, s)| *from == plugin && s.id == id).map(|s| s.1.clone()).unwrap_or_default();
    let lang = dalycinema_naming::lang_code(&found.lang).map(str::to_string);
    Ok((bytes, if found.name.is_empty() { name } else { found.name }, lang))
}

// ─── Полки ───

/// Полки всех плагинов, общие и личные: номер полки, она сама и значок. Готовые отдаются сразу, а обновляются в фоне.
/// `section` — страница витрины: полка со своим местом на чужой не нужна.
pub async fn shelves(st: &AppState, person: Uuid, section: &str) -> sqlx::Result<Vec<(String, Shelf, Option<String>)>> {
    let plugins = working(&st.db, Can::Shelves, Some(person)).await?;
    let all = join_all(plugins.iter().map(|p| async move {
        let (common, own) = tokio::join!(shelves_of(st, p), own_shelves(st, p, person));
        (p, common, own)
    }))
    .await;
    let section = if section == "all" { "home" } else { section };
    let mut out = Vec::new();
    for (p, common, own) in all {
        let mut seen = HashSet::new();
        // Личная с тем же ключом — вместо общей
        for s in own.iter().chain(common.iter()).filter(|s| seen.insert(&s.key)) {
            if s.place.is_empty() || s.place.iter().any(|x| x == section) {
                out.push((format!("plugin-{}-{}", p.about.key, s.key), s.clone(), p.about.icon.clone()));
            }
        }
    }
    out.sort_by_key(|(_, s, _)| s.order.unwrap_or_default());
    Ok(out)
}
/// Полки одного человека. Прежним плагинам и тем, кто личных не делает, это не стоит ничего.
async fn own_shelves(st: &AppState, p: &Plugin, person: Uuid) -> Arc<Vec<Shelf>> {
    if p.abi < 3 {
        return Arc::default();
    }
    let Ok(ride) = st.plugins.live(st, p).ride(st, p, Some(person), false).await else { return Arc::default() };
    let (later, plugin, asked) = (st.clone(), p.clone(), ride.clone());
    let work = async move {
        let found: Vec<Shelf> = quiet(call::trying(&later, &plugin, asked, Call::MyShelves).await).map_err(|e| e.text)?;
        Ok(found.into_iter().filter_map(tidy).take(10).collect())
    };
    let mut ticket = ride.account.shelves.ask(person.to_string(), move || Box::pin(work));
    match tokio::time::timeout(SHELVES_WAIT, ticket.get()).await {
        Ok(done) => done.unwrap_or_default(),
        Err(_) => {
            ticket.leave();
            Arc::default()
        }
    }
}
async fn shelves_of(st: &AppState, p: &Plugin) -> Arc<Vec<Shelf>> {
    let live = st.plugins.live(st, p);
    let have = lock(&live.shelves).shelves.clone();
    let fresh = |l: &Live| lock(&l.shelves).good_until.is_some_and(|t| t > Instant::now());
    if !fresh(&live) && (have.is_none() || live.shelves_one.try_lock().is_ok()) {
        let (st, p, live) = (st.clone(), p.clone(), live.clone());
        let task = tokio::spawn(async move {
            let _one = live.shelves_one.lock().await;
            if fresh(&live) {
                return;
            }
            let done = call::<Vec<Shelf>>(&st, &p, Call::Shelves).await;
            let mut kept = lock(&live.shelves);
            kept.good_until = Some(Instant::now() + if done.is_ok() { SHELVES } else { SHELVES_RETRY });
            if let Ok((list, _)) = done {
                kept.shelves = Some(Arc::new(list.into_iter().filter_map(tidy).take(10).collect()));
            }
        });
        if have.is_none() {
            let _ = tokio::time::timeout(SHELVES_WAIT, task).await;
        }
    }
    have.or_else(|| lock(&live.shelves).shelves.clone()).unwrap_or_default()
}
fn tidy(mut s: Shelf) -> Option<Shelf> {
    s.title = s.title.trim().chars().take(80).collect();
    s.items.retain(|i| ["movie", "series"].contains(&i.kind.as_str()) && (i.tmdb.is_some() || i.anilist.is_some()));
    s.items.truncate(20);
    for i in &mut s.items {
        i.note = i.note.take().map(|n| n.trim().chars().take(80).collect::<String>()).filter(|n| !n.is_empty());
    }
    let key = !s.key.is_empty() && s.key.len() <= 64 && s.key.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b));
    (key && !s.title.is_empty() && !s.items.is_empty()).then_some(s)
}

// ─── События ───

pub async fn listeners(db: &PgPool) -> sqlx::Result<Vec<Plugin>> {
    working(db, Can::Events, None).await
}
/// Отдаёт событие и не ждёт: у каждого плагина своя очередь.
pub fn tell(st: &AppState, p: Plugin, e: Event) {
    let queue = st.plugins.live(st, &p).queue.clone();
    if Arc::strong_count(&queue) > QUEUE {
        tracing::warn!(plugin = p.about.key, "plugin is too slow, event dropped");
        return;
    }
    let st = st.clone();
    tokio::spawn(async move {
        let _turn = queue.lock().await;
        // Ошибка уже в журнале плагина
        let _ = call::<Value>(&st, &p, Call::Event(e)).await;
    });
}

// ─── Проверка ───

#[derive(Serialize)]
pub struct Tested {
    title: String,
    note: Option<String>,
}
/// Пробует то, что плагин умеет. С `q` — только поиск, если он есть.
pub async fn test(st: &AppState, p: &Plugin, q: Option<&str>) -> Result<Vec<Tested>> {
    if let Some((_, label)) = p.missing(st) {
        return fail(format!("сначала заполните «{label}»"));
    }
    wake(st, p).await;
    quiet::<Value>(call(st, p, Call::CheckSettings).await)?;
    let q = q.map(str::trim).filter(|q| !q.is_empty());
    let searches = [Can::Indexer, Can::Subtitles, Can::Metadata].into_iter().any(|c| p.can(c));
    let word = q.unwrap_or("film").to_string();
    let mut out = Vec::new();
    if p.can(Can::Indexer) {
        let found = search_as(st, p.id, None, Query { words: vec![word.clone()], ..Query::default() }, Eyes::default()).await?;
        out.extend(found.into_iter().map(|(i, _)| {
            let size = (i.size_bytes > 0).then(|| format!("{:.1} ГБ", i.size_bytes as f64 / (1u64 << 30) as f64));
            let note: Vec<String> = size.into_iter().chain(i.seeders.map(|n| format!("раздают {n}"))).collect();
            Tested { title: i.title, note: (!note.is_empty()).then(|| crate::tell::say(note.join(", "))) }
        }));
    }
    if p.can(Can::Metadata) {
        let lang = st.settings().await.map_err(|e| Error::new(e.to_string()))?.metadata_lang.clone();
        let ask = MetaQuery { kind: "movie".into(), title: word.clone(), lang, ..MetaQuery::default() };
        let found: Vec<MetaHit> = quiet(call(st, p, Call::Find(ask)).await)?;
        out.extend(found.into_iter().map(|h| Tested { title: h.title, note: h.year.map(|y| y.to_string()) }));
    }
    if p.can(Can::Subtitles) {
        let ask = SubQuery { title: word.clone(), file: format!("{word}.mkv"), ..SubQuery::default() };
        let (found, _): (Vec<SubFound>, _) = call(st, p, Call::FindSubtitles(ask)).await?;
        out.extend(found.into_iter().map(|s| Tested { title: s.name, note: Some(s.lang).filter(|l| !l.is_empty()) }));
    }
    if p.can(Can::Shelves) && (q.is_none() || !searches) {
        let (found, _): (Vec<Shelf>, _) = call(st, p, Call::Shelves).await?;
        out.extend(
            found
                .into_iter()
                .map(|s| Tested { title: s.title, note: Some(crate::tell::say(format!("тайтлов: {}", s.items.len()))) }),
        );
    }
    if p.can(Can::Events) && (q.is_none() || !searches) {
        let e = Event {
            kind: "test".into(),
            title: "DalyCinema".into(),
            text: "Проверка связи".into(),
            url: st.config.public_url.clone(),
            at: Utc::now().to_rfc3339(),
            ..Event::default()
        };
        call::<Value>(st, p, Call::Event(e)).await?;
        out.push(Tested { title: "Пробное событие отправлено".into(), note: None });
    }
    out.truncate(50);
    let who = call::who(st, p, &account::Ride::alone(st.plugins.live(st, p).common.clone()));
    for t in &mut out {
        t.title = who.hide(&t.title).chars().take(300).collect();
        t.note = t.note.take().map(|n| who.hide(&n).chars().take(300).collect());
    }
    Ok(out)
}
