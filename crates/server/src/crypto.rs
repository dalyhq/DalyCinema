//! Случайные токены, хеши, PKCE и шифрование секретов в базе.

use std::{io::Write, num::NonZeroU32, path::Path};

use anyhow::Context;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use ring::{
    aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey},
    hkdf::{HKDF_SHA256, Salt},
    hmac, pbkdf2,
};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

pub fn b64(data: impl AsRef<[u8]>) -> String {
    URL_SAFE_NO_PAD.encode(data)
}

pub fn b64_decode(data: &str) -> Option<Vec<u8>> {
    URL_SAFE_NO_PAD.decode(data.trim_end_matches('=')).ok()
}

/// Случайные байты из системного генератора. Его отказ — поломка окружения: запрос получит 500.
pub fn random_bytes<const N: usize>() -> Result<[u8; N], getrandom::Error> {
    let mut buf = [0u8; N];
    getrandom::fill(&mut buf)?;
    Ok(buf)
}

/// 256 бит в base64url: коды, state, nonce, verifier и токены сессий.
pub fn random_token() -> Result<String, getrandom::Error> {
    Ok(b64(random_bytes::<32>()?))
}

pub fn sha256(data: impl AsRef<[u8]>) -> [u8; 32] {
    Sha256::digest(data.as_ref()).into()
}

/// PKCE S256: base64url(sha256(verifier)).
pub fn pkce_challenge(verifier: &str) -> String {
    b64(sha256(verifier))
}

/// verifier и challenge по RFC 7636: 43–128 символов из unreserved.
pub fn valid_pkce(value: &str) -> bool {
    (43..=128).contains(&value.len()) && value.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_' | '~'))
}

/// Сравнение секретов за постоянное время. Хеши выравнивают длину, поэтому не утекает и она.
pub fn secrets_match(a: &str, b: &str) -> bool {
    sha256(a).ct_eq(&sha256(b)).into()
}

/// Пароль, который выбрал человек, — только медленный хеш: сам пароль после запуска сервера в памяти не лежит.
#[derive(Clone)]
pub struct Password {
    salt: [u8; 16],
    hash: [u8; 32],
}
/// Столько советует OWASP для PBKDF2-HMAC-SHA256
const ROUNDS: NonZeroU32 = NonZeroU32::new(600_000).unwrap();
impl Password {
    pub fn new(text: &str) -> anyhow::Result<Self> {
        let salt = random_bytes::<16>().map_err(|e| anyhow::anyhow!("system random generator failed: {e}"))?;
        let mut hash = [0; 32];
        pbkdf2::derive(pbkdf2::PBKDF2_HMAC_SHA256, ROUNDS, &salt, text.as_bytes(), &mut hash);
        Ok(Self { salt, hash })
    }
    /// Считает доли секунды: в обработчике — только через `spawn_blocking`.
    pub fn matches(&self, text: &str) -> bool {
        pbkdf2::verify(pbkdf2::PBKDF2_HMAC_SHA256, ROUNDS, &self.salt, text.as_bytes(), &self.hash).is_ok()
    }
    /// Как хеш лежит в базе: вид, соль и сам хеш.
    pub fn stored(&self) -> String {
        format!("pbkdf2-600k${}${}", hex::encode(self.salt), hex::encode(self.hash))
    }
    pub fn read(text: &str) -> Option<Self> {
        let (salt, hash) = text.strip_prefix("pbkdf2-600k$")?.split_once('$')?;
        Some(Self { salt: hex::decode(salt).ok()?.try_into().ok()?, hash: hex::decode(hash).ok()?.try_into().ok()? })
    }
}
impl std::fmt::Debug for Password {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Password(…)")
    }
}

/// Шифрует секреты, которые лежат в базе: украденная копия базы их не раскроет. Ключ — от `DALYCINEMA_SECRET_KEY`,
/// поэтому со сменой ключа секреты придётся ввести заново.
pub struct Vault(LessSafeKey);

const SEALED: &str = "v1.";

