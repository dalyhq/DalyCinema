//! Cookie, которые сервер хранит сам: у каждого источника со входом и у каждого плагина — свои.

use std::{
    io::BufReader,
    sync::{Mutex, MutexGuard},
};

use chrono::{DateTime, Utc};
use cookie_store::CookieStore;
use reqwest::header::{HeaderMap, HeaderValue, SET_COOKIE};
use url::Url;

/// Больше сайту для входа не нужно, а забить базу он не должен
const MAX: usize = 200;
const MAX_VALUE: usize = 8 << 10;

#[derive(Default)]
pub struct Jar(Mutex<Kept>);
#[derive(Default)]
struct Kept {
    store: CookieStore,
    changed: bool,
}

impl Jar {
    /// Из того, что отдал [`Jar::dump`]. Непонятное — то же, что пустое: сервер войдёт заново.
    pub fn load(saved: &str) -> Self {
        let store = cookie_store::serde::json::load_all(BufReader::new(saved.as_bytes())).unwrap_or_default();
        Self(Mutex::new(Kept { store, changed: false }))
    }
    /// Всё вместе с сессионными: для сервера сессия не кончается, когда закрыли браузер.
    pub fn dump(&self) -> String {
        let mut out = Vec::new();
        match cookie_store::serde::json::save_incl_expired_and_nonpersistent(&self.kept().store, &mut out) {
            Ok(()) => String::from_utf8(out).unwrap_or_default(),
            Err(_) => String::new(),
        }
    }
    fn kept(&self) -> MutexGuard<'_, Kept> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// Менялись ли cookie с прошлого вопроса.
    pub fn take_changed(&self) -> bool {
        std::mem::take(&mut self.kept().changed)
    }
    pub fn is_empty(&self) -> bool {
        self.kept().store.iter_unexpired().next().is_none()
    }
    pub fn clear(&self) {
        *self.kept() = Kept { store: CookieStore::default(), changed: true };
    }
    /// Кладёт cookie строкой `a=1; b=2` как выданные сайтом `host`: они действуют и на его поддоменах. Возвращает, сколько взято.
    pub fn put(&self, line: &str, host: &str, until: Option<DateTime<Utc>>) -> usize {
        let Ok(url) = format!("https://{host}/").parse::<Url>() else { return 0 };
        // У адреса и имени из одного слова поддоменов не бывает
        let domain = url.domain().filter(|d| d.contains('.')).map(|d| format!("; Domain={d}")).unwrap_or_default();
        let until = until.map(|t| format!("; Expires={}", t.format("%a, %d %b %Y %H:%M:%S GMT"))).unwrap_or_default();
        let before = self.values().len();
        let pairs =
            line.trim_start_matches("Cookie:").split(';').map(str::trim).filter(|p| p.split_once('=').is_some_and(|(k, _)| !k.is_empty()));
        let headers = pairs.filter_map(|p| HeaderValue::from_str(&format!("{p}; Path=/{domain}{until}")).ok()).map(|v| (SET_COOKIE, v));
        self.keep(&url, &headers.collect());
        self.values().len() - before
    }
    /// Значения, которых не должно быть в текстах для людей.
    pub fn values(&self) -> Vec<String> {
        self.kept().store.iter_any().map(|c| c.value().to_string()).collect()
    }

    /// Когда кончится сессия. Срок пишут не всегда; входа обычно касаются cookie, закрытые от скриптов.
    pub fn ends(&self) -> Option<DateTime<Utc>> {
        let kept = self.kept();
        let until = |c: &cookie_store::Cookie<'_>| match c.expires {
            cookie_store::CookieExpiration::AtUtc(t) => DateTime::from_timestamp(t.unix_timestamp(), 0),
            _ => None,
        };
        let closed = kept.store.iter_unexpired().filter(|c| c.http_only() == Some(true)).filter_map(until).min();
        closed.or_else(|| kept.store.iter_unexpired().filter_map(until).max())
    }

    pub(crate) fn header(&self, url: &Url) -> Option<HeaderValue> {
        let kept = self.kept();
        let all: Vec<String> = kept.store.get_request_values(url).map(|(k, v)| format!("{k}={v}")).collect();
        HeaderValue::from_str(&all.join("; ")).ok().filter(|_| !all.is_empty())
    }
    pub(crate) fn keep(&self, url: &Url, headers: &HeaderMap) {
        let mut kept = self.kept();
        for c in headers.get_all(SET_COOKIE).iter().filter_map(|v| v.to_str().ok()).filter(|c| c.len() <= MAX_VALUE) {
            if kept.store.iter_any().count() < MAX && kept.store.parse(c, url).is_ok() {
                kept.changed = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cookies_stay_with_their_site() {
        let jar = Jar::default();
        let url = |s: &str| s.parse::<Url>().unwrap();
        let mut h = HeaderMap::new();
        h.append(SET_COOKIE, HeaderValue::from_static("sid=abc; Path=/; HttpOnly"));
        h.append(SET_COOKIE, HeaderValue::from_static("all=1; Domain=films.example; Secure"));
        h.append(SET_COOKIE, HeaderValue::from_static("alien=1; Domain=other.example"));
        jar.keep(&url("https://www.films.example/login"), &h);
        assert!(jar.take_changed() && !jar.take_changed());
        let sent = |jar: &Jar, u: &str| {
            let mut all: Vec<String> =
                jar.header(&url(u)).map(|v| v.to_str().unwrap().split("; ").map(str::to_string).collect()).unwrap_or_default();
            all.sort();
            all
        };
        for jar in [&jar, &Jar::load(&jar.dump())] {
            assert_eq!(sent(jar, "https://www.films.example/"), ["all=1", "sid=abc"]);
            assert_eq!(sent(jar, "https://films.example/"), ["all=1"]);
            assert_eq!(sent(jar, "http://www.films.example/"), ["sid=abc"]);
            assert!(sent(jar, "https://other.example/").is_empty());
        }
        let given = Jar::default();
        assert_eq!(given.put("a=1; b=2=3; мусор", "films.example", DateTime::from_timestamp(4_000_000_000, 0)), 2);
        assert_eq!(sent(&given, "https://www.films.example/"), ["a=1", "b=2=3"]);
        assert!(sent(&given, "https://other.example/").is_empty() && given.ends() == DateTime::from_timestamp(4_000_000_000, 0));
        assert!(given.put("a=1", "127.0.0.1", None) == 1 && sent(&given, "http://127.0.0.1:80/") == ["a=1"]);
        jar.clear();
        assert!(jar.is_empty() && Jar::load("не то").is_empty());
    }
}
