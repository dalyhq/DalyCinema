//! Запросы к источнику: переадресации вручную, пределы и защита домашней сети.
//!
//! Сам шаг — в [`crate::net`]: его делает либо сервер, либо домашний агент. Всё остальное, что здесь, — только сервер.

use std::{
    sync::LazyLock,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail, ensure};
use bytes::Bytes;
use encoding_rs::Encoding;
use regex::bytes::Regex;
use reqwest::{
    Method,
    header::{self, HeaderMap, HeaderName, HeaderValue},
};
use url::Url;

use crate::{
    Jar, Source, hosts,
    login::SignedOut,
    net::{self, Carrier, Errand, Fault, Home, MAX_WAIT, Step, Tempo},
    source::Ask,
    trace,
};

const TIMEOUT: Duration = Duration::from_secs(40);
const RETRIES: u32 = 2;
/// Плагин ходит на чужой сайт: начинаем с трёх раз в секунду, а дальше темп подбирается сам
const PLUGIN_TEMPO: Tempo = Tempo { usual: Duration::from_millis(300), fastest: Duration::from_millis(150) };

/// Проверку «вы не робот» сервер не обходит: её проходит человек в своём браузере.
pub const HUMAN: &str = "сайт просит подтвердить, что вы человек: войдите в браузере и вставьте cookie";

pub enum Answer {
    Page(Page),
    Magnet(String),
}
impl Answer {
    pub fn page(self) -> Result<Page> {
        match self {
            Self::Page(p) => Ok(p),
            Self::Magnet(_) => bail!("вместо списка источник прислал одну раздачу"),
        }
    }
}

pub struct Page {
    pub status: u16,
    pub url: Url,
    pub body: Vec<u8>,
    pub headers: HeaderMap,
}
impl Page {
    fn head(&self, name: header::HeaderName) -> &[u8] {
        self.headers.get(name).map(HeaderValue::as_bytes).unwrap_or_default()
    }
    fn retry_after(&self) -> Option<Duration> {
        std::str::from_utf8(self.head(header::RETRY_AFTER)).ok()?.trim().parse().ok().map(Duration::from_secs)
    }

    /// Вместо ответа — проверка «вы не робот».
    pub fn asks_human(&self) -> bool {
        const MARKS: [&[u8]; 4] = [b"captcha", b"challenges.cloudflare.com", b"cf-chl-", b"ddos-guard"];
        let has = |mark: &[u8]| self.body[..self.body.len().min(256 << 10)].windows(mark.len()).any(|w| w.eq_ignore_ascii_case(mark));
        self.headers.get("cf-mitigated").is_some_and(|v| v == "challenge")
            || matches!(self.status, 401 | 403 | 429 | 503) && MARKS.into_iter().any(has)
    }

    pub fn check(&self) -> Result<()> {
        ensure!(!self.asks_human(), HUMAN);
        match self.status {
            200..=299 => Ok(()),
            s @ (401 | 403) => Err(SignedOut(format!("источник не пускает ({s}): проверьте cookie и ключ")).into()),
            404 => bail!("по этому адресу ничего нет (404)"),
            429 => bail!("источник просит подождать: слишком много запросов (429)"),
            s @ 500.. => bail!("источник сейчас не работает ({s})"),
            s => bail!("источник ответил {s}"),
        }
    }

