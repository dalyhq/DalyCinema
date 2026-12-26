//! Что сервер делает по просьбе плагина: сеть, разбор страниц, настройки, память и журнал.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use dalycinema_indexers::{Answer, FORM, Guard, Pass, Trip, Visit, form, hide};
use dalycinema_plugin::{
    About, Access, Account, Error, Result, fail, select_here,
    wire::{Area, Ask, Fetch, Head, Level, Part},
};
use futures_util::{StreamExt, stream};
use reqwest::{
    Method,
    header::{CONTENT_TYPE, HeaderMap, HeaderName, HeaderValue},
};
use serde_json::{Map, Value, json};
use sqlx::PgPool;
use tokio::runtime::Handle;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::{
    account::{self, Ride},
    lock,
    sandbox::Host,
    titles,
};
use crate::agent::Line;

/// Ответ сайта
const MAX_BODY: usize = 16 << 20;
/// Запросов в сеть за один вызов
const FETCHES: u32 = 100;
/// Из них одновременно
const AT_ONCE: usize = 8;
/// Строк журнала за один вызов
const LINES: usize = 50;
const LINE: usize = 2000;
/// Память плагина между вызовами
const STORE: i64 = 1 << 20;
/// Его же память об одном человеке
const OWN_STORE: i64 = 256 << 10;

/// Ответы сайтов, которые плагин разрешил запомнить: свои у каждого плагина и каждого аккаунта, до первой правки настроек.
#[derive(Default)]
pub struct Pages(Mutex<HashMap<String, Kept>>);
struct Kept {
    until: Instant,
    page: Arc<(Head, Vec<u8>)>,
}
impl Pages {
    const SIZE: usize = 16 << 20;
    const LONGEST: Duration = Duration::from_secs(24 * 3600);

    /// `None` — такой запрос не запоминают.
    fn key(f: &Fetch, body: &[u8]) -> Option<String> {
        let get = f.method.is_empty() || f.method.eq_ignore_ascii_case("GET");
        (get && f.cache? > 0 && f.form.is_none() && body.is_empty()).then(|| json!([f.url, f.headers, f.raw]).to_string())
    }
    fn get(&self, key: &str) -> Option<Arc<(Head, Vec<u8>)>> {
        let all = self.0.lock().unwrap_or_else(|e| e.into_inner());
        all.get(key).filter(|k| k.until > Instant::now()).map(|k| k.page.clone())
    }
    fn put(&self, key: String, time: Duration, page: Arc<(Head, Vec<u8>)>) {
        let now = Instant::now();
        let mut all = self.0.lock().unwrap_or_else(|e| e.into_inner());
        all.retain(|k, x| x.until > now && *k != key);
        let mut size = page.1.len() + all.values().map(|x| x.page.1.len()).sum::<usize>();
        while size > Self::SIZE {
            // Первым уходит то, что и так скоро устареет
            let Some(k) = all.iter().min_by_key(|(_, x)| x.until).map(|(k, _)| k.clone()) else { return };
            size -= all.remove(&k).map_or(0, |x| x.page.1.len());
        }
        all.insert(key, Kept { until: now + time.min(Self::LONGEST), page });
    }
}

/// Плагин, каким его видит вызов.
pub struct Who {
    pub id: Uuid,
    pub about: About,
    pub home: bool,
    /// Дорога через домашнего агента, если плагину её включили
    pub via: Option<Arc<Line>>,
    pub values: Map<String, Value>,
    pub secrets: HashMap<String, String>,
    pub ride: Ride,
}
impl Who {
    /// Убирает из текста секреты настроек, вход и cookie сайтов.
    pub fn hide(&self, text: &str) -> String {
        let mut secrets: Vec<String> = self.secrets.values().cloned().collect();
        // Короткие cookie — язык и тема
        secrets.extend(self.ride.signer.jar.values().into_iter().filter(|v| v.len() > 7));
        if let Some(c) = &*lock(&self.ride.signer.creds) {
            secrets.extend([&c.password, &c.token, &c.refresh].map(String::clone));
            // Имя своего аккаунта журналу плагина ни к чему: его читает администратор
            secrets.extend((self.ride.signer.person.is_some() && c.login.len() > 3).then(|| c.login.clone()));
        }
        hide(text, &secrets)
    }
    /// Браузер и ключ — такие, какие они сейчас: токен мог обновиться посреди вызова.
    pub fn pass(&self) -> Pass {
        account::pass(&self.about, lock(&self.ride.signer.creds).as_ref())
    }
    pub fn guard<'a>(&'a self, pass: &'a Pass) -> Guard<'a> {
        Guard {
            hosts: &self.about.hosts,
            home: self.home,
            jar: &self.ride.signer.jar,
            via: self.via.as_deref().map(|l| l as _),
            pass: Some(pass),
        }
    }
}

