//! Аккаунты на сайтах плагинов: общий, который ввёл администратор, и свои у людей.
//!
//! У каждого аккаунта всё отдельное: cookie, вход, отдых после сбоев и запомненные ответы сайта. Чужая ошибка в пароле
//! другим не мешает, а страница, открытая под одним аккаунтом, под другим не покажется.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, atomic::AtomicBool},
    time::Duration,
};

use chrono::{DateTime, Utc};
use dalycinema_indexers::{Jar, Key, Pass, Place, Trace, Turn, hosts};
use dalycinema_plugin::{About, Code, Error, Login, LoginKind, Page, Release, Result, Setting, SettingKind, Shelf, Whose};
use reqwest::header::{HeaderName, HeaderValue};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sqlx::types::Json;
use uuid::Uuid;

use super::{Plugin, about, broken, call::Rest, desk::Pages, lock};
use crate::{AppState, agent::Line, shared::Shared};

/// Что человек ввёл для входа. В базе лежит зашифрованным.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Creds {
    pub way: LoginKind,
    pub login: String,
    pub password: String,
    /// Ключ, а у OAuth — токен
    pub token: String,
    pub refresh: String,
    pub ends_at: Option<DateTime<Utc>>,
    /// Браузер, под которым ходить: сайты сверяют его с cookie
    pub agent: String,
}

/// Строка человека у плагина.
#[derive(Clone, Default, sqlx::FromRow)]
pub struct Own {
    pub user_id: Uuid,
    pub settings: Json<Map<String, Value>>,
    pub secrets: Option<String>,
    pub account: Option<String>,
    pub cookies: Option<String>,
    pub own_agent: bool,
    /// «Только через мой компьютер» — у человека сразу для всех плагинов
    pub only_own_agent: bool,
    pub needs_login: bool,
    pub last_error: Option<String>,
    pub last_ok_at: Option<DateTime<Utc>>,
    pub watching: bool,
}
const OWN: &str = "user_id, settings, secrets, account, cookies, own_agent, needs_login, last_error, last_ok_at, watching,
    coalesce((SELECT (u.settings->>'onlyOwnAgent')::boolean FROM users u WHERE u.id = user_id), false) AS only_own_agent";
impl Own {
    pub async fn load(st: &AppState, plugin: Uuid, user: Uuid) -> sqlx::Result<Option<Self>> {
        let sql = format!("SELECT {OWN} FROM plugin_people WHERE plugin_id = $1 AND user_id = $2");
        sqlx::query_as(sqlx::AssertSqlSafe(sql)).bind(plugin).bind(user).fetch_optional(&st.db).await
    }
    pub async fn of(st: &AppState, user: Uuid) -> sqlx::Result<Vec<(Uuid, Self)>> {
        #[derive(sqlx::FromRow)]
        struct Row {
            plugin_id: Uuid,
            #[sqlx(flatten)]
            own: Own,
        }
        let sql = format!("SELECT plugin_id, {OWN} FROM plugin_people WHERE user_id = $1");
        let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(sql)).bind(user).fetch_all(&st.db).await?;
        Ok(rows.into_iter().map(|r| (r.plugin_id, r.own)).collect())
    }
    /// Есть ли у человека здесь что-то своё, а не одно согласие.
    pub fn connected(&self) -> bool {
        self.account.is_some() || self.secrets.is_some() || !self.settings.is_empty()
    }
    /// Меняется вместе с тем, что человек ввёл: найденное под прежним аккаунтом под новым не покажется.
    pub fn rev(&self) -> String {
        let all = json!([self.settings, self.secrets, self.account, self.own_agent || self.only_own_agent]).to_string();
        hex::encode(crate::crypto::sha256(all.as_bytes()))
    }
    pub fn secrets(&self, st: &AppState, plugin: Uuid) -> HashMap<String, String> {
        let text = self.secrets.as_ref().and_then(|s| st.vault.open(&place(plugin, Some(self.user_id), "secrets"), s));
        text.and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }
}

