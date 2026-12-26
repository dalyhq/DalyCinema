//! Куда подключаться и что разрешено. Файл — только у агента, который запускают сами; приложения для Mac и Windows передают всё через stdin.

use std::{
    fs,
    io::Write,
    net::IpAddr,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail, ensure};
use dalycinema_indexers::wire::TOKEN;
use serde::{Deserialize, Serialize};
use url::{Host, Url};

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Config {
    pub server: String,
    pub token: String,
    /// Можно ли ходить к соседям по домашней сети
    pub home_network: bool,
    /// Можно ли ходить к службам на самом этом компьютере
    pub this_computer: bool,
    /// Как назвать этот компьютер на сайте; пусто — как он называется сам
    #[serde(skip_serializing_if = "String::is_empty")]
    pub name: String,
}
impl Config {
    pub fn name(&self) -> String {
        let own = || gethostname::gethostname().to_string_lossy().trim_end_matches(".local").to_string();
        if self.name.trim().is_empty() { own() } else { self.name.trim().into() }
    }
    /// Адрес сервера без хвоста.
    pub fn server(&self) -> Result<Url> {
        let text = self.server.trim().trim_end_matches('/');
        let text = if text.contains("://") { text.to_string() } else { format!("https://{text}") };
        let url: Url = text.parse().ok().context("неверный адрес сервера")?;
        ensure!(matches!(url.scheme(), "http" | "https") && url.host().is_some(), "адрес сервера начинается с https://");
        ensure!(url.username().is_empty() && url.password().is_none(), "имени и пароля в адресе сервера быть не должно");
        Ok(url)
    }
}

/// Токен уходит только по шифрованному соединению. Сам себе компьютер — исключение: это разработка.
pub fn is_safe(server: &Url) -> bool {
    let here = match server.host() {
        Some(Host::Domain(name)) => name == "localhost",
        Some(Host::Ipv4(ip)) => IpAddr::from(ip).is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    };
    server.scheme() == "https" || server.scheme() == "http" && here
}
/// Похоже ли на токен агента: чужой ключ, вставленный по ошибке, никуда уйти не должен.
pub fn is_token(text: &str) -> bool {
    text.strip_prefix(TOKEN).is_some_and(|rest| rest.len() >= 32 && rest.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b)))
}

pub fn path() -> Result<PathBuf> {
    let of = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    if let Some(own) = of("DALYCINEMA_AGENT_CONFIG") {
        return Ok(own);
    }
    // На Windows папка настроек своя у каждого человека, и другим она закрыта
    let dir = if cfg!(windows) { of("APPDATA") } else { of("XDG_CONFIG_HOME").or_else(|| Some(of("HOME")?.join(".config"))) };
    Ok(dir.context("неизвестно, где домашняя папка: задайте DALYCINEMA_AGENT_CONFIG")?.join("dalycinema/agent.json"))
}
/// `None` — агент ещё не настроен.
pub fn load(path: &Path) -> Result<Option<Config>> {
    let shown = path.display();
    let open = match fs::metadata(path) {
        Ok(m) => guard::is_open(&m),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => bail!("не получилось прочитать {shown}: {e}"),
    };
    ensure!(!open, "{shown} видят и другие, а в нём токен: выполните chmod 600 {shown}");
    let text = fs::read_to_string(path).with_context(|| format!("не получилось прочитать {shown}"))?;
    // Текст ошибки разбора показал бы кусок файла, а в нём токен
    serde_json::from_str(&text).ok().map(Some).with_context(|| format!("{shown} испорчен: настройте агента заново"))
}
/// Пишет рядом и подменяет: недописанного файла не бывает, а права у нового верны с первого байта.
pub fn save(path: &Path, config: &Config) -> Result<()> {
    let dir = path.parent().context("неверный путь к файлу настроек")?;
    guard::folder().recursive(true).create(dir).with_context(|| format!("не получилось создать {}", dir.display()))?;
    let new = path.with_extension("new");
    let _ = fs::remove_file(&new);
    let mut file = guard::file().write(true).create_new(true).open(&new)?;
    file.write_all(serde_json::to_string_pretty(config)?.as_bytes())?;
    file.sync_all()?;
    fs::rename(&new, path).with_context(|| format!("не получилось записать {}", path.display()))
}

/// Как закрыть файл от других людей на этом компьютере.
#[cfg(unix)]
mod guard {
    use std::{
        fs::{DirBuilder, Metadata, OpenOptions},
        os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt},
    };

    pub fn is_open(m: &Metadata) -> bool {
        m.permissions().mode() & 0o077 != 0
    }
    pub fn folder() -> DirBuilder {
        let mut b = DirBuilder::new();
        b.mode(0o700);
        b
    }
    pub fn file() -> OpenOptions {
        let mut o = OpenOptions::new();
        o.mode(0o600);
        o
    }
}
/// На Windows права достаются от папки `%APPDATA%`, а она открыта только хозяину.
#[cfg(not(unix))]
mod guard {
    use std::fs::{DirBuilder, Metadata, OpenOptions};

    pub fn is_open(_: &Metadata) -> bool {
        false
    }
    pub fn folder() -> DirBuilder {
        DirBuilder::new()
    }
    pub fn file() -> OpenOptions {
        OpenOptions::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_https_and_this_computer() {
        let ok = |s: &str| Config { server: s.into(), ..Config::default() }.server().is_ok_and(|u| is_safe(&u));
        for s in ["https://cinema.example", "cinema.example/", "http://localhost:8500", "http://127.0.0.1:1", "http://[::1]:1"] {
            assert!(ok(s), "{s}");
        }
        for s in
            ["http://cinema.example", "http://192.168.1.5:8500", "http://localhost.example", "ftp://localhost", "https://a:b@c.example", ""]
        {
            assert!(!ok(s), "{s}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn the_file_is_only_for_its_owner() {
        use std::os::unix::fs::PermissionsExt;
        let path = std::env::temp_dir().join(format!("dalycinema-agent-{}", std::process::id())).join("a/agent.json");
        assert!(load(&path).unwrap().is_none());
        let config = Config { server: "https://a.example".into(), token: "dca_x".into(), ..Config::default() };
        for _ in 0..2 {
            save(&path, &config).unwrap();
        }
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(load(&path).unwrap().unwrap().token, "dca_x");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(load(&path).is_err());
        fs::remove_dir_all(path.parent().unwrap().parent().unwrap()).unwrap();
    }

    #[test]
    fn tokens_look_like_tokens() {
        assert!(is_token(&format!("dca_{}", "a".repeat(43))));
        assert!(!is_token("dca_") && !is_token(&"a".repeat(43)) && !is_token(&format!("dca_{} b", "a".repeat(43))));
    }
}
