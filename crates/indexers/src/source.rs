//! Описание источника, подстановки в адрес и проверка до сохранения.

use std::{
    collections::BTreeMap,
    sync::{Arc, LazyLock},
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use encoding_rs::Encoding;
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_encode, utf8_percent_encode};
use regex::{Captures, Regex};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use serde::{Deserialize, Serialize};
use url::Url;

use crate::{Login, net::Carrier, parse};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Torznab,
    Rss,
    Json,
    Html,
}
impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Torznab => "torznab",
            Self::Rss => "rss",
            Self::Json => "json",
            Self::Html => "html",
        }
    }
}
impl TryFrom<String> for Kind {
    type Error = serde_json::Error;
    fn try_from(s: String) -> Result<Self, Self::Error> {
        serde_json::from_value(s.into())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FieldName {
    Title,
    Link,
    Details,
    Size,
    Seeders,
    Leechers,
    Published,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Field {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub select: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attr: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub regex: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub template: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Details {
    pub link: Field,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Categories {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub movie: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub series: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub anime: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Method {
    #[default]
    Get,
    Post,
}

/// Номер страницы встаёт на место `{page}`: `start`, `start + step`… — не больше `max` страниц.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Pages {
    pub max: u32,
    pub start: u32,
    pub step: u32,
}
impl Default for Pages {
    fn default() -> Self {
        Self { max: 1, start: 1, step: 1 }
    }
}

/// Условие на строку: нужное есть в ней, а с `not` — нет.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Filter {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub select: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attr: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub regex: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub not: bool,
}

/// Вход по форме.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Auth {
    /// Страница с формой
    pub url: String,
    /// Поля формы; `{username}` и `{password}` — из секретов источника. Скрытые поля сервер берёт со страницы сам
    pub fields: BTreeMap<String, String>,
    /// Селектор, который есть только у вошедшего
    #[serde(skip_serializing_if = "Option::is_none")]
    pub check: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Config {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rows: Option<String>,
    pub fields: BTreeMap<FieldName, Field>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<Details>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub headers: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub categories: Option<Categories>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub method: Option<Method>,
    /// Тело POST: поля формы или JSON с теми же подстановками, что и в адресе
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    /// Кодировка запроса, если сайт ждёт не UTF-8
    #[serde(skip_serializing_if = "Option::is_none")]
    pub charset: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pages: Option<Pages>,
    /// Пауза между запросами к сайту
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delay_ms: Option<u64>,
    /// Селектор, который есть только на странице входа
    #[serde(skip_serializing_if = "Option::is_none")]
    pub login: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub filter: Vec<Filter>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auth: Option<Auth>,
}

#[derive(Clone, Default)]
pub struct Source {
    pub kind: Kind,
    pub url: String,
    pub config: Config,
    pub api_key: Option<String>,
    pub cookie: Option<String>,
    /// Имя, пароль и сессия для `config.auth`
    pub login: Option<Arc<Login>>,
    /// Кто ходит на сайт вместо сервера
    pub via: Option<Arc<dyn Carrier>>,
}

#[derive(Clone, Debug, Default)]
pub struct Query<'a> {
    /// Варианты названия: ищется каждый
    pub words: &'a [String],
    /// movie, series или anime
    pub kind: Option<&'a str>,
    pub season: Option<i32>,
    pub episode: Option<i32>,
}
impl Query<'_> {
    /// Есть ли в названии слова хотя бы одного варианта.
    pub fn matches(&self, title: &str) -> bool {
        fn split(s: &str) -> Vec<String> {
            let s = s.to_lowercase().replace('ё', "е");
            s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_string).collect()
        }
        // Год, сезон и серию в лентах пишут по-разному: их проверит отбор
        let number = |w: &String| {
            let year = w.len() == 4 && (w.starts_with("19") || w.starts_with("20")) && w.bytes().all(|b| b.is_ascii_digit());
            let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
            year || w.strip_prefix('s').is_some_and(|w| digits(w) || w.split_once('e').is_some_and(|(s, e)| digits(s) && digits(e)))
        };
        let title = split(title);
        self.words.iter().any(|w| {
            let all = split(w);
            let named = all.iter().any(|w| !number(w));
            all.iter().filter(|w| !named || !number(w)).all(|w| title.contains(w))
        })
    }
}

const MAX_PAGES: u32 = 10;
const MAX_DELAY: u64 = 10_000;

const UNRESERVED: &AsciiSet = &NON_ALPHANUMERIC.remove(b'-').remove(b'.').remove(b'_').remove(b'~');
fn encode(s: &str) -> String {
    utf8_percent_encode(s, UNRESERVED).to_string()
}

static PLACEHOLDER: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"\{([A-Za-z]+)(?::0([1-9]))?\}").ok());

