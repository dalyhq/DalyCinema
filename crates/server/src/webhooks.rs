//! Вебхуки: те же события, что в уведомлениях, — в Discord, Telegram или своей программе.
//!
//! Адрес вебхука — секрет: он не попадает ни в журнал, ни в ответы, ни в текст ошибки.

use std::{
    collections::HashMap,
    error::Error,
    sync::{Arc, LazyLock, Mutex},
    time::Duration,
};

use anyhow::{Context, bail, ensure};
use dalycinema_plugin::Event as Heard;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use url::Url;
use uuid::Uuid;

use crate::{
    AppState,
    images::url as image,
    notices::{self, Event},
    plugins,
    say::Lang,
    secrets,
};

const TIMEOUT: Duration = Duration::from_secs(10);
const PAUSE: Duration = Duration::from_secs(5);
/// Больше ждущих событий у одного вебхука не копим: он всё равно не отвечает
const QUEUE: usize = 100;
/// У каждого вебхука своя очередь: события идут по порядку, а молчащий не задерживает остальных.
static QUEUES: LazyLock<Mutex<HashMap<Uuid, Arc<tokio::sync::Mutex<()>>>>> = LazyLock::new(Mutex::default);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "text", rename_all = "lowercase")]
pub enum Format {
    Json,
    Discord,
    Telegram,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    /// Вид события; у проверки — test
    pub kind: Value,
    pub title: String,
    pub text: String,
    pub url: String,
    pub image: Option<String>,
    pub title_id: Option<Uuid>,
    pub at: chrono::DateTime<chrono::Utc>,
}

fn body(format: Format, chat: Option<&str>, m: &Message) -> Value {
    match format {
        Format::Json => json!(m),
        Format::Discord => json!({
            // Название и просьба — чужой текст: звать ими людей нельзя
            "allowed_mentions": {"parse": []},
            "embeds": [{"title": m.title.chars().take(250).collect::<String>(), "description": m.text, "url": m.url}],
        }),
        Format::Telegram => {
            json!({"chat_id": chat, "text": format!("{}\n{}\n{}", m.title, m.text, m.url), "link_preview_options": {"is_disabled": true}})
        }
    }
}

/// Проверяет адрес до сохранения. Имя, которое ведёт в домашнюю сеть, остановит отправка.
pub fn check(url: &Url, home: bool) -> anyhow::Result<()> {
    ensure!(url.scheme() == "https" || home && url.scheme() == "http", "нужен адрес https");
    ensure!(url.username().is_empty() && url.password().is_none(), "имя и пароль в адресе не поддерживаются");
    dalycinema_indexers::client(url, home).ok().context("адрес ведёт в домашнюю сеть")?;
    Ok(())
}

async fn post(url: &str, home: bool, body: &Value) -> anyhow::Result<()> {
    let url: Url = url.parse().ok().context("неверный адрес")?;
    check(&url, home)?;
    let sent = dalycinema_indexers::client(&url, home)?
        .post(url)
        .timeout(TIMEOUT)
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .body(body.to_string())
        .send()
        .await;
    match sent {
        Ok(r) if r.status().is_success() => Ok(()),
        // Переадресации не выполняются: они увели бы куда угодно
        Ok(r) if r.status().is_redirection() => bail!("вместо приёма — переадресация ({})", r.status().as_u16()),
        Ok(r) => bail!("ответ {}", r.status().as_u16()),
        Err(e) if e.is_timeout() => bail!("не ответил за {} секунд", TIMEOUT.as_secs()),
        Err(e) => {
            let e = e.without_url();
            let mut cause: &dyn Error = &e;
            while let Some(next) = cause.source() {
                cause = next;
            }
            bail!("не получилось соединиться ({cause})")
        }
    }
}

#[derive(sqlx::FromRow)]
pub struct Hook {
    pub id: Uuid,
    url: String,
    format: Format,
    chat_id: Option<String>,
}

/// Отправляет и записывает исход. `again` — повторить один раз, если не вышло.
pub async fn deliver(st: &AppState, h: &Hook, m: &Message, again: bool) -> Option<String> {
    let body = body(h.format, h.chat_id.as_deref(), m);
    // После смены ключа сервера адрес придётся ввести заново
    let url = st.vault.open(&secrets::place("webhook", h.id, "url"), &h.url).unwrap_or_default();
    let mut done = post(&url, st.config.webhooks_home, &body).await;
    if done.is_err() && again {
        tokio::time::sleep(PAUSE).await;
        done = post(&url, st.config.webhooks_home, &body).await;
    }
    let error = done.err().map(|e| e.to_string());
    if let Some(error) = &error {
        tracing::warn!(webhook = %h.id, error, "webhook failed");
    }
    if let Err(e) = sqlx::query("UPDATE webhooks SET last_error = $2 WHERE id = $1").bind(h.id).bind(&error).execute(&st.db).await {
        tracing::error!(error = %e, "cannot save webhook state");
    }
    error
}