pub struct Desk {
    pub db: PgPool,
    pub who: Arc<Who>,
    pub net: Handle,
    pub deadline: Instant,
    pub stop: CancellationToken,
    pub fetches: u32,
    /// Идёт вход: только ему видны имя и пароль
    pub entering: bool,
    pub log: Vec<(Level, String)>,
}

impl Host for Desk {
    fn ask(&mut self, ask: Ask, tail: &[u8]) -> Result<(Value, Vec<u8>)> {
        let plain = |v: Value| Ok((v, vec![]));
        match ask {
            Ask::Fetch(f) => {
                self.count(1)?;
                let page = self.wait(self.fetch(f, tail))?;
                Ok((json!(page.0), page.1.clone()))
            }
            Ask::FetchAll { list } => self.fetch_all(list, tail),
            Ask::Titles { .. } | Ask::Title { .. } if !self.who.about.access.contains(&Access::Titles) => {
                fail("в описании плагина нет доступа к каталогу")
            }
            Ask::Titles { q } => plain(json!(self.net.block_on(titles::find(&self.db, &q)).map_err(lost)?)),
            Ask::Title { id } => match id.parse() {
                Ok(id) => plain(json!(self.net.block_on(titles::one(&self.db, id, None)).map_err(lost)?)),
                Err(_) => plain(Value::Null),
            },
            Ask::Select(s) => match std::str::from_utf8(tail) {
                Ok(text) if s.fields.len() <= 40 => plain(json!(select_here(&s, text)?)),
                Ok(_) => fail("слишком много полей"),
                Err(_) => fail("разбирать можно только текст в UTF-8"),
            },
            Ask::Setting { key } => plain(self.setting(&key)?),
            Ask::StoreGet { key, area } => plain(json!(self.stored(&key, area)?)),
            Ask::StoreSet { key, value, area } => self.store(&key, value, area).map(|()| (Value::Null, vec![])),
            Ask::Account => plain(json!(self.account())),
            Ask::Log { level, text } => {
                if self.log.len() < LINES {
                    let text: String = text.chars().filter(|c| !c.is_control() || *c == '\n').take(LINE).collect();
                    self.log.push((level, text));
                }
                plain(Value::Null)
            }
            Ask::Found { list } => {
                if let Some(tell) = &self.who.ride.eyes.found {
                    tell(list);
                }
                plain(Value::Null)
            }
            Ask::Now => plain(json!(chrono::Utc::now().timestamp_millis())),
        }
    }
}

impl Desk {
    fn left(&self) -> Duration {
        self.deadline.saturating_duration_since(Instant::now())
    }

    fn count(&mut self, n: usize) -> Result<()> {
        self.fetches = self.fetches.saturating_add(n as u32);
        if self.fetches > FETCHES {
            return fail(format!("не больше {FETCHES} запросов в сеть за один вызов, а их уже {}", self.fetches));
        }
        Ok(())
    }
    /// Ждёт сеть, пока есть время и пока ответ кому-то нужен.
    fn wait<T>(&self, work: impl Future<Output = Result<T>>) -> Result<T> {
        let work = async {
            tokio::select! {
                () = self.stop.cancelled() => fail("вызов отменён"),
                done = tokio::time::timeout(self.left(), work) => done.unwrap_or_else(|_| fail("сайт не успел ответить")),
            }
        };
        match &self.who.ride.eyes.trace {
            Some(t) => self.net.block_on(t.around(work)),
            None => self.net.block_on(work),
        }
    }

