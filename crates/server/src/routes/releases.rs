//! Поиск раздач и источники, которые настраивает админ.

mod proof;
mod report;

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, patch, post},
};
use bytes::Bytes;
use chrono::{DateTime, Utc};
use dalycinema_indexers::{Config, Item, Kind, Login, Preset, Preview, Query as Search, Source, Torrent, Trace, net::Offline, presets};
use dalycinema_naming::{DubType, Hint, StudioDict, parse, release};
use dalycinema_plugin as plugin;
use futures_util::{
    StreamExt,
    future::{BoxFuture, join_all},
    stream::FuturesUnordered,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::{
    AppState,
    agent::{Line, OFFLINE},
    auth::{Admin, Downloader},
    error::{AppError, AppResult, Body, bad},
    notices::{self, Data, Trouble},
    plugins::{self, account::Eyes},
    secrets,
    shared::{Mishap, Parts, Shared},
};

use super::live;

/// Дольше, чем живёт выдача: устаревшую отдают ещё час, и из неё тоже выбирают
const TTL: Duration = Duration::from_secs(2 * 3600);
const MAX_ITEMS: usize = 500;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/releases", get(releases))
        .route("/api/releases/live", get(releases_live))
        .route("/api/admin/indexers", get(indexers).post(add))
        .route("/api/admin/indexers/presets", get(ready))
        .route("/api/admin/indexers/preview", post(preview))
        .route("/api/admin/indexers/test", post(test_all))
        .route("/api/admin/indexers/{id}", patch(edit).delete(remove))
        .route("/api/admin/indexers/{id}/test", post(test))
        .route("/api/admin/indexers/{id}/try", post(report::run))
}

/// Источник по правилам разбора или из плагина: у него ни адреса, ни правил, ни секретов.
#[derive(Clone, Copy, PartialEq)]
enum Nature {
    Site(Kind),
    Plugin,
}
impl TryFrom<String> for Nature {
    type Error = <Kind as TryFrom<String>>::Error;
    fn try_from(s: String) -> Result<Self, Self::Error> {
        if s == "plugin" { Ok(Self::Plugin) } else { Kind::try_from(s).map(Self::Site) }
    }
}
impl Nature {
    fn as_str(self) -> &'static str {
        match self {
            Self::Site(k) => k.as_str(),
            Self::Plugin => "plugin",
        }
    }
}

/// Входы по форме: сессия у источника одна на все запросы. Правка источника заводит её заново.
#[derive(Default)]
pub struct Logins(Mutex<HashMap<Uuid, Arc<Login>>>);
impl Logins {
    fn all(&self) -> std::sync::MutexGuard<'_, HashMap<Uuid, Arc<Login>>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[derive(Clone, sqlx::FromRow)]
pub(super) struct Indexer {
    id: Uuid,
    name: String,
    #[sqlx(try_from = "String")]
    kind: Nature,
    plugin_id: Option<Uuid>,
    /// Зашифрованы: см. [`crate::crypto::Vault`]
    username: Option<String>,
    password: Option<String>,
    session: Option<String>,
    url: String,
    config: Option<sqlx::types::Json<Config>>,
    api_key: Option<String>,
    cookie: Option<String>,
    enabled: bool,
    last_error: Option<String>,
    last_ok_at: Option<DateTime<Utc>>,
    priority: i32,
    searches: i32,
    failures: i32,
    total_ms: i64,
    taken: i32,
    paused_until: Option<DateTime<Utc>>,
    /// Отказов подряд
    streak: i32,
    via_agent: bool,
    /// У источника из плагина действует флаг плагина
    #[sqlx(default)]
    plugin_via: Option<bool>,
    /// Последние удачные ответы
    recent_ms: Vec<i32>,
    /// Чем проверить, что сайт не изменился
    proofs: sqlx::types::Json<Vec<proof::Proof>>,
    /// С каких пор источник не находит того, что находил
    changed_at: Option<DateTime<Utc>>,
    /// Значок плагина
    #[sqlx(default)]
    icon: Option<String>,
    /// Меняется вместе с настройками источника и его плагина
    #[sqlx(default)]
    rev: String,
    /// От чьего имени спрашивать. `None` — под общим аккаунтом: такой ответ годится всем
    #[sqlx(skip)]
    person: Option<Uuid>,
}
impl Indexer {
    pub(super) fn name(&self) -> &str {
        &self.name
    }
    pub(super) fn json(&self, st: &AppState) -> Value {
        let answered = i64::from(self.searches - self.failures);
        json!({
            "id": self.id, "name": self.name, "icon": self.icon, "kind": self.kind.as_str(), "pluginId": self.plugin_id, "url": self.url, "config": self.config,
            "hasKey": self.secret(st, "api_key").is_some(), "hasCookie": self.secret(st, "cookie").is_some(), "hasLogin": self.credentials(st).is_some(),
            "enabled": self.enabled, "viaAgent": self.via_agent(), "lastError": self.last_error, "lastOkAt": self.last_ok_at,
            "priority": self.priority, "pausedUntil": self.paused_until.filter(|t| *t > Utc::now()), "changedAt": self.changed_at,
            "stats": {"searches": self.searches, "failures": self.failures, "avgMs": (answered > 0).then(|| self.total_ms / answered), "taken": self.taken},
        })
    }
    fn via_agent(&self) -> bool {
        self.plugin_via.unwrap_or(self.via_agent)
    }
    /// Дорога через домашнего агента: своя у каждого обращения.
    fn line(&self, st: &AppState) -> Option<Arc<Line>> {
        self.via_agent().then(|| st.shared_agent(&self.name))
    }
    fn place(&self, what: &str) -> String {
        secrets::place("indexer", self.id, what)
    }
    /// `None` — секрета нет или сменился ключ сервера.
    fn secret(&self, st: &AppState, what: &str) -> Option<String> {
        let sealed = match what {
            "username" => &self.username,
            "password" => &self.password,
            "api_key" => &self.api_key,
            "cookie" => &self.cookie,
            _ => &self.session,
        };
        st.vault.open(&self.place(what), sealed.as_ref()?)
    }
    /// Имя и пароль. После смены ключа сервера их придётся ввести заново.
    fn credentials(&self, st: &AppState) -> Option<(String, String)> {
        Some((self.secret(st, "username")?, self.secret(st, "password")?))
    }
    /// Общая для всех запросов сессия источника.
    fn login(&self, st: &AppState) -> Option<Arc<Login>> {
        self.config.as_ref()?.auth.as_ref()?;
        let (username, password) = self.credentials(st)?;
        let session = || self.secret(st, "session").unwrap_or_default();
        Some(st.logins.all().entry(self.id).or_insert_with(|| Arc::new(Login::new(&username, &password, &session()))).clone())
    }
    /// `None` — источник из плагина.
    fn source(&self, st: &AppState, login: Option<Arc<Login>>, line: Option<Arc<Line>>) -> Option<Source> {
        let Nature::Site(kind) = self.kind else { return None };
        Some(Source {
            kind,
            url: self.url.clone(),
            config: self.config.as_ref().map(|c| c.0.clone()).unwrap_or_default(),
            api_key: self.secret(st, "api_key"),
            cookie: self.secret(st, "cookie"),
            login,
            via: line.map(|l| l as _),
        })
    }