/// Где лежит секрет: чужой строкой его не подменить.
pub fn place(plugin: Uuid, person: Option<Uuid>, what: &str) -> String {
    match person {
        Some(user) => format!("plugin:{plugin}:{user}:{what}"),
        None => format!("plugin:{plugin}:{what}"),
    }
}
pub fn open_creds(st: &AppState, p: &Plugin, person: Option<Uuid>, sealed: Option<&String>) -> Option<Creds> {
    let c: Creds = serde_json::from_str(&st.vault.open(&place(p.id, person, "account"), sealed?)?).ok()?;
    // Новая версия плагина могла разучиться так входить
    p.about.sign_in.as_ref()?.way(c.way).map(|_| c)
}

// ─── Живой аккаунт ───

pub struct Account {
    pub person: Option<Uuid>,
    pub jar: Arc<Jar>,
    pub pages: Arc<Pages>,
    /// Блоки на страницах тайтлов и личные полки: тоже под этим аккаунтом
    pub(super) sections: Arc<Shared<Page>>,
    pub(super) shelves: Arc<Shared<Vec<Shelf>>>,
    pub(super) turn: Turn,
    pub(super) rest: Mutex<Rest>,
    pub creds: Mutex<Option<Creds>>,
    /// Как вход записан в базе: обновлённый токен не должен лечь поверх нового входа
    pub(super) sealed: Mutex<Option<String>>,
    /// Токен обновляет один
    pub(super) renewing: tokio::sync::Mutex<()>,
    /// Сайт просил код: без человека дальше не войти, и пробовать — только слать ему новые коды
    pub(super) locked: AtomicBool,
    values: Map<String, Value>,
    secrets: HashMap<String, String>,
    own_agent: bool,
}
impl Account {
    pub fn common(st: &AppState, p: &Plugin) -> Self {
        let creds = open_creds(st, p, None, p.account.as_ref());
        let cookies = p.cookies.as_ref().and_then(|c| st.vault.open(&place(p.id, None, "cookies"), c));
        Self { rest: Mutex::new(Rest::until(p.resting_until)), ..Self::new(None, creds, p.account.clone(), cookies) }
    }
    pub fn of(st: &AppState, p: &Plugin, own: &Own) -> Self {
        let person = Some(own.user_id);
        let creds = open_creds(st, p, person, own.account.as_ref());
        let cookies = own.cookies.as_ref().and_then(|c| st.vault.open(&place(p.id, person, "cookies"), c));
        let secrets = own.secrets(st, p.id).into_iter().map(|(k, v)| (k, v.into())).collect();
        let text = |v: Value| if let Value::String(s) = v { s } else { String::new() };
        Self {
            values: about::keep(&p.about, own.settings.0.clone(), false),
            secrets: about::keep(&p.about, secrets, true).into_iter().map(|(k, v)| (k, text(v))).collect(),
            own_agent: own.own_agent || own.only_own_agent,
            ..Self::new(person, creds, own.account.clone(), cookies)
        }
    }
    #[cfg(test)]
    pub fn bare(person: Option<Uuid>, creds: Option<Creds>) -> Self {
        Self::new(person, creds, None, None)
    }
    fn new(person: Option<Uuid>, creds: Option<Creds>, sealed: Option<String>, cookies: Option<String>) -> Self {
        let hour = Duration::from_secs(3600);
        Self {
            person,
            jar: Arc::new(Jar::load(&cookies.unwrap_or_default())),
            pages: Arc::default(),
            sections: Shared::new(hour, 24 * hour, hour / 6, 200),
            shelves: Shared::new(hour, 24 * hour, hour / 6, 200),
            turn: Turn::default(),
            rest: Mutex::default(),
            creds: Mutex::new(creds),
            sealed: Mutex::new(sealed),
            renewing: tokio::sync::Mutex::default(),
            locked: AtomicBool::new(false),
            values: Map::new(),
            secrets: HashMap::new(),
            own_agent: false,
        }
    }
    /// Тот же аккаунт с ещё не сохранённым входом: прежние cookie и отдых ему ни к чему.
    pub fn trying(&self, creds: Option<Creds>, jar: Arc<Jar>) -> Self {
        Self {
            jar,
            values: self.values.clone(),
            secrets: self.secrets.clone(),
            own_agent: self.own_agent,
            ..Self::new(self.person, creds, None, None)
        }
    }
    pub fn token(&self) -> String {
        lock(&self.creds).as_ref().map(|c| c.token.clone()).unwrap_or_default()
    }
    pub(super) fn resting(&self) -> Option<DateTime<Utc>> {
        lock(&self.rest).until.filter(|t| *t > Utc::now())
    }
}

