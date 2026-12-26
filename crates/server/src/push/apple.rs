//! Уведомления приложений через службу Apple (APNs). Работает, только если администратор вставил ключ разработчика.

use std::{
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

use anyhow::Context;
use aws_lc_rs::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair};
use base64::{Engine, engine::general_purpose::STANDARD};
use reqwest::{Client, StatusCode, header};
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::{Letter, Sent, TIMEOUT, jwt, later};
use crate::error::{AppResult, bad, field};

/// Apple просит менять подпись не чаще раза в 20 минут и не реже раза в час
const FRESH: Duration = Duration::from_secs(45 * 60);

/// Приложение на устройстве.
#[derive(Clone, Serialize, Deserialize)]
pub struct Phone {
    pub token: String,
    /// Идентификатор приложения: свою сборку подписывают своим
    topic: String,
    /// Сборка разработчика живёт на отдельном адресе. Какой нужен, узнаётся с первой отправки
    #[serde(default)]
    sandbox: bool,
}
impl Phone {
    pub fn check(&self) -> AppResult<()> {
        let hex = (32..=200).contains(&self.token.len()) && self.token.bytes().all(|b| b.is_ascii_hexdigit());
        let topic = (3..=155).contains(&self.topic.len()) && self.topic.bytes().all(|b| b.is_ascii_alphanumeric() || b"-.".contains(&b));
        if hex && topic { Ok(()) } else { Err(bad("неверный адрес устройства")) }
    }
}

/// Ключ из кабинета разработчика Apple.
pub struct Key {
    pub pem: String,
    pub id: String,
    pub team: String,
}
impl Key {
    pub fn check(&self) -> AppResult<()> {
        for (name, v) in [("keyId", &self.id), ("teamId", &self.team)] {
            if v.len() != 10 || !v.bytes().all(|b| b.is_ascii_digit() || b.is_ascii_uppercase()) {
                return Err(field(name, "десять латинских букв и цифр — как в кабинете Apple"));
            }
        }
        self.pair().map(drop).map_err(|_| field("key", "это не ключ .p8: вставьте файл целиком"))
    }
    fn pair(&self) -> anyhow::Result<EcdsaKeyPair> {
        let body: String = self.pem.lines().map(str::trim).filter(|l| !l.starts_with("-----")).collect();
        let der = STANDARD.decode(body).context("not a PEM file")?;
        EcdsaKeyPair::from_private_key_der(&ECDSA_P256_SHA256_FIXED_SIGNING, &der).ok().context("not a P-256 key")
    }
}

type Signed = (String, Instant, String);
/// Подпись общая для всех отправок: `<ключ и команда>, когда, подпись`.
#[derive(Default)]
pub struct Signature(Mutex<Option<Signed>>);
impl Signature {
    fn get(&self, key: &Key) -> anyhow::Result<String> {
        let who = format!("{} {}", key.id, key.team);
        let mut kept = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((w, at, s)) = &*kept
            && *w == who
            && at.elapsed() < FRESH
        {
            return Ok(s.clone());
        }
        let claims = json!({"iss": key.team, "iat": chrono::Utc::now().timestamp()});
        let new = jwt(&key.pair()?, &json!({"alg": "ES256", "kid": key.id}), &claims)?;
        *kept = Some((who, Instant::now(), new.clone()));
        Ok(new)
    }
    /// Ключ сменили: прежняя подпись не нужна.
    pub fn forget(&self) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

/// Apple отвечает только по HTTP/2.
static HTTP: LazyLock<Option<Client>> = LazyLock::new(|| {
    Client::builder()
        .http2_prior_knowledge()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(8))
        .build()
        .ok()
});

#[derive(Default, Deserialize)]
struct Answer {
    reason: String,
}

