//! Разбор ответа: rss, json и html приводятся к одному виду.

use std::collections::BTreeMap;

use anyhow::{Context, Result, bail, ensure};
use percent_encoding::{AsciiSet, CONTROLS, utf8_percent_encode};
use regex::{Regex, RegexBuilder};
use roxmltree::Node;
use scraper::{ElementRef, Html, Selector};
use serde_json::Value;
use url::Url;

use crate::{Config, Field, FieldName, Filter, Item, Kind, Source, http::Page, login::SignedOut, values};

const MAX_ROWS: usize = 500;

#[derive(Debug, Default)]
pub struct Found {
    /// Сколько строк в ответе, вместе с непонятыми
    pub rows: usize,
    pub items: Vec<Item>,
}
impl Found {
    pub fn useful(self) -> Result<Vec<Item>> {
        ensure!(self.rows == 0 || !self.items.is_empty(), "строк нашлось {}, но ни в одной нет названия и ссылки", self.rows);
        Ok(self.items)
    }
}

struct Rule {
    select: Option<String>,
    css: Option<Selector>,
    attr: Option<String>,
    regex: Option<Regex>,
    template: Option<String>,
}

pub(crate) fn css(s: &str) -> Result<Selector> {
    Selector::parse(s).ok().with_context(|| format!("непонятный селектор «{s}»"))
}
impl Rule {
    fn new(f: &Field, kind: Kind) -> Result<Self> {
        // Пустое поле формы — то же, что его отсутствие
        let some = |s: &Option<String>| s.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
        let select = some(&f.select);
        let regex = some(&f.regex)
            .map(|r| {
                RegexBuilder::new(&r)
                    .size_limit(1 << 20)
                    .dfa_size_limit(1 << 20)
                    .build()
                    .ok()
                    .with_context(|| format!("непонятное или слишком сложное выражение «{r}»"))
            })
            .transpose()?;
        let rule = Self {
            css: select.as_deref().filter(|_| kind == Kind::Html).map(css).transpose()?,
            select,
            attr: some(&f.attr),
            regex,
            template: some(&f.template),
        };
        if kind == Kind::Json {
            ensure!(rule.select.is_some() || rule.template.is_some(), "у правила нужен путь или шаблон");
        }
        Ok(rule)
    }

    /// Первое значение, которое прошло и выражение, и шаблон.
    fn apply(&self, values: Vec<String>, row: Option<&Value>, link: bool) -> Option<String> {
        if values.is_empty() && self.select.is_none() {
            return fill(self.template.as_deref()?, None, row, link);
        }
        values.into_iter().find_map(|v| {
            let v = match &self.regex {
                Some(r) => r.captures(&v).and_then(|c| c.get(1).or_else(|| c.get(0)))?.as_str(),
                None => &v,
            };
            let v = v.trim();
            if v.is_empty() {
                return None;
            }
            match &self.template {
                Some(t) => fill(t, Some(v), row, link),
                None => Some(v.to_string()),
            }
        })
    }
}

/// `{value}` и имена полей json. Не хватает хоть одного — значения нет.
fn fill(template: &str, value: Option<&str>, row: Option<&Value>, link: bool) -> Option<String> {
    const PART: &AsciiSet = &CONTROLS.add(b' ').add(b'"').add(b'#').add(b'%').add(b'&').add(b'+').add(b'<').add(b'>').add(b'?');
    let (mut out, mut rest) = (String::new(), template);
    while let Some((before, name, after)) = rest.split_once('{').and_then(|(b, t)| t.split_once('}').map(|(n, a)| (b, n, a))) {
        out.push_str(before);
        if name == "value" {
            out.push_str(value?);
        } else {
            let v = scalar(at(row?, name)?)?;
            // Поле внутри ссылки — её кусок, а с начала — сама ссылка: портить её кодированием нельзя
            if link && !out.is_empty() { out.extend(utf8_percent_encode(&v, PART)) } else { out.push_str(&v) }
        }
        rest = after;
    }
    Some(out + rest)
}