impl Vault {
    pub fn new(secret: &[u8]) -> anyhow::Result<Self> {
        let main = Salt::new(HKDF_SHA256, b"dalycinema").extract(secret);
        let okm = main.expand(&[b"secrets in the database"], &AES_256_GCM).map_err(|_| anyhow::anyhow!("cannot derive a key"))?;
        Ok(Self(LessSafeKey::new(UnboundKey::from(okm))))
    }
    /// `place` — чей это секрет: переставленный в другую строку базы, он не откроется.
    pub fn seal(&self, place: &str, text: &str) -> anyhow::Result<String> {
        Ok(format!("{SEALED}{}", b64(self.seal_bytes(place, text.as_bytes().to_vec())?)))
    }
    pub fn seal_bytes(&self, place: &str, mut data: Vec<u8>) -> anyhow::Result<Vec<u8>> {
        let nonce = random_bytes::<NONCE_LEN>().map_err(|e| anyhow::anyhow!("system random generator failed: {e}"))?;
        self.0
            .seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::from(place), &mut data)
            .map_err(|_| anyhow::anyhow!("cannot encrypt a secret"))?;
        Ok([&nonce[..], &data].concat())
    }
    /// Зашифровано ли уже: до миграции секреты лежали открыто.
    pub fn is_sealed(text: &str) -> bool {
        text.starts_with(SEALED)
    }
    /// `None` — ключ сменился или запись испорчена.
    pub fn open(&self, place: &str, sealed: &str) -> Option<String> {
        String::from_utf8(self.open_bytes(place, b64_decode(sealed.strip_prefix(SEALED)?)?)?).ok()
    }
    pub fn open_bytes(&self, place: &str, mut raw: Vec<u8>) -> Option<Vec<u8>> {
        let (nonce, data) = raw.split_first_chunk_mut::<NONCE_LEN>()?;
        Some(self.0.open_in_place(Nonce::assume_unique_for_key(*nonce), Aad::from(place), data).ok()?.to_vec())
    }
}

/// Ключ для подписи того, что сервер хранит сам для себя. Для каждого дела — свой.
pub fn signing_key(secret: &[u8], what: &[u8]) -> anyhow::Result<hmac::Key> {
    let main = Salt::new(HKDF_SHA256, b"dalycinema").extract(secret);
    let what = [what];
    let okm = main.expand(&what, hmac::HMAC_SHA256).map_err(|_| anyhow::anyhow!("cannot derive a key"))?;
    Ok(okm.into())
}

/// Ключ сервера, если его не задали: создаётся один раз и лежит в папке данных, а не в базе.
pub fn stored_key(dir: &Path) -> anyhow::Result<Vec<u8>> {
    let path = dir.join("secret.key");
    if !path.exists() {
        std::fs::create_dir_all(dir)?;
        let mut new = std::fs::OpenOptions::new();
        new.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut new, 0o600);
        new.open(&path)?.write_all(hex::encode(random_bytes::<32>()?).as_bytes())?;
    }
    let key = hex::decode(std::fs::read_to_string(&path)?.trim()).ok().filter(|k| k.len() >= 32);
    key.with_context(|| format!("{} is damaged: restore it or delete it and enter the secrets again", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_survives_a_restart() {
        let dir = std::env::temp_dir().join(format!("dalycinema-key-{}", random_token().unwrap()));
        let key = stored_key(&dir).unwrap();
        assert_eq!((key.len(), stored_key(&dir).unwrap()), (32, key));
        std::fs::write(dir.join("secret.key"), "").unwrap();
        assert!(stored_key(&dir).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn secrets_are_sealed_to_their_place() {
        let vault = Vault::new(&[7; 32]).unwrap();
        let sealed = vault.seal("indexer:1:password", "п@роль").unwrap();
        assert!(sealed.starts_with(SEALED) && sealed != vault.seal("indexer:1:password", "п@роль").unwrap());
        assert_eq!(vault.open("indexer:1:password", &sealed).as_deref(), Some("п@роль"));
        assert_eq!(vault.open("indexer:2:password", &sealed), None);
        assert_eq!(Vault::new(&[8; 32]).unwrap().open("indexer:1:password", &sealed), None);
        assert_eq!((vault.open("x", "п@роль"), vault.open("x", "v1.AAAA")), (None, None));
    }

    #[test]
    fn password_is_kept_as_a_salted_hash() {
        let (a, b) = (Password::new("стеклянный парус").unwrap(), Password::new("стеклянный парус").unwrap());
        assert!(a.matches("стеклянный парус") && !a.matches("стеклянный Парус") && !a.matches(""));
        assert_ne!(a.hash, b.hash);
        assert_eq!(format!("{a:?}"), "Password(…)");
    }

    #[test]
    fn pkce_matches_rfc7636_example() {
        assert_eq!(pkce_challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
        assert!(valid_pkce("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"));
        assert!(!valid_pkce("short"));
        assert!(!valid_pkce(&"a".repeat(43).replace('a', "+")));
    }

    #[test]
    fn tokens_are_random_and_compare_safely() {
        let (a, b) = (random_token().unwrap(), random_token().unwrap());
        assert_ne!(a, b);
        assert_eq!(a.len(), 43);
        assert!(secrets_match(&a, &a.clone()));
        assert!(!secrets_match(&a, &b));
        assert!(!secrets_match(&a, ""));
    }
}
