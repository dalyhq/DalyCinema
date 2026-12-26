//! Обмен через память модуля: `[длина JSON, u32 LE][JSON][байты]`. Байты — тело запроса, файл .torrent и подобное.

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;

use crate::{ActionCall, EpisodeCtx, Error, Event, Ids, ImageKind, MetaQuery, Query, Release, Result, SubQuery, TitleCtx, Visit, Watched};

/// Версия договора. Сервер понимает её и все прежние, поэтому старые плагины пересобирать не нужно.
pub const ABI: u32 = 4;

pub fn pack(json: &impl Serialize, tail: &[u8]) -> Vec<u8> {
    // Наши типы записываются всегда; случись иначе, другая сторона увидит пустоту и скажет об этом
    let json = serde_json::to_vec(json).unwrap_or_default();
    let mut out = Vec::with_capacity(4 + json.len() + tail.len());
    out.extend((json.len() as u32).to_le_bytes());
    out.extend(json);
    out.extend(tail);
    out
}
pub fn unpack<T: DeserializeOwned>(raw: &[u8]) -> Option<(T, &[u8])> {
    let (len, rest) = raw.split_first_chunk::<4>()?;
    let (json, tail) = rest.split_at_checked(u32::from_le_bytes(*len) as usize)?;
    Some((serde_json::from_slice(json).ok()?, tail))
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum Reply {
    Ok { ok: Value },
    Err(Error),
}
/// Ответ другой стороны: значение и байты.
pub fn reply(raw: &[u8]) -> Result<(Value, &[u8])> {
    match unpack(raw) {
        Some((Reply::Ok { ok }, tail)) => Ok((ok, tail)),
        Some((Reply::Err(e), _)) => Err(e),
        None => Err(Error::new("ответ не по договору")),
    }
}
pub fn answer(r: Result<(Value, Vec<u8>)>) -> Vec<u8> {
    match r {
        Ok((ok, tail)) => pack(&Reply::Ok { ok }, &tail),
        Err(e) => pack(&Reply::Err(e), &[]),
    }
}

/// Сервер → плагин.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "call", content = "arg", rename_all = "camelCase")]
pub enum Call {
    Search(Query),
    Latest(u32),
    Resolve(Release),
    Login,
    FindSubtitles(SubQuery),
    GetSubtitles(String),
    Shelves,
    Event(Event),
    // Договор 2
    CheckSettings,
    Find(MetaQuery),
    Details { id: String, lang: String },
    Images { id: String, kind: ImageKind },
    Ratings(Ids),
    Person { id: String, lang: String },
    Recommend(Ids),
    Actions(TitleCtx),
    Run(ActionCall),
    Tick(String),
    Markers(EpisodeCtx),
    Page(Visit),
    // Договор 3
    MyShelves,
    Watched(Watched),
    Section(TitleCtx),
    Inspect(Release),
}

/// Плагин → сервер.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum Ask {
    Fetch(Fetch),
    /// Разметка — в байтах; ответ — список строк
    Select(Select),
    Setting {
        key: String,
    },
    StoreGet {
        key: String,
        #[serde(default, skip_serializing_if = "Area::is_usual")]
        area: Area,
    },
    /// Без значения ключ убирается
    StoreSet {
        key: String,
        value: Option<String>,
        #[serde(default, skip_serializing_if = "Area::is_usual")]
        area: Area,
    },
    Log {
        level: Level,
        text: String,
    },
    /// Миллисекунды с 1970 года
    Now,
    // Договор 2
    /// Несколько запросов сразу; тела лежат в байтах подряд. Ответ — список [`Part`], тела — тоже подряд
    FetchAll {
        list: Vec<(Fetch, u32)>,
    },
    /// Поиск в каталоге; нужен доступ `titles`
    Titles {
        q: String,
    },
    Title {
        id: String,
    },
    // Договор 3
    Account,
    // Договор 4
    /// Часть найденного: видна человеку, пока поиск ещё идёт
    Found {
        list: Vec<Release>,
    },
}
/// Чья память.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Area {
    /// Того аккаунта, под которым идёт вызов: своего у человека или общего
    #[default]
    Account,
    /// Человека, от имени которого идёт вызов, каким бы ни был аккаунт
    Person,
    /// Одна на всех
    Common,
}
impl Area {
    fn is_usual(&self) -> bool {
        *self == Self::Account
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Part {
    Ok { head: Head, len: u32 },
    Err(Error),
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Fetch {
    pub method: String,
    pub url: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub headers: Vec<(String, String)>,
    /// Поля формы: сервер запишет их в кодировке `charset`. Нет — тело лежит в байтах
    #[serde(skip_serializing_if = "Option::is_none")]
    pub form: Option<Vec<(String, String)>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub charset: Option<String>,
    /// Ответ нужен как есть; иначе сервер переведёт его в UTF-8
    pub raw: bool,
    /// Столько секунд сервер может отвечать тем же, не спрашивая сайт
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cache: Option<u32>,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Select {
    pub rows: String,
    /// Имя → `селектор@атрибут`
    pub fields: Vec<(String, String)>,
    pub xml: bool,
    /// Адрес страницы: относительные ссылки в `href`, `src` и `action` станут полными
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
}
/// Начало ответа на `fetch`; тело — в байтах.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Head {
    pub status: u16,
    /// Адрес после переадресаций
    pub url: String,
    pub headers: Vec<(String, String)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Info,
    Warn,
    Error,
}
