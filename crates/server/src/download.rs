//! Большой файл из интернета: с докачкой и проверкой контрольной суммы. Кому он нужен — модель поиска и выпуски приложений.

use std::{path::Path, time::Duration};

use anyhow::{bail, ensure};
use reqwest::{StatusCode, header::RANGE};
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

const SILENCE: Duration = Duration::from_secs(60);
const ATTEMPTS: usize = 4;

pub struct File<'a> {
    pub url: &'a str,
    pub name: &'a str,
    pub size: u64,
    /// Строчными буквами
    pub sha256: &'a str,
}

/// Один файл. Обрыв продолжается с того же места, сумма считается на ходу.
pub async fn get(http: &reqwest::Client, f: &File<'_>, to: &Path, mut tell: impl FnMut(u64)) -> anyhow::Result<()> {
    let mut out = tokio::fs::File::create(to).await?;
    let (mut hash, mut have) = (Sha256::new(), 0u64);
    let mut last = None;
    for attempt in 0..ATTEMPTS {
        if attempt > 0 {
            tokio::time::sleep(Duration::from_secs(1 << attempt)).await;
        }
        // Общий срок запроса здесь ни при чём: файл большой, а тишину меряем сами
        let mut ask = http.get(f.url).timeout(Duration::from_secs(6 * 3600));
        if have > 0 {
            ask = ask.header(RANGE, format!("bytes={have}-"));
        }
        let mut res = match tokio::time::timeout(SILENCE, ask.send()).await {
            Ok(Ok(r)) if r.status().is_success() => r,
            Ok(Ok(r)) if r.status().is_client_error() && r.status() != StatusCode::TOO_MANY_REQUESTS => {
                bail!("источник файла ответил {}", r.status().as_u16())
            }
            Ok(Ok(r)) => {
                last = Some(format!("источник файла ответил {}", r.status().as_u16()));
                continue;
            }
            Ok(Err(e)) => {
                last = Some(format!("источник файла не ответил: {}", e.without_url()));
                continue;
            }
            Err(_) => {
                last = Some("источник файла не отвечает".into());
                continue;
            }
        };
        if have > 0 && res.status() != StatusCode::PARTIAL_CONTENT {
            // Продолжать источник не умеет: сначала
            out = tokio::fs::File::create(to).await?;
            (hash, have) = (Sha256::new(), 0);
        }
        last = loop {
            match tokio::time::timeout(SILENCE, res.chunk()).await {
                Ok(Ok(Some(bytes))) => {
                    have += bytes.len() as u64;
                    ensure!(have <= f.size, "{}: файл больше, чем должен быть", f.name);
                    hash.update(&bytes);
                    out.write_all(&bytes).await?;
                    // Кто-то может уже читать этот файл: сказанное должно лежать на диске
                    out.flush().await?;
                    tell(have);
                }
                Ok(Ok(None)) => break None,
                Ok(Err(e)) => break Some(format!("связь оборвалась: {}", e.without_url())),
                Err(_) => break Some("источник файла замолчал".into()),
            }
        };
        if have == f.size {
            out.sync_all().await?;
            ensure!(hex::encode(hash.finalize()) == f.sha256, "{}: контрольная сумма не сошлась", f.name);
            return Ok(());
        }
    }
    bail!("{}", last.unwrap_or_else(|| format!("{}: файл пришёл не целиком", f.name)))
}