/// Отправляет уведомление. Если сборка оказалась с другого адреса Apple, исправляет `phone.sandbox`.
pub async fn send(phone: &mut Phone, key: &Key, signature: &Signature, hosts: &[String; 2], letter: &Letter) -> anyhow::Result<Sent> {
    let first = post(phone, key, signature, hosts, letter).await?;
    if !matches!(&first, Sent::Refused(why) if why == "BadDeviceToken") {
        return Ok(first);
    }
    phone.sandbox = !phone.sandbox;
    Ok(match post(phone, key, signature, hosts, letter).await? {
        // Не знает ни тот адрес, ни другой
        Sent::Refused(why) if why == "BadDeviceToken" => Sent::Gone,
        other => other,
    })
}
async fn post(phone: &Phone, key: &Key, signature: &Signature, hosts: &[String; 2], letter: &Letter) -> anyhow::Result<Sent> {
    let b = &letter.body;
    let body = json!({
        "aps": {"alert": {"title": b.title, "body": b.text}, "sound": "default", "thread-id": b.kind},
        "id": b.id, "kind": b.kind, "href": b.href,
    });
    let expires = chrono::Utc::now().timestamp() + letter.ttl.as_secs() as i64;
    let answer = HTTP
        .as_ref()
        .context("no HTTP client")?
        .post(format!("{}/3/device/{}", hosts[usize::from(phone.sandbox)], phone.token))
        .timeout(TIMEOUT)
        .header(header::AUTHORIZATION, format!("bearer {}", signature.get(key)?))
        .header("apns-topic", &phone.topic)
        .header("apns-push-type", "alert")
        .header("apns-priority", "10")
        .header("apns-expiration", expires)
        .header("apns-collapse-id", letter.topic.simple().to_string())
        .json(&body)
        .send()
        .await;
    let Ok(r) = answer else { return Ok(Sent::Later("служба Apple не ответила".into(), None)) };
    let (status, headers) = (r.status(), r.headers().clone());
    if status.is_success() {
        return Ok(Sent::Done);
    }
    let reason = r.json::<Answer>().await.unwrap_or_default().reason;
    Ok(match status {
        StatusCode::GONE => Sent::Gone,
        StatusCode::FORBIDDEN => {
            signature.forget();
            Sent::Denied(format!("Apple не принимает ключ ({reason})"))
        }
        s if s == StatusCode::TOO_MANY_REQUESTS || s.is_server_error() => later(s, &headers),
        _ => Sent::Refused(reason),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_is_checked_before_saving() {
        let pair = EcdsaKeyPair::generate(&ECDSA_P256_SHA256_FIXED_SIGNING).unwrap();
        let pem = format!("-----BEGIN PRIVATE KEY-----\n{}\n-----END PRIVATE KEY-----\n", STANDARD.encode(pair.to_pkcs8v1().unwrap()));
        let key = |pem: &str, id: &str| Key { pem: pem.into(), id: id.into(), team: "TEAM123456".into() };
        assert!(key(&pem, "ABC1234567").check().is_ok());
        assert!(key(&pem, "abc").check().is_err());
        assert!(key("-----BEGIN PRIVATE KEY-----\nAAAA\n-----END PRIVATE KEY-----", "ABC1234567").check().is_err());
    }

    #[test]
    fn signature_is_reused_until_the_key_changes() {
        let pair = EcdsaKeyPair::generate(&ECDSA_P256_SHA256_FIXED_SIGNING).unwrap();
        let mut key = Key { pem: STANDARD.encode(pair.to_pkcs8v1().unwrap()), id: "ABC1234567".into(), team: "TEAM123456".into() };
        let s = Signature::default();
        let first = s.get(&key).unwrap();
        assert_eq!(first, s.get(&key).unwrap());
        key.id = "ABC7654321".into();
        assert_ne!(first, s.get(&key).unwrap());
    }

    #[test]
    fn device_address_is_plain() {
        let ok = |token: &str, topic: &str| Phone { token: token.into(), topic: topic.into(), sandbox: false }.check().is_ok();
        assert!(ok(&"ab".repeat(32), "rest.daly.cinema"));
        assert!(!ok("../../x", "rest.daly.cinema") && !ok(&"ab".repeat(32), "a\r\nb"));
    }
}
