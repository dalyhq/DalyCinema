//! Обращения к серверу: сеть, разбор страниц, настройки, память и журнал.

use std::{collections::BTreeMap, fmt::Display, time::Duration};

use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;

pub use crate::wire::Level;
use crate::{
    Account, Error, Release, Result, TitleCtx, fail,
    wire::{self, Area, Ask, Fetch, Head, Part, Select},
};

#[cfg(target_arch = "wasm32")]
fn send(raw: &[u8]) -> Vec<u8> {
    #[link(wasm_import_module = "dalycinema")]
    unsafe extern "C" {
        fn host(at: *const u8, len: usize) -> u64;
    }
    // SAFETY: сервер прочтёт ровно эти байты, а ответ положит в буфер из `dc_alloc`
    let out = unsafe { host(raw.as_ptr(), raw.len()) };
    crate::glue::take((out >> 32) as u32, out as u32)
}
#[cfg(not(target_arch = "wasm32"))]
use crate::testing::send;

fn ask(ask: &Ask, tail: &[u8]) -> Result<(Value, Vec<u8>)> {
    let raw = send(&wire::pack(ask, tail));
    let (v, tail) = wire::reply(&raw)?;
    Ok((v, tail.to_vec()))
}

// ─── Сеть ───

/// Запрос. Уходит только на адреса из описания плагина; cookie сервер хранит и подставляет сам.
#[derive(Clone, Debug)]
#[must_use = "запрос отправляют send, text, bytes или json"]
pub struct Request {
    ask: Fetch,
    body: Vec<u8>,
}
/// Запрос GET.
pub fn fetch(url: impl Into<String>) -> Request {
    request("GET", url)
}
/// Запрос POST: дальше — [`Request::form`], [`Request::send_json`] или [`Request::body`].
pub fn post(url: impl Into<String>) -> Request {
    request("POST", url)
}
pub fn request(method: &str, url: impl Into<String>) -> Request {
    Request { ask: Fetch { method: method.into(), url: url.into(), ..Fetch::default() }, body: vec![] }
}

impl Request {
    /// Добавляет в адрес `имя=значение`.
    pub fn query(mut self, name: &str, value: impl Display) -> Self {
        let sep = if self.ask.url.contains('?') { '&' } else { '?' };
        self.ask.url += &format!("{sep}{}={}", encode(name), encode(&value.to_string()));
        self
    }
    pub fn header(mut self, name: &str, value: impl Display) -> Self {
        self.ask.headers.push((name.into(), value.to_string()));
        self
    }
    /// Поля формы. Для сайта не в UTF-8 добавьте [`Request::charset`].
    pub fn form(mut self, fields: &[(&str, &str)]) -> Self {
        self.ask.form = Some(fields.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect());
        self
    }
    pub fn charset(mut self, name: &str) -> Self {
        self.ask.charset = Some(name.into());
        self
    }
    pub fn body(mut self, bytes: impl Into<Vec<u8>>) -> Self {
        self.body = bytes.into();
        self
    }
    pub fn send_json(self, value: &impl Serialize) -> Self {
        let body = serde_json::to_vec(value).unwrap_or_default();
        self.header("content-type", "application/json").body(body)
    }

    /// Сервер может отвечать тем же, не спрашивая сайт: до суток, только GET и только удачные ответы.
    pub fn cache(mut self, time: Duration) -> Self {
        self.ask.cache = Some(time.as_secs().min(u32::MAX.into()) as u32);
        self
    }
    /// Тело нужно как есть, без перевода в UTF-8: для [`fetch_all`]. Одиночному запросу хватит [`Request::bytes`].
    pub fn raw(mut self) -> Self {
        self.ask.raw = true;
        self
    }

    /// Ответ с любым кодом; текст уже в UTF-8, какой бы ни была кодировка сайта.
    pub fn send(self) -> Result<Response> {
        let (head, body) = ask(&Ask::Fetch(self.ask), &self.body)?;
        let Head { status, url, headers } = serde_json::from_value(head)?;
        Ok(Response { status, url, headers, body })
    }
    /// Дальше — только удачный ответ: код не 2xx становится ошибкой.
    pub fn text(self) -> Result<String> {
        Ok(self.send()?.ok()?.text())
    }
    pub fn json<T: DeserializeOwned>(self) -> Result<T> {
        self.send()?.ok()?.json()
    }
    /// Файл как есть.
    pub fn bytes(mut self) -> Result<Vec<u8>> {
        self.ask.raw = true;
        Ok(self.send()?.ok()?.body)
    }
}

