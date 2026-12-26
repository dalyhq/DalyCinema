//! Web Push: шифрование для браузера (RFC 8291, 8188) и подпись сервера — VAPID (RFC 8292).

use aws_lc_rs::{
    aead::{AES_128_GCM, Aad, LessSafeKey, Nonce, UnboundKey},
    agreement::{ECDH_P256, PrivateKey, UnparsedPublicKey, agree},
    error::Unspecified as Failed,
    hkdf::{HKDF_SHA256, KeyType, Salt},
    signature::{EcdsaKeyPair, KeyPair},
};
use reqwest::{StatusCode, header};
use serde::{Deserialize, Serialize};
use serde_json::json;
use url::Url;

use super::{Letter, Sent, TIMEOUT, jwt, later};
use crate::{
    crypto::{b64, b64_decode, random_bytes},
    error::{AppResult, bad},
    webhooks,
};

/// Запись одна, и больше службы не принимают
const RECORD: u32 = 4096;
/// Подпись живёт не дольше суток; половины хватает с запасом на неточные часы
const SIGNED: i64 = 12 * 3600;

/// Подписка — как её отдаёт браузер.
#[derive(Clone, Serialize, Deserialize)]
pub struct Subscription {
    pub endpoint: String,
    keys: Keys,
}
#[derive(Clone, Serialize, Deserialize)]
struct Keys {
    p256dh: String,
    auth: String,
}
impl Subscription {
    /// Адрес пришёл от клиента: только https и только наружу. Имя, ведущее в домашнюю сеть, остановит отправка.
    pub fn check(&self, home: bool) -> AppResult<()> {
        let url = Url::parse(&self.endpoint).ok().filter(|_| self.endpoint.len() <= 2048).ok_or_else(|| bad("неверный адрес подписки"))?;
        webhooks::check(&url, home).map_err(|e| bad(e.to_string()))?;
        seal(self, b"").map(drop).map_err(|_| bad("неверные ключи подписки"))
    }
}

struct Len(usize);
impl KeyType for Len {
    fn len(&self) -> usize {
        self.0
    }
}

fn derive<const N: usize>(salt: &[u8], secret: &[u8], info: &[&[u8]]) -> Result<[u8; N], Failed> {
    let mut out = [0; N];
    Salt::new(HKDF_SHA256, salt).extract(secret).expand(info, Len(N))?.fill(&mut out)?;
    Ok(out)
}
fn seal(to: &Subscription, text: &[u8]) -> anyhow::Result<Vec<u8>> {
    let failed = |_| anyhow::anyhow!("cannot encrypt for the browser");
    seal_with(to, text, &PrivateKey::generate(&ECDH_P256).map_err(failed)?, &random_bytes()?).map_err(failed)
}
fn seal_with(to: &Subscription, text: &[u8], own: &PrivateKey, salt: &[u8; 16]) -> Result<Vec<u8>, Failed> {
    let theirs = b64_decode(&to.keys.p256dh).filter(|k| k.len() == 65).ok_or(Failed)?;
    let auth = b64_decode(&to.keys.auth).filter(|a| a.len() == 16).ok_or(Failed)?;
    let ours = own.compute_public_key()?;
    let secret = agree(own, UnparsedPublicKey::new(&ECDH_P256, &theirs), Failed, |shared| {
        derive::<32>(&auth, shared, &[b"WebPush: info\0", &theirs, ours.as_ref()])
    })?;
    let key: [u8; 16] = derive(salt, &secret, &[b"Content-Encoding: aes128gcm\0"])?;
    let nonce: [u8; 12] = derive(salt, &secret, &[b"Content-Encoding: nonce\0"])?;
    // Двойка — признак последней записи
    let mut data = [text, &[2]].concat();
    LessSafeKey::new(UnboundKey::new(&AES_128_GCM, &key)?).seal_in_place_append_tag(
        Nonce::assume_unique_for_key(nonce),
        Aad::empty(),
        &mut data,
    )?;
    let size = RECORD.to_be_bytes();
    Ok([&salt[..], &size, &[65], ours.as_ref(), &data].concat())
}