    /// Кодировка: из заголовка, иначе из начала самой страницы (meta или объявление XML), иначе UTF-8.
    pub fn encoding(&self) -> &'static Encoding {
        static RE: LazyLock<Option<Regex>> =
            LazyLock::new(|| Regex::new(r#"(?i)(?:charset|<\?xml[^>]*encoding)\s*=\s*["']?\s*([\w-]+)"#).ok());
        let find = |b: &[u8]| Encoding::for_label(RE.as_ref()?.captures(b)?.get(1)?.as_bytes());
        let markup = self.body.trim_ascii_start().starts_with(b"<");
        find(self.head(header::CONTENT_TYPE))
            .or_else(|| if markup { find(&self.body[..self.body.len().min(4096)]) } else { None })
            .unwrap_or(encoding_rs::UTF_8)
    }
    pub fn text(&self) -> String {
        self.encoding().decode(&self.body).0.into_owned()
    }
}

/// Тот же сайт. Другой порт — уже другая служба, а с https на http секреты ушли бы открытым текстом.
pub(crate) fn same_site(own: &Url, url: &Url) -> bool {
    let upgraded = own.scheme() == "http" && own.port().is_none() && url.scheme() == "https" && url.port().is_none();
    own.host() == url.host() && ((own.scheme() == url.scheme() && own.port_or_known_default() == url.port_or_known_default()) || upgraded)
}

/// Чьими правами открывается адрес.
#[derive(Clone, Copy)]
pub enum Access<'a> {
    /// Источник: его секреты уходят на его же сайт
    Source(&'a Source),
    /// Он же, когда входит: без шифрования пароль уходит только внутри дома
    Login(&'a Source),
    /// Ссылка от человека; `home` — пускать ли в домашнюю сеть
    Link {
        home: bool,
    },
    /// Файл плагина или каталог: только https, а с `home` — и http из домашней сети
    File {
        home: bool,
    },
    Plugin(Guard<'a>),
}
/// Что можно плагину: только адреса из его описания, и у него свои cookie.
#[derive(Clone, Copy)]
pub struct Guard<'a> {
    pub hosts: &'a [String],
    pub home: bool,
    pub jar: &'a Jar,
    /// Кто ходит вместо сервера
    pub via: Option<&'a dyn Carrier>,
    pub pass: Option<&'a Pass>,
}
/// Чем человек представился сайту: браузер, под которым он входил, и ключ. Ни того, ни другого плагин не видит.
#[derive(Clone, Debug, Default)]
pub struct Pass {
    pub agent: Option<HeaderValue>,
    pub key: Option<Key>,
}
#[derive(Clone, Debug)]
pub struct Key {
    /// Только на эти адреса
    pub hosts: Vec<String>,
    pub place: Place,
}
#[derive(Clone, Debug)]
pub enum Place {
    Header(HeaderName, HeaderValue),
    /// Имя и значение в адресе
    Query(String, String),
}
impl Guard<'_> {
    /// Ключ уходит туда, куда объявлен, и не дальше сайта, с которого начали. Без шифрования — только внутри дома.
    fn key(&self, own: Option<&Url>, url: &Url) -> Option<&Place> {
        let key = self.pass?.key.as_ref()?;
        let safe = self.home || url.scheme() == "https";
        (safe && hosts::allowed(&key.hosts, url) && own.is_some_and(|own| same_site(own, url))).then_some(&key.place)
    }
}
impl<'a> Access<'a> {
    fn source(&self) -> Option<&'a Source> {
        match self {
            Self::Source(s) | Self::Login(s) => Some(s),
            _ => None,
        }
    }
    fn via(&self) -> Option<&'a dyn Carrier> {
        match self {
            Self::Plugin(g) => g.via,
            _ => self.source()?.via.as_deref(),
        }
    }
    fn jar(&self) -> Option<&'a Jar> {
        match self {
            Self::Source(s) | Self::Login(s) => s.session().map(|l| &l.jar),
            Self::Plugin(g) => Some(g.jar),
            _ => None,
        }
    }
    /// Проверяется каждый шаг переадресации, а не только первый адрес.
    fn check(&self, url: &Url) -> Result<()> {
        ensure!(matches!(url.scheme(), "http" | "https"), "неизвестная схема адреса");
        match self {
            Self::File { home } => ensure!(*home || url.scheme() == "https", "нужен адрес https"),
            Self::Plugin(g) => {
                let to = url.host_str().unwrap_or_default();
                ensure!(url.username().is_empty() && url.password().is_none(), "имя и пароль в адресе не поддерживаются");
                ensure!(hosts::allowed(g.hosts, url), "плагину нельзя обращаться к {to}: этого адреса нет в его описании");
            }
            _ => {}
        }
        Ok(())
    }

    /// Поручение тому, кто ходит вместо сервера: список адресов и то, можно ли ему к себе домой.
    fn errand(&self, own: Option<&Url>, step: Step, max: usize, left: Duration) -> Result<Errand> {
        let to = &step.url;
        let home = match (self, own) {
            (Self::Login(_), _) if to.scheme() == "http" => Home::Only,
            (Self::Plugin(g), _) => {
                if g.home {
                    Home::Yes
                } else {
                    Home::No
                }
            }
            // Адрес источника вписал администратор: он и есть разрешение. Остальные — только рядом с ним
            (_, Some(own)) if own.host() == to.host() => Home::Yes,
            (_, Some(own)) => Home::Like(own.host_str().unwrap_or_default().into()),
            _ => Home::No,
        };
        // Записанный прямо домашний адрес виден и отсюда
        ensure!(home != Home::No || net::plainly_home(to) != Some(true), Fault::Closed { zone: net::Zone::Home });
        let hosts = match self {
            Self::Plugin(g) => g.hosts.to_vec(),
            _ => vec![net::site(to)],
        };
        Ok(Errand { step, hosts, home, max, left })
    }
}

