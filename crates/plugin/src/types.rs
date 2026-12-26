//! О чём говорят сервер и плагин.

use std::{
    collections::BTreeMap,
    fmt::{self, Display},
};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::SignIn;

/// Ошибка плагина: её текст увидит администратор.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Error {
    #[serde(rename = "error")]
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<Code>,
    /// Ключ настройки, в которой дело
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Code {
    /// Сайт просит войти: сервер вызовет `login` и повторит
    Login,
    /// Плагин этого не умеет
    Unsupported,
    /// Сайт просит второй фактор: код введёт человек, и сервер позовёт `login` ещё раз
    Code,
    /// Человек не подключил свой аккаунт, а общего нет. Ставит только сервер
    #[serde(skip)]
    Account,
    /// Домашний агент не на связи. Ставит только сервер и только у себя: плагинам этот код не приходит и от них не принимается
    #[serde(skip)]
    Offline,
}
impl Error {
    pub fn new(text: impl Display) -> Self {
        Self { text: text.to_string(), code: None, field: None }
    }
    /// Сессии нет или она кончилась: сервер один раз вызовет `login` и повторит вызов.
    pub fn login() -> Self {
        Self { code: Some(Code::Login), ..Self::new("сайт просит войти") }
    }
    /// Только в `login`: сайт прислал код или ждёт его из приложения. `text` человек увидит над полем кода.
    pub fn code(text: impl Display) -> Self {
        Self { code: Some(Code::Code), ..Self::new(text) }
    }
    pub fn unsupported() -> Self {
        Self { code: Some(Code::Unsupported), ..Self::new("плагин этого не умеет") }
    }
    /// Дело в настройке `key`: администратор увидит текст рядом с ней.
    pub fn at(key: &str, text: impl Display) -> Self {
        Self { field: Some(key.into()), ..Self::new(text) }
    }
}
impl Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}
// Сам Error не реализует std::error::Error: иначе `?` не принимал бы чужие ошибки
impl<E: std::error::Error> From<E> for Error {
    fn from(e: E) -> Self {
        Self::new(e)
    }
}
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// `return fail("на странице нет таблицы")`.
pub fn fail<T>(text: impl Display) -> Result<T> {
    Err(Error::new(text))
}
/// `find(…).or_fail("нет ссылки")?` — ошибка с понятным текстом вместо `None`.
pub trait OrFail<T> {
    fn or_fail(self, text: impl Display) -> Result<T>;
}
impl<T> OrFail<T> for Option<T> {
    fn or_fail(self, text: impl Display) -> Result<T> {
        self.ok_or_else(|| Error::new(text))
    }
}

