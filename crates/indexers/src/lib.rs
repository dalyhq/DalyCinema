//! Источники раздач: адрес поиска и правила разбора ответа → список находок. Других программ не нужно.

mod cookies;
pub mod hosts;
mod http;
mod login;
pub mod net;
mod parse;
mod source;
mod trace;
mod values;
pub mod wire;

use std::{collections::HashSet, sync::LazyLock};

use anyhow::{Context, Result, anyhow, bail};
use bytes::Bytes;
use chrono::{DateTime, Utc};
use futures_util::future::join_all;
use http::Access;
use login::SignedOut;
use serde::{Deserialize, Serialize};
use source::Ask;

pub use cookies::Jar;
pub use http::{Answer, FORM, Guard, HUMAN, Key, Page, Pass, Place, Trip};
pub use login::{Attempt, Login, Turn};
pub use net::client;
pub use source::{Auth, Categories, Config, Details, Field, FieldName, Filter, Kind, Method, Pages, Query, Source, form, hide};
pub use trace::{Step as Visit, Trace};
pub use values::date;

const MAX_PAGE: usize = 8 << 20;
const MAX_TORRENT: usize = 10 << 20;
const MAX_SAMPLE: usize = 20_000;

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub title: String,
    pub link: Option<String>,
    pub details: Option<String>,
    pub size_bytes: i64,
    pub seeders: Option<i64>,
    pub leechers: Option<i64>,
    pub published_at: Option<DateTime<Utc>>,
}

/// По чему узнаётся одна и та же раздача.
fn address(i: &Item) -> Option<String> {
    i.link.clone().or_else(|| i.details.clone())
}

/// Проверка правил: что ответил источник и что из этого получилось.
#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sample: Option<String>,
    pub rows: usize,
    pub items: Vec<Item>,
}

#[derive(Debug, PartialEq)]
pub enum Torrent {
    Magnet(String),
    File(Bytes),
}

/// Готовое описание: добавляется одним нажатием.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Preset {
    pub key: String,
    pub name: String,
    pub description: String,
    pub kind: Kind,
    pub url: String,
    pub config: Option<Config>,
}

pub fn presets() -> &'static [Preset] {
    static ALL: LazyLock<Vec<Preset>> = LazyLock::new(|| serde_json::from_str(include_str!("presets.json")).unwrap_or_default());
    &ALL
}

impl Source {
    pub async fn search(&self, q: &Query<'_>) -> Result<Vec<Item>> {
        self.search_by_parts(q, &|_| {}).await
    }
    /// То же, но каждая страница видна сразу. Одна раздача в них встречается и дважды.
    pub async fn search_by_parts(&self, q: &Query<'_>, tell: &(dyn Fn(Vec<Item>) + Sync)) -> Result<Vec<Item>> {
        let Pages { max, start, step } = self.pages();
        let mut asks = Vec::new();
        for page in 0..max {
            asks.push(self.asks(q, start + page * step)?);
        }
        let names = asks.first().map_or(0, Vec::len);
        // Лента без поиска отдаёт всё подряд
        let fits = |i: &Item| self.searches() || q.matches(&i.title);
        let part = |found: &[Item]| tell(found.iter().filter(|i| fits(i)).cloned().collect());
        let pages = join_all((0..names).map(|n| self.pages_of(asks.iter().filter_map(move |a| a.get(n)), &part))).await;
        let mut items: Vec<Item> = Vec::new();
        let (mut error, mut answered) = (None, false);
        for page in pages {
            match page {
                Ok(found) => {
                    answered = true;
                    items.extend(found);
                }
                Err(e) => error = error.or(Some(e)),
            }
        }
        if let Some(e) = error.filter(|_| !answered) {
            return Err(self.safe(e));
        }
        let mut seen = HashSet::new();
        items.retain(|i| seen.insert(address(i)));
        items.retain(fits);
        Ok(items)
    }

    /// Страницы одной выдачи: до последней или до той, где нового уже нет.
    async fn pages_of(&self, asks: impl Iterator<Item = &Ask>, tell: &(dyn Fn(&[Item]) + Sync)) -> Result<Vec<Item>> {
        let mut items: Vec<Item> = Vec::new();
        let mut seen = HashSet::new();
        for ask in asks {
            let page = async {
                let mut pass = self.pass().await?;
                loop {
                    let page = async {
                        let page = http::send(Access::Source(self), ask.clone(), MAX_PAGE).await?.page()?;
                        page.check()?;
                        parse::page(self, page).await?.useful()
                    };
                    match page.await {
                        Err(e) => self.again(&mut pass, e).await?,
                        found => return found,
                    }
                }
            };
            let mut found = match page.await {
                Ok(found) => found,
                // Первые страницы уже есть: они полезнее ошибки
                Err(_) if !items.is_empty() => break,
                Err(e) => return Err(e),
            };
            found.retain(|i| seen.insert(address(i)));
            if found.is_empty() {
                break;
            }
            tell(&found);
            items.append(&mut found);
        }
        Ok(items)
    }