/// Несколько запросов сразу: сервер отправляет их вместе и ждёт всех. Ответы — в том же порядке, ошибка одного
/// остальным не мешает. К одному сайту запросы всё равно идут с вежливыми паузами, к разным — одновременно.
pub fn fetch_all(requests: Vec<Request>) -> Result<Vec<Result<Response>>> {
    let bodies: Vec<u8> = requests.iter().flat_map(|r| &r.body).copied().collect();
    let list = requests.into_iter().map(|r| (r.ask, r.body.len() as u32)).collect();
    let (parts, tail) = ask(&Ask::FetchAll { list }, &bodies)?;
    let mut tail = tail.into_iter();
    let one = |p| match p {
        Part::Ok { head: Head { status, url, headers }, len } => {
            Ok(Response { status, url, headers, body: tail.by_ref().take(len as usize).collect() })
        }
        Part::Err(e) => Err(e),
    };
    Ok(serde_json::from_value::<Vec<Part>>(parts)?.into_iter().map(one).collect())
}

#[derive(Clone, Debug, Default)]
pub struct Response {
    pub status: u16,
    /// Адрес после переадресаций
    pub url: String,
    /// Имена — строчными буквами
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}
impl Response {
    pub fn ok(self) -> Result<Self> {
        match self.status {
            200..=299 => Ok(self),
            401 | 403 => Err(Error { text: format!("сайт не пускает ({})", self.status), ..Error::login() }),
            s => fail(format!("сайт ответил {s}")),
        }
    }
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
    pub fn json<T: DeserializeOwned>(&self) -> Result<T> {
        serde_json::from_slice(&self.body).map_err(|e| Error::new(format!("сайт ответил не тем JSON: {e}")))
    }
    /// Строки страницы; ссылки в `href` и `src` становятся полными. См. [`select`].
    pub fn select(&self, rows: &str, fields: &[(&str, &str)]) -> Result<Vec<Row>> {
        run_select(rows, fields, false, Some(&self.url), &self.body)
    }
    /// То же для XML: RSS и подобного.
    pub fn select_xml(&self, rows: &str, fields: &[(&str, &str)]) -> Result<Vec<Row>> {
        run_select(rows, fields, true, Some(&self.url), &self.body)
    }
    /// Есть ли на странице хоть один такой элемент: например, форма входа.
    pub fn has(&self, selector: &str) -> Result<bool> {
        Ok(!self.select(selector, &[])?.is_empty())
    }
}

/// Как в адресах: всё, кроме букв латиницы, цифр и `-._~`, становится `%XX`.
pub fn encode(s: &str) -> String {
    s.bytes().fold(String::new(), |mut out, b| {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(b.into());
        } else {
            out += &format!("%{b:02X}");
        }
        out
    })
}

// ─── Выдача ───

/// Показывает найденное, не дожидаясь конца поиска: позовите после каждой страницы, и человек увидит её сразу.
/// В ответе `search` эти раздачи можно и повторить, и опустить: одинаковые сервер сложит сам.
pub fn found(list: &[Release]) {
    // Показ раньше срока — удобство: сорвись он, раздачи всё равно придут в ответе
    if !list.is_empty() {
        let _ = ask(&Ask::Found { list: list.to_vec() }, &[]);
    }
}

// ─── Разбор страниц ───

/// Строка выдачи: имена полей и найденный текст. Чего не нашлось, того нет.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row(pub BTreeMap<String, String>);
impl Row {
    pub fn get(&self, field: &str) -> Option<String> {
        self.0.get(field).cloned()
    }
    /// Пустая строка, если поля нет.
    pub fn text(&self, field: &str) -> String {
        self.get(field).unwrap_or_default()
    }
    pub fn number(&self, field: &str) -> Option<i64> {
        self.0.get(field)?.chars().filter(char::is_ascii_digit).collect::<String>().parse().ok()
    }
}

