//! Домашний агент, который подключён не сюда, а к Хабу: сервер просит Хаб, тот — компьютер человека.
//!
//! Шаг один и тот же, что у собственных агентов ([`crate::agent`]), меняется только дорога. Кто из них пойдёт, решает
//! первый запрос вызова: сначала компьютер из Хаба, потом подключённый по-старому.

use std::{sync::Arc, time::Duration};

use anyhow::Result;
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use dalycinema_indexers::net::{Errand, Fault, Home, Offline, Reply, Zone, plainly_home};
use dalyhub_protocol::agent::{self, Ask, Fetch, HEAD, Head};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use serde_json::Value;
use sqlx::PgPool;
use url::Url;
use uuid::Uuid;

use super::{Hub, Link, Trouble};

/// Спросить, на связи ли компьютер, — дело быстрое: дольше ждать незачем
const ASK: Duration = Duration::from_secs(3);
/// Хаб следит за сроком сам; это — если он о нём забыл
const GRACE: Duration = Duration::from_secs(2);

/// Чей компьютер просить.
pub struct Door {
    pub hub: Arc<Hub>,
    pub db: PgPool,
    /// `None` — общий
    pub user: Option<Uuid>,
}
impl Door {
    /// Есть ли там кому сходить прямо сейчас.
    pub async fn open(&self) -> Option<Courier> {
        let link = self.hub.link()?;
        let sub = match self.user {
            None => None,
            Some(user) => {
                let sub = super::sub(&self.db, &link, user).await.unwrap_or_else(|e| {
                    tracing::error!(error = %e, "cannot tell whose computer to ask");
                    None
                });
                Some(sub?)
            }
        };
        link.can_go(sub, ASK).await.then_some(Courier { link, sub })
    }
}

/// Компьютер из Хаба, через который идёт весь этот вызов.
pub struct Courier {
    link: Arc<Link>,
    sub: Option<Uuid>,
}
impl Courier {
    pub async fn carry(&self, source: &str, e: Errand) -> Result<Reply> {
        let (max, left) = (e.max, e.left + GRACE);
        let fetch = fetch(self.sub, source, &e)?;
        // Брошенное ожидание закрывает и соединение: Хаб отменит запрос у агента
        match tokio::time::timeout(left, self.go(&fetch, max)).await {
            Ok(done) => done,
            Err(_) => Err(Fault::Late.into()),
        }
    }
    async fn go(&self, fetch: &Fetch, max: usize) -> Result<Reply> {
        let offline = || {
            // Узнали только что: следующий вызов пусть спросит заново, а не верит памяти
            self.link.forget_ready();
            anyhow::Error::from(Offline)
        };
        let mut res = match self.link.fetch(fetch).await {
            Ok(r) => r,
            Err(Trouble::Answered(..)) => return Err(Fault::Other.into()),
            Err(_) => return Err(offline()),
        };
        let status = res.status();
        if !status.is_success() {
            let v: Value = res.json().await.unwrap_or_default();
            return match serde_json::from_value::<agent::Fault>(v["fault"].clone()) {
                Ok(agent::Fault::Offline) => Err(offline()),
                Ok(fault) => Err(ours(fault, max).into()),
                // Без причины 502 говорит не Хаб, а прокси перед ним; 404 — человека оттуда убрали
                Err(_) if matches!(status.as_u16(), 404 | 502) => Err(offline()),
                Err(_) => Err(Fault::Other.into()),
            };
        }
        let head = res.headers().get(HEAD).and_then(|h| URL_SAFE_NO_PAD.decode(h.as_bytes().trim_ascii_end()).ok());
        let head: Head = head.and_then(|h| serde_json::from_slice(&h).ok()).ok_or(Fault::Other)?;
        let mut body = Vec::new();
        while let Some(part) = res.chunk().await.map_err(Fault::from)? {
            if body.len() + part.len() > max {
                return Err(ours(agent::Fault::TooBig, max).into());
            }
            body.extend_from_slice(&part);
        }
        Ok(Reply { status: head.status, headers: heard(&head.headers), body })
    }
}

/// Заголовки у агента Хаба — текст UTF-8, а не «байт — символ», как у здешнего: русский адрес в `Location` иначе пропал бы.
fn heard(list: &agent::Headers) -> HeaderMap {
    let one = |(k, v): &(String, String)| Some((HeaderName::try_from(k).ok()?, HeaderValue::from_bytes(v.as_bytes()).ok()?));
    let mut map = HeaderMap::new();
    for (k, v) in list.iter().filter_map(one) {
        map.append(k, v);
    }
    map
}
fn fetch(sub: Option<Uuid>, source: &str, e: &Errand) -> Result<Fetch, Fault> {
    Ok(Fetch {
        sub,
        body: e.step.body.as_ref().map(|b| STANDARD.encode(b)),
        ask: Ask {
            id: 0,
            source: source.into(),
            method: e.step.method.to_string(),
            url: e.step.url.to_string(),
            headers: e.step.headers.iter().map(|(k, v)| (k.to_string(), String::from_utf8_lossy(v.as_bytes()).into_owned())).collect(),
            // Длину для агента Хаб посчитает сам
            body: None,
            hosts: e.hosts.clone(),
            home: at_home(&e.step.url, &e.home)?,
            max: e.max,
            left_ms: e.left.as_millis() as u64,
        },
    })
}
/// Договор Хаба знает только «можно домой» и «нельзя». Имя сайта разрешает агент, поэтому тонкие случаи решаются строго:
/// домашним считается лишь адрес, в котором это написано.
fn at_home(url: &Url, home: &Home) -> Result<bool, Fault> {
    let plainly = |u: &Url| plainly_home(u) == Some(true);
    match home {
        Home::No => Ok(false),
        Home::Yes => Ok(true),
        // Пароль без шифрования наружу не уйдёт
        Home::Only if plainly(url) => Ok(true),
        Home::Only => Err(Fault::Closed { zone: Zone::Public }),
        Home::Like(host) => Ok(Url::parse(&format!("http://{host}/")).is_ok_and(|u| plainly(&u))),
    }
}
fn ours(f: agent::Fault, max: usize) -> Fault {
    match f {
        agent::Fault::Connect { cause } => Fault::Connect { cause },
        agent::Fault::Broken { cause } => Fault::Broken { cause },
        agent::Fault::TooBig => Fault::TooBig { mb: max >> 20 },
        agent::Fault::Late => Fault::Late,
        agent::Fault::Closed => Fault::Closed { zone: Zone::Home },
        agent::Fault::NotAllowed => Fault::Shut { zone: Zone::Home },
        agent::Fault::Busy => Fault::Busy,
        agent::Fault::Offline => Fault::Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn home_is_decided_strictly() {
        let of = |url: &str, home: Home| at_home(&url.parse().unwrap(), &home);
        assert_eq!(of("http://192.168.0.2/", Home::No), Ok(false));
        assert_eq!(of("https://a.example/", Home::Yes), Ok(true));
        assert_eq!(of("http://192.168.0.2/login", Home::Only), Ok(true));
        assert_eq!(of("http://a.example/login", Home::Only), Err(Fault::Closed { zone: Zone::Public }));
        assert_eq!(of("https://a.example/", Home::Like("192.168.0.2:8080".into())), Ok(true));
        assert_eq!(of("https://a.example/", Home::Like("a.example".into())), Ok(false));
    }
}