// ─── Описание ───

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Can {
    /// Источник раздач
    Indexer,
    Subtitles,
    /// Полки на главной
    Shelves,
    /// Узнаёт о событиях сервера
    Events,
    /// Описания, картинки и оценки фильмов
    Metadata,
    /// Пункты в меню тайтла и серии
    Actions,
    /// Работает по расписанию
    Schedule,
    /// Знает, где опенинг и титры
    Markers,
    /// Своя страница на сайте
    Pages,
    // Договор 3
    /// Узнаёт, что человек начал, досмотрел, оценил и отложил, — если тот разрешил
    Watching,
    /// Небольшой раздел на странице фильма или сериала
    Section,
}
/// К чему плагину нужен доступ. Администратор соглашается на это при установке.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Access {
    /// Читать каталог: названия, годы и номера в базах. Людей и просмотров в нём нет
    Titles,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SettingKind {
    Text,
    Secret,
    Number,
    Switch,
    Choice,
    /// Несколько строк: значение — массив
    List,
    #[serde(rename = "text-long")]
    TextLong,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Choice {
    pub value: String,
    pub label: String,
}
/// Поле видно, только когда другая настройка равна этому.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct When {
    pub key: String,
    pub is: Value,
}
/// Поле, которое заполняет администратор.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Setting {
    pub key: String,
    pub label: String,
    pub kind: SettingKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<Choice>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<Value>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub required: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<f64>,
    /// У выбора: можно несколько, значение — массив
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub many: bool,
    /// Под каким заголовком показать
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<When>,
    /// Своё у каждого человека
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub personal: bool,
}
impl Setting {
    fn new(kind: SettingKind, key: &str, label: &str) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            kind,
            note: None,
            options: vec![],
            default: None,
            required: false,
            min: None,
            max: None,
            step: None,
            many: false,
            group: None,
            when: None,
            personal: false,
        }
    }
    pub fn text(key: &str, label: &str) -> Self {
        Self::new(SettingKind::Text, key, label)
    }
    /// Пароль или ключ: сервер хранит его зашифрованным и никому не показывает.
    pub fn secret(key: &str, label: &str) -> Self {
        Self::new(SettingKind::Secret, key, label)
    }
    pub fn number(key: &str, label: &str) -> Self {
        Self::new(SettingKind::Number, key, label)
    }
    pub fn switch(key: &str, label: &str) -> Self {
        Self::new(SettingKind::Switch, key, label)
    }
    /// Выбор из готового: пары «значение, подпись».
    pub fn choice(key: &str, label: &str, options: &[(&str, &str)]) -> Self {
        let options = options.iter().map(|(v, l)| Choice { value: (*v).into(), label: (*l).into() }).collect();
        Self { options, ..Self::new(SettingKind::Choice, key, label) }
    }
    /// Список строк: адреса, слова. Читается как `Vec<String>`.
    pub fn list(key: &str, label: &str) -> Self {
        Self::new(SettingKind::List, key, label)
    }
    /// Текст в несколько строк.
    pub fn long_text(key: &str, label: &str) -> Self {
        Self::new(SettingKind::TextLong, key, label)
    }
    /// Пределы числа.
    pub fn between(self, min: f64, max: f64) -> Self {
        Self { min: Some(min), max: Some(max), ..self }
    }
    pub fn step(self, step: f64) -> Self {
        Self { step: Some(step), ..self }
    }
    /// Выбрать можно несколько; читается как `Vec<String>`.
    pub fn many(self) -> Self {
        Self { many: true, ..self }
    }
    pub fn group(self, title: &str) -> Self {
        Self { group: Some(title.into()), ..self }
    }
    /// Показывать, только когда настройка `key` равна `is`.
    pub fn when(self, key: &str, is: impl Into<Value>) -> Self {
        Self { when: Some(When { key: key.into(), is: is.into() }), ..self }
    }
    /// Каждый заполняет у себя в «Настройках»; администратор — общее значение для остальных. Чужих секретов он не видит.
    pub fn personal(self) -> Self {
        Self { personal: true, ..self }
    }
    pub fn note(self, note: &str) -> Self {
        Self { note: Some(note.into()), ..self }
    }
    pub fn default(self, value: impl Into<Value>) -> Self {
        Self { default: Some(value.into()), ..self }
    }
    pub fn required(self) -> Self {
        Self { required: true, ..self }
    }
}