    /// `eyes` — кто смотрит за поиском; `refused` узнаёт о находках, которые открыть не выйдет.
    async fn find(
        &self,
        st: &AppState,
        q: &plugin::Query,
        eyes: Watching,
        refused: &(dyn Fn(plugin::Release) + Sync),
    ) -> Result<Vec<Row>, Miss> {
        if let Some(id) = self.plugin_id {
            let part = eyes.part.map(|tell| -> Arc<dyn Fn(Vec<plugin::Release>) + Send + Sync> {
                Arc::new(move |list| tell(list.into_iter().filter_map(plugins::item).map(own).collect()))
            });
            let found = plugins::ask_for(st, id, self.person, q.clone(), Eyes { found: part, trace: eyes.trace }).await?;
            let mut good = Vec::new();
            for r in found {
                match plugins::item(r.clone()) {
                    Some(x) => good.push(own(x)),
                    None => refused(r),
                }
            }
            return Ok(good);
        }
        let (login, line) = (self.login(st), self.line(st));
        let source = self.source(st, login.clone(), line.clone()).ok_or("неизвестный источник")?;
        let search = Search { words: &q.words, kind: q.kind.as_deref(), season: q.season, episode: q.episode };
        let tell = |list: Vec<Item>| {
            if let Some(part) = &eyes.part {
                part(list.into_iter().map(|i| (i, None)).collect());
            }
        };
        let work = source.search_by_parts(&search, &tell);
        let found = match &eyes.trace {
            Some(t) => t.around(work).await,
            None => work.await,
        };
        let found = found.map_err(|e| Miss::Failed(e.to_string()));
        self.keep_session(st, login).await;
        // Нашлось не всё: запомненное на час было бы неполным
        if line.is_some_and(|l| l.lost()) {
            return Err(Miss::Offline);
        }
        Ok(found?.into_iter().map(|i| (i, None)).collect())
    }
    /// Записывает cookie входа, если они поменялись: после перезапуска входить заново не придётся.
    async fn keep_session(&self, st: &AppState, login: Option<Arc<Login>>) {
        let Some(login) = login else { return };
        // Источник успели поправить: эта сессия уже не его
        let same = st.logins.all().get(&self.id).is_some_and(|now| Arc::ptr_eq(now, &login));
        if !same || !login.jar.take_changed() {
            return;
        }
        let saved = async {
            let sealed = st.vault.seal(&self.place("session"), &login.jar.dump())?;
            sqlx::query("UPDATE indexers SET session = $2 WHERE id = $1").bind(self.id).bind(sealed).execute(&st.db).await?;
            anyhow::Ok(())
        };
        if let Err(e) = saved.await {
            tracing::error!(error = %e, "cannot save a session");
        }
    }
}

/// Находка источника и то, что прислал плагин.
type Row = (Item, Option<plugin::Release>);
fn own((i, r): (Item, plugin::Release)) -> Row {
    (i, Some(r))
}
/// Кто смотрит за поиском, пока он идёт.
#[derive(Clone, Default)]
struct Watching {
    /// Сюда приходит каждая страница
    part: Option<Arc<dyn Fn(Vec<Row>) + Send + Sync>>,
    trace: Option<Trace>,
}

const OF_PLUGIN: &str = "(SELECT p.about->>'icon' FROM plugins p WHERE p.id = plugin_id) AS icon,
    (SELECT p.via_agent FROM plugins p WHERE p.id = plugin_id) AS plugin_via";
/// Источники, которые работают у этого человека; без него — общие. Источник выключенного плагина молчит вместе с ним.
async fn working(st: &AppState, person: Option<Uuid>, order: &'static str) -> sqlx::Result<Vec<Indexer>> {
    let open = plugins::working(&st.db, plugin::Can::Indexer, person).await?;
    let ids: Vec<Uuid> = open.iter().map(|p| p.id).collect();
    let ready = "enabled AND (plugin_id IS NULL OR plugin_id = ANY($1))";
    let rev = "md5(concat_ws('|', url, config, api_key, cookie, username, password, via_agent,
        (SELECT concat_ws('|', p.sha256, p.settings, p.secrets, p.account, p.home, p.via_agent) FROM plugins p WHERE p.id = plugin_id)))";
    let sql = format!("SELECT *, {OF_PLUGIN}, {rev} AS rev FROM indexers WHERE {ready} ORDER BY {order}");
    let mut all: Vec<Indexer> = sqlx::query_as(sqlx::AssertSqlSafe(sql)).bind(ids).fetch_all(&st.db).await?;
    let Some(person) = person else { return Ok(all) };
    let own = plugins::account::Own::of(st, person).await?;
    for i in &mut all {
        let Some(p) = open.iter().find(|p| Some(p.id) == i.plugin_id) else { continue };
        let mine = own.iter().find(|(id, o)| *id == p.id && o.connected()).map(|(_, o)| o);
        // Свой аккаунт, свой плагин или общий, которым делиться не велено: ответ только для этого человека
        if mine.is_some() || p.owner_id.is_some() || !p.shared_account && plugins::account::personal(&p.about) {
            i.person = Some(person);
            i.rev = format!("{}:{person}:{}", i.rev, mine.map(plugins::account::Own::rev).unwrap_or_default());
        }
    }
    Ok(all)
}
async fn indexer(st: &AppState, id: Uuid) -> AppResult<Indexer> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT *, {OF_PLUGIN} FROM indexers WHERE id = $1"))).bind(id).fetch_one(&st.db).await?)
}
/// После стольких отказов подряд источник отдыхает: минуту, потом пять, потом по полчаса.
const STREAK: i32 = 5;
/// Записывает исход обращения.
async fn note(st: &AppState, id: Uuid, error: Option<&str>, took: Duration) {
    let done: sqlx::Result<(String, i32)> = sqlx::query_as(
        "UPDATE indexers SET last_error = $2, last_ok_at = CASE WHEN $2::text IS NULL THEN now() ELSE last_ok_at END, searches = searches + 1,
            failures = failures + ($2 IS NOT NULL)::int, total_ms = total_ms + CASE WHEN $2 IS NULL THEN $3 ELSE 0 END,
            recent_ms = CASE WHEN $2 IS NULL THEN (recent_ms || $3::int)[greatest(1, cardinality(recent_ms) - 18):] ELSE recent_ms END,
            streak = CASE WHEN $2 IS NULL THEN 0 ELSE streak + 1 END,
            paused_until = CASE WHEN $2 IS NOT NULL AND streak + 1 >= $4
                THEN now() + make_interval(mins => CASE streak + 1 - $4 WHEN 0 THEN 1 WHEN 1 THEN 5 ELSE 30 END) END
         WHERE id = $1 RETURNING name, streak",
    )
    .bind(id)
    .bind(error)
    .bind(took.as_millis() as i64)
    .bind(STREAK)
    .fetch_one(&st.db)
    .await;
    let key = format!("source:{id}");
    match done {
        Ok((_, 0)) => notices::mended(&st.db, &key).await,
        Ok((name, STREAK..)) => {
            notices::trouble(st, &key, None, Data { trouble: Some(Trouble::Source { name }), ..Data::default() }).await;
        }
        _ => {}
    }
}