/// Разбирает HTML. `rows` — селектор строки, поля — `имя, селектор внутри строки`.
///
/// `a.name` берёт текст, `a.name@href` — атрибут, `@data-id` — атрибут самой строки, пустая строка — весь её текст.
pub fn select(html: &str, rows: &str, fields: &[(&str, &str)]) -> Result<Vec<Row>> {
    run_select(rows, fields, false, None, html.as_bytes())
}
/// То же для XML. Вместо селекторов — имена тегов: `item`, `enclosure@url`, `attr[name=seeders]@value`.
/// Приставка пространства имён не нужна.
pub fn select_xml(xml: &str, rows: &str, fields: &[(&str, &str)]) -> Result<Vec<Row>> {
    run_select(rows, fields, true, None, xml.as_bytes())
}
fn run_select(rows: &str, fields: &[(&str, &str)], xml: bool, base: Option<&str>, text: &[u8]) -> Result<Vec<Row>> {
    let fields = fields.iter().map(|(name, rule)| (name.to_string(), rule.to_string())).collect();
    let (found, _) = ask(&Ask::Select(Select { rows: rows.into(), fields, xml, base: base.map(Into::into) }), text)?;
    Ok(serde_json::from_value::<Vec<_>>(found)?.into_iter().map(Row).collect())
}

// ─── Настройки, память, журнал ───

/// Значение настройки или её `default`; `None` — не заполнена.
pub fn setting<T: DeserializeOwned>(key: &str) -> Result<Option<T>> {
    let (v, _) = ask(&Ask::Setting { key: key.into() }, &[])?;
    if v.is_null() { Ok(None) } else { Ok(Some(serde_json::from_value(v)?)) }
}

/// Под каким входом идёт вызов: способ, а в `login` — ещё имя, пароль и код.
pub fn account() -> Result<Account> {
    Ok(serde_json::from_value(ask(&Ask::Account, &[])?.0)?)
}

fn read<T: DeserializeOwned>(area: Area, key: &str) -> Result<Option<T>> {
    match ask(&Ask::StoreGet { key: key.into(), area }, &[])?.0 {
        Value::String(s) => Ok(Some(serde_json::from_str(&s)?)),
        _ => Ok(None),
    }
}
fn write(area: Area, key: &str, value: Option<String>) -> Result<()> {
    ask(&Ask::StoreSet { key: key.into(), value, area }, &[]).map(drop)
}
/// Память между вызовами: до 1 МБ на плагин. У каждого аккаунта своя: что узнали под одним, под другим не видно.
pub fn store_get<T: DeserializeOwned>(key: &str) -> Result<Option<T>> {
    read(Area::Account, key)
}
pub fn store_set(key: &str, value: &impl Serialize) -> Result<()> {
    write(Area::Account, key, Some(serde_json::to_string(value)?))
}
pub fn store_remove(key: &str) -> Result<()> {
    write(Area::Account, key, None)
}
/// Память о человеке, от имени которого идёт вызов: до 256 КБ. Есть и у тех, кто своего аккаунта не подключал.
/// Вне вызовов от имени человека — ошибка.
pub fn my_get<T: DeserializeOwned>(key: &str) -> Result<Option<T>> {
    read(Area::Person, key)
}
pub fn my_set(key: &str, value: &impl Serialize) -> Result<()> {
    write(Area::Person, key, Some(serde_json::to_string(value)?))
}
pub fn my_remove(key: &str) -> Result<()> {
    write(Area::Person, key, None)
}
/// Общая память, даже когда вызов идёт под своим аккаунтом человека. Личному в ней не место.
pub fn common_get<T: DeserializeOwned>(key: &str) -> Result<Option<T>> {
    read(Area::Common, key)
}
pub fn common_set(key: &str, value: &impl Serialize) -> Result<()> {
    write(Area::Common, key, Some(serde_json::to_string(value)?))
}

/// Тайтлы каталога по названию, до двадцати. Нужен доступ [`Access::Titles`](crate::Access::Titles).
pub fn titles(q: &str) -> Result<Vec<TitleCtx>> {
    Ok(serde_json::from_value(ask(&Ask::Titles { q: q.into() }, &[])?.0)?)
}
/// Тайтл каталога по номеру из [`TitleCtx`] или события.
pub fn title(id: &str) -> Result<Option<TitleCtx>> {
    Ok(serde_json::from_value(ask(&Ask::Title { id: id.into() }, &[])?.0)?)
}

/// Строка в журнале плагина: он виден администратору.
pub fn log(level: Level, text: impl Display) {
    // Журнал не стоит того, чтобы из-за него сорвался вызов
    let _ = ask(&Ask::Log { level, text: text.to_string() }, &[]);
}

/// Миллисекунды с 1970 года.
pub fn now() -> i64 {
    ask(&Ask::Now, &[]).ok().and_then(|(v, _)| v.as_i64()).unwrap_or(0)
}