/// Кто этот плагин и что ему нужно. Администратор видит это до установки.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct About {
    /// Латиница, цифры и дефис: по нему узнаётся обновление
    pub key: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub author: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub homepage: Option<String>,
    pub provides: Vec<Can>,
    /// Куда можно ходить: `example.org`, `*.example.org`, `example.org:8080`
    pub hosts: Vec<String>,
    pub settings: Vec<Setting>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub access: Vec<Access>,
    /// Картинка адресом `data:`
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Снимки, тоже адресами `data:`
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub screenshots: Vec<String>,
    pub links: Links,
    /// Что нового, простым Markdown
    #[serde(skip_serializing_if = "Option::is_none")]
    pub changelog: Option<String>,
    /// Подробный рассказ, простым Markdown
    #[serde(skip_serializing_if = "Option::is_none")]
    pub readme: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub categories: Vec<String>,
    /// Кому видны пункты меню: viewer, finder, downloader, approver, admin. Пусто — всем
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub roles: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub schedule: Vec<Tick>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<Entrance>,
    /// Адрес тайтла у поставщика описаний: `https://films.example/{id}`
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    /// На каких условиях даны данные
    #[serde(skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    /// Как плагин входит на свой сайт
    #[serde(rename = "signIn", skip_serializing_if = "Option::is_none")]
    pub sign_in: Option<SignIn>,
}
/// Ссылки на карточке плагина, только https.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Links {
    /// Не сказано — берётся `homepage`
    pub site: Option<String>,
    pub source: Option<String>,
    pub support: Option<String>,
}
/// Дело по расписанию.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tick {
    pub key: String,
    pub name: String,
    /// Раз в столько минут, не чаще пяти
    pub every: u32,
}
/// Дверь на страницу плагина.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Entrance {
    pub title: String,
    pub audience: Audience,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Audience {
    #[default]
    Admin,
    Everyone,
}
impl About {
    pub fn new(key: &str, name: &str, version: &str) -> Self {
        Self { key: key.into(), name: name.into(), version: version.into(), ..Self::default() }
    }
    pub fn description(self, text: &str) -> Self {
        Self { description: text.into(), ..self }
    }
    pub fn author(self, name: &str) -> Self {
        Self { author: name.into(), ..self }
    }
    pub fn homepage(self, url: &str) -> Self {
        Self { homepage: Some(url.into()), ..self }
    }
    pub fn provides(self, can: &[Can]) -> Self {
        Self { provides: can.into(), ..self }
    }
    pub fn hosts(self, hosts: &[&str]) -> Self {
        Self { hosts: hosts.iter().map(|h| h.to_string()).collect(), ..self }
    }
    pub fn setting(mut self, s: Setting) -> Self {
        self.settings.push(s);
        self
    }
    pub fn access(self, access: &[Access]) -> Self {
        Self { access: access.into(), ..self }
    }
    /// Квадратный SVG, PNG или WebP до 64 КБ: `.icon(include_bytes!("icon.svg"))`. Смотрится на тёмном и в 24 точки.
    /// Скрипты и внешние ссылки сервер из SVG уберёт.
    pub fn icon(self, image: &[u8]) -> Self {
        Self { icon: Some(picture(image)), ..self }
    }
    /// Снимок для карточки: PNG, JPEG или WebP до 300 КБ, не больше четырёх.
    pub fn screenshot(mut self, image: &[u8]) -> Self {
        self.screenshots.push(picture(image));
        self
    }
    /// Где лежит исходный код.
    pub fn source(mut self, url: &str) -> Self {
        self.links.source = Some(url.into());
        self
    }
    /// Куда писать о неполадках.
    pub fn support(mut self, url: &str) -> Self {
        self.links.support = Some(url.into());
        self
    }
    pub fn changelog(self, text: &str) -> Self {
        Self { changelog: Some(text.into()), ..self }
    }
    pub fn readme(self, text: &str) -> Self {
        Self { readme: Some(text.into()), ..self }
    }
    pub fn categories(self, names: &[&str]) -> Self {
        Self { categories: names.iter().map(|n| n.to_string()).collect(), ..self }
    }
    /// Кому видны пункты меню: `viewer`, `finder`, `downloader`, `approver`, `admin`.
    pub fn roles(self, roles: &[&str]) -> Self {
        Self { roles: roles.iter().map(|r| r.to_string()).collect(), ..self }
    }
    /// Раз в `minutes` минут сервер позовёт `tick(key)`.
    pub fn every(mut self, minutes: u32, key: &str, name: &str) -> Self {
        self.schedule.push(Tick { key: key.into(), name: name.into(), every: minutes });
        self
    }
    pub fn page(self, title: &str, audience: Audience) -> Self {
        Self { page: Some(Entrance { title: title.into(), audience }), ..self }
    }
    pub fn link(self, template: &str) -> Self {
        Self { link: Some(template.into()), ..self }
    }
    pub fn license(self, text: &str) -> Self {
        Self { license: Some(text.into()), ..self }
    }
}