    pub async fn preview(&self, q: &Query<'_>) -> Preview {
        let mut p = Preview::default();
        p.error = self.try_out(q, &mut p).await.err().map(|e| self.safe(e).to_string());
        p.ok = p.error.is_none();
        for link in p.items.iter_mut().flat_map(|i| [&mut i.link, &mut i.details]).flatten() {
            *link = self.hide(link);
        }
        p
    }

    async fn try_out(&self, q: &Query<'_>, p: &mut Preview) -> Result<()> {
        self.validate()?;
        let ask = self.asks(q, self.pages().start)?.into_iter().next().context("что искать?")?;
        let mut pass = self.pass().await?;
        let found = loop {
            let page = http::send(Access::Source(self), ask.clone(), MAX_PAGE).await?.page()?;
            p.status = Some(page.status);
            p.sample = Some(self.hide(&page.text()).chars().take(MAX_SAMPLE).collect());
            let found = match page.check() {
                Ok(()) => parse::page(self, page).await,
                Err(e) => Err(e),
            };
            match found {
                Err(e) => self.again(&mut pass, e).await?,
                Ok(found) => break found,
            }
        };
        p.rows = found.rows;
        p.items = found.useful()?;
        Ok(())
    }

    /// Находка → magnet или файл .torrent. Без прямой ссылки она ищется на странице раздачи.
    pub async fn open(&self, link: Option<&str>, details: Option<&str>) -> Result<Torrent> {
        self.fetch(link, details).await.map_err(|e| self.safe(e))
    }

    async fn fetch(&self, link: Option<&str>, details: Option<&str>) -> Result<Torrent> {
        let mut pass = self.pass().await?;
        loop {
            match self.fetch_once(link, details).await {
                Err(e) => self.again(&mut pass, e).await?,
                done => return done,
            }
        }
    }
    async fn fetch_once(&self, link: Option<&str>, details: Option<&str>) -> Result<Torrent> {
        let link = match (link, details) {
            (Some(l), _) => l.to_string(),
            (None, Some(d)) => match http::get(Access::Source(self), d.parse()?, MAX_PAGE).await? {
                Answer::Magnet(m) => m,
                Answer::Page(page) => {
                    page.check()?;
                    parse::details(self, page).await?
                }
            },
            (None, None) => bail!("у раздачи нет ссылки"),
        };
        if link.starts_with("magnet:") {
            return Ok(Torrent::Magnet(link));
        }
        torrent(http::get(Access::Source(self), link.parse()?, MAX_TORRENT).await?)
    }

    fn safe(&self, e: anyhow::Error) -> anyhow::Error {
        anyhow!(self.hide(&format!("{e:#}")))
    }
}

/// Ссылка, которую человек вставил сам. `home` — можно ли ходить по адресам домашней сети.
pub async fn open_link(link: &str, home: bool) -> Result<Torrent> {
    torrent(http::get(Access::Link { home }, link.parse()?, MAX_TORRENT).await?)
}

/// Файл плагина или каталог. С `home` годятся и http, и домашняя сеть.
pub async fn download(url: &str, home: bool, max: usize) -> Result<Vec<u8>> {
    let url = url.trim().parse().ok().context("неверный адрес")?;
    let page = http::get(Access::File { home }, url, max).await?.page()?;
    page.check()?;
    Ok(page.body)
}

impl Guard<'_> {
    /// Запрос плагина: своим правам он не хозяин, адреса и пределы проверяет сервер.
    pub async fn send(self, trip: Trip, max: usize) -> Result<Answer> {
        let answer = http::send(Access::Plugin(self), trip, max).await.map_err(|e| match format!("{e:#}") {
            text if text.contains(net::INNER) => anyhow!("адрес ведёт в домашнюю сеть: её этому плагину может открыть администратор"),
            text => anyhow!(text),
        })?;
        if let Answer::Page(p) = &answer {
            anyhow::ensure!(!p.asks_human(), HUMAN);
        }
        Ok(answer)
    }
    /// Файл .torrent по ссылке из выдачи плагина.
    pub async fn open(self, link: &str) -> Result<Torrent> {
        let trip = Trip::from(Ask { url: link.parse().ok().context("неверная ссылка на раздачу")?, body: None });
        torrent(self.send(trip, MAX_TORRENT).await?)
    }
}

fn torrent(answer: Answer) -> Result<Torrent> {
    match answer {
        // Источники часто отвечают переадресацией на magnet
        Answer::Magnet(m) => Ok(Torrent::Magnet(m)),
        Answer::Page(page) => {
            page.check()?;
            // Описание раздачи — словарь bencode, он всегда начинается с «d»
            if !page.body.starts_with(b"d") {
                return Err(SignedOut("вместо файла .torrent пришла страница: возможно, источник просит войти".into()).into());
            }
            Ok(Torrent::File(page.body.into()))
        }
    }
}
