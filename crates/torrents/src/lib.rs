//! Торрент-сервис DalyCinema: качает раздачи и отдаёт их файлы потоком, не дожидаясь конца загрузки.
//!
//! О каталоге и людях он ничего не знает: его единственный клиент — сервер DalyCinema. Работает внутри него
//! или отдельным процессом, если задан `DALYCINEMA_TORRENTS_URL`; разницы для сервера нет, говорит он всегда по HTTP.
//! Папка загрузок у них общая: готовые файлы в медиатеку переносит сервер.

pub mod api;
pub mod engine;
mod known;
pub mod storage;

use std::sync::Arc;

pub use engine::{Engine, GUEST, Options, WATCH, parse};

/// Обслуживает запросы, пока не остановят.
pub async fn serve(
    engine: Arc<Engine>,
    listener: tokio::net::TcpListener,
    token: &str,
    stop: impl Future<Output = ()> + Send + 'static,
) -> anyhow::Result<()> {
    let ticker = tokio::spawn(engine.clone().run());
    let done = axum::serve(listener, api::app(engine.clone(), token)).with_graceful_shutdown(stop).into_future();
    let result = done.await;
    ticker.abort();
    engine.stop().await;
    Ok(result?)
}