fn picture(image: &[u8]) -> String {
    let kind = match image {
        [0x89, b'P', b'N', b'G', ..] => "png",
        [0xff, 0xd8, ..] => "jpeg",
        [b'R', b'I', b'F', b'F', ..] => "webp",
        _ => "svg+xml",
    };
    format!("data:image/{kind};base64,{}", base64(image))
}
fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for part in bytes.chunks(3) {
        let n = part.iter().fold(0u32, |n, b| n << 8 | u32::from(*b)) << (8 * (3 - part.len()));
        for i in 0..4 {
            out.push(if i <= part.len() { LETTERS[(n >> (18 - 6 * i) & 63) as usize].into() } else { '=' });
        }
    }
    out
}

// ─── Источник раздач ───

/// Что ищут. Номера и год известны не всегда: человек может искать и просто словами.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Query {
    /// Варианты названия, иногда уже с сезоном и серией; годится находка по любому
    pub words: Vec<String>,
    /// movie, series или anime
    pub kind: Option<String>,
    pub season: Option<i32>,
    pub episode: Option<i32>,
    pub year: Option<i32>,
    pub tmdb: Option<i64>,
    pub imdb: Option<String>,
    pub anilist: Option<i64>,
    /// Студии озвучки, ради которых ищут: они уже есть и в `words`, но сайту с отдельным полем так точнее
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub studios: Vec<String>,
}

