//! Очередь к провайдеру: не больше стольких запросов сразу, а попросил подождать — ждут все.

use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

use anyhow::{Context, bail};
use reqwest::{RequestBuilder, Response, StatusCode, header::RETRY_AFTER};
use tokio::sync::Semaphore;

/// Дольше человек ждать не станет: лучше ответить без этих данных
const PATIENCE: Duration = Duration::from_secs(5);

pub struct Gate {
    slots: Semaphore,
    until: Mutex<Option<Instant>>,
}

impl Gate {
    pub const fn new(slots: usize) -> Self {
        Self { slots: Semaphore::const_new(slots), until: Mutex::new(None) }
    }

    /// Адреса в ошибке нет: в нём бывает ключ.
    pub async fn send(&self, req: RequestBuilder) -> anyhow::Result<Response> {
        for _ in 0..3 {
            let _slot = self.slots.acquire().await?;
            let wait = self.until.lock().unwrap_or_else(|e| e.into_inner()).map(|t| t.saturating_duration_since(Instant::now()));
            if let Some(wait) = wait.filter(|w| !w.is_zero()) {
                if wait > PATIENCE {
                    bail!("provider asked to wait {} s", wait.as_secs());
                }
                tokio::time::sleep(wait).await;
            }
            let res = req.try_clone().context("request cannot be repeated")?.send().await.map_err(reqwest::Error::without_url)?;
            if res.status() != StatusCode::TOO_MANY_REQUESTS {
                return Ok(res);
            }
            let pause = res.headers().get(RETRY_AFTER).and_then(|v| v.to_str().ok()?.parse().ok()).unwrap_or(1_u64).clamp(1, 120);
            *self.until.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now() + Duration::from_secs(pause));
        }
        bail!("provider keeps answering 429")
    }
}

#[cfg(test)]
mod tests {
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    use super::*;

    /// Отвечает по очереди заготовленным и считает, сколько раз спросили.
    async fn server(answers: Vec<String>) -> (String, tokio::task::JoinHandle<usize>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let task = tokio::spawn(async move {
            let mut asked = 0;
            for a in answers {
                let Ok(Ok((mut s, _))) = tokio::time::timeout(Duration::from_secs(3), listener.accept()).await else { break };
                let _ = s.read(&mut [0; 4096]).await;
                asked += 1;
                let _ = s.write_all(format!("HTTP/1.1 {a}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n").as_bytes()).await;
            }
            asked
        });
        (url, task)
    }

    #[tokio::test]
    async fn waits_as_long_as_asked() {
        let gate = Gate::new(2);
        let (url, asked) = server(vec!["429 Slow\r\nretry-after: 1".into(), "200 OK".into()]).await;
        let started = Instant::now();
        let res = gate.send(reqwest::Client::new().get(url)).await.unwrap();
        assert!(res.status().is_success() && started.elapsed() >= Duration::from_millis(900));
        assert_eq!(asked.await.unwrap(), 2);
    }

    #[tokio::test]
    async fn long_pause_is_for_everyone() {
        let gate = Gate::new(2);
        let (url, asked) = server(vec!["429 Slow\r\nretry-after: 60".into(), "200 OK".into()]).await;
        let http = reqwest::Client::new();
        assert!(gate.send(http.get(&url)).await.is_err());
        assert!(gate.send(http.get(&url)).await.is_err(), "пауза ещё идёт");
        assert_eq!(asked.await.unwrap(), 1);
    }
}
