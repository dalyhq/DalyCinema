//! Разговор сервера с домашним агентом: что лежит в сообщениях. Как они ходят, здесь не знают.
//!
//! Договор версии 1. Соединение открывает агент: WebSocket `GET /api/agent/live` с `Authorization: Bearer dca_…`.
//!
//! 1. Агент представляется — [`Up::Hello`], сервер отвечает [`Down::Welcome`] или закрывает соединение с кодом из [`close`].
//! 2. Сервер просит сделать шаг — [`Down::Ask`]; если у запроса есть тело, следом идут его куски.
//! 3. Агент отвечает [`Up::Head`], кусками тела и [`Up::End`] — или [`Up::Fault`], когда угодно. [`Down::Stop`] отменяет шаг.
//!
//! Сообщения — JSON в текстовых кадрах, куски тел — двоичные кадры: номер шага (четыре байта, старший первым) и не больше
//! [`CHUNK`] байт. Куски разных шагов идут вперемежку, поэтому большой ответ не задерживает остальные. Незнакомое сообщение
//! пропускается: так новая сторона понимает старую. Живость проверяет сервер обычными кадрами ping.

use std::time::Duration;

use bytes::{BufMut, Bytes, BytesMut};
use reqwest::{
    Method,
    header::{HeaderMap, HeaderName, HeaderValue},
};
use serde::{Deserialize, Serialize};

use crate::net::{Errand, Fault, Home, Step};

pub const VERSION: u32 = 1;
pub const PATH: &str = "/api/agent/live";
/// Меняет короткий код с сайта на токен
pub const PAIR: &str = "/api/agent/pair";
pub const TOKEN: &str = "dca_";
pub const CHUNK: usize = 64 << 10;
/// Самое большое сообщение
pub const MAX_MESSAGE: usize = 1 << 20;
/// Чаще сервер не пингует; молчит втрое дольше — связи нет
pub const PING: Duration = Duration::from_secs(3);

/// Почему сервер закрыл соединение.
pub mod close {
    /// Подключился другой агент
    pub const REPLACED: u16 = 4001;
    /// Агент говорит на версии, которую сервер уже не понимает
    pub const OLD_AGENT: u16 = 4002;
    /// Токен отозван
    pub const REVOKED: u16 = 4003;
}

/// Заголовки как есть: байт — символ, поэтому не теряется и то, что не UTF-8.
pub type Headers = Vec<(String, String)>;
pub fn headers(map: &HeaderMap) -> Headers {
    map.iter().map(|(k, v)| (k.to_string(), v.as_bytes().iter().map(|b| *b as char).collect())).collect()
}
pub fn header_map(list: &Headers) -> HeaderMap {
    let one = |(k, v): &(String, String)| {
        let raw: Option<Vec<u8>> = v.chars().map(|c| u8::try_from(c).ok()).collect();
        Some((HeaderName::try_from(k).ok()?, HeaderValue::from_bytes(&raw?).ok()?))
    };
    let mut map = HeaderMap::new();
    for (k, v) in list.iter().filter_map(one) {
        map.append(k, v);
    }
    map
}

/// От агента серверу.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Up {
    Hello {
        protocol: u32,
        version: String,
        /// Как назвать этот компьютер человеку
        name: String,
        os: String,
        home_network: bool,
        this_computer: bool,
        /// Сколько шагов он делает сразу
        at_once: usize,
        /// Его уже вытеснили: место он займёт, только если оно свободно
        #[serde(default)]
        spare: bool,
    },
    Head {
        id: u32,
        status: u16,
        headers: Headers,
    },
    End {
        id: u32,
    },
    Fault {
        id: u32,
        fault: Fault,
    },
    #[serde(other)]
    Other,
}

/// От сервера агенту.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Down {
    Welcome {
        protocol: u32,
        /// Агент служит одному человеку: домашняя сеть и сам компьютер закрыты, что бы ни было в его настройках
        #[serde(default)]
        own: bool,
    },
    Ask(Ask),
    Stop {
        id: u32,
    },
    #[serde(other)]
    Other,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Ask {
    pub id: u32,
    /// Название источника или плагина: его видит человек за этим компьютером
    pub source: String,
    pub method: String,
    pub url: String,
    pub headers: Headers,
    /// Сколько байт тела придёт следом; `None` — тела нет
    pub body: Option<usize>,
    pub hosts: Vec<String>,
    pub home: Home,
    pub max: usize,
    pub left_ms: u64,
}
impl Ask {
    pub fn new(id: u32, source: &str, e: &Errand) -> Self {
        Self {
            id,
            source: source.into(),
            method: e.step.method.to_string(),
            url: e.step.url.to_string(),
            headers: headers(&e.step.headers),
            body: e.step.body.as_ref().map(Bytes::len),
            hosts: e.hosts.clone(),
            home: e.home.clone(),
            max: e.max,
            left_ms: e.left.as_millis() as u64,
        }
    }
    /// `None` — такого запроса не бывает.
    pub fn errand(self, body: Bytes) -> Option<Errand> {
        let step = Step {
            method: Method::from_bytes(self.method.as_bytes()).ok()?,
            url: self.url.parse().ok()?,
            headers: header_map(&self.headers),
            body: self.body.map(|_| body),
        };
        Some(Errand { step, hosts: self.hosts, home: self.home, max: self.max, left: Duration::from_millis(self.left_ms) })
    }
}

/// Кусок тела → двоичный кадр.
pub fn pack(id: u32, chunk: &[u8]) -> Bytes {
    let mut out = BytesMut::with_capacity(4 + chunk.len());
    out.put_u32(id);
    out.put_slice(chunk);
    out.freeze()
}
pub fn unpack(mut frame: Bytes) -> Option<(u32, Bytes)> {
    let id = u32::from_be_bytes(*frame.first_chunk::<4>()?);
    Some((id, frame.split_off(4)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_travel_whole() {
        let mut headers = HeaderMap::new();
        headers.append("set-cookie", HeaderValue::from_static("a=1"));
        headers.append("set-cookie", HeaderValue::from_static("b=2"));
        headers.insert("location", HeaderValue::from_bytes("/фильм".as_bytes()).unwrap());
        let step = Step { method: Method::POST, url: "https://a.example/x?q=1".parse().unwrap(), headers, body: Some("тело".into()) };
        let errand =
            Errand { step, hosts: vec!["a.example".into()], home: Home::Like("a.example".into()), max: 7, left: Duration::from_secs(3) };
        let text = serde_json::to_string(&Down::Ask(Ask::new(5, "Источник", &errand))).unwrap();
        let Ok(Down::Ask(ask)) = serde_json::from_str(&text) else { panic!("{text}") };
        assert_eq!(ask.id, 5);
        let back = ask.errand("тело".into()).unwrap();
        assert_eq!((&back.step.headers, &back.step.url, &back.step.body), (&errand.step.headers, &errand.step.url, &errand.step.body));
        assert_eq!((back.home, back.hosts, back.max, back.left), (errand.home, errand.hosts, 7, errand.left));
    }

    #[test]
    fn unknown_messages_are_skipped() {
        assert!(matches!(serde_json::from_str(r#"{"type":"dance","id":1}"#), Ok(Down::Other)));
        assert!(matches!(serde_json::from_str(r#"{"type":"dance","id":1}"#), Ok(Up::Other)));
        assert_eq!(unpack(pack(7, b"ab")), Some((7, Bytes::from_static(b"ab"))));
        assert_eq!(unpack(Bytes::from_static(b"abc")), None);
    }
}