    async fn fetch(&self, f: Fetch, body: &[u8]) -> Result<Arc<(Head, Vec<u8>)>> {
        let key = Pages::key(&f, body);
        let pages = &self.who.ride.account.pages;
        if let Some(page) = key.as_ref().and_then(|k| pages.get(k)) {
            if let Some(t) = &self.who.ride.eyes.trace {
                let (status, bytes) = (Some(page.0.status), page.1.len());
                t.add(Visit { method: "GET".into(), url: f.url, status, bytes, cached: true, ..Visit::default() });
            }
            return Ok(page);
        }
        let (raw, time) = (f.raw, Duration::from_secs(f.cache.unwrap_or(0).into()));
        let pass = self.who.pass();
        let sent = self.who.guard(&pass).send(trip(f, body)?, MAX_BODY).await;
        let page = match sent.map_err(|e| Error::new(self.who.hide(&format!("{e:#}"))))? {
            // Сайт раздач часто отвечает переадресацией на magnet: это и есть ответ
            Answer::Magnet(url) => return Ok(Arc::new((Head { status: 302, url, headers: vec![] }, vec![]))),
            Answer::Page(p) => p,
        };
        // Cookie хранит сервер, поэтому и показывать их плагину незачем
        let shown = page.headers.iter().filter(|(k, _)| *k != "set-cookie");
        let headers = shown.map(|(k, v)| (k.to_string(), String::from_utf8_lossy(v.as_bytes()).into_owned())).collect();
        let head = Head { status: page.status, url: page.url.to_string(), headers };
        let good = (200..300).contains(&page.status);
        let page = Arc::new((head, if raw { page.body } else { page.text().into_bytes() }));
        if let Some(key) = key.filter(|_| good) {
            pages.put(key, time, page.clone());
        }
        Ok(page)
    }

    fn fetch_all(&mut self, list: Vec<(Fetch, u32)>, mut bodies: &[u8]) -> Result<(Value, Vec<u8>)> {
        self.count(list.len())?;
        let mut asked = Vec::with_capacity(list.len());
        for (f, len) in list {
            let (body, rest) = bodies.split_at_checked(len as usize).ok_or_else(|| Error::new("тела запросов короче обещанного"))?;
            asked.push(self.fetch(f, body));
            bodies = rest;
        }
        let done: Vec<_> = self.wait(async { Ok(stream::iter(asked).buffered(AT_ONCE).collect().await) })?;
        let mut tail = Vec::new();
        let parts: Vec<Part> = done
            .into_iter()
            .map(|done| match done {
                Ok(page) if tail.len() + page.1.len() <= MAX_BODY => {
                    tail.extend(&page.1);
                    Part::Ok { head: page.0.clone(), len: page.1.len() as u32 }
                }
                Ok(_) => Part::Err(Error::new("ответы вместе больше 16 МБ: запросите их по частям")),
                Err(e) => Part::Err(e),
            })
            .collect();
        Ok((json!(parts), tail))
    }

    fn setting(&self, key: &str) -> Result<Value> {
        let Some(s) = self.who.about.settings.iter().find(|s| s.key == key) else {
            return fail(format!("в описании плагина нет настройки «{key}»"));
        };
        let secret = || self.who.secrets.get(key).map(|s| json!(s));
        Ok(self.who.values.get(key).cloned().or_else(secret).or_else(|| s.default.clone()).unwrap_or_default())
    }

    fn account(&self) -> Account {
        let creds = lock(&self.who.ride.signer.creds).clone().unwrap_or_default();
        let (login, password) = if self.entering { (creds.login, creds.password) } else { Default::default() };
        let code = self.who.ride.code.clone().filter(|_| self.entering);
        Account { way: creds.way, login, password, code, own: self.who.ride.own() }
    }