// ─── Поиск ───

/// Найденная раздача ждёт, пока её выберут: файл .torrent источник отдаёт только со своей cookie.
pub(super) struct Cached {
    at: Instant,
    indexer: Uuid,
    link: Option<String>,
    details: Option<String>,
    /// Название и размер: раздачу дополняют по прежнему адресу
    title: String,
    size: i64,
    /// Что прислал плагин: по этому он найдёт ссылку
    own: Option<plugin::Release>,
    /// Под чьим аккаунтом нашлось
    person: Option<Uuid>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Release {
    pub id: Uuid,
    pub title: String,
    pub indexer: String,
    pub size_bytes: i64,
    pub seeders: Option<i64>,
    pub leechers: Option<i64>,
    pub published_at: Option<DateTime<Utc>>,
    pub height: Option<i32>,
    pub sd: bool,
    pub rip: Option<&'static str>,
    pub hdr: Option<&'static str>,
    pub codec: Option<&'static str>,
    /// dub, multi, two, single, author
    pub voice: Option<&'static str>,
    pub original: bool,
    pub langs: Vec<String>,
    pub subs: Vec<String>,
    pub studios: Vec<String>,
    pub source: String,
    /// Важность источника
    #[serde(skip)]
    pub priority: i32,
    #[serde(skip)]
    pub indexer_id: Uuid,
    /// Хеш, если источник дал magnet-ссылку сразу
    #[serde(skip)]
    pub hash: Option<String>,
    /// Что о содержимом сказал плагин
    #[serde(skip)]
    pub contents: Option<Arc<plugin::Contents>>,
}
#[derive(Clone, Debug, Serialize)]
pub struct Failed {
    pub indexer: String,
    pub error: String,
    /// `agent_offline`, `plugin_account` — дело не в источнике
    pub code: Option<&'static str>,
}
pub struct Found {
    /// Сначала те, у кого больше раздающих
    pub items: Vec<Release>,
    pub failed: Vec<Failed>,
}

/// Найденное одним источником: общее для всех, кто ищет то же самое.
pub type Hunts = Shared<Vec<Release>, Miss>;
/// Код ошибки: без своего аккаунта этот плагин человеку не ответит
const ACCOUNT: &str = "plugin_account";
/// Почему источник ничего не дал.
#[derive(Clone, Debug, PartialEq)]
pub enum Miss {
    /// Домашний агент не на связи: сам источник ни при чём
    Offline,
    /// Нужен свой аккаунт или пора войти заново: дело за человеком, а не за источником
    Account(String),
    Failed(String),
}
impl From<&str> for Miss {
    fn from(text: &str) -> Self {
        Self::Failed(text.into())
    }
}
impl From<plugin::Error> for Miss {
    fn from(e: plugin::Error) -> Self {
        match e.code {
            Some(plugin::Code::Offline) => Self::Offline,
            Some(plugin::Code::Account) => Self::Account(e.text),
            _ => Self::Failed(e.text),
        }
    }
}
impl Mishap for Miss {
    fn passing(&self) -> bool {
        *self == Self::Offline
    }
}
impl Miss {
    fn text(&self) -> String {
        match self {
            Self::Offline => Offline.to_string(),
            Self::Account(e) | Self::Failed(e) => e.clone(),
        }
    }
    fn code(&self) -> Option<&'static str> {
        match self {
            Self::Offline => Some(OFFLINE),
            Self::Account(_) => Some(ACCOUNT),
            Self::Failed(_) => None,
        }
    }
}
pub fn hunts() -> Arc<Hunts> {
    Shared::new(Duration::from_secs(600), Duration::from_secs(3600), Duration::from_secs(60), 200)
}