fn at<'a>(v: &'a Value, path: &str) -> Option<&'a Value> {
    path.split('.').filter(|p| !p.is_empty()).try_fold(v, |v, p| match v {
        Value::Array(a) => a.get(p.parse::<usize>().ok()?),
        v => v.get(p),
    })
}
fn scalar(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.trim().to_string()).filter(|s| !s.is_empty()),
        Value::Number(n) => Some(n.to_string()),
        Value::Array(a) => scalar(a.first()?),
        _ => None,
    }
}

struct Rules {
    fields: BTreeMap<FieldName, Rule>,
    /// Ссылку можно найти на странице раздачи
    details: bool,
    /// Условия на строку; второе значение — «не»
    filter: Vec<(Rule, bool)>,
}
impl Rules {
    fn new(config: &Config, kind: Kind) -> Result<Self> {
        let fields = config
            .fields
            .iter()
            .map(|(name, f)| Ok((*name, Rule::new(f, kind).with_context(|| format!("поле {}", label(*name)))?)))
            .collect::<Result<_>>()?;
        let filter = config
            .filter
            .iter()
            .map(|Filter { select, attr, regex, not }| {
                let field = Field { select: select.clone(), attr: attr.clone(), regex: regex.clone(), template: None };
                Ok((Rule::new(&field, kind).context("условие на строку")?, *not))
            })
            .collect::<Result<_>>()?;
        Ok(Self { fields, details: config.details.is_some(), filter })
    }

    /// Подходит ли строка под все условия. `raw` — значения по правилу; пустая строка — нужное есть, но без текста.
    fn keeps(&self, raw: impl Fn(&Rule) -> Vec<String>) -> bool {
        self.filter.iter().all(|(rule, not)| {
            let has = raw(rule).iter().any(|v| rule.regex.as_ref().is_none_or(|r| r.is_match(v)));
            has != *not
        })
    }

    fn item(&self, base: &Url, row: Option<&Value>, raw: impl Fn(FieldName, Option<&Rule>) -> Vec<String>) -> Option<Item> {
        let text = |name| {
            let rule = self.fields.get(&name);
            let values = raw(name, rule);
            match rule {
                Some(r) => r.apply(values, row, matches!(name, FieldName::Link | FieldName::Details)),
                None => values.into_iter().next(),
            }
        };
        let item = Item {
            title: text(FieldName::Title)?,
            link: text(FieldName::Link).and_then(|l| absolute(base, &l)),
            details: text(FieldName::Details).and_then(|l| absolute(base, &l)),
            size_bytes: text(FieldName::Size).and_then(|s| values::size(&s)).unwrap_or(0),
            seeders: text(FieldName::Seeders).and_then(|s| values::count(&s)),
            leechers: text(FieldName::Leechers).and_then(|s| values::count(&s)),
            published_at: text(FieldName::Published).and_then(|s| values::date(&s)),
        };
        (item.link.is_some() || (self.details && item.details.is_some())).then_some(item)
    }
}

fn label(name: FieldName) -> &'static str {
    match name {
        FieldName::Title => "«название»",
        FieldName::Link => "«ссылка»",
        FieldName::Details => "«страница раздачи»",
        FieldName::Size => "«размер»",
        FieldName::Seeders => "«раздают»",
        FieldName::Leechers => "«качают»",
        FieldName::Published => "«дата»",
    }
}

fn absolute(base: &Url, link: &str) -> Option<String> {
    let link = link.trim().replace("&amp;", "&");
    if link.get(..7).is_some_and(|s| s.eq_ignore_ascii_case("magnet:")) {
        return Some(format!("magnet:{}", &link[7..]));
    }
    base.join(&link).ok().filter(|u| matches!(u.scheme(), "http" | "https")).map(String::from)
}