/// Что внутри раздачи, если сайт об этом говорит. Всё необязательно: чего не знаете, оставьте пустым.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Contents {
    /// 2160, 1080, 720…
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<i32>,
    /// Языки звука: `ru`, `rus` или «Русский»
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub langs: Vec<String>,
    /// Студии озвучки
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub studios: Vec<String>,
    /// Языки субтитров
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub subs: Vec<String>,
    /// Все файлы раздачи: по ним сервер узнаёт, какие серии там есть на самом деле
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<ReleaseFile>,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ReleaseFile {
    /// Путь внутри раздачи, через `/`
    pub path: String,
    /// 0 — неизвестно
    pub size_bytes: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Release {
    pub title: String,
    /// magnet или адрес файла .torrent. Нет — сервер спросит `resolve`, когда раздачу выберут
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    /// Что угодно для `resolve`: номер раздачи, адрес её страницы
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// 0 — неизвестно
    pub size_bytes: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seeders: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub leechers: Option<i64>,
    /// В любом обычном виде: 2026-12-22, RFC 3339, RFC 2822, секунды с 1970 года
    #[serde(skip_serializing_if = "Option::is_none")]
    pub published: Option<String>,
    /// Что сайт рассказал о содержимом прямо в выдаче
    #[serde(flatten)]
    pub contents: Contents,
}

/// Откуда взять раздачу.
#[derive(Clone, Debug, PartialEq)]
pub enum Link {
    Magnet(String),
    /// Содержимое файла .torrent
    Torrent(Vec<u8>),
    /// Адрес файла .torrent: сервер скачает его с cookie плагина
    Url(String),
}

// ─── Субтитры ───

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SubQuery {
    pub title: String,
    pub original_title: Option<String>,
    pub year: Option<i32>,
    pub season: Option<i32>,
    pub episode: Option<i32>,
    pub tmdb: Option<i64>,
    pub imdb: Option<String>,
    pub anilist: Option<i64>,
    /// Нужный язык, `ru`; `None` — любые
    pub lang: Option<String>,
    /// Имя видеофайла: по нему подбирают субтитры к той же сборке
    pub file: String,
    pub size_bytes: i64,
    pub duration_ms: Option<i64>,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SubFound {
    /// По нему сервер спросит сам файл
    pub id: String,
    pub name: String,
    pub lang: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// Сделаны для этого самого файла: сервер может поставить их сам
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub exact: bool,
    /// Насколько плагин уверен, 0…1. От 0,8 — тоже годятся без человека
    #[serde(skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f32>,
}
/// Файл srt, ass или vtt.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SubFile {
    pub name: String,
    pub bytes: Vec<u8>,
}

// ─── Полки ───

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Shelf {
    pub key: String,
    pub title: String,
    pub items: Vec<ShelfItem>,
    /// Где показать: home, movies, series, anime. Пусто — везде, куда подходит содержимое
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub place: Vec<String>,
    /// Меньше — выше среди полок плагинов
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order: Option<i32>,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ShelfItem {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tmdb: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub anilist: Option<i64>,
    /// movie или series
    pub kind: String,
    /// Подпись под карточкой: почему она здесь
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}
impl ShelfItem {
    pub fn movie(tmdb: i64) -> Self {
        Self { tmdb: Some(tmdb), kind: "movie".into(), ..Self::default() }
    }
    pub fn series(tmdb: i64) -> Self {
        Self { tmdb: Some(tmdb), kind: "series".into(), ..Self::default() }
    }
    pub fn note(self, text: &str) -> Self {
        Self { note: Some(text.into()), ..self }
    }
}

// ─── События ───

/// То же, что приходит вебхукам.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Event {
    /// episode, available, request, approved, declined, problem или test
    pub kind: String,
    pub title: String,
    pub text: String,
    pub url: String,
    pub image: Option<String>,
    pub title_id: Option<String>,
    /// RFC 3339
    pub at: String,
}

// ─── Описания ───

/// Номера в базах: `tmdb`, `imdb`, `anilist`, `tvmaze` и ключи плагинов.
pub type Ids = BTreeMap<String, String>;

/// Что ищут. Знают обычно не всё.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MetaQuery {
    /// movie или series
    pub kind: String,
    pub title: String,
    pub year: Option<i32>,
    pub anime: bool,
    pub ids: Ids,
    /// На каком языке нужны описания: `ru`
    pub lang: String,
}
/// Строка выдачи.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MetaHit {
    /// По нему сервер спросит `details`
    pub id: String,
    /// movie или series; пусто — то, что искали
    pub kind: String,
    pub title: String,
    pub original_title: Option<String>,
    pub year: Option<i32>,
    pub overview: Option<String>,
    pub poster: Option<String>,
    pub backdrop: Option<String>,
    /// 0…10
    pub rating: Option<f32>,
    pub genres: Vec<String>,
    pub anime: bool,
    pub ids: Ids,
}
/// Описание целиком. Чего плагин не знает, то возьмут у следующего поставщика.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Meta {
    pub title: Option<String>,
    pub original_title: Option<String>,
    /// Родной записью: 斉藤の駅
    pub native_title: Option<String>,
    /// Другие названия: по ним узнаются файлы
    pub aliases: Vec<String>,
    pub tagline: Option<String>,
    pub overview: Option<String>,
    pub year: Option<i32>,
    pub end_year: Option<i32>,
    /// 2026-12-22
    pub release_date: Option<String>,
    /// ongoing или ended
    pub status: Option<String>,
    /// 0…10
    pub rating: Option<f32>,
    pub votes: Option<i32>,
    /// 16+
    pub age: Option<String>,
    pub runtime_min: Option<i32>,
    pub original_lang: Option<String>,
    pub anime: Option<bool>,
    pub genres: Vec<String>,
    pub tags: Vec<String>,
    pub studios: Vec<String>,
    /// Коды стран: JP
    pub countries: Vec<String>,
    pub people: Vec<MetaPerson>,
    pub seasons: Vec<MetaSeason>,
    pub franchise: Option<Franchise>,
    pub trailers: Vec<String>,
    pub poster: Option<String>,
    pub backdrop: Option<String>,
    pub logo: Option<String>,
    pub ids: Ids,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MetaPerson {
    pub id: String,
    pub name: String,
    /// actor, director, writer, composer, creator, producer
    pub job: String,
    /// Кого играет
    pub role: Option<String>,
    pub photo: Option<String>,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MetaSeason {
    /// 0 — спецвыпуски
    pub number: i32,
    pub name: Option<String>,
    pub overview: Option<String>,
    pub year: Option<i32>,
    pub poster: Option<String>,
    pub episodes: Vec<MetaEpisode>,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MetaEpisode {
    pub number: i32,
    pub title: Option<String>,
    pub overview: Option<String>,
    pub air_date: Option<String>,
    pub runtime_min: Option<i32>,
    pub still: Option<String>,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Franchise {
    /// Один и тот же у всех частей
    pub id: String,
    pub name: String,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ImageKind {
    #[default]
    Poster,
    Backdrop,
    Logo,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Image {
    pub url: String,
    pub kind: ImageKind,
    pub lang: Option<String>,
    pub width: i32,
    pub height: i32,
    pub rating: Option<f32>,
}
/// Оценка с другого места: «7,9 из 10, 1200 голосов».
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rating {
    /// Латиницей: по нему узнаётся та же оценка
    pub source: String,
    pub name: String,
    pub value: f32,
    pub max: f32,
    pub votes: Option<i64>,
    pub url: Option<String>,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PersonMeta {
    pub name: String,
    pub bio: Option<String>,
    pub photo: Option<String>,
    pub born: Option<String>,
    pub died: Option<String>,
    pub ids: Ids,
}

// ─── Каталог, меню, отметки ───

/// Тайтл каталога, каким его видит плагин.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TitleCtx {
    pub id: String,
    /// movie или series
    pub kind: String,
    pub anime: bool,
    pub title: String,
    pub original_title: Option<String>,
    pub year: Option<i32>,
    pub ids: Ids,
    /// Есть, когда речь о серии
    pub season: Option<i32>,
    pub episode: Option<i32>,
}
/// Пункт в «…».
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Action {
    pub key: String,
    pub label: String,
    /// Имя значка сайта: refresh, link, download, star, bell, trash
    pub icon: Option<String>,
    /// Что спросить, прежде чем выполнить
    pub confirm: Option<String>,
}
impl Action {
    pub fn new(key: &str, label: &str) -> Self {
        Self { key: key.into(), label: label.into(), ..Self::default() }
    }
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ActionCall {
    pub key: String,
    pub title: TitleCtx,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ActionResult {
    pub message: Option<String>,
    /// Куда предложить перейти
    pub link: Option<String>,
    /// Страница изменилась: пусть перечитает
    pub refresh: bool,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct EpisodeCtx {
    pub title: TitleCtx,
    pub duration_ms: i64,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MarkerKind {
    Recap,
    #[default]
    Opening,
    Ending,
    Preview,
    Credits,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Marker {
    pub kind: MarkerKind,
    pub start_ms: i64,
    pub end_ms: i64,
}

// ─── Просмотр ───

/// Что сделал человек. Приходит только от тех, кто сам это разрешил, без имени и почты: чей это аккаунт, решает
/// его собственный вход или личные настройки.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Watched {
    /// Один и тот же у повторов: после сбоя событие приходит ещё раз
    pub id: String,
    pub kind: WatchedKind,
    /// С номером серии, если речь о ней
    pub title: TitleCtx,
    /// 1…10, только у `rated`
    pub score: Option<i32>,
    /// Когда это случилось, RFC 3339
    pub at: String,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WatchedKind {
    #[default]
    Started,
    Finished,
    Rated,
    /// Оценку сняли
    Unrated,
    /// Добавлено в список
    Listed,
    Unlisted,
}

// ─── Своя страница ───

/// Что открыли: `path` — часть адреса внутри страницы плагина, `form` — поля отправленной формы.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Visit {
    pub path: String,
    pub form: Option<serde_json::Map<String, Value>>,
    /// Что ввели в [`Block::Search`]
    pub q: String,
    /// Номер страницы у [`Block::Pager`], с первой
    pub page: u32,
}
/// Страница из готовых блоков: рисует их сайт. Ни HTML, ни скриптов в ней не бывает.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Page {
    pub title: String,
    pub blocks: Vec<Block>,
    /// Что сказать после отправки формы
    pub message: Option<String>,
    /// Перечитывать страницу раз в столько секунд, не чаще пяти
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refresh: Option<u32>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Block {
    Heading {
        text: String,
    },
    /// Простой Markdown
    Text {
        text: String,
    },
    Divider,
    Stats {
        items: Vec<Stat>,
    },
    Table {
        columns: Vec<String>,
        rows: Vec<Vec<String>>,
    },
    List {
        items: Vec<Line>,
    },
    /// Тайтлы каталога и витрины, как на полках
    Cards {
        #[serde(default)]
        title: Option<String>,
        items: Vec<ShelfItem>,
    },
    Form {
        path: String,
        fields: Vec<Setting>,
        submit: String,
    },
    Button {
        label: String,
        path: String,
        #[serde(default)]
        confirm: Option<String>,
    },
    Chart {
        title: String,
        #[serde(default)]
        unit: Option<String>,
        points: Vec<Point>,
    },
    // Договор 3
    /// Картинка с адресов плагина: браузер возьмёт её у сервера, а не у сайта
    Image {
        url: String,
        #[serde(default)]
        note: Option<String>,
    },
    /// Сколько сделано из скольки
    Progress {
        label: String,
        value: f64,
        max: f64,
        #[serde(default)]
        note: Option<String>,
    },
    /// Вкладки: `path` — путь внутри страницы, открытая узнаётся по нему
    Tabs {
        items: Vec<Tab>,
        current: String,
    },
    /// Поле поиска: введённое придёт в [`Visit::q`] на этот `path`
    Search {
        path: String,
        #[serde(default)]
        value: String,
        #[serde(default)]
        label: Option<String>,
    },
    /// Листание: номер придёт в [`Visit::page`]
    Pager {
        path: String,
        page: u32,
        pages: u32,
        #[serde(default)]
        q: String,
    },
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tab {
    pub title: String,
    pub path: String,
}
impl Tab {
    pub fn new(title: &str, path: &str) -> Self {
        Self { title: title.into(), path: path.into() }
    }
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Stat {
    pub label: String,
    pub value: String,
    pub note: Option<String>,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Line {
    pub title: String,
    pub note: Option<String>,
    /// Путь внутри страницы плагина
    pub path: Option<String>,
    /// Или ссылка наружу, только https
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    /// Кнопки справа, не больше трёх
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub buttons: Vec<Press>,
}
/// Кнопка в строке списка: отправляет пустую форму на `path`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Press {
    pub label: String,
    pub path: String,
    /// Имя значка, как у [`Action`]
    pub icon: Option<String>,
    pub confirm: Option<String>,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Point {
    pub label: String,
    pub value: f64,
}

/// Размер из текста: «1,4 ГБ», «700 MiB». Приставки двоичные, как на всех сайтах раздач.
pub fn size(text: &str) -> i64 {
    let text = text.trim().replace(',', ".").replace(['\u{a0}', ' '], "").to_lowercase();
    let end = text.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(text.len());
    let power = match text[end..].chars().next() {
        Some('k' | 'к') => 1,
        Some('m' | 'м') => 2,
        Some('g' | 'г') => 3,
        Some('t' | 'т') => 4,
        _ => 0,
    };
    text[..end].parse::<f64>().map_or(0, |n| (n * 1024_f64.powi(power)) as i64)
}
