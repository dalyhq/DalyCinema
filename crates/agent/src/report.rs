//! Что агент говорит о себе: человеку — строками, приложениям для Mac и Windows — JSON. Ни адресов страниц, ни cookie здесь не бывает.

use std::{io::Write, sync::Mutex};

use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    BadToken,
    Replaced,
    Insecure,
    Unreachable,
    OldAgent,
    OldServer,
}
impl Reason {
    pub fn text(self) -> &'static str {
        match self {
            Self::BadToken => "сервер не принял токен: создайте новый на сайте и настройте агента заново",
            Self::Replaced => "к серверу подключился другой агент; этот вернётся, когда место освободится",
            Self::Insecure => "адрес сервера должен начинаться с https://",
            Self::Unreachable => "сервер не отвечает, пробую снова",
            Self::OldAgent => "сервер новее агента: обновите агента",
            Self::OldServer => "этот сервер ещё не знает о домашнем агенте: обновите сервер",
        }
    }
    /// Само это не пройдёт: сервер отказал, а не пропал.
    pub fn is_refusal(self) -> bool {
        self != Self::Unreachable
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Connecting,
    Online,
    Down(Reason),
}

pub struct Report {
    server: String,
    json: bool,
    last: Mutex<Option<State>>,
}
#[derive(Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum Line<'a> {
    State { state: &'a str, reason: Option<Reason>, server: &'a str },
    Request { source: &'a str, host: &'a str, ok: bool },
}
impl Report {
    pub fn new(server: String, json: bool) -> Self {
        Self { server, json, last: Mutex::default() }
    }
    fn line(&self, line: &Line) {
        let text = serde_json::to_string(line).unwrap_or_default();
        // Читать больше некому
        if writeln!(std::io::stdout(), "{text}").and_then(|()| std::io::stdout().flush()).is_err() {
            std::process::exit(0);
        }
    }
    /// Повторы не нужны: о каждом состоянии говорится один раз.
    pub fn state(&self, now: State) {
        let mut last = self.last.lock().unwrap_or_else(|e| e.into_inner());
        if last.replace(now) == Some(now) {
            return;
        }
        let (state, reason) = match now {
            State::Connecting => ("connecting", None),
            State::Online => ("online", None),
            State::Down(r) => (if r.is_refusal() { "refused" } else { "offline" }, Some(r)),
        };
        if self.json {
            return self.line(&Line::State { state, reason, server: &self.server });
        }
        let text = match now {
            State::Connecting => format!("подключаюсь к {}", self.server),
            State::Online => format!("на связи с {}", self.server),
            State::Down(r) => r.text().to_string(),
        };
        eprintln!("{text}");
    }
    pub fn request(&self, source: &str, host: &str, ok: bool) {
        if self.json {
            self.line(&Line::Request { source, host, ok });
        }
    }
}