/// Запрос целиком.
#[derive(Clone)]
pub struct Trip {
    pub method: Method,
    pub url: Url,
    /// Уходят только на сайт, с которого начали
    pub headers: HeaderMap,
    pub body: Option<Bytes>,
}
impl From<Ask> for Trip {
    fn from(Ask { url, body }: Ask) -> Self {
        let mut headers = HeaderMap::new();
        if let Some(b) = &body {
            let kind = if Ask::is_json(b) { "application/json" } else { FORM };
            headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(kind));
        }
        let method = if body.is_some() { Method::POST } else { Method::GET };
        Self { method, url, headers, body: body.map(Into::into) }
    }
}
pub const FORM: &str = "application/x-www-form-urlencoded";

pub async fn get(access: Access<'_>, url: Url, max: usize) -> Result<Answer> {
    send(access, Ask { url, body: None }, max).await
}

/// Запрос с паузой между обращениями к сайту и повтором, если он просит подождать.
pub async fn send(access: Access<'_>, trip: impl Into<Trip>, max: usize) -> Result<Answer> {
    let trip = trip.into();
    let tempo = match access {
        // Паузу источника задал администратор: быстрее неё не ходим
        Access::Source(s) | Access::Login(s) => Some(Tempo { usual: s.delay(), fastest: s.delay() }),
        Access::Plugin(_) => Some(PLUGIN_TEMPO),
        Access::Link { .. } | Access::File { .. } => None,
    };
    // До очереди: чужой адрес не должен задерживать обращения к своему
    access.check(&trip.url)?;
    let lane = access.via().map_or("", Carrier::lane);
    let mut tries = 0;
    loop {
        let asked = Instant::now();
        net::queue(lane, &trip.url, tempo.map_or(Duration::ZERO, |t| net::pace(lane, &trip.url, t))).await?;
        let sent = Instant::now();
        let done = tokio::time::timeout(TIMEOUT, follow(access, trip.clone(), max)).await;
        let answer = done.context("источник не ответил за 40 секунд").and_then(|a| a);
        if let Some(t) = trace::now() {
            t.add(visit(&trip, &answer, sent - asked, sent.elapsed()));
        }
        // Не дождались — сайту, возможно, тяжело. Иная ошибка о его терпении не говорит
        let tired = match &answer {
            Ok(Answer::Page(p)) => matches!(p.status, 429 | 503).then_some(true).or((p.status < 400).then_some(false)),
            Ok(Answer::Magnet(_)) => Some(false),
            Err(_) => (sent.elapsed() >= TIMEOUT - SLACK).then_some(true),
        };
        if let (Some(tempo), Some(tired)) = (tempo, tired) {
            net::learn(lane, &trip.url, tempo, tired);
        }
        let answer = answer?;
        let Answer::Page(page) = &answer else { return Ok(answer) };
        let wait = page.retry_after().unwrap_or(Duration::from_secs(2 << tries));
        if !matches!(page.status, 429 | 503) || page.asks_human() || tries == RETRIES || wait > MAX_WAIT {
            return Ok(answer);
        }
        net::hold(lane, &trip.url, wait);
        tries += 1;
    }
}

