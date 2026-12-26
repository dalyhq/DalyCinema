//! Машинный код плагинов на диске: после перезапуска компилировать их заново не нужно.
//!
//! Файл — это код, который сервер выполнит у себя, без песочницы. Поэтому годится только подписанный этим же сервером:
//! подпись — под ключом из `DALYCINEMA_SECRET_KEY`, в неё входят плагин, движок и сам код.

use std::{
    collections::HashSet,
    fs,
    io::{ErrorKind, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
};

use ring::hmac;

use super::sandbox::{Ready, Sandbox};
use crate::crypto::{random_token, signing_key};

const TAG: usize = 32;

pub struct Code {
    dir: PathBuf,
    key: hmac::Key,
    engine: String,
}

impl Code {
    pub fn new(data: &Path, secret: &[u8], sandbox: &Sandbox) -> anyhow::Result<Self> {
        let dir = data.join("plugins");
        fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir)?;
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
        Ok(Self { dir, key: signing_key(secret, b"compiled plugins")?, engine: sandbox.fingerprint() })
    }

    fn path(&self, sha256: &str) -> PathBuf {
        self.dir.join(format!("{sha256}-{}.cwasm", self.engine))
    }
    /// Длина у имени и движка постоянная, поэтому границы между частями однозначны.
    fn signed(&self, sha256: &str, code: &[u8]) -> Vec<u8> {
        [sha256.as_bytes(), self.engine.as_bytes(), code].concat()
    }

    /// `None` — такого ещё нет, он от другого движка или испорчен.
    pub fn load(&self, sandbox: &Sandbox, sha256: &str) -> Option<Ready> {
        let path = self.path(sha256);
        let raw = match fs::read(&path) {
            Ok(raw) => raw,
            Err(e) if e.kind() == ErrorKind::NotFound => return None,
            Err(e) => {
                tracing::warn!(error = %e, "cannot read a compiled plugin");
                return None;
            }
        };
        let done = raw.split_at_checked(TAG).and_then(|(tag, code)| {
            hmac::verify(&self.key, &self.signed(sha256, code), tag).ok()?;
            // SAFETY: подпись сошлась — это те самые байты, которые сервер получил от `save`; из файла они уже прочитаны,
            // и подменить их между проверкой и загрузкой нельзя
            unsafe { sandbox.load(code) }.inspect_err(|e| tracing::warn!(error = format!("{e:#}"), "cannot load a compiled plugin")).ok()
        });
        if done.is_none() {
            tracing::warn!(plugin = sha256, "a compiled plugin is damaged or signed with another key, compiling again");
            let _ = fs::remove_file(path);
        }
        done
    }

    pub fn save(&self, sandbox: &Sandbox, sha256: &str, ready: &Ready) -> anyhow::Result<()> {
        let code = sandbox.save(ready)?;
        let tag = hmac::sign(&self.key, &self.signed(sha256, &code));
        // Файл появляется целиком: недописанный остался бы под чужим именем
        let draft = self.dir.join(format!("{}.new", random_token()?));
        let mut f = fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&draft)?;
        let written = f.write_all(tag.as_ref()).and_then(|()| f.write_all(&code)).and_then(|()| fs::rename(&draft, self.path(sha256)));
        written.inspect_err(|_| {
            let _ = fs::remove_file(&draft);
        })?;
        Ok(())
    }

    /// Убирает код плагинов, которых больше нет, и собранный прежним движком.
    pub fn sweep(&self, used: &HashSet<String>) -> anyhow::Result<()> {
        for f in fs::read_dir(&self.dir)? {
            let path = f?.path();
            if !used.iter().any(|sha| self.path(sha) == path) {
                fs::remove_file(path)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use dalycinema_plugin::{Error, wire};
    use serde_json::json;
    use tokio_util::sync::CancellationToken;

    use super::*;
    use crate::plugins::sandbox::Nobody;

    fn sandbox() -> Sandbox {
        Sandbox::new(2).unwrap()
    }
    fn wasm() -> Vec<u8> {
        let reply = wire::answer(Ok((json!("жив"), vec![])));
        let hex: String = reply.iter().map(|b| format!("\\{b:02x}")).collect();
        let text = format!(
            r#"(module (memory (export "memory") 1) (data (i32.const 1024) "{hex}")
                (func (export "dc_abi") (result i32) (i32.const 1))
                (func (export "dc_alloc") (param i32) (result i32) (i32.const 8192))
                (func (export "dc_call") (param i32 i32) (result i64) (i64.const {})))"#,
            (1024u64 << 32) | reply.len() as u64
        );
        wat::parse_str(text).unwrap()
    }

    #[test]
    fn only_own_untouched_code_is_loaded() {
        let (s, dir, sha) = (sandbox(), tempfile::tempdir().unwrap(), "ab".repeat(32));
        let code = Code::new(dir.path(), &[7; 32], &s).unwrap();
        assert!(code.load(&s, &sha).is_none());
        let ready = s.compile(&wasm()).unwrap();
        code.save(&s, &sha, &ready).unwrap();
        // Второй запуск сервера: движок новый, код с диска
        let again = sandbox();
        let code = Code::new(dir.path(), &[7; 32], &again).unwrap();
        let loaded = code.load(&again, &sha).unwrap();
        let said = again.call(&loaded, &wire::Call::Login, Nobody, Duration::from_secs(1), CancellationToken::new()).0;
        assert_eq!(said, Ok::<_, Error>((json!("жив"), vec![])));

        let path = code.path(&sha);
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(fs::metadata(path.parent().unwrap()).unwrap().permissions().mode() & 0o777, 0o700);
        let raw = fs::read(&path).unwrap();
        // Чужой ключ, чужое имя, лишний бит, обрезанный файл
        assert!(Code::new(dir.path(), &[8; 32], &again).unwrap().load(&again, &sha).is_none());
        let other = "cd".repeat(32);
        fs::write(code.path(&other), &raw).unwrap();
        assert!(code.load(&again, &other).is_none());
        let mut bent = raw.clone();
        bent[raw.len() / 2] ^= 1;
        for bad in [bent, raw[..raw.len() - 1].to_vec(), raw[..TAG].to_vec(), vec![]] {
            fs::write(&path, bad).unwrap();
            assert!(code.load(&again, &sha).is_none());
            assert!(!path.exists(), "испорченный файл убран");
        }
        fs::write(&path, &raw).unwrap();
        code.sweep(&HashSet::from([sha.clone()])).unwrap();
        assert!(code.load(&again, &sha).is_some());
        code.sweep(&HashSet::new()).unwrap();
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 0);
    }
}