/// Скобки, кавычки и двоеточия в названии поисковые движки принимают за свой язык запросов.
fn plain(q: &str) -> String {
    let q = q.replace(|c: char| c.is_control() || r#":"()[]{}^~*?!\/|+"#.contains(c), " ");
    q.split_whitespace().map(|w| w.trim_start_matches('-')).filter(|w| w.contains(char::is_alphanumeric)).collect::<Vec<_>>().join(" ")
}

/// Один запрос к источнику.
#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    pub url: Url,
    /// Тело POST-запроса; `None` — обычный GET
    pub body: Option<String>,
}
impl Ask {
    pub fn is_json(body: &str) -> bool {
        body.trim_start().starts_with(['{', '['])
    }
}

impl Source {
    fn body(&self) -> Option<&str> {
        let post = self.kind != Kind::Torznab && self.config.method == Some(Method::Post);
        post.then(|| self.config.body.as_deref().unwrap_or_default())
    }
    /// Есть ли такая подстановка в адресе или теле.
    fn has(&self, part: &str) -> bool {
        self.url.contains(part) || self.body().is_some_and(|b| b.contains(part))
    }
    pub(crate) fn searches(&self) -> bool {
        self.kind == Kind::Torznab || self.has("{q}")
    }
    pub(crate) fn pages(&self) -> Pages {
        self.config.pages.clone().filter(|_| self.kind != Kind::Torznab).unwrap_or_default()
    }
    /// Torznab обычно стоит дома и сам бережёт сайты, а чужой сайт бережём мы.
    pub(crate) fn delay(&self) -> Duration {
        let usual = if self.kind == Kind::Torznab { 0 } else { 1000 };
        Duration::from_millis(self.config.delay_ms.unwrap_or(usual).min(MAX_DELAY))
    }

    /// Запросы за страницей `page`: по одному на каждое название.
    pub(crate) fn asks(&self, q: &Query, page: u32) -> Result<Vec<Ask>> {
        let mut asks = Vec::new();
        for words in q.words {
            // Обычный поиск словами умеют все, а поиск по номеру серии — нет
            let mut words = if self.kind == Kind::Torznab { words.trim().to_string() } else { plain(words) };
            if !self.has("{season") {
                match (q.season, q.episode) {
                    (Some(s), Some(e)) => words.push_str(&format!(" S{s:02}E{e:02}")),
                    (Some(s), None) => words.push_str(&format!(" S{s:02}")),
                    _ => {}
                }
            }
            let ask = if self.kind == Kind::Torznab {
                Ask { url: self.torznab(&words, q)?, body: None }
            } else {
                let url = Url::parse(&self.fill(&self.url, &words, q, page, false)?).context("неверный адрес источника")?;
                let body = self.body().map(|b| self.fill(b, &words, q, page, Ask::is_json(b))).transpose()?;
                Ask { url, body }
            };
            if !asks.contains(&ask) {
                asks.push(ask);
            }
        }
        Ok(asks)
    }

