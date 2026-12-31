//! Журнал сервера для страницы управления: последние записи из памяти, без секретов.

use std::{
    collections::VecDeque,
    fmt::Write,
    sync::{LazyLock, Mutex, MutexGuard, RwLock},
};

use chrono::{DateTime, Utc};
use regex::{Captures, Regex};
use serde::Serialize;
use tracing::{
    Event, Level, Subscriber,
    field::{Field, Visit},
};
use tracing_subscriber::{Layer, layer::Context};

use crate::Config;

const KEEP: usize = 5000;
const LONG: usize = 2000;

#[derive(Clone, Debug, Serialize)]
pub struct Line {
    /// Время записи — оно же её номер: двух одинаковых не бывает
    pub at: DateTime<Utc>,
    pub level: &'static str,
    pub target: String,
    pub text: String,
}

static RING: Mutex<VecDeque<Line>> = Mutex::new(VecDeque::new());
static SECRETS: RwLock<Vec<String>> = RwLock::new(Vec::new());

fn ring() -> MutexGuard<'static, VecDeque<Line>> {
    RING.lock().unwrap_or_else(|e| e.into_inner())
}

/// Собственные секреты сервера известны дословно: их вырезаем отовсюду.
pub fn hide(c: &Config) {
    let password = url::Url::parse(&c.database_url).ok().and_then(|u| u.password().map(str::to_string));
    let all = [
        c.admin_password.clone(),
        c.tmdb_key.clone(),
        c.oidc.as_ref().and_then(|o| o.client_secret.clone()),
        c.hub.as_ref().map(|h| h.token.clone()),
        c.torrents.as_ref().map(|t| t.1.clone()),
        Some(hex::encode(&c.secret_key)),
        password,
    ];
    // Пароль базы для разработки бывает обычным словом: вырезать его значило бы испортить весь журнал
    hide_more(all.into_iter().flatten().filter(|s| s.len() >= 12));
}
/// Секреты, которые стали известны на ходу.
pub fn hide_more(new: impl IntoIterator<Item = String>) {
    let mut all = SECRETS.write().unwrap_or_else(|e| e.into_inner());
    for s in new {
        if !all.contains(&s) {
            all.push(s);
        }
    }
}

static RULES: LazyLock<Vec<(Regex, &str)>> = LazyLock::new(|| {
    [
        // Параметры адреса: ключи источников, коды входа
        (r#"([?&][\w.\[\]-]+=)[^&\s"'<>)]+"#, "$1•••"),
        (r"(?i)\b(bearer|basic)\s+[\w.~+/=-]+", "$1 •••"),
        // Имя и пароль в адресе
        (r"(://)[^/\s@]+@", "$1•••@"),
        (r#"(?i)\b([\w-]*(?:password|passkey|token|secret|api_?key|cookie|authorization)[\w-]*["']?\s*[:=]\s*["']?)[^\s"',;}&]+"#, "$1•••"),
        (r"\b(dck_|dhb_|dhs_|dham_|dhd_|dhr_|v1\.)[\w-]+", "$1•••"),
    ]
    .into_iter()
    .filter_map(|(r, to)| Some((Regex::new(r).ok()?, to)))
    .collect()
});
static LONG_WORD: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"[A-Za-z0-9_-]{24,}").ok());

/// Похоже ли слово на случайное: ключ, код, хеш. Номера строк базы и названия через дефис — нет.
fn random(word: &str) -> bool {
    if word.len() == 36 && uuid::Uuid::try_parse(word).is_ok() {
        return false;
    }
    let class = |c: char| {
        if c.is_ascii_digit() {
            0
        } else if c.is_ascii_uppercase() {
            1
        } else {
            2
        }
    };
    let solid: Vec<u8> = word.chars().filter(char::is_ascii_alphanumeric).map(class).collect();
    let turns = solid.windows(2).filter(|w| w[0] != w[1]).count();
    // Столько же символов в кодах и токенах самого сервера. Цифр в таком коде может не оказаться
    let mixed = [1, 2].iter().all(|c| solid.contains(c));
    if word.len() == 43 && mixed && (word.len() - solid.len() <= 4 || turns * 4 >= solid.len()) {
        return true;
    }
    if !solid.contains(&0) {
        return false;
    }
    let run = word
        .split(['-', '_'])
        .any(|p| p.len() >= 24 && p.chars().any(|c| c.is_ascii_alphabetic()) && p.chars().any(|c| c.is_ascii_digit()));
    run || turns * 100 >= solid.len() * 42
}

/// Текст без секретов.
pub fn clean(text: &str) -> String {
    let mut out = text.to_string();
    for s in SECRETS.read().unwrap_or_else(|e| e.into_inner()).iter() {
        out = out.replace(s.as_str(), "•••");
    }
    for (rule, to) in RULES.iter() {
        out = rule.replace_all(&out, *to).into_owned();
    }
    if let Some(r) = &*LONG_WORD {
        out = r.replace_all(&out, |c: &Captures| if random(&c[0]) { "•••".to_string() } else { c[0].to_string() }).into_owned();
    }
    out
}

/// Слой tracing, который складывает записи в память.
pub struct Memory;

#[derive(Default)]
struct Text {
    message: String,
    fields: String,
}
impl Visit for Text {
    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "message" {
            self.message = value.into();
        } else {
            let _ = write!(self.fields, " {}={value}", field.name());
        }
    }
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        self.record_str(field, &format!("{value:?}"));
    }
}

