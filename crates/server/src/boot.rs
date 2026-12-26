//! Запуск сервера: логи, база с повторами, сигнал остановки.

use std::{io::IsTerminal, str::FromStr, time::Duration};

use anyhow::Context;
use sqlx::{
    PgPool,
    postgres::{PgConnectOptions, PgPoolOptions},
};
use tracing_subscriber::{EnvFilter, Layer, layer::SubscriberExt, util::SubscriberInitExt};

use crate::logs;

/// Транзакция, которая простаивает дольше, обрывается самим Postgres: сеть (провайдеры метаданных)
/// в транзакциях не ждут, а зависшая (отменённый на середине запрос) иначе держала бы строку полосы
/// очереди, и задачи этой полосы не брал бы ни один исполнитель.
const IDLE_IN_TRANSACTION: &str = "60s";

/// Фильтр из DALYCINEMA_LOG; DALYCINEMA_LOG_FORMAT=json — строки JSON для сервера, иначе читаемый вывод.
pub fn init_tracing(default_filter: &str) {
    let filter = std::env::var("DALYCINEMA_LOG")
        .ok()
        .filter(|f| !f.trim().is_empty())
        .and_then(|f| EnvFilter::try_new(f).ok())
        .unwrap_or_else(|| EnvFilter::new(default_filter));
    let json = std::env::var("DALYCINEMA_LOG_FORMAT").is_ok_and(|f| f.trim() == "json");
    let output = tracing_subscriber::fmt::layer();
    let output = if json {
        output.json().flatten_event(true).with_current_span(true).with_span_list(false).boxed()
    } else {
        // Цвета — только в терминале: в файле и в docker logs они превращаются в мусор
        output.with_ansi(std::io::stdout().is_terminal()).boxed()
    };
    tracing_subscriber::registry().with(filter).with(output).with(logs::Memory).init();
}

/// База в compose может подниматься дольше приложения, поэтому пробуем несколько раз.
pub async fn connect(url: &str, max_connections: u32) -> anyhow::Result<PgPool> {
    let options = PgConnectOptions::from_str(url)
        .context("DALYCINEMA_DATABASE_URL is not a valid Postgres URL")?
        .options([("idle_in_transaction_session_timeout", IDLE_IN_TRANSACTION)]);
    let mut attempt = 0;
    loop {
        attempt += 1;
        match PgPoolOptions::new()
            .max_connections(max_connections)
            .acquire_timeout(Duration::from_secs(5))
            .connect_with(options.clone())
            .await
        {
            Ok(pool) => return Ok(pool),
            Err(e) if attempt < 15 => {
                tracing::warn!(attempt, error = %e, "database is not ready, retrying");
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
            Err(e) => return Err(e).context("connect to database"),
        }
    }
}

/// Ctrl+C локально и SIGTERM от docker.
pub async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            s.recv().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
    tracing::info!("shutting down");
}