/// Строка записи об обращении.
fn visit(trip: &Trip, answer: &Result<Answer>, wait: Duration, took: Duration) -> trace::Step {
    let (status, error, bytes) = match answer {
        Ok(Answer::Page(p)) => (Some(p.status), p.asks_human().then(|| HUMAN.to_string()), p.body.len()),
        Ok(Answer::Magnet(_)) => (Some(302), None, 0),
        Err(e) => (None, Some(format!("{e:#}")), 0),
    };
    let (method, url) = (trip.method.to_string(), trip.url.to_string());
    trace::Step { method, url, status, error, wait_ms: trace::ms(wait), took_ms: trace::ms(took), bytes, cached: false }
}

/// Разница во времени с тем, кто ходит вместо сервера, не должна превращать его ответ «не успел» в наш
const SLACK: Duration = Duration::from_secs(1);

async fn follow(access: Access<'_>, Trip { mut method, mut url, mut headers, mut body }: Trip, max: usize) -> Result<Answer> {
    let deadline = Instant::now() + TIMEOUT - SLACK;
    let (own, mut home) = match access {
        Access::Source(s) | Access::Login(s) => (Some(Url::parse(&s.url).context("неверный адрес источника")?), None),
        Access::Plugin(Guard { home, .. }) => (Some(url.clone()), Some(home)),
        Access::Link { home } | Access::File { home } => (None, Some(home)),
    };
    let jar = access.jar();
    for _ in 0..6 {
        access.check(&url)?;
        let mut all = headers.clone();
        if let (Some(source), Some(own)) = (access.source(), &own)
            && same_site(own, &url)
        {
            all.extend(source.headers()?);
        }
        if let Some(cookies) = jar.and_then(|j| j.header(&url)) {
            all.entry(header::COOKIE).or_insert(cookies);
        }
        let mut to = url.clone();
        if let Access::Plugin(g) = &access {
            all.extend(g.pass.and_then(|p| p.agent.clone()).map(|a| (header::USER_AGENT, a)));
            match g.key(own.as_ref(), &url) {
                Some(Place::Header(name, value)) => drop(all.insert(name, value.clone())),
                // В адрес, который увидит плагин, ключ не попадает
                Some(Place::Query(name, value)) => drop(to.query_pairs_mut().append_pair(name, value)),
                None => {}
            }
        }
        let step = Step { method: method.clone(), url: to, headers: all, body: body.clone() };
        let res = match access.via() {
            Some(via) => via.carry(access.errand(own.as_ref(), step, max, deadline.saturating_duration_since(Instant::now()))?).await?,
            None => {
                let inner = match (&own, home) {
                    (_, Some(h)) => h,
                    (Some(own), None) if own.host() == url.host() => true,
                    (Some(own), None) => *home.insert(net::at_home(own).await),
                    (None, None) => false,
                };
                net::open(&net::client(&url, inner)?, step, max).await?.whole().await?
            }
        };
        if let Some(jar) = jar {
            jar.keep(&url, &res.headers);
        }
        if let (300..400, Some(to)) = (res.status, res.headers.get(header::LOCATION)) {
            let to = String::from_utf8_lossy(to.as_bytes()).into_owned();
            if to.starts_with("magnet:") {
                return Ok(Answer::Magnet(to));
            }
            let next = url.join(&to).context("источник прислал неверную переадресацию")?;
            let stays = own.as_ref().is_some_and(|own| same_site(own, &next));
            // Как в браузере: после формы открывается страница. В теле бывает ключ — на чужой сайт оно не уходит
            if body.is_some() && (!stays || !matches!(res.status, 307 | 308)) {
                (method, body) = (Method::GET, None);
                headers.remove(header::CONTENT_TYPE);
            }
            if !stays {
                headers.clear();
            }
            url = next;
            continue;
        }
        return Ok(Answer::Page(Page { status: res.status, url, body: res.body, headers: res.headers }));
    }
    bail!("источник переадресует по кругу")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn home_links_need_permission() {
        for url in ["http://127.0.0.1:1/x", "http://localhost:1/x", "http://[::1]:1/x", "http://2130706433:1/x"] {
            let Err(e) = get(Access::Link { home: false }, url.parse().unwrap(), 10).await else { panic!("{url}") };
            assert!(!format!("{e:#}").contains("refused"), "{url}: до соединения дойти не должно: {e:#}");
        }
    }

    #[test]
    fn secrets_stay_on_their_site() {
        let same = |a: &str, b: &str| same_site(&a.parse().unwrap(), &b.parse().unwrap());
        assert!(same("https://a.example/s", "https://a.example/dl") && same("http://a.example/", "https://a.example/"));
        for other in ["https://b.example/", "http://a.example/", "https://a.example:8443/", "https://a.example.evil.example/"] {
            assert!(!same("https://a.example/", other), "{other}");
        }
    }

    #[test]
    fn a_key_goes_only_where_it_is_meant_to() {
        let (jar, hosts) = (Jar::default(), ["*.films.example".to_string(), "cdn.example".to_string()]);
        let place = Place::Query("apikey".into(), "тайна".into());
        let pass = Pass { key: Some(Key { hosts: vec!["api.films.example".into(), "cdn.example".into()], place }), agent: None };
        let sent = |home: bool, from: &str, to: &str| {
            let guard = Guard { hosts: &hosts, home, jar: &jar, via: None, pass: Some(&pass) };
            guard.key(Some(&from.parse().unwrap()), &to.parse().unwrap()).is_some()
        };
        let api = "https://api.films.example/";
        assert!(sent(false, api, "https://api.films.example/x"));
        // Соседний адрес сайта, переадресация на другой — пусть и объявленный — и открытый текст
        assert!(!sent(false, "https://www.films.example/", "https://www.films.example/") && !sent(false, api, "https://cdn.example/x"));
        assert!(!sent(false, "http://api.films.example/", "http://api.films.example/"));
        assert!(sent(true, "http://api.films.example/", "http://api.films.example/"));
    }

    #[test]
    fn robots_checks_are_not_a_login_page() {
        let page = |status, header: &'static str, body: &str| {
            let mut headers = HeaderMap::new();
            if !header.is_empty() {
                headers.insert("cf-mitigated", HeaderValue::from_static(header));
            }
            Page { status, url: "https://a.example".parse().unwrap(), body: body.into(), headers }
        };
        assert!(page(403, "", "<div class='g-reCAPTCHA'>").asks_human() && page(200, "challenge", "").asks_human());
        // На обычной странице капча бывает у формы отзыва
        assert!(!page(200, "", "<div class='g-recaptcha'>").asks_human() && !page(403, "", "нет доступа").asks_human());
        assert_eq!(page(503, "", "ddos-guard").check().unwrap_err().to_string(), HUMAN);
        assert!(page(401, "", "").check().unwrap_err().is::<SignedOut>());
    }

    #[test]
    fn encodings() {
        let page = |content_type: &str, body: &[u8]| {
            let url = "http://a.example".parse().unwrap();
            let headers = HeaderMap::from_iter([(header::CONTENT_TYPE, content_type.parse().unwrap())]);
            Page { status: 200, url, body: body.into(), headers }.text()
        };
        let word = b"\xd4\xe8\xeb\xfc\xec"; // «Фильм» в windows-1251
        assert_eq!(page("text/html; charset=windows-1251", word), "Фильм");
        assert!(page("text/html", &[b"<meta charset=\"windows-1251\">", &word[..]].concat()).ends_with("Фильм"));
        assert!(page("text/xml", &[b"<?xml version=\"1.0\" encoding=\"windows-1251\"?>", &word[..]].concat()).ends_with("Фильм"));
        assert_eq!(page("application/json", "Фильм".as_bytes()), "Фильм");
    }
}