    /// Чья это память: человек и то, уйдёт ли она вместе с его аккаунтом. `None` — общая.
    fn owner(&self, area: Area) -> Result<Option<(Uuid, bool)>> {
        let ride = &self.who.ride;
        match area {
            Area::Common => Ok(None),
            Area::Account => Ok(ride.account.person.map(|user| (user, true))),
            Area::Person => match ride.person {
                Some(user) => Ok(Some((user, false))),
                None => fail("вызов идёт не от имени человека: его памяти здесь нет"),
            },
        }
    }
    fn stored(&self, key: &str, area: Area) -> Result<Option<String>> {
        let get = match self.owner(area)? {
            None => sqlx::query_scalar("SELECT value FROM plugin_store WHERE plugin_id = $1 AND key = $2").bind(self.who.id).bind(key),
            Some((user, account)) => sqlx::query_scalar(
                "SELECT value FROM plugin_people_store WHERE plugin_id = $1 AND key = $2 AND user_id = $3 AND account = $4",
            )
            .bind(self.who.id)
            .bind(key)
            .bind(user)
            .bind(account),
        };
        self.net.block_on(get.fetch_optional(&self.db)).map_err(lost)
    }
    fn store(&self, key: &str, value: Option<String>, area: Area) -> Result<()> {
        if key.is_empty() || key.len() > 200 {
            return fail("ключ памяти — от 1 до 200 байт");
        }
        // Postgres такого в тексте не хранит
        if key.contains('\0') || value.as_ref().is_some_and(|v| v.contains('\0')) {
            return fail("в памяти хранится только текст");
        }
        let owner = self.owner(area)?;
        let (limit, id) = (if owner.is_some() { OWN_STORE } else { STORE }, self.who.id);
        let saved = async {
            let mut tx = self.db.begin().await?;
            // Замок на плагине или человеке: параллельные вызовы не должны вместе превысить предел
            let size: i64 = match owner {
                None => {
                    sqlx::query("SELECT 1 FROM plugins WHERE id = $1 FOR UPDATE").bind(id).fetch_one(&mut *tx).await?;
                    sqlx::query("DELETE FROM plugin_store WHERE plugin_id = $1 AND key = $2").bind(id).bind(key).execute(&mut *tx).await?;
                    if let Some(v) = &value {
                        let add = sqlx::query("INSERT INTO plugin_store (plugin_id, key, value) VALUES ($1, $2, $3)");
                        add.bind(id).bind(key).bind(v).execute(&mut *tx).await?;
                    }
                    let size =
                        "SELECT coalesce(sum(octet_length(key) + octet_length(value)), 0)::bigint FROM plugin_store WHERE plugin_id = $1";
                    sqlx::query_scalar(size).bind(id).fetch_one(&mut *tx).await?
                }
                Some((user, account)) => {
                    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1::text || $2::text, 0))")
                        .bind(id)
                        .bind(user)
                        .execute(&mut *tx)
                        .await?;
                    let del = "DELETE FROM plugin_people_store WHERE plugin_id = $1 AND user_id = $2 AND account = $3 AND key = $4";
                    sqlx::query(del).bind(id).bind(user).bind(account).bind(key).execute(&mut *tx).await?;
                    if let Some(v) = &value {
                        let add = "INSERT INTO plugin_people_store (plugin_id, user_id, account, key, value) VALUES ($1, $2, $3, $4, $5)";
                        sqlx::query(add).bind(id).bind(user).bind(account).bind(key).bind(v).execute(&mut *tx).await?;
                    }
                    let size = "SELECT coalesce(sum(octet_length(key) + octet_length(value)), 0)::bigint FROM plugin_people_store
                        WHERE plugin_id = $1 AND user_id = $2";
                    sqlx::query_scalar(size).bind(id).bind(user).fetch_one(&mut *tx).await?
                }
            };
            if size <= limit {
                tx.commit().await?;
            }
            sqlx::Result::Ok(size <= limit)
        };
        match self.net.block_on(saved) {
            Ok(true) => Ok(()),
            Ok(false) if owner.is_some() => fail("память о человеке переполнена: в ней помещается 256 КБ"),
            Ok(false) => fail("память плагина переполнена: в ней помещается 1 МБ"),
            Err(e) => Err(lost(e)),
        }
    }
}
fn lost(e: sqlx::Error) -> Error {
    tracing::error!(error = %e, "plugin store");
    Error::new("память плагина сейчас недоступна")
}