    fn torznab(&self, words: &str, q: &Query) -> Result<Url> {
        let mut url = Url::parse(&self.url).context("неверный адрес источника")?;
        let cat = match q.kind {
            Some("movie") => "2000",
            Some(_) => "5000",
            None => "2000,5000",
        };
        url.query_pairs_mut().extend_pairs([("t", "search"), ("q", words), ("cat", cat), ("limit", "100")]);
        if let Some(k) = &self.api_key {
            url.query_pairs_mut().append_pair("apikey", k);
        }
        Ok(url)
    }

    pub(crate) fn charset(&self) -> Result<&'static Encoding> {
        let Some(name) = self.config.charset.as_deref().map(str::trim).filter(|c| !c.is_empty()) else {
            return Ok(encoding_rs::UTF_8);
        };
        Encoding::for_label(name.as_bytes()).with_context(|| format!("неизвестная кодировка «{name}»"))
    }

    fn fill(&self, template: &str, words: &str, q: &Query, page: u32, json: bool) -> Result<String> {
        let number = |n: Option<i32>, c: &Captures| {
            let width = c.get(2).and_then(|w| w.as_str().parse().ok()).unwrap_or(0);
            n.map(|n| format!("{n:0width$}")).unwrap_or_default()
        };
        let categories = self.config.categories.as_ref().and_then(|c| match q.kind? {
            "movie" => c.movie.as_deref(),
            "anime" => c.anime.as_deref().or(c.series.as_deref()),
            _ => c.series.as_deref(),
        });
        let charset = self.charset()?;
        let text = |s: &str| {
            if json {
                let quoted = serde_json::Value::from(s).to_string();
                quoted[1..quoted.len() - 1].to_string()
            } else {
                percent_encode(&charset.encode(s).0, UNRESERVED).to_string()
            }
        };
        let mut unknown = None;
        let filled = PLACEHOLDER.as_ref().context("нет разбора подстановок")?.replace_all(template, |c: &Captures| match &c[1] {
            "q" => text(words),
            "season" => number(q.season, c),
            "episode" => number(q.episode, c),
            "page" if self.config.pages.is_some() => page.to_string(),
            // Кусок адреса от самого админа: в нём бывает и «&»
            "categories" => categories.unwrap_or_default().to_string(),
            "apiKey" => text(self.api_key.as_deref().unwrap_or_default()),
            _ => {
                unknown = Some(c[0].to_string());
                String::new()
            }
        });
        match unknown.as_deref() {
            Some("{page}") => bail!("для {{page}} укажите, сколько страниц читать"),
            Some(u) => bail!("неизвестная подстановка {u}"),
            None => Ok(filled.into_owned()),
        }
    }

    /// Проверяет описание, не обращаясь к сети.
    pub fn validate(&self) -> Result<()> {
        let rest = ["https://", "http://"].iter().find_map(|s| self.url.strip_prefix(s));
        let host = rest.context("адрес должен начинаться с http:// или https://")?.split(['/', '?', '#']).next().unwrap_or_default();
        ensure!(!host.contains('{'), "подстановки в имени сайта не работают");
        let asks = self.asks(&Query { words: &["a".into()], ..Query::default() }, 1)?;
        self.headers()?;
        if self.kind == Kind::Torznab {
            return Ok(());
        }
        let c = &self.config;
        if let Some(body) = asks.first().and_then(|a| a.body.as_deref()).filter(|b| Ask::is_json(b)) {
            serde_json::from_str::<serde_json::Value>(body).ok().context("тело запроса похоже на JSON, но записано с ошибкой")?;
        }
        ensure!(c.method == Some(Method::Post) || c.body.as_ref().is_none_or(|b| b.trim().is_empty()), "тело бывает только у запроса POST");
        if let Some(p) = &c.pages {
            ensure!((1..=MAX_PAGES).contains(&p.max), "страниц можно читать от 1 до {MAX_PAGES}");
            ensure!((1..=1000).contains(&p.step) && p.start <= 1000, "неверный номер первой страницы или шаг");
            ensure!(p.max == 1 || self.has("{page}"), "чтобы читать несколько страниц, поставьте {{page}} в адрес или тело запроса");
        }
        ensure!(c.delay_ms.is_none_or(|d| d <= MAX_DELAY), "пауза между запросами — не больше {} секунд", MAX_DELAY / 1000);
        if self.kind != Kind::Rss {
            let has = |n| c.fields.contains_key(&n);
            ensure!(has(FieldName::Title), "нужно правило для названия");
            ensure!(has(FieldName::Link) || has(FieldName::Details), "нужно правило для ссылки или страницы раздачи");
            ensure!(has(FieldName::Link) || c.details.is_some(), "укажите, где на странице раздачи лежит ссылка");
            ensure!(self.kind != Kind::Html || c.rows.as_ref().is_some_and(|r| !r.trim().is_empty()), "нужен селектор строки");
        }
        if let Some(a) = &c.auth {
            ensure!(matches!(self.kind, Kind::Html | Kind::Json), "вход по форме работает у источников html и json");
            let url = Url::parse(a.url.trim()).ok().filter(|u| matches!(u.scheme(), "http" | "https"));
            ensure!(url.is_some_and(|u| u.host().is_some()), "адрес страницы входа должен начинаться с http:// или https://");
            let has = |part: &str| a.fields.values().any(|v| v.contains(part));
            ensure!(has("{username}") && has("{password}"), "в полях формы входа нужны {{username}} и {{password}}");
        }
        parse::check(self)
    }

    /// Заголовки и cookie: уходят только на сайт самого источника.
    pub(crate) fn headers(&self) -> Result<HeaderMap> {
        let mut map = HeaderMap::new();
        for (name, value) in &self.config.headers {
            let n = HeaderName::from_bytes(name.trim().as_bytes()).with_context(|| format!("неверное имя заголовка «{name}»"))?;
            ensure!(n != reqwest::header::COOKIE, "cookie задаётся отдельным полем: так она не видна в настройках");
            map.insert(n, HeaderValue::from_str(value.trim()).ok().with_context(|| format!("недопустимые символы в заголовке «{name}»"))?);
        }
        if let Some(c) = &self.cookie {
            map.insert(reqwest::header::COOKIE, HeaderValue::from_str(c.trim()).ok().context("недопустимые символы в cookie")?);
        }
        Ok(map)
    }

    /// Убирает секреты из текста, который увидят люди.
    pub fn hide(&self, text: &str) -> String {
        let mut secrets: Vec<String> = [&self.cookie, &self.api_key].into_iter().flatten().cloned().collect();
        // Короткие значения cookie — язык и тема: их замена только испортила бы текст
        let long = |v: &str| v.len() > 7;
        secrets.extend(
            self.cookie.iter().flat_map(|c| c.split(';')).filter_map(|p| Some(p.split_once('=')?.1.trim().to_string())).filter(|v| long(v)),
        );
        if let Some(l) = &self.login {
            secrets.push(l.password.clone());
            secrets.extend([l.username.clone()].into_iter().filter(|u| u.len() > 2));
            secrets.extend(l.jar.values().into_iter().filter(|v| long(v)));
        }
        hide(text, &secrets)
    }
}

/// Заменяет секреты точками, как бы они ни были записаны: сами по себе, в адресе или в разметке.
pub fn hide(text: &str, secrets: &[String]) -> String {
    let markup = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
    let mut all: Vec<String> =
        secrets.iter().map(|s| s.trim()).filter(|s| !s.is_empty()).flat_map(|s| [s.to_string(), encode(s), markup(s)]).collect();
    // Сначала длинные: короткое значение разрезало бы целую cookie
    all.sort_by_key(|s| std::cmp::Reverse(s.len()));
    all.dedup();
    all.iter().fold(text.to_string(), |t, s| t.replace(s.as_str(), "•••"))
}

/// Поля формы в кодировке сайта.
pub fn form(fields: &[(String, String)], charset: &'static Encoding) -> String {
    let part = |s: &str| percent_encode(&charset.encode(s).0, UNRESERVED).to_string();
    fields.iter().map(|(k, v)| format!("{}={}", part(k), part(v))).collect::<Vec<_>>().join("&")
}