pub fn check(source: &Source) -> Result<()> {
    Rules::new(&source.config, source.kind)?;
    if source.kind == Kind::Html {
        css(source.config.rows.as_deref().unwrap_or_default())?;
    }
    if let Some(l) = login(&source.config) {
        ensure!(source.kind == Kind::Html || source.config.auth.is_some(), "признак страницы входа работает только у источников html");
        css(l).context("признак страницы входа")?;
    }
    if let Some(c) = source.config.auth.as_ref().and_then(|a| a.check.as_deref()).filter(|c| !c.trim().is_empty()) {
        css(c).context("признак вошедшего")?;
    }
    if let Some(d) = &source.config.details {
        // Страница раздачи у json бывает и страницей, и json: селектор проверится при открытии
        let kind = if source.kind == Kind::Json { Kind::Rss } else { Kind::Html };
        Rule::new(&d.link, kind).context("ссылка на странице раздачи")?;
    }
    Ok(())
}

/// Большие страницы разбираются долго: не держим этим остальные запросы.
pub(crate) async fn aside<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(f).await.context("не получилось разобрать ответ")?
}

fn login(config: &Config) -> Option<&str> {
    config.login.as_deref().map(str::trim).filter(|l| !l.is_empty())
}

/// Страница ли это входа.
fn asks_login(config: &Config, sign: Option<&str>, text: &str) -> Result<bool> {
    let Some(sign) = login(config).or(sign) else { return Ok(false) };
    Ok(text.trim_start().starts_with('<') && Html::parse_document(text).select(&css(sign)?).next().is_some())
}
const PASSWORD: &str = "input[type=password]";

pub async fn page(source: &Source, page: Page) -> Result<Found> {
    let (kind, config, cookie) = (source.kind, source.config.clone(), source.cookie.is_some());
    let session = source.session().is_some();
    aside(move || {
        let text = page.text();
        let found = match kind {
            Kind::Torznab | Kind::Rss => rss(&config, kind, &text, &page.url),
            Kind::Json => json(&config, &text, &page.url),
            Kind::Html => html(&config, &text, &page.url),
        };
        // Форма входа бывает и в шапке у гостя, поэтому сама по себе она ошибка, только если cookie задана
        let empty = !found.as_ref().is_ok_and(|f| f.rows > 0);
        if asks_login(&config, ((cookie || session) && empty).then_some(PASSWORD), &text)? {
            let what = match (session, cookie) {
                (true, _) => "проверьте имя и пароль",
                (_, true) => "обновите cookie",
                _ => "добавьте cookie своего входа",
            };
            return Err(SignedOut(format!("источник показал страницу входа вместо выдачи: {what}")).into());
        }
        found
    })
    .await
}

fn rss(config: &Config, kind: Kind, text: &str, base: &Url) -> Result<Found> {
    let rules = Rules::new(config, kind)?;
    let doc = roxmltree::Document::parse(text.trim_start()).ok().context("источник ответил не XML")?;
    // Ошибки Torznab приходят с кодом 200: <error code="100" description="…"/>
    let root = doc.root_element();
    ensure!(!root.has_tag_name("error"), "{}", root.attribute("description").unwrap_or("ошибка источника"));
    let mut found = Found::default();
    for n in doc.descendants().filter(|n| n.tag_name().name() == "item") {
        let raw = |r: &Rule| match r.select.as_deref() {
            Some(tag) => tags(n, tag).filter_map(|t| content(t, r.attr.as_deref()).or(r.attr.is_none().then(String::new))).collect(),
            None => tags(n, "title").filter_map(|t| content(t, None)).collect(),
        };
        if !rules.keeps(raw) {
            continue;
        }
        found.rows += 1;
        if found.items.len() < MAX_ROWS {
            found.items.extend(rules.item(base, None, |name, rule| match rule.and_then(|r| Some((r, r.select.as_deref()?))) {
                Some((r, tag)) => tags(n, tag).filter_map(|t| content(t, r.attr.as_deref())).collect(),
                None => usual(n, name, rules.details).into_iter().collect(),
            }));
        }
    }
    Ok(found)
}
fn tags<'a, 'd>(n: Node<'a, 'd>, tag: &str) -> impl Iterator<Item = Node<'a, 'd>> {
    // Приставку пространства имён (torrent:seeds) в каждой ленте пишут свою
    let tag = tag.rsplit(':').next().unwrap_or(tag).to_string();
    n.descendants().skip(1).filter(move |c| c.tag_name().name().eq_ignore_ascii_case(&tag))
}
fn content(n: Node, attr: Option<&str>) -> Option<String> {
    let s = attr.map_or_else(|| n.text(), |a| n.attribute(a))?.trim();
    (!s.is_empty()).then(|| s.to_string())
}
/// Где это поле лежит в обычной ленте и в Torznab.
fn usual(n: Node, name: FieldName, by_details: bool) -> Option<String> {
    let text = |tag| tags(n, tag).find_map(|t| content(t, None));
    let enclosure = |attr| tags(n, "enclosure").find_map(|t| content(t, Some(attr)));
    let attr = |name: &str| {
        tags(n, "attr").find(|t| t.attribute("name").is_some_and(|a| a.eq_ignore_ascii_case(name))).and_then(|t| content(t, Some("value")))
    };
    let seeders = || attr("seeders").or_else(|| text("seeders")).or_else(|| text("seeds"));
    match name {
        FieldName::Title => text("title"),
        FieldName::Link => attr("magneturl")
            .or_else(|| text("magneturi"))
            .or_else(|| enclosure("url"))
            .or_else(|| if by_details { None } else { text("link") }),
        FieldName::Details => text(if by_details { "link" } else { "comments" }),
        FieldName::Size => text("size").or_else(|| attr("size")).or_else(|| text("contentlength")).or_else(|| enclosure("length")),
        FieldName::Seeders => seeders(),
        // peers — все участники вместе с раздающими
        FieldName::Leechers => attr("leechers").or_else(|| text("leechers")).or_else(|| {
            let (all, seeders) = (attr("peers")?.parse::<i64>().ok()?, seeders()?.parse::<i64>().ok()?);
            Some((all - seeders).max(0).to_string())
        }),
        FieldName::Published => text("pubdate"),
    }
}