/// Кто ждёт.
#[derive(Clone, Copy, PartialEq)]
pub enum Pace {
    /// Человек, который видит ответы по мере готовности
    Live,
    /// Человек, который увидит всё сразу: досрочно бросать источник ради него незачем
    Page,
    /// К источнику вернулись, когда остальные вопросы кончились: пусть договорит
    Late,
    /// Фоновая работа, которой спешить некуда
    Calm,
}
/// Чем кончилось обращение к источнику.
pub enum Outcome {
    Done,
    /// Дольше ждать нет смысла; что он найдёт, попадёт в следующий поиск
    Slow,
    Failed(String),
    Resting(String),
    /// Домашний агент, через которого он ходит, не на связи
    Offline,
    /// Человеку пора подключить свой аккаунт
    Account(String),
}
impl Outcome {
    /// Строка для списка «кто не ответил».
    pub fn failed(&self, indexer: &str) -> Option<Failed> {
        let code = match self {
            Self::Offline => Some(OFFLINE),
            Self::Account(_) => Some(ACCOUNT),
            _ => None,
        };
        self.error().map(|error| Failed { indexer: indexer.into(), error, code })
    }
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Done => "done",
            Self::Slow => "slow",
            Self::Failed(_) => "failed",
            Self::Resting(_) => "resting",
            Self::Offline => "offline",
            Self::Account(_) => "account",
        }
    }
    pub fn error(&self) -> Option<String> {
        match self {
            Self::Done => None,
            Self::Slow => Some("отвечает дольше обычного: что найдёт, появится при следующем поиске".into()),
            Self::Failed(e) | Self::Account(e) => Some(e.clone()),
            Self::Offline => Some(Offline.to_string()),
            Self::Resting(e) => Some(format!("не отвечал несколько раз подряд, пока пропускаем: {e}")),
        }
    }
}
pub struct Answer {
    pub state: Outcome,
    pub items: Arc<Vec<Release>>,
    pub took: Duration,
}

/// Источник для поиска.
#[derive(Clone)]
pub struct Seeker(Arc<Indexer>);
/// Источники этого человека по важности; без него — общие, для работы в фоне.
pub async fn seekers(st: &AppState, person: Option<Uuid>) -> sqlx::Result<Vec<Seeker>> {
    Ok(working(st, person, "priority, name").await?.into_iter().map(|i| Seeker(Arc::new(i))).collect())
}
impl Seeker {
    pub fn id(&self) -> Uuid {
        self.0.id
    }
    pub fn name(&self) -> &str {
        &self.0.name
    }
    /// Правила, по которым он ищет: поменялись — найденное раньше не годится.
    pub fn rev(&self) -> (Uuid, &str) {
        (self.0.id, &self.0.rev)
    }
    pub fn asker(&self) -> live::Asker {
        live::Asker { id: self.0.id.to_string(), name: self.0.name.clone(), icon: self.0.icon.clone() }
    }
    /// Сколько его имеет смысл ждать: в полтора раза дольше его почти самого долгого ответа. Того, кто в прошлый раз
    /// не ответил, — меньше всего.
    fn patience(&self, pace: Pace) -> Duration {
        if pace == Pace::Late {
            return Duration::from_secs(25);
        }
        if self.0.streak > 0 {
            return Duration::from_secs(5);
        }
        if pace == Pace::Page {
            return Duration::from_secs(15);
        }
        let mut ms = self.0.recent_ms.clone();
        ms.sort_unstable();
        let slow = ms.get(ms.len() * 95 / 100).filter(|_| ms.len() >= 3);
        Duration::from_millis(slow.map_or(15_000, |ms| (*ms as u64 * 3 / 2).clamp(8000, 15_000)))
    }

    /// `words` — варианты названия, `kind` — movie, series или anime. Год и номера нужны только плагинам:
    /// правила источников о них не знают.
    /// `part` получает найденное к этой минуте, пока источник ещё ищет.
    pub async fn ask(&self, st: &AppState, q: &plugin::Query, pace: Pace, mut part: impl FnMut(Arc<Vec<Release>>)) -> Answer {
        let (i, started) = (&self.0, Instant::now());
        let end = |state, items| Answer { state, items, took: started.elapsed() };
        // Правка источника или плагина меняет `rev`: найденное по прежним правилам больше не годится
        let key = json!([i.id, i.rev, q]).to_string();
        let (state, source, query) = (st.clone(), i.clone(), q.clone());
        // Ждать нечего, а прежние находки ещё годятся
        if i.via_agent() && i.person.is_none() && (pace == Pace::Calm || !st.hunts.has(&key)) && !st.shared_agent_ready().await {
            return end(Outcome::Offline, Arc::default());
        }
        // Общий отдых своего аккаунта не касается: у того он свой, внутри плагина
        let resting = i.person.is_none() && i.paused_until.is_some_and(|t| t > Utc::now());
        if resting && !st.hunts.has(&key) {
            return end(Outcome::Resting(i.last_error.clone().unwrap_or_default()), Arc::default());
        }
        let work = move |parts| -> BoxFuture<'static, _> { Box::pin(async move { source.hunt(&state, &query, parts).await }) };
        // Слежению нужны новинки, а не то, что нашлось для человека час назад
        let mut ticket = st.hunts.ask_for(key, pace == Pace::Calm, work);
        let done = match pace {
            Pace::Calm => ticket.get().await,
            Pace::Live | Pace::Page | Pace::Late => {
                match tokio::time::timeout_at((ticket.since + self.patience(pace)).into(), ticket.get_with(&mut part)).await {
                    Ok(done) => done,
                    Err(_) => {
                        ticket.leave();
                        return end(Outcome::Slow, Arc::default());
                    }
                }
            }
        };
        match done {
            Ok(items) => end(Outcome::Done, items),
            Err(Miss::Offline) => end(Outcome::Offline, Arc::default()),
            Err(Miss::Account(e)) => end(Outcome::Account(e), Arc::default()),
            Err(Miss::Failed(e)) => end(Outcome::Failed(e), Arc::default()),
        }
    }
}
impl Indexer {
    /// Пропажа домашнего агента и чужие аккаунты источнику в счёт не идут.
    async fn note(&self, st: &AppState, miss: Option<&Miss>, took: Duration) {
        if self.person.is_some() {
            return;
        }
        match miss {
            Some(Miss::Offline | Miss::Account(_)) => {}
            Some(Miss::Failed(e)) => note(st, self.id, Some(e), took).await,
            None => note(st, self.id, None, took).await,
        }
    }
    async fn hunt(self: &Arc<Self>, st: &AppState, q: &plugin::Query, parts: Parts<Vec<Release>>) -> Result<Vec<Release>, Miss> {
        let started = Instant::now();
        let heap = Arc::new(Heap::new(st, self, q.kind.as_deref()));
        let seen = heap.clone();
        let part = move |list: Vec<Row>| {
            if seen.add(list) {
                parts.tell(seen.all());
            }
        };
        let found = self.find(st, q, Watching { part: Some(Arc::new(part)), trace: None }, &|_| {}).await;
        self.note(st, found.as_ref().err(), started.elapsed()).await;
        heap.add(found?);
        let all = heap.all();
        self.witness(st, q, all.len()).await;
        Ok(all)
    }
}