/// Под кем идёт вызов.
#[derive(Clone)]
pub struct Ride {
    /// От чьего имени, даже если аккаунт общий
    pub person: Option<Uuid>,
    /// Чьи настройки, память и ответы сайта
    pub account: Arc<Account>,
    /// Чей вход: у человека без своего входа он может быть общим
    pub signer: Arc<Account>,
    /// Одноразовый код от человека. Нигде не хранится
    pub code: Option<String>,
    pub eyes: Eyes,
}
/// Кто смотрит за вызовом, пока он идёт.
#[derive(Clone, Default)]
pub struct Eyes {
    /// Кому отдать находки, не дожидаясь конца поиска
    pub found: Option<Arc<dyn Fn(Vec<Release>) + Send + Sync>>,
    /// Запись обращений к сайтам
    pub trace: Option<Trace>,
}
impl Ride {
    pub fn alone(account: Arc<Account>) -> Self {
        Self { person: account.person, signer: account.clone(), account, code: None, eyes: Eyes::default() }
    }
    pub fn own(&self) -> bool {
        self.account.person.is_some()
    }
}

/// Есть ли у плагина то, что человек заполняет у себя.
pub fn personal(a: &About) -> bool {
    a.settings.iter().any(|s| s.personal) || a.sign_in.as_ref().is_some_and(|s| s.whose != Whose::Shared && !s.ways.is_empty())
}
/// Без своего аккаунта рассказывать о просмотре нечего: чужому аккаунту он не нужен.
pub fn needs_own(a: &About) -> bool {
    a.settings.iter().any(|s| s.personal && s.required)
        || a.sign_in.as_ref().is_some_and(|s| s.whose != Whose::Shared && s.way(LoginKind::None).is_none())
}
pub fn refuse(text: impl Into<String>) -> Error {
    Error { code: Some(Code::Account), ..Error::new(text.into()) }
}
/// Чего из личного не хватает: ключ и подпись.
pub fn lacks<'a>(a: &'a About, values: &Map<String, Value>, secrets: &HashMap<String, String>) -> Option<&'a Setting> {
    let empty =
        |s: &&Setting| s.personal && s.required && s.default.is_none() && !values.contains_key(&s.key) && !secrets.contains_key(&s.key);
    a.settings.iter().filter(|s| about::shown(a, values, s)).find(empty)
}

/// Есть ли общий аккаунт, под которым пойдёт тот, кто своего не подключил.
pub fn common_works(st: &AppState, p: &Plugin) -> bool {
    choose(p, st, None, Arc::new(Account::common(st, p)), None, false).is_ok()
}

/// Выбирает аккаунт. `strict` — только свой: общий здесь не годится.
pub fn choose(
    p: &Plugin,
    st: &AppState,
    person: Option<Uuid>,
    common: Arc<Account>,
    own: Option<Arc<Account>>,
    strict: bool,
) -> Result<Ride> {
    let a = &p.about;
    let account = match own {
        Some(own) => {
            if let Some(s) = lacks(a, &own.values, &own.secrets) {
                return Err(refuse(format!("заполните «{}» в своих настройках плагина", s.label)));
            }
            own
        }
        None if person.is_some() && (strict && needs_own(a) || personal(a) && !p.shared_account) => {
            return Err(refuse(format!("подключите свой аккаунт: «{}» работает только с ним", a.name)));
        }
        None => {
            if lacks(a, &p.settings, &p.secrets(st)).is_some() {
                return Err(refuse(format!("подключите свой аккаунт: общего у «{}» нет", a.name)));
            }
            common.clone()
        }
    };
    let Some(sign) = &a.sign_in else {
        return Ok(Ride { person, ..Ride::alone(account) });
    };
    let ready = |x: &Arc<Account>| lock(&x.creds).is_some();
    let shares = sign.whose == Whose::Shared || sign.whose == Whose::Any && (person.is_none() || p.shared_account && !strict);
    let signer = if ready(&account) && sign.whose != Whose::Shared {
        account.clone()
    } else if shares && ready(&common) {
        common
    } else if sign.way(LoginKind::None).is_some() {
        account.clone()
    } else {
        return Err(refuse(match (sign.whose, person) {
            (Whose::Shared, _) | (Whose::Any, None) => format!("администратор ещё не вошёл на сайт «{}»", a.name),
            (Whose::Own, None) => format!("у «{}» нет общего аккаунта: он у каждого свой", a.name),
            _ => format!("подключите свой аккаунт «{}»", a.name),
        }));
    };
    Ok(Ride { person, account, signer, code: None, eyes: Eyes::default() })
}