fn json(config: &Config, text: &str, base: &Url) -> Result<Found> {
    let rules = Rules::new(config, Kind::Json)?;
    let doc: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok().context("источник ответил не JSON")?;
    let path = config.rows.as_deref().unwrap_or_default();
    let rows = match at(&doc, path) {
        Some(Value::Array(a)) => a.as_slice(),
        Some(Value::Null) => &[],
        _ if path.is_empty() => bail!("ответ — не список: укажите путь к нему"),
        _ => bail!("в ответе нет списка «{path}»"),
    };
    let flag = |v: &Value| match v {
        Value::Bool(b) => Some(b.to_string()),
        Value::Object(_) => Some(String::new()),
        v => scalar(v),
    };
    let raw = |row: &Value, r: &Rule| r.select.as_deref().and_then(|s| flag(at(row, s)?)).into_iter().collect();
    let rows: Vec<&Value> = rows.iter().filter(|row| rules.keeps(|r| raw(row, r))).collect();
    let items = rows.iter().take(MAX_ROWS).filter_map(|row| {
        let raw = |_: FieldName, r: Option<&Rule>| r.and_then(|r| scalar(at(row, r.select.as_deref()?)?)).into_iter().collect();
        rules.item(base, Some(row), raw)
    });
    Ok(Found { rows: rows.len(), items: items.collect() })
}

fn html(config: &Config, text: &str, base: &Url) -> Result<Found> {
    let rules = Rules::new(config, Kind::Html)?;
    let row = css(config.rows.as_deref().unwrap_or_default())?;
    let doc = Html::parse_document(text);
    let mut found = Found::default();
    for e in doc.select(&row) {
        let raw = |r: &Rule| {
            let value = |e| inside(e, r.attr.as_deref()).or(r.attr.is_none().then(String::new));
            r.css.as_ref().map_or_else(|| value(e).into_iter().collect(), |css| e.select(css).filter_map(value).collect())
        };
        if !rules.keeps(raw) {
            continue;
        }
        found.rows += 1;
        if found.items.len() < MAX_ROWS {
            found.items.extend(rules.item(base, None, |_, rule| match rule {
                Some(Rule { css: Some(css), attr, .. }) => e.select(css).filter_map(|e| inside(e, attr.as_deref())).collect(),
                Some(r) => inside(e, r.attr.as_deref()).into_iter().collect(),
                None => vec![],
            }));
        }
    }
    Ok(found)
}
fn inside(e: ElementRef, attr: Option<&str>) -> Option<String> {
    let s = match attr {
        Some(a) => e.attr(a)?.trim().to_string(),
        None => e.text().flat_map(str::split_whitespace).collect::<Vec<_>>().join(" "),
    };
    (!s.is_empty()).then_some(s)
}