/// Найденное одним поиском источника: растёт по мере ответов сайта, и у каждой раздачи с первой минуты свой номер.
struct Heap {
    st: AppState,
    from: Arc<Indexer>,
    hint: Hint,
    all: Mutex<(Vec<Release>, HashSet<String>)>,
}
impl Heap {
    fn new(st: &AppState, from: &Arc<Indexer>, kind: Option<&str>) -> Self {
        let hint = if kind == Some("movie") { Hint::Movies } else { Hint::Series };
        Self { st: st.clone(), from: from.clone(), hint, all: Mutex::default() }
    }
    fn all(&self) -> Vec<Release> {
        self.all.lock().unwrap_or_else(|e| e.into_inner()).0.clone()
    }
    /// Добавляет новое; `false` — всё это уже было.
    fn add(&self, found: Vec<Row>) -> bool {
        let mut all = self.all.lock().unwrap_or_else(|e| e.into_inner());
        let before = all.0.len();
        let mut cache = self.st.downloads.releases.lock().unwrap_or_else(|e| e.into_inner());
        cache.retain(|_, r| r.at.elapsed() < TTL);
        for row in found {
            let (x, own) = &row;
            let same = json!([x.title, x.link, x.details, own.as_ref().map(|r| &r.id)]).to_string();
            if all.0.len() < MAX_ITEMS && all.1.insert(same) {
                all.0.push(self.release(row, &mut cache));
            }
        }
        all.0.len() > before
    }
    fn release(&self, (x, own): Row, cache: &mut HashMap<Uuid, Cached>) -> Release {
        let (me, hint) = (&self.from, self.hint);
        let id = Uuid::new_v4();
        let hash = x.link.as_deref().and_then(magnet_hash);
        let contents = own.as_ref().map(|r| &r.contents).filter(|c| **c != plugin::Contents::default()).cloned().map(Arc::new);
        let (title, size) = (x.title.clone(), x.size_bytes);
        cache.insert(
            id,
            Cached { at: Instant::now(), indexer: me.id, link: x.link, details: x.details, title, size, own, person: me.person },
        );
        let p = parse(&format!("{}.mkv", x.title.replace('/', " ")), hint);
        let each = (hint == Hint::Movies && x.size_bytes > 0).then_some(x.size_bytes as f32 / 1e9);
        let r = release(&x.title, each, StudioDict::builtin());
        let height = r.height.or(p.height);
        Release {
            id,
            title: x.title,
            indexer: me.name.clone(),
            size_bytes: x.size_bytes,
            seeders: x.seeders,
            leechers: x.leechers,
            published_at: x.published_at,
            height,
            sd: r.sd && height.is_none(),
            rip: r.rip,
            hdr: p.hdr,
            codec: p.codec,
            voice: r.voice.map(DubType::as_str),
            original: r.original,
            langs: if r.langs.is_empty() && r.subs.is_empty() { p.langs } else { r.langs },
            subs: r.subs,
            studios: if r.studios.is_empty() { p.studios } else { r.studios },
            source: format!("release:{id}"),
            priority: me.priority,
            indexer_id: me.id,
            hash,
            contents,
        }
    }
}

/// Ищет во всех включённых источниках сразу.
async fn search_all(st: &AppState, person: Uuid, q: &plugin::Query) -> AppResult<Found> {
    let all = seekers(st, Some(person)).await?;
    let answers = join_all(all.iter().map(|s| async move { (s, s.ask(st, q, Pace::Page, |_| {}).await) })).await;
    let (mut items, mut failed) = (Vec::new(), Vec::new());
    for (s, a) in answers {
        items.extend(a.items.iter().cloned());
        failed.extend(a.state.failed(s.name()));
    }
    items.sort_by_key(|x: &Release| std::cmp::Reverse(x.seeders));
    Ok(Found { items, failed })
}