pub fn public(key: &EcdsaKeyPair) -> String {
    b64(key.public_key())
}

/// Отправляет одно уведомление. `site` — адрес сервера: по нему служба знает, к кому обратиться.
pub async fn send(to: &Subscription, key: &EcdsaKeyPair, site: &str, home: bool, letter: &Letter) -> anyhow::Result<Sent> {
    let url: Url = to.endpoint.parse()?;
    webhooks::check(&url, home)?;
    let contact = if site.starts_with("https://") { site } else { "mailto:admin@example.com" };
    let claims = json!({"aud": url.origin().ascii_serialization(), "exp": chrono::Utc::now().timestamp() + SIGNED, "sub": contact});
    let signed = jwt(key, &json!({"typ": "JWT", "alg": "ES256"}), &claims)?;
    let answer = dalycinema_indexers::client(&url, home)?
        .post(url)
        .timeout(TIMEOUT)
        .header(header::AUTHORIZATION, format!("vapid t={signed}, k={}", public(key)))
        .header(header::CONTENT_ENCODING, "aes128gcm")
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .header("TTL", letter.ttl.as_secs())
        .header("Urgency", if letter.urgent { "high" } else { "normal" })
        // Недоставленное с той же темой служба заменит, а не добавит
        .header("Topic", letter.topic.simple().to_string())
        .body(seal(to, &serde_json::to_vec(&letter.body)?)?)
        .send()
        .await;
    let r = match answer {
        Ok(r) => r,
        Err(e) if e.is_timeout() => return Ok(Sent::Later("служба уведомлений не ответила вовремя".into(), None)),
        Err(_) => return Ok(Sent::Later("не получилось соединиться со службой уведомлений".into(), None)),
    };
    Ok(match r.status() {
        s if s.is_success() => Sent::Done,
        StatusCode::NOT_FOUND | StatusCode::GONE => Sent::Gone,
        s if s == StatusCode::TOO_MANY_REQUESTS || s.is_server_error() => later(s, r.headers()),
        s => Sent::Refused(format!("служба уведомлений ответила {}", s.as_u16())),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn browser() -> Subscription {
        Subscription {
            endpoint: "https://push.example/x".into(),
            keys: Keys {
                p256dh: "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4".into(),
                auth: "BTBZMqHH6r4Tts7J_aSIgg".into(),
            },
        }
    }

    #[test]
    fn matches_the_example_of_rfc8291() {
        let own = PrivateKey::from_private_key(&ECDH_P256, &b64_decode("yfWPiYE-n46HLnH0KqZOF1fJJU3MYrct3AELtAQ-oRw").unwrap()).unwrap();
        let salt: [u8; 16] = b64_decode("DGv6ra1nlYgDCS1FRnbzlw").unwrap().try_into().unwrap();
        let sealed = seal_with(&browser(), b"When I grow up, I want to be a watermelon", &own, &salt).unwrap();
        assert_eq!(
            b64(sealed),
            "DGv6ra1nlYgDCS1FRnbzlwAAEABBBP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A_yl95bQpu6cVPTpK4Mqgkf1CXztLVBSt2Ks3oZwbuwXPXLWyouBWLVWGNWQexSgSxsj_Qulcy4a-fN"
        );
    }

    #[test]
    fn only_public_https_with_real_keys() {
        let with = |endpoint: &str| Subscription { endpoint: endpoint.into(), ..browser() }.check(false).is_ok();
        assert!(with("https://push.example/x"));
        for url in
            ["http://push.example/x", "https://127.0.0.1/x", "https://10.0.0.1/x", "https://[::1]/x", "https://a:b@push.example/x", "x"]
        {
            assert!(!with(url), "{url}");
        }
        let mut broken = browser();
        broken.keys.p256dh = b64([4; 65]);
        assert!(broken.check(false).is_err(), "точка не на кривой");
        broken = browser();
        broken.keys.auth = "AAAA".into();
        assert!(broken.check(false).is_err());
    }
}
