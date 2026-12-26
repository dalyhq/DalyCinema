//! Запись обращений к сайтам: её смотрит администратор, когда проверяет источник.

use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use serde::Serialize;

/// Больше на экране не прочесть
const MOST: usize = 200;

/// Одно обращение. Адрес — как есть: секреты из него убирает тот, кто показывает.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Step {
    pub method: String,
    pub url: String,
    /// `None` — ответа не было
    pub status: Option<u16>,
    pub error: Option<String>,
    /// Ждал своей очереди к сайту
    pub wait_ms: u64,
    /// Ждал ответа
    pub took_ms: u64,
    pub bytes: usize,
    /// Ответ был уже известен, сайт не беспокоили
    pub cached: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Trace(Arc<Mutex<Vec<Step>>>);
impl Trace {
    pub fn add(&self, step: Step) {
        let mut all = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if all.len() < MOST {
            all.push(step);
        }
    }
    pub fn steps(&self) -> Vec<Step> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
    /// Записывает всё, что запросит `work`.
    pub async fn around<F: Future>(&self, work: F) -> F::Output {
        NOW.scope(self.clone(), work).await
    }
}

tokio::task_local! {
    static NOW: Trace;
}
/// Запись, если она сейчас идёт.
pub(crate) fn now() -> Option<Trace> {
    NOW.try_with(Clone::clone).ok()
}

pub(crate) fn ms(d: Duration) -> u64 {
    d.as_millis() as u64
}