/// Почему раздачу не получить: то же, что [`AppError`], но пригодное всем, кто её ждёт.
#[derive(Clone, Debug)]
pub struct Refusal(Arc<AppError>);
impl From<AppError> for Refusal {
    fn from(e: AppError) -> Self {
        Self(Arc::new(e))
    }
}
impl From<&'static str> for Refusal {
    fn from(text: &'static str) -> Self {
        AppError::Unavailable(text.into()).into()
    }
}
impl Mishap for Refusal {
    fn passing(&self) -> bool {
        true
    }
}
impl From<Refusal> for AppError {
    fn from(r: Refusal) -> Self {
        match &*r.0 {
            Self::Conflict { code, message } => Self::Conflict { code, message: message.clone() },
            Self::BadRequest(m) => Self::BadRequest(m.clone()),
            Self::Unavailable(m) => Self::Unavailable(m.clone()),
            Self::NotFound => Self::NotFound,
            e => anyhow::anyhow!("{e:#}").into(),
        }
    }
}
/// Полученные раздачи: лучшую готовят заранее, и «Смотреть» её уже не ждёт. Живут только в памяти: в файле .torrent
/// бывает личный ключ.
pub type Opened = Shared<Bytes, Refusal>;
pub fn opened() -> Arc<Opened> {
    Shared::new(Duration::from_secs(15 * 60), Duration::from_secs(15 * 60), Duration::ZERO, 60)
}
const STALE: &str = "результаты поиска устарели, найдите раздачу ещё раз";
/// Файл .torrent найденной раздачи, откуда бы он ни взялся.
pub(super) async fn torrent(st: &AppState, id: &str) -> AppResult<Bytes> {
    let id: Uuid = id.parse().map_err(|_| bad("неизвестная раздача"))?;
    // Другой запрос находит ту же раздачу под другим номером, поэтому узнаём её по тому, как её открывают. Одного адреса мало:
    // раздачу дополняют новой серией по прежнему адресу, и с ней меняются название и размер
    let same = |r: &Cached| {
        let own = r.own.as_ref().map(|o| (&o.id, &o.title));
        json!([r.indexer, r.person, r.link, r.details, r.title, r.size, own]).to_string()
    };
    let known = st.downloads.releases.lock().unwrap_or_else(|e| e.into_inner()).get(&id).map(same);
    let key = known.ok_or_else(|| bad(STALE))?;
    let later = st.clone();
    let work = move || -> BoxFuture<'static, _> {
        Box::pin(async move {
            Ok(match open(&later, id).await? {
                Torrent::File(f) => f,
                Torrent::Magnet(m) => later.torrents.resolve(m).await?,
            })
        })
    };
    Ok(st.opened.ask(key, work).get().await?.as_ref().clone())
}
async fn open(st: &AppState, id: Uuid) -> AppResult<Torrent> {
    let (from, link, details, own, person) = st
        .downloads
        .releases
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&id)
        .map(|r| (r.indexer, r.link.clone(), r.details.clone(), r.own.clone(), r.person))
        .ok_or_else(|| bad(STALE))?;
    let i = indexer(st, from).await?;
    let opened = match (i.plugin_id, own) {
        (Some(id), Some(r)) => plugins::open_as(st, id, person, r).await.map_err(Miss::from),
        _ => {
            let (login, line) = (i.login(st), i.line(st));
            let source = i.source(st, login.clone(), line.clone()).ok_or_else(|| bad("неизвестный источник"))?;
            let opened = source.open(link.as_deref(), details.as_deref()).await;
            i.keep_session(st, login).await;
            opened.map_err(|e| if line.is_some_and(|l| l.lost()) { Miss::Offline } else { Miss::Failed(e.to_string()) })
        }
    };
    match opened {
        Ok(t) => Ok(t),
        Err(Miss::Offline) => Err(AppError::Conflict {
            code: OFFLINE, message: format!("не получилось получить раздачу: {Offline}")
        }),
        Err(Miss::Account(e)) => Err(AppError::Conflict { code: ACCOUNT, message: e }),
        Err(Miss::Failed(e)) => Err(bad(format!("не получилось получить раздачу: {e}"))),
    }
}

/// Хеш из magnet-ссылки. Старая запись по основанию 32 не разбирается: такую раздачу просто узнаем позже.
fn magnet_hash(link: &str) -> Option<String> {
    let (_, rest) = link.strip_prefix("magnet:?")?.split_once("urn:btih:")?;
    let hash: String = rest.chars().take_while(char::is_ascii_alphanumeric).collect::<String>().to_lowercase();
    (hash.len() == 40 && hash.bytes().all(|b| b.is_ascii_hexdigit())).then_some(hash)
}

/// Что о раздаче говорит её страница, если источник — плагин и он умеет её читать.
pub async fn page(st: &AppState, id: Uuid) -> Option<plugin::Contents> {
    let (from, own, person) =
        st.downloads.releases.lock().unwrap_or_else(|e| e.into_inner()).get(&id).map(|r| (r.indexer, r.own.clone(), r.person))?;
    let plugin = indexer(st, from).await.ok()?.plugin_id?;
    match plugins::read_page(st, plugin, person, own?).await {
        Ok(c) => c,
        Err(e) => {
            tracing::info!(error = e.text, "a plugin cannot read a release page");
            None
        }
    }
}

/// Раздачу из этого источника взяли.
pub(super) async fn count_taken(st: &AppState, source: &str) {
    let id = source.strip_prefix("release:").and_then(|id| id.parse::<Uuid>().ok());
    let from = id.and_then(|id| st.downloads.releases.lock().unwrap_or_else(|e| e.into_inner()).get(&id).map(|r| r.indexer));
    if let Some(from) = from {
        let _ = sqlx::query("UPDATE indexers SET taken = taken + 1 WHERE id = $1").bind(from).execute(&st.db).await;
    }
}

#[derive(Deserialize)]
struct ReleaseQuery {
    q: String,
    kind: Option<String>,
    season: Option<i32>,
    episode: Option<i32>,
}
impl ReleaseQuery {
    fn ask(self) -> AppResult<plugin::Query> {
        let words = self.q.split_whitespace().collect::<Vec<_>>().join(" ");
        if words.is_empty() {
            return Err(bad("что искать?"));
        }
        Ok(plugin::Query { words: vec![words], kind: self.kind, season: self.season, episode: self.episode, ..plugin::Query::default() })
    }
}
async fn releases(State(st): State<AppState>, Downloader(u): Downloader, Query(q): Query<ReleaseQuery>) -> AppResult<Json<Value>> {
    let mut found = search_all(&st, u.id, &q.ask()?).await?;
    found.items.truncate(MAX_ITEMS);
    Ok(Json(json!({"items": found.items, "failed": found.failed})))
}
/// То же потоком: каждый источник — как только ответил.
async fn releases_live(
    State(st): State<AppState>,
    Downloader(u): Downloader,
    Query(q): Query<ReleaseQuery>,
) -> AppResult<impl IntoResponse> {
    let (q, all) = (q.ask()?, seekers(&st, Some(u.id)).await?);
    Ok(live::stream(move |tell: live::Tell| async move {
        tell.start(&all.iter().map(Seeker::asker).collect::<Vec<_>>()).await;
        let (part, mut parts) = mpsc::unbounded_channel();
        let mut asked: FuturesUnordered<_> = all
            .iter()
            .map(|s| {
                let (st, q, part, started) = (&st, &q, part.clone(), Instant::now());
                async move {
                    let tell = |items| drop(part.send((s, items, started.elapsed(), None)));
                    let a = s.ask(st, q, Pace::Live, tell).await;
                    (s, a.items, a.took, Some(a.state))
                }
            })
            .collect();
        // Показанного второй раз не присылаем
        let (mut shown, mut counts) = (HashSet::new(), HashMap::<Uuid, usize>::new());
        loop {
            let (s, items, took, state) = tokio::select! {
                biased;
                Some(part) = parts.recv() => part,
                done = asked.next() => match done { Some(done) => done, None => break },
            };
            let (id, count) = (s.id().to_string(), counts.entry(s.id()).or_default());
            let new: Vec<&Release> = items.iter().filter(|r| shown.insert(r.id)).collect();
            *count += new.len();
            if !new.is_empty() {
                tell.items(&id, &new, took).await;
            }
            if let Some(state) = state {
                tell.source(&id, state.as_str(), *count, took, state.error()).await;
            }
        }
        let total = shown.len();
        tell.end(json!({"total": total})).await;
    }))
}