/// Настройки, какими их видит вызов: у человека со своим аккаунтом общих личных значений нет.
pub fn values(p: &Plugin, st: &AppState, account: &Account) -> (Map<String, Value>, HashMap<String, String>) {
    let (mut values, mut secrets) = (p.settings.0.clone(), p.secrets(st));
    if account.person.is_some() {
        for s in p.about.settings.iter().filter(|s| s.personal) {
            values.remove(&s.key);
            secrets.remove(&s.key);
        }
        values.extend(account.values.clone());
        secrets.extend(account.secrets.clone());
    }
    (values, secrets)
}

/// Через кого идёт вызов: через компьютер самого человека, если он это включил, иначе — через общего агента, если тот включён у
/// плагина, иначе — сам сервер. `signer` — чей вход уйдёт с запросами.
pub fn road(st: &AppState, p: &Plugin, account: &Account, signer: &Account) -> Option<Arc<Line>> {
    let own = account.person.filter(|_| account.own_agent && signer.person.is_some() && keeps_no_secrets(st, p));
    match own {
        Some(user) => Some(st.agent.only_own(user, &p.about.name)),
        None => p.via_agent.then(|| st.agent.line(&p.about.name)),
    }
}
/// Общих секретов у плагина нет. С ними через чужой компьютер ходить нельзя: его хозяин их прочитал бы.
pub fn keeps_no_secrets(st: &AppState, p: &Plugin) -> bool {
    p.secrets(st).keys().all(|k| p.about.settings.iter().any(|s| s.personal && s.key == *k))
}

/// Что сервер добавит к запросам: браузер и ключ.
pub fn pass(a: &About, creds: Option<&Creds>) -> Pass {
    let Some(c) = creds else { return Pass::default() };
    let way = a.sign_in.as_ref().and_then(|s| s.way(c.way));
    let key = way.filter(|_| !c.token.is_empty()).and_then(|w| Some(Key { hosts: homes(a, w), place: spot(w, &c.token)? }));
    Pass { agent: HeaderValue::from_str(&c.agent).ok().filter(|_| !c.agent.is_empty()), key }
}
/// Адреса, которым предназначен ключ.
fn homes(a: &About, way: &Login) -> Vec<String> {
    if way.hosts.is_empty() { a.hosts.first().cloned().into_iter().collect() } else { way.hosts.clone() }
}
fn spot(way: &Login, token: &str) -> Option<Place> {
    if let Some(name) = &way.query {
        return Some(Place::Query(name.clone(), token.into()));
    }
    let (name, value) = way.pair(token);
    let mut value = HeaderValue::from_str(&value).ok()?;
    value.set_sensitive(true);
    Some(Place::Header(HeaderName::try_from(name).ok()?, value))
}
/// Сайт, которому отдать cookie без указания, чьи они.
pub fn site(a: &About) -> Option<String> {
    let way = a.sign_in.as_ref()?.way(LoginKind::Cookie)?;
    homes(a, way).first().map(|h| h.trim_start_matches("*.").to_string())
}