pub fn trip(f: Fetch, body: &[u8]) -> Result<Trip> {
    const METHODS: [Method; 6] = [Method::GET, Method::POST, Method::PUT, Method::PATCH, Method::DELETE, Method::HEAD];
    // Этими заголовками сервер распоряжается сам
    const OWN: [&str; 8] = ["host", "content-length", "transfer-encoding", "connection", "upgrade", "te", "trailer", "keep-alive"];
    let name = if f.method.is_empty() { "GET" } else { &f.method };
    let method =
        METHODS.into_iter().find(|m| m.as_str().eq_ignore_ascii_case(name)).ok_or_else(|| Error::new("неизвестный вид запроса"))?;
    let url = f.url.parse().map_err(|_| Error::new("неверный адрес запроса"))?;
    let mut headers = HeaderMap::new();
    for (k, v) in &f.headers {
        let k = k.to_lowercase();
        if OWN.contains(&k.as_str()) || k.starts_with("proxy-") {
            return fail(format!("заголовок {k} плагин задать не может"));
        }
        match (HeaderName::try_from(&k), HeaderValue::from_str(v)) {
            (Ok(k), Ok(v)) => headers.append(k, v),
            _ => return fail(format!("недопустимые символы в заголовке {k}")),
        };
    }
    let body = match &f.form {
        Some(fields) => {
            let label = f.charset.as_deref().unwrap_or("utf-8");
            let charset = encoding_rs::Encoding::for_label(label.as_bytes());
            headers.insert(CONTENT_TYPE, HeaderValue::from_static(FORM));
            Some(form(fields, charset.ok_or_else(|| Error::new(format!("неизвестная кодировка «{label}»")))?).into())
        }
        None => (!body.is_empty()).then(|| body.to_vec().into()),
    };
    Ok(Trip { method, url, headers, body })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_are_put_together() {
        let ask = Fetch {
            method: "post".into(),
            url: "https://a.example/".into(),
            form: Some(vec![("имя".into(), "а&б".into())]),
            charset: Some("windows-1251".into()),
            ..Fetch::default()
        };
        let t = trip(ask.clone(), b"").unwrap();
        assert_eq!((t.method, t.body.as_deref()), (Method::POST, Some(&b"%E8%EC%FF=%E0%26%E1"[..])));
        assert_eq!(t.headers[CONTENT_TYPE], FORM);
        let error = |f: Fetch| trip(f, b"").err().unwrap().text;
        assert!(error(Fetch { headers: vec![("Host".into(), "b.example".into())], ..ask.clone() }).contains("host"));
        assert!(error(Fetch { headers: vec![("X".into(), "a\nb".into())], ..ask.clone() }).contains("недопустимые"));
        assert!(error(Fetch { method: "CONNECT".into(), ..ask }).contains("вид запроса"));
    }

    #[test]
    fn answers_are_kept_within_bounds() {
        let ask = |url: &str| Fetch { url: url.into(), cache: Some(60), ..Fetch::default() };
        let page = |size: usize| Arc::new((Head::default(), vec![0; size]));
        let key = |url: &str| Pages::key(&ask(url), b"").unwrap();
        assert!(Pages::key(&Fetch { method: "POST".into(), ..ask("a") }, b"").is_none() && Pages::key(&ask("a"), b"x").is_none());
        assert!(Pages::key(&Fetch { cache: None, ..ask("a") }, b"").is_none());
        // Те же адреса с другими заголовками — другой ответ
        assert_ne!(key("a"), Pages::key(&Fetch { headers: vec![("accept-language".into(), "ru".into())], ..ask("a") }, b"").unwrap());
        let pages = Pages::default();
        pages.put(key("a"), Duration::from_secs(10), page(10 << 20));
        pages.put(key("b"), Duration::from_secs(20), page(5 << 20));
        assert!(pages.get(&key("a")).is_some() && pages.get(&key("b")).is_some());
        pages.put(key("c"), Duration::from_secs(20), page(5 << 20));
        assert!(pages.get(&key("a")).is_none() && pages.get(&key("b")).is_some() && pages.get(&key("c")).is_some());
        pages.put(key("d"), Duration::ZERO, page(1));
        assert!(pages.get(&key("d")).is_none());
        pages.put(key("e"), Duration::from_secs(1), page(Pages::SIZE + 1));
        assert!(pages.get(&key("e")).is_none());
    }

    #[test]
    fn secrets_are_hidden() {
        let secrets = HashMap::from([("key".to_string(), "п&роль".to_string())]);
        let creds = account::Creds { token: "маяк".into(), login: "saito".into(), ..Default::default() };
        let own = account::Account::bare(Some(Uuid::nil()), Some(creds));
        let who = Who {
            id: Uuid::nil(),
            about: About::default(),
            home: false,
            via: None,
            values: Map::new(),
            secrets,
            ride: Ride::alone(Arc::new(own)),
        };
        assert_eq!(who.hide("a=п&роль b=%D0%BF%26%D1%80%D0%BE%D0%BB%D1%8C c=п&amp;роль"), "a=••• b=••• c=•••");
        assert_eq!(who.hide("Bearer маяк, saito"), "Bearer •••, •••");
    }
}