/// Ссылка со страницы раздачи. Без селектора выражение ищет прямо в коде страницы.
pub async fn details(source: &Source, page: Page) -> Result<String> {
    let field = source.config.details.clone().context("не указано, где на странице раздачи лежит ссылка")?.link;
    let config = source.session().map(|_| source.config.clone());
    aside(move || {
        let text = page.text();
        if let Some(config) = config
            && asks_login(&config, Some(PASSWORD), &text)?
        {
            return Err(SignedOut("вместо страницы раздачи источник показал страницу входа".into()).into());
        }
        let link = match serde_json::from_str::<Value>(&text) {
            Ok(v) => {
                let rule = Rule::new(&field, Kind::Json)?;
                let value = rule.select.as_deref().and_then(|s| scalar(at(&v, s)?));
                rule.apply(value.into_iter().collect(), Some(&v), true)
            }
            Err(_) => {
                let rule = Rule::new(&field, Kind::Html)?;
                let values = match &rule.css {
                    Some(css) => Html::parse_document(&text).select(css).filter_map(|e| inside(e, rule.attr.as_deref())).collect(),
                    None => vec![text],
                };
                rule.apply(values, None, true)
            }
        };
        link.and_then(|l| absolute(&page.url, &l)).context("на странице раздачи нет ссылки: возможно, источник просит войти")
    })
    .await
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn base() -> Url {
        "https://films.example/search?q=a".parse().unwrap()
    }
    fn config(v: Value) -> Config {
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn torznab_feed() {
        let xml = r#"<?xml version="1.0"?><rss xmlns:torznab="http://torznab.com/schemas/2015/feed"><channel><title>лента</title>
            <item><title>Тест S01</title><size>123</size><link>http://x/dl?apikey=1</link><pubDate>Mon, 06 Jul 2026 10:00:00 +0000</pubDate>
            <torznab:attr name="seeders" value="7"/><torznab:attr name="peers" value="9"/></item><item><title>без ссылки</title></item></channel></rss>"#;
        let f = rss(&Config::default(), Kind::Torznab, xml, &base()).unwrap();
        let i = &f.items[0];
        assert_eq!((f.rows, f.items.len(), i.size_bytes, i.seeders, i.leechers), (2, 1, 123, Some(7), Some(2)));
        assert_eq!(i.link.as_deref(), Some("http://x/dl?apikey=1"));
        assert!(i.published_at.is_some());
        let e = rss(&Config::default(), Kind::Torznab, r#"<error code="100" description="неверный ключ"/>"#, &base()).unwrap_err();
        assert_eq!(e.to_string(), "неверный ключ");
    }

    #[test]
    fn rss_with_and_without_rules() {
        let xml = r#"<rss xmlns:t="urn:t"><channel><item><title>Тихая гавань [1080p]</title><link>/release/7</link>
            <enclosure url="/get/7.torrent" length="2048"/><t:seeds>12</t:seeds><description>Размер: 1,5 ГБ</description></item></channel></rss>"#;
        let f = rss(&Config::default(), Kind::Rss, xml, &base()).unwrap();
        assert_eq!((f.items[0].size_bytes, f.items[0].seeders), (2048, Some(12)));
        assert_eq!(f.items[0].link.as_deref(), Some("https://films.example/get/7.torrent"));
        let c = config(json!({"fields": {
            "title": {"regex": r"^(.+?) \["}, "size": {"select": "description"}, "link": {"select": "enclosure", "attr": "url", "template": "{value}?f=1"},
        }}));
        let f = rss(&c, Kind::Rss, xml, &base()).unwrap();
        assert_eq!((f.items[0].title.as_str(), f.items[0].size_bytes), ("Тихая гавань", 1536 << 20));
        assert_eq!(f.items[0].link.as_deref(), Some("https://films.example/get/7.torrent?f=1"));
        // Ссылка ленты ведёт на страницу раздачи
        let xml = xml.replace("<enclosure", "<other");
        let c = config(json!({"details": {"link": {"select": "a"}}}));
        let i = rss(&c, Kind::Rss, &xml, &base()).unwrap().items.remove(0);
        assert_eq!((i.link, i.details.as_deref()), (None, Some("https://films.example/release/7")));
    }

    #[test]
    fn json_rows() {
        let c = config(json!({"rows": "data.list", "fields": {
            "title": {"select": "names.0"}, "size": {"select": "size"}, "seeders": {"select": "peers.up"}, "published": {"select": "added"},
            "link": {"template": "magnet:?xt=urn:btih:{hash}&dn={names}"},
        }}));
        let text = r#"{"data": {"list": [
            {"names": ["Луна & море"], "size": "700 МБ", "peers": {"up": 3}, "added": 1783332000, "hash": "ab"}, {"names": ["Без ссылки"]}]}}"#;
        let f = json(&c, text, &base()).unwrap();
        assert_eq!((f.rows, f.items.len()), (2, 1));
        let i = &f.items[0];
        assert_eq!((i.title.as_str(), i.size_bytes, i.seeders), ("Луна & море", 700 << 20, Some(3)));
        assert_eq!(i.link.as_deref(), Some("magnet:?xt=urn:btih:ab&dn=%D0%9B%D1%83%D0%BD%D0%B0%20%26%20%D0%BC%D0%BE%D1%80%D0%B5"));
        assert_eq!(json(&c, r#"{"data": {}}"#, &base()).unwrap_err().to_string(), "в ответе нет списка «data.list»");
        assert!(json(&c, "<html>", &base()).is_err());
    }

    #[test]
    fn html_rows() {
        let c = config(json!({"rows": "table tr.row", "fields": {
            "title": {"select": "a.name"}, "details": {"select": "a.name", "attr": "href"}, "link": {"select": "a", "attr": "href", "regex": "^magnet:.+"},
            "size": {"select": "td:nth-child(2)"}, "seeders": {"attr": "data-up"}, "leechers": {"regex": r"качают (\d+)"},
        }, "details": {"link": {"select": ".dl"}}}));
        let text = r#"<table><tr><th>Имя</th></tr>
            <tr class="row" data-up="1 204"><td><a class="name" href="view.php?id=5">Северный
              ветер</a> <a href="magnet:?xt=urn:btih:cd&amp;dn=x">⬇</a></td><td>1.4&nbsp;GB</td><td>качают 8</td></tr>
            <tr class="row"><td><a class="name" href="/t/6">Южный ветер</a></td><td></td></tr></table>"#;
        let f = html(&c, text, &base()).unwrap();
        assert_eq!((f.rows, f.items.len()), (2, 2));
        let i = &f.items[0];
        assert_eq!((i.title.as_str(), i.size_bytes, i.seeders, i.leechers), ("Северный ветер", 1_503_238_554, Some(1204), Some(8)));
        assert_eq!(i.link.as_deref(), Some("magnet:?xt=urn:btih:cd&dn=x"));
        assert_eq!(i.details.as_deref(), Some("https://films.example/view.php?id=5"));
        assert_eq!((f.items[1].link.as_deref(), f.items[1].seeders), (None, None));
    }

    #[test]
    fn only_web_links_and_bounded_rows() {
        assert_eq!(absolute(&base(), "javascript:alert(1)"), None);
        assert_eq!(absolute(&base(), "file:///etc/passwd"), None);
        let rows: Vec<Value> = (0..600).map(|n| json!({"t": n, "l": "/x"})).collect();
        let c = config(json!({"fields": {"title": {"select": "t"}, "link": {"select": "l"}}}));
        let f = json(&c, &Value::from(rows).to_string(), &base()).unwrap();
        assert_eq!((f.rows, f.items.len()), (600, MAX_ROWS));
    }
}
