//! Живая выдача: Server-Sent Events. Каждый источник показывает найденное, как только ответил.

use std::{
    convert::Infallible,
    pin::Pin,
    task::{Context, Poll},
    time::Duration,
};

use axum::response::sse::{Event, KeepAlive, Sse};
use futures_util::Stream;
use serde::Serialize;
use serde_json::{Value, json};
use tokio::{sync::mpsc, task::JoinHandle};

/// Так часто сервер убеждается, что слушатель ещё на месте
const ALIVE: Duration = Duration::from_secs(5);

/// Кого спросили. Значок есть у плагинов, у своих источников его рисует сайт.
#[derive(Clone, Serialize)]
pub struct Asker {
    pub id: String,
    pub name: String,
    pub icon: Option<String>,
}
#[derive(Clone)]
pub struct Tell(mpsc::Sender<Event>, crate::say::Lang);
impl Tell {
    async fn send(&self, event: &str, mut data: Value) {
        // Поток переводит себя сам: ответ целиком здесь не собрать
        if self.1 != crate::say::Lang::RU {
            crate::tell::walk(&mut data, "", self.1);
        }
        // Не ушло — слушателя больше нет, и работу сейчас прервут
        let _ = self.0.send(Event::default().event(event).data(data.to_string())).await;
    }
    pub async fn start(&self, sources: &[Asker]) {
        self.send("start", json!({"sources": sources})).await;
    }
    pub async fn items(&self, source: &str, items: &impl Serialize, took: Duration) {
        self.send("items", json!({"source": source, "items": items, "tookMs": took.as_millis() as u64})).await;
    }
    pub async fn source(&self, id: &str, state: &str, count: usize, took: Duration, error: Option<String>) {
        self.send("source", json!({"id": id, "state": state, "count": count, "tookMs": took.as_millis() as u64, "error": error})).await;
    }
    /// Осмотрено столько-то из стольких
    pub async fn look(&self, done: usize, total: usize) {
        self.send("look", json!({"done": done, "total": total})).await;
    }
    pub async fn end(&self, data: Value) {
        self.send("end", data).await;
    }
}

struct Live {
    events: mpsc::Receiver<Event>,
    work: JoinHandle<()>,
}
impl Stream for Live {
    type Item = Result<Event, Infallible>;
    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        self.events.poll_recv(cx).map(|e| e.map(Ok))
    }
}
/// Слушатель ушёл — прерывается и работа, а с ней всё, чего ждал только он.
impl Drop for Live {
    fn drop(&mut self) {
        self.work.abort();
    }
}

pub fn stream<F: Future<Output = ()> + Send + 'static>(work: impl FnOnce(Tell) -> F) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let (tell, events) = mpsc::channel(32);
    let work = tokio::spawn(work(Tell(tell, crate::tell::here())));
    Sse::new(Live { events, work }).keep_alive(KeepAlive::new().interval(ALIVE))
}