impl<S: Subscriber> Layer<S> for Memory {
    fn on_event(&self, event: &Event<'_>, _: Context<'_, S>) {
        let mut t = Text::default();
        event.record(&mut t);
        let mut text = clean(&format!("{}{}", t.message, t.fields));
        if let Some((cut, _)) = text.char_indices().nth(LONG) {
            text.truncate(cut);
            text.push('…');
        }
        let m = event.metadata();
        push(name(*m.level()), m.target(), text);
    }
}
fn push(level: &'static str, target: &str, text: String) {
    let mut ring = ring();
    // До микросекунды: столько же переживает JSON и столько хранит Postgres
    let now = DateTime::from_timestamp_micros(Utc::now().timestamp_micros()).unwrap_or_else(Utc::now);
    let at = ring.back().map_or(now, |l| now.max(l.at + chrono::TimeDelta::microseconds(1)));
    ring.push_back(Line { at, level, target: target.into(), text });
    if ring.len() > KEEP {
        ring.pop_front();
    }
}

fn name(l: Level) -> &'static str {
    match l {
        Level::ERROR => "error",
        Level::WARN => "warn",
        Level::INFO => "info",
        Level::DEBUG => "debug",
        Level::TRACE => "trace",
    }
}
const LEVELS: [&str; 5] = ["error", "warn", "info", "debug", "trace"];
pub fn known(level: &str) -> bool {
    LEVELS.contains(&level)
}

pub struct Ask<'a> {
    /// Не менее важные, чем этот уровень
    pub level: Option<&'a str>,
    pub q: Option<&'a str>,
    pub before: Option<DateTime<Utc>>,
    pub after: Option<DateTime<Utc>>,
}
/// Свежие — первыми. Второе — есть ли записи старше отданных.
pub fn read(ask: &Ask, limit: usize) -> (Vec<Line>, bool) {
    let rank = |l: &str| LEVELS.iter().position(|x| *x == l).unwrap_or(LEVELS.len());
    let q = ask.q.map(|q| q.trim().to_lowercase()).filter(|q| !q.is_empty());
    let mut lines: Vec<Line> = ring()
        .iter()
        .rev()
        .filter(|l| ask.before.is_none_or(|t| l.at < t) && ask.after.is_none_or(|t| l.at > t))
        .filter(|l| ask.level.is_none_or(|min| rank(l.level) <= rank(min)))
        .filter(|l| q.as_ref().is_none_or(|q| l.text.to_lowercase().contains(q) || l.target.to_lowercase().contains(q)))
        .take(limit + 1)
        .cloned()
        .collect();
    let more = lines.len() > limit;
    lines.truncate(limit);
    (lines, more)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_do_not_reach_the_log() {
        assert_eq!(RULES.len(), 5);
        for (text, hidden) in [
            ("GET https://a.example/api?t=search&apikey=qwerty12", "qwerty12"),
            ("https://ada:hunter@a.example/x", "hunter"),
            ("Authorization: Bearer abc.def", "abc.def"),
            ("cookie=uid; api_key: \"zzz\"", "zzz"),
            ("code Zp3Yk0vQ8mN1sT6uW2xR5aB9cD4eF7gH-iJkLmNoPqR is wrong", "Zp3Yk0vQ8"),
            ("code ZpkYkOvQxmNbsTguWcxRaBtcDveFsgHLiJkLmNoPqRw has no digits", "ZpkYkOvQ"),
            ("code Zp-Yk_vQ-mN_sT-uW_xR-aB_cD-eF_gH-JkLmNoPqRs has many dashes", "Zp-Yk_vQ"),
            ("hash 0a1b2c3d4e5f60718293a4b5c6d7e8f901234567", "0a1b2c"),
            ("key dck_abc", "dck_abc"),
            ("hub dhb_abc and dhs_def", "dhb_abc"),
        ] {
            assert!(!clean(text).contains(hidden), "{}", clean(text));
        }
        for text in [
            "title 019f1c5e-7a3b-7c1d-8e2f-0a1b2c3d4e5f refreshed",
            "Quiet-Harbour-2024-1080p-WEB-DL-Example-Group is ready",
            "address=127.0.0.1:8500 public_url=http://localhost:3500 listening",
        ] {
            assert_eq!(clean(text), text);
        }
        for _ in 0..5000 {
            let code = crate::crypto::random_token().unwrap();
            assert!(!clean(&format!("x {code} y")).contains(&code), "{code}");
        }
    }

    #[test]
    fn log_is_paged_in_both_directions() {
        for n in 0..5 {
            push(if n == 3 { "error" } else { "info" }, "paging", format!("line {n}"));
        }
        let ask = Ask { level: None, q: Some("paging"), before: None, after: None };
        let (first, more) = read(&ask, 2);
        assert!(more && first[0].text == "line 4" && first[1].text == "line 3");
        let (rest, more) = read(&Ask { before: Some(first[1].at), ..ask }, 10);
        assert_eq!((rest.len(), more), (3, false));
        let (new, _) = read(&Ask { level: None, q: Some("paging"), before: None, after: Some(first[1].at) }, 10);
        assert_eq!(new.len(), 1);
        assert_eq!(read(&Ask { level: Some("warn"), q: Some("paging"), before: None, after: None }, 10).0.len(), 1);
    }
}