// ─── Источники ───

async fn indexers(State(st): State<AppState>, Admin(_): Admin) -> AppResult<Json<Vec<Value>>> {
    let shown = "plugin_id IS NULL OR plugin_id IN (SELECT id FROM plugins WHERE enabled AND owner_id IS NULL)";
    let all: Vec<Indexer> =
        sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT *, {OF_PLUGIN} FROM indexers WHERE {shown} ORDER BY priority, name")))
            .fetch_all(&st.db)
            .await?;
    Ok(Json(all.iter().map(|i| i.json(&st)).collect()))
}
async fn ready(Admin(_): Admin) -> Json<Vec<Preset>> {
    let words =
        |p: &Preset| Preset { name: crate::tell::say(p.name.clone()), description: crate::tell::say(p.description.clone()), ..p.clone() };
    Json(presets().iter().map(words).collect())
}

#[derive(Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct IndexerBody {
    name: Option<String>,
    kind: Option<Kind>,
    url: Option<String>,
    config: Option<Config>,
    api_key: Option<String>,
    cookie: Option<String>,
    username: Option<String>,
    password: Option<String>,
    enabled: Option<bool>,
    priority: Option<i32>,
    via_agent: Option<bool>,
}
impl IndexerBody {
    /// Чего в теле нет, остаётся прежним; пустой секрет убирается. Возвращает, нужно ли входить на сайт заново.
    pub(super) fn apply(self, st: &AppState, i: &mut Indexer) -> AppResult<bool> {
        let entry = |i: &Indexer| (i.credentials(st), json!(i.config.as_ref().map(|c| &c.auth)), i.url.clone());
        let before = entry(i);
        // Пробел в пароле бывает и по делу: обрезать его нельзя
        let trim = |s: Option<String>| s.map(|s| s.trim().to_string());
        for (what, new) in
            [("username", trim(self.username)), ("password", self.password), ("api_key", trim(self.api_key)), ("cookie", trim(self.cookie))]
        {
            let Some(new) = new else { continue };
            let sealed = (!new.is_empty()).then(|| st.vault.seal(&i.place(what), &new)).transpose()?;
            *match what {
                "username" => &mut i.username,
                "password" => &mut i.password,
                "api_key" => &mut i.api_key,
                _ => &mut i.cookie,
            } = sealed;
        }
        i.name = self.name.map_or_else(|| std::mem::take(&mut i.name), |n| n.trim().to_string());
        i.url = self.url.map_or_else(|| std::mem::take(&mut i.url), |u| u.trim().to_string());
        i.kind = self.kind.map_or(i.kind, Nature::Site);
        i.config = self.config.map(sqlx::types::Json).or_else(|| i.config.take()).filter(|_| i.kind != Nature::Site(Kind::Torznab));
        i.enabled = self.enabled.unwrap_or(i.enabled);
        i.priority = self.priority.unwrap_or(i.priority);
        i.via_agent = self.via_agent.unwrap_or(i.via_agent);
        let changed = entry(i) != before;
        if changed {
            i.session = None;
        }
        Ok(changed)
    }
    /// У источника из плагина правятся только порядок и выключатель, а домашний агент у них с плагином один.
    fn only_order(&self) -> bool {
        let Self { name, kind, url, config, api_key, cookie, username, password, enabled: _, priority: _, via_agent: _ } = self;
        name.is_none()
            && kind.is_none()
            && url.is_none()
            && config.is_none()
            && [api_key, cookie, username, password].iter().all(|s| s.is_none())
    }
}
pub(super) fn blank() -> Indexer {
    Indexer {
        id: Uuid::now_v7(),
        name: String::new(),
        kind: Nature::Site(Kind::Torznab),
        plugin_id: None,
        person: None,
        icon: None,
        username: None,
        password: None,
        session: None,
        url: String::new(),
        config: None,
        api_key: None,
        cookie: None,
        enabled: true,
        last_error: None,
        last_ok_at: None,
        priority: 25,
        searches: 0,
        failures: 0,
        total_ms: 0,
        taken: 0,
        paused_until: None,
        streak: 0,
        via_agent: false,
        plugin_via: None,
        recent_ms: vec![],
        proofs: sqlx::types::Json(vec![]),
        changed_at: None,
        rev: String::new(),
    }
}
/// Источники, которые завели люди: у плагинов свои настройки.
pub(super) async fn own_indexers(st: &AppState) -> sqlx::Result<Vec<Indexer>> {
    sqlx::query_as("SELECT * FROM indexers WHERE plugin_id IS NULL ORDER BY priority, name").fetch_all(&st.db).await
}
pub(super) fn check(st: &AppState, i: &Indexer) -> AppResult<()> {
    if i.name.is_empty() {
        return Err(bad("нужно название"));
    }
    if !(1..=50).contains(&i.priority) {
        return Err(bad("важность источника — от 1 до 50"));
    }
    if let Some(source) = i.source(st, None, None) {
        source.validate().map_err(|e| bad(format!("{e:#}")))?;
    }
    Ok(())
}
pub(super) async fn save(st: &AppState, i: &Indexer) -> AppResult<Json<Value>> {
    check(st, i)?;
    // Источник поправили: отдых после отказов ему больше не нужен
    sqlx::query(
        "INSERT INTO indexers (id, name, kind, url, config, api_key, cookie, enabled, priority, username, password, session, plugin_id, via_agent)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14)
         ON CONFLICT (id) DO UPDATE SET name = $2, kind = $3, url = $4, config = $5, api_key = $6, cookie = $7, enabled = $8, priority = $9,
            username = $10, password = $11, session = $12, via_agent = $14, streak = 0, paused_until = NULL",
    )
    .bind(i.id)
    .bind(&i.name)
    .bind(i.kind.as_str())
    .bind(&i.url)
    .bind(&i.config)
    .bind(&i.api_key)
    .bind(&i.cookie)
    .bind(i.enabled)
    .bind(i.priority)
    .bind(&i.username)
    .bind(&i.password)
    .bind(&i.session)
    .bind(i.plugin_id)
    .bind(i.via_agent)
    .execute(&st.db)
    .await?;
    Ok(Json(indexer(st, i.id).await?.json(st)))
}
async fn add(State(st): State<AppState>, Admin(_): Admin, Body(b): Body<IndexerBody>) -> AppResult<Json<Value>> {
    let mut i = blank();
    b.apply(&st, &mut i)?;
    save(&st, &i).await
}
async fn edit(State(st): State<AppState>, Admin(_): Admin, Path(id): Path<Uuid>, Body(b): Body<IndexerBody>) -> AppResult<Json<Value>> {
    let mut i = indexer(&st, id).await?;
    let mut b = b;
    if let Some(plugin) = i.plugin_id {
        if !b.only_order() {
            return Err(bad("этот источник настраивается на странице плагина"));
        }
        if let Some(on) = b.via_agent.take() {
            plugins::change(&st, plugin, plugins::Change::via_agent(on)).await?;
        }
    }
    let again = b.apply(&st, &mut i)?;
    let saved = save(&st, &i).await?;
    if again {
        st.logins.all().remove(&id);
    }
    Ok(saved)
}
async fn remove(State(st): State<AppState>, Admin(_): Admin, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    if indexer(&st, id).await.is_ok_and(|i| i.plugin_id.is_some()) {
        return Err(bad("этот источник удаляется вместе с плагином"));
    }
    sqlx::query("DELETE FROM indexers WHERE id = $1").bind(id).execute(&st.db).await?;
    st.logins.all().remove(&id);
    sqlx::query("DELETE FROM notifications WHERE key = $1").bind(format!("source:{id}")).execute(&st.db).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct PreviewBody {
    id: Option<Uuid>,
    q: String,
    #[serde(flatten)]
    indexer: IndexerBody,
}
async fn preview(State(st): State<AppState>, Admin(_): Admin, Body(b): Body<PreviewBody>) -> AppResult<Json<Preview>> {
    let mut i = match b.id {
        Some(id) => indexer(&st, id).await?,
        None => blank(),
    };
    if i.plugin_id.is_some() {
        return Err(bad("у источника из плагина нет правил разбора"));
    }
    // Правила входа те же — годится общая сессия, иначе проверка входит сама и ничего не сохраняет
    let login = match b.indexer.apply(&st, &mut i)? {
        false if b.id.is_some() => i.login(&st),
        _ => i.credentials(&st).map(|(username, password)| Arc::new(Login::new(&username, &password, ""))),
    };
    let source = i.source(&st, login.clone(), i.line(&st)).ok_or_else(|| bad("неизвестный источник"))?;
    let shown = source.preview(&Search { words: &[b.q], ..Search::default() }).await;
    i.keep_session(&st, login).await;
    Ok(Json(shown))
}
/// Настоящий поиск: список возможностей отдают и без ключа. Пустой запрос понимает только Torznab.
async fn probe(st: &AppState, i: &Indexer) -> Value {
    let word = if i.kind == Nature::Site(Kind::Torznab) { "" } else { "film" };
    let started = Instant::now();
    let error =
        i.find(st, &plugin::Query { words: vec![word.into()], ..plugin::Query::default() }, Watching::default(), &|_| {}).await.err();
    i.note(st, error.as_ref(), started.elapsed()).await;
    if error.is_none() {
        st.hunts.forgive(&format!("[\"{}\"", i.id));
    }
    match error {
        None => json!({"ok": true}),
        Some(e) => json!({"ok": false, "error": e.text(), "code": e.code()}),
    }
}
/// Отвечал ли с этого времени хоть один источник; если не спрашивали — спросим.
pub async fn alive(st: &AppState, since: DateTime<Utc>) -> sqlx::Result<bool> {
    let all = working(st, None, "last_ok_at DESC NULLS LAST").await?;
    if all.first().is_some_and(|i| i.last_ok_at.is_some_and(|at| at > since)) {
        return Ok(true);
    }
    for i in &all {
        if probe(st, i).await["ok"] == true {
            return Ok(true);
        }
    }
    Ok(false)
}
/// Проверку просит человек: отдых плагина ей не помеха, иначе вместо причины он увидел бы «отдыхает».
async fn asked(st: &AppState, i: &Indexer) -> Value {
    if let Some(p) = i.plugin_id
        && let Ok(p) = plugins::one(&st.db, p).await
    {
        plugins::wake(st, &p).await;
    }
    probe(st, i).await
}
async fn test(State(st): State<AppState>, Admin(_): Admin, Path(id): Path<Uuid>) -> AppResult<Json<Value>> {
    Ok(Json(asked(&st, &indexer(&st, id).await?).await))
}
async fn test_all(State(st): State<AppState>, Admin(_): Admin) -> AppResult<Json<Vec<Value>>> {
    let all = working(&st, None, "priority, name").await?;
    let one = |i| {
        let st = &st;
        async move {
            let i: Indexer = i;
            let mut v = asked(st, &i).await;
            v["id"] = json!(i.id);
            v["name"] = json!(i.name);
            v
        }
    };
    Ok(Json(join_all(all.into_iter().map(one)).await))
}