/// Отдаёт событие вебхукам и не ждёт их.
pub fn fire(st: &AppState, e: Event) {
    let st = st.clone();
    tokio::spawn(async move {
        if let Err(e) = send(&st, e).await {
            tracing::error!(error = format!("{e:#}"), "webhooks");
        }
    });
}
async fn send(st: &AppState, e: Event) -> anyhow::Result<()> {
    let hooks: Vec<Hook> = sqlx::query_as("SELECT id, url, format, chat_id FROM webhooks WHERE enabled AND $1 = ANY(events)")
        .bind(e.kind)
        .fetch_all(&st.db)
        .await?;
    let listeners = plugins::listeners(&st.db).await?;
    if hooks.is_empty() && listeners.is_empty() {
        return Ok(());
    }
    let title: Option<(String, Option<Uuid>)> =
        sqlx::query_as("SELECT title, poster_id FROM titles WHERE id = $1").bind(e.title).fetch_optional(&st.db).await?;
    let (name, poster) = title.unzip();
    let lang = Lang::find(&st.settings().await?.metadata_lang).unwrap_or(Lang::RU);
    let (title, text) = notices::words(e.kind, name, &e.data, lang);
    let full = |path: String| format!("{}{path}", st.config.public_url);
    let m = Message {
        kind: json!(e.kind),
        title,
        text,
        url: full(notices::href(e.title, &e.data)),
        image: image(poster.flatten()).map(full),
        title_id: e.title,
        at: chrono::Utc::now(),
    };
    for p in listeners {
        let kind = m.kind.as_str().unwrap_or_default().to_string();
        let (title, text, url, image) = (m.title.clone(), m.text.clone(), m.url.clone(), m.image.clone());
        plugins::tell(st, p, Heard { kind, title, text, url, image, title_id: m.title_id.map(|t| t.to_string()), at: m.at.to_rfc3339() });
    }
    for h in hooks {
        let queue = QUEUES.lock().unwrap_or_else(|e| e.into_inner()).entry(h.id).or_default().clone();
        if Arc::strong_count(&queue) > QUEUE {
            tracing::warn!(webhook = %h.id, "webhook is too slow, event dropped");
            continue;
        }
        let (st, m) = (st.clone(), m.clone());
        tokio::spawn(async move {
            let _turn = queue.lock().await;
            deliver(&st, &h, &m, true).await;
        });
    }
    Ok(())
}

/// Пробное сообщение: ответ нужен сразу, поэтому без повтора.
pub async fn test(st: &AppState, id: Uuid) -> crate::error::AppResult<Option<String>> {
    let h: Hook = sqlx::query_as("SELECT id, url, format, chat_id FROM webhooks WHERE id = $1").bind(id).fetch_one(&st.db).await?;
    let m = Message {
        kind: json!("test"),
        title: st.settings().await?.server_name,
        text: "Проверка связи".into(),
        url: st.config.public_url.clone(),
        image: None,
        title_id: None,
        at: chrono::Utc::now(),
    };
    Ok(deliver(st, &h, &m, false).await)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notices::Kind;

    #[test]
    fn only_https_and_only_outside() {
        let ok = |url: &str, home| check(&url.parse().unwrap(), home).is_ok();
        assert!(ok("https://hooks.example/x", false));
        for url in [
            "http://hooks.example/x",
            "https://127.0.0.1/x",
            "https://192.168.1.1/x",
            "https://[::1]/x",
            "https://me:pw@hooks.example/x",
            "ftp://hooks.example/",
        ] {
            assert!(!ok(url, false), "{url}");
        }
        assert!(ok("http://127.0.0.1:9000/x", true) && !ok("ftp://127.0.0.1/", true));
    }

    #[tokio::test]
    async fn names_of_home_are_refused_and_the_secret_stays() {
        let e = post("https://localhost:1/secret-key", false, &json!({})).await.unwrap_err().to_string();
        assert!(e.contains("домашнюю сеть") && !e.contains("secret-key"), "{e}");
    }

    #[test]
    fn formats() {
        let m = Message {
            kind: json!(Kind::Request),
            title: "Demo".into(),
            text: "@everyone".into(),
            url: "https://a.example/title/1".into(),
            image: None,
            title_id: None,
            at: chrono::Utc::now(),
        };
        assert_eq!(body(Format::Json, None, &m)["kind"], "request");
        assert_eq!(body(Format::Discord, None, &m)["allowed_mentions"]["parse"], json!([]));
        let t = body(Format::Telegram, Some("42"), &m);
        assert_eq!((&t["chat_id"], &t["text"]), (&json!("42"), &json!("Demo\n@everyone\nhttps://a.example/title/1")));
    }
}