pub fn check(a: &About, home: bool) -> std::result::Result<(), String> {
    let Some(s) = &a.sign_in else { return Ok(()) };
    let sure = |ok: bool, text: &str| if ok { Ok(()) } else { Err(format!("описание плагина: {text}")) };
    sure(!s.ways.is_empty() && s.ways.len() <= 5, "способов входа — от одного до пяти")?;
    let mut seen = std::collections::HashSet::new();
    sure(s.ways.iter().all(|w| seen.insert(w.kind)), "каждый способ входа — один раз")?;
    sure(!a.hosts.is_empty(), "вход есть, а адресов нет")?;
    let word = |s: &Option<String>, max: usize| s.as_ref().is_none_or(|s| s.chars().count() <= max && !s.chars().any(char::is_control));
    for w in &s.ways {
        sure(word(&w.label, 80) && word(&w.note, 500) && word(&w.prefix, 40), "слишком длинные подписи входа")?;
        sure(w.hosts.iter().all(|h| a.hosts.iter().any(|x| hosts::within(x, h))), "ключ ставится только на адреса из hosts")?;
        sure(w.header.is_none() || w.query.is_none(), "ключ — либо в заголовке, либо в адресе")?;
        let own = ["host", "cookie", "user-agent", "content-length", "transfer-encoding", "connection"];
        let name = |h: &String| HeaderName::try_from(h.as_str()).is_ok_and(|n| !own.contains(&n.as_str()));
        sure(w.header.as_ref().is_none_or(name), "в этот заголовок ключ не поставить")?;
        let address = |u: &String| {
            u.parse::<url::Url>().is_ok_and(|u| (u.scheme() == "https" || home && u.scheme() == "http") && hosts::allowed(&a.hosts, &u))
        };
        let all = [&w.authorize, &w.token, &w.device, &w.revoke];
        sure(all.into_iter().flatten().all(address), "адреса входа — только https и только из hosts")?;
        let oauth = w.kind == LoginKind::OAuth;
        sure(!oauth || w.token.is_some() && (w.authorize.is_some() || w.device.is_some()), "OAuth нужны адреса входа и токена")?;
        sure(oauth || all.iter().all(|u| u.is_none()) && w.client.is_none(), "адреса входа и client бывают только у OAuth")?;
        sure(w.scopes.len() <= 50 && w.params.len() <= 20, "слишком много параметров входа")?;
        const FIXED: [&str; 8] =
            ["client_id", "redirect_uri", "response_type", "scope", "state", "code_challenge", "code_challenge_method", "code"];
        sure(w.params.iter().all(|(k, _)| !FIXED.contains(&k.as_str())), "этими параметрами входа распоряжается сервер")?;
    }
    Ok(())
}
/// Настройка, которую заполняет сам человек, и условие при ней — обе личные.
pub fn check_personal(a: &About) -> bool {
    let of = |key: &str| a.settings.iter().find(|s| s.key == key).is_some_and(|s| s.personal);
    a.settings.iter().all(|s| s.when.as_ref().is_none_or(|w| of(&w.key) == s.personal))
}
pub fn secret(s: &Setting) -> bool {
    s.kind == SettingKind::Secret
}

/// Записывает cookie аккаунта, если они менялись.
pub async fn save_cookies(st: &AppState, plugin: Uuid, account: &Account) -> anyhow::Result<()> {
    if !account.jar.take_changed() {
        return Ok(());
    }
    let sealed = st.vault.seal(&place(plugin, account.person, "cookies"), &account.jar.dump())?;
    match account.person {
        Some(user) => {
            sqlx::query("UPDATE plugin_people SET cookies = $3 WHERE plugin_id = $1 AND user_id = $2")
                .bind(plugin)
                .bind(user)
                .bind(sealed)
                .execute(&st.db)
                .await?
        }
        None => sqlx::query("UPDATE plugins SET cookies = $2 WHERE id = $1").bind(plugin).bind(sealed).execute(&st.db).await?,
    };
    Ok(())
}
/// Как вход записан сейчас.
pub async fn sealed(st: &AppState, plugin: Uuid, person: Option<Uuid>) -> Result<Option<String>> {
    let found: Option<Option<String>> = match person {
        Some(user) => {
            let get = sqlx::query_scalar("SELECT account FROM plugin_people WHERE plugin_id = $1 AND user_id = $2");
            get.bind(plugin).bind(user).fetch_optional(&st.db).await
        }
        None => sqlx::query_scalar("SELECT account FROM plugins WHERE id = $1").bind(plugin).fetch_optional(&st.db).await,
    }
    .map_err(broken)?;
    Ok(found.flatten())
}
