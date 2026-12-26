//! Каталоги плагинов: список версий по https с суммой каждого файла и папка плагинов, приехавших вместе с сервером.

use std::{collections::HashSet, path::PathBuf, sync::Arc, time::Duration};

use anyhow::{Context, ensure};
use chrono::{DateTime, Utc};
use dalycinema_plugin::{Access, Links};
use futures_util::future::join_all;
use serde::{Deserialize, Serialize};
use sqlx::types::Json;
use uuid::Uuid;

use super::{About, art, compare, install, lock};
use crate::{
    AppState,
    error::{AppError, AppResult, bad},
};

const MAX: usize = 2 << 20;
/// Файл плагина
pub const MAX_WASM: usize = 20 << 20;
const FRESH: chrono::TimeDelta = chrono::TimeDelta::hours(1);
const WAIT: Duration = Duration::from_secs(10);

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Data {
    name: String,
    plugins: Vec<Entry>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Entry {
    key: String,
    name: String,
    description: String,
    author: String,
    icon: Option<String>,
    screenshots: Vec<String>,
    links: Links,
    readme: Option<String>,
    changelog: Option<String>,
    license: Option<String>,
    access: Vec<Access>,
    provides: Vec<String>,
    hosts: Vec<String>,
    categories: Vec<String>,
    versions: Vec<Version>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Version {
    version: String,
    url: String,
    sha256: String,
    /// Размер в байтах и день выхода, если каталог их знает
    size: Option<i64>,
    date: Option<String>,
}

#[derive(sqlx::FromRow)]
pub struct Catalog {
    pub id: Uuid,
    pub url: String,
    pub name: String,
    data: Json<Data>,
    pub error: Option<String>,
    fetched_at: DateTime<Utc>,
}

/// То, что можно поставить: последняя версия.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Available {
    pub key: String,
    name: String,
    description: String,
    author: String,
    pub version: String,
    pub url: String,
    pub sha256: String,
    /// Название каталога; `builtin` — приехал вместе с сервером
    catalog: String,
    pub installed: Option<String>,
    icon: Option<String>,
    screenshots: Vec<String>,
    links: Links,
    readme: Option<String>,
    changelog: Option<String>,
    license: Option<String>,
    access: Vec<Access>,
    pub provides: Vec<String>,
    hosts: Vec<String>,
    categories: Vec<String>,
    size_bytes: Option<i64>,
    updated_at: Option<String>,
}

impl Catalog {
    /// Свой каталог DalyCinema: он есть всегда, убрать его нельзя.
    pub fn official(&self, st: &AppState) -> bool {
        st.config.plugins_catalog.as_ref() == Some(&self.url)
    }
}
/// Свой каталог первым, дальше — в том порядке, как их добавляли.
pub async fn all(st: &AppState) -> sqlx::Result<Vec<Catalog>> {
    sqlx::query_as("SELECT * FROM plugin_catalogs ORDER BY url = $1 DESC NULLS LAST, id")
        .bind(&st.config.plugins_catalog)
        .fetch_all(&st.db)
        .await
}
/// Подключает свой каталог. Прочтёт его первое же обновление: запуск не должен ждать интернета.
pub async fn ensure(st: &AppState) -> sqlx::Result<()> {
    if let Some(url) = &st.config.plugins_catalog {
        sqlx::query(
            "INSERT INTO plugin_catalogs (url, name, data, fetched_at) VALUES ($1, 'DalyCinema', $2, 'epoch') ON CONFLICT (url) DO NOTHING",
        )
        .bind(url)
        .bind(Json(Data::default()))
        .execute(&st.db)
        .await?;
    }
    Ok(())
}
pub async fn remove(st: &AppState, id: Uuid) -> AppResult<()> {
    let own = sqlx::query_scalar("SELECT url = $2 FROM plugin_catalogs WHERE id = $1").bind(id).bind(&st.config.plugins_catalog);
    if own.fetch_optional(&st.db).await?.flatten() == Some(true) {
        return Err(bad("каталог DalyCinema встроен в сервер: отключить его нельзя"));
    }
    sqlx::query("DELETE FROM plugin_catalogs WHERE id = $1").bind(id).execute(&st.db).await?;
    Ok(())
}

/// Скачивает и проверяет каталог. Адреса файлов бывают и относительными — от адреса самого каталога.
pub async fn fetch(st: &AppState, url: &str) -> anyhow::Result<Data> {
    let raw = dalycinema_indexers::download(url, st.config.plugins_home, MAX).await?;
    let mut data = parse(url, &raw, st.config.plugins_home)?;
    for p in &mut data.plugins {
        art::adopt(&st.db, &mut p.icon, &mut p.screenshots).await?;
    }
    Ok(data)
}
fn parse(url: &str, raw: &[u8], home: bool) -> anyhow::Result<Data> {
    let base: url::Url = url.parse().ok().context("неверный адрес")?;
    let mut d: Data = serde_json::from_slice(raw).ok().context("это не каталог плагинов")?;
    let short = |s: &mut String, max: usize| *s = s.trim().chars().take(max).collect();
    short(&mut d.name, 80);
    ensure!(!d.name.is_empty(), "у каталога нет названия");
    for p in &mut d.plugins {
        short(&mut p.name, 80);
        short(&mut p.author, 80);
        short(&mut p.description, 1000);
        p.readme.iter_mut().for_each(|r| short(r, 50_000));
        p.changelog.iter_mut().for_each(|r| short(r, 50_000));
        p.license.iter_mut().for_each(|l| short(l, 300));
        let https = |l: &String| l.starts_with("https://") && l.len() <= 500;
        for l in [&mut p.links.site, &mut p.links.source, &mut p.links.support] {
            *l = l.take().filter(https);
        }
        // Картинки тоже бывают рядом с каталогом
        let near = |a: String| if a.starts_with("data:") { Some(a) } else { base.join(&a).ok().map(String::from) };
        p.icon = p.icon.take().and_then(near);
        p.screenshots = std::mem::take(&mut p.screenshots).into_iter().filter_map(near).collect();
        for list in [&mut p.provides, &mut p.hosts, &mut p.categories] {
            list.truncate(20);
            list.iter_mut().for_each(|s| short(s, 100));
        }
        // Строка с ошибкой не прячет остальной каталог
        p.versions.retain_mut(|v| {
            let Ok(full) = base.join(&v.url) else { return false };
            v.sha256 = v.sha256.trim().to_lowercase();
            v.url = full.to_string();
            let sum = v.sha256.len() == 64 && v.sha256.bytes().all(|b| b.is_ascii_hexdigit());
            sum && !v.version.is_empty() && (full.scheme() == "https" || home && full.scheme() == "http")
        });
        p.versions.sort_by(|a, b| compare(&b.version, &a.version));
    }
    d.plugins.retain(|p| !p.versions.is_empty() && !p.key.is_empty() && !p.name.is_empty());
    d.plugins.truncate(1000);
    Ok(d)
}

pub async fn add(st: &AppState, url: &str) -> anyhow::Result<Catalog> {
    let url = url.trim();
    let data = fetch(st, url).await?;
    Ok(sqlx::query_as(
        "INSERT INTO plugin_catalogs (url, name, data) VALUES ($1, $2, $3)
         ON CONFLICT (url) DO UPDATE SET name = $2, data = $3, error = NULL, fetched_at = now() RETURNING *",
    )
    .bind(url)
    .bind(&data.name)
    .bind(Json(&data))
    .fetch_one(&st.db)
    .await?)
}

/// Обновляет те, что старше часа. Не ответивший каталог остаётся прежним, а рядом с ним видна ошибка.
pub async fn refresh(st: &AppState) -> sqlx::Result<()> {
    let old: Vec<Catalog> = all(st).await?.into_iter().filter(|c| Utc::now() - c.fetched_at > FRESH).collect();
    join_all(old.into_iter().map(|c| async move {
        let found = tokio::time::timeout(WAIT, fetch(st, &c.url)).await.unwrap_or_else(|_| Err(anyhow::anyhow!("каталог не ответил")));
        let (data, error) = match found {
            Ok(d) => (d, None),
            Err(e) => (c.data.0, Some(format!("{e:#}"))),
        };
        let name = if data.name.is_empty() { c.name } else { data.name.clone() };
        sqlx::query("UPDATE plugin_catalogs SET name = $2, data = $3, error = $4, fetched_at = now() WHERE id = $1")
            .bind(c.id)
            .bind(name)
            .bind(Json(data))
            .bind(error)
            .execute(&st.db)
            .await
    }))
    .await
    .into_iter()
    .collect::<sqlx::Result<Vec<_>>>()?;
    Ok(())
}

/// Самая новая версия каждого плагина. Есть в двух каталогах — предложит тот, что добавлен раньше. То, что есть у нас самих,
/// чужой каталог не заменит: иначе он подсунул бы под знакомым именем своё.
/// `owner` — чьи установленные считать; без него — общие.
pub async fn available(st: &AppState, owner: Option<Uuid>) -> sqlx::Result<Vec<Available>> {
    let have: Vec<(String, String)> = sqlx::query_as("SELECT key, about->>'version' FROM plugins WHERE owner_id IS NOT DISTINCT FROM $1")
        .bind(owner)
        .fetch_all(&st.db)
        .await?;
    let own = (BUILTIN.to_string(), Data { name: BUILTIN.into(), plugins: lock(&st.plugins.builtin).iter().map(Builtin::entry).collect() });
    let mut catalogs = vec![(true, own.0, own.1)];
    catalogs.extend(all(st).await?.into_iter().map(|c| (c.official(st), c.name, c.data.0)));
    let mut all = newest(catalogs, &have);
    // Источники раздач без загрузок ставить незачем
    all.retain(|a| st.config.downloads || a.installed.is_some() || !a.provides.iter().any(|p| p == "indexer"));
    Ok(all)
}

/// Скачивает файл плагина или берёт свой: `builtin:<ключ>`. Сумма из каталога должна сойтись.
pub async fn file(st: &AppState, url: &str, sha256: Option<&str>) -> AppResult<Vec<u8>> {
    let wasm = if let Some(key) = url.strip_prefix("builtin:") {
        let path = lock(&st.plugins.builtin).iter().find(|b| b.about.key == key).map(|b| b.path.clone());
        let path = path.ok_or_else(|| bad("такого плагина вместе с сервером не приехало"))?;
        tokio::fs::read(path).await.map_err(|e| bad(format!("не получилось прочитать плагин: {e}")))?
    } else {
        let file = dalycinema_indexers::download(url, st.config.plugins_home, MAX_WASM);
        file.await.map_err(|e| bad(format!("не получилось скачать плагин: {e:#}")))?
    };
    let sum = hex::encode(crate::crypto::sha256(&wasm));
    if sha256.is_some_and(|s| !s.trim().eq_ignore_ascii_case(&sum)) {
        return Err(bad("файл не тот, что описан в каталоге: контрольная сумма не совпала"));
    }
    Ok(wasm)
}

const BUILTIN: &str = "builtin";
/// Плагин из папки `DALYCINEMA_PLUGINS_DIR`.
pub struct Builtin {
    about: About,
    path: PathBuf,
    size: i64,
    pub sha256: String,
}
impl Builtin {
    pub fn art(&self) -> Vec<Option<String>> {
        self.about.screenshots.iter().cloned().map(Some).chain([self.about.icon.clone()]).collect()
    }
    fn entry(&self) -> Entry {
        let a = self.about.clone();
        let provides = a.provides.iter().filter_map(|c| serde_json::json!(c).as_str().map(str::to_string)).collect();
        let version = Version {
            version: a.version,
            url: format!("builtin:{}", a.key),
            sha256: self.sha256.clone(),
            size: Some(self.size),
            date: None,
        };
        Entry {
            key: a.key,
            name: a.name,
            description: a.description,
            author: a.author,
            icon: a.icon,
            screenshots: a.screenshots,
            links: a.links,
            readme: a.readme,
            changelog: a.changelog,
            license: a.license,
            access: a.access,
            provides,
            hosts: a.hosts,
            categories: a.categories,
            versions: vec![version],
        }
    }
}
/// Читает папку при запуске. Негодный файл остальным не мешает.
pub async fn builtin(st: &AppState) {
    let Some(dir) = &st.config.plugins_dir else { return };
    let files =
        std::fs::read_dir(dir).map(|d| d.flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "wasm")).collect());
    let files: Vec<PathBuf> = files.unwrap_or_else(|e| {
        tracing::warn!(dir = %dir.display(), error = %e, "cannot read the plugins folder");
        vec![]
    });
    for path in files {
        let read = async {
            let wasm = tokio::fs::read(&path).await.map_err(|e| bad(e.to_string()))?;
            let size = wasm.len() as i64;
            Ok::<_, AppError>((install::describe(st, &Arc::new(wasm)).await?, size))
        };
        match read.await {
            Ok(((about, _, sha256), size)) => lock(&st.plugins.builtin).push(Builtin { about, path, size, sha256 }),
            Err(e) => tracing::warn!(file = %path.display(), error = %e, "cannot read a built-in plugin"),
        }
    }
}
/// `true` — каталог наш.
fn newest(catalogs: Vec<(bool, String, Data)>, have: &[(String, String)]) -> Vec<Available> {
    let mut out: Vec<Available> = Vec::new();
    let mut ours: HashSet<String> = HashSet::new();
    for (own, catalog, data) in catalogs {
        for p in data.plugins {
            let Some(v) = p.versions.into_iter().next() else { continue };
            if own {
                ours.insert(p.key.clone());
            } else if ours.contains(&p.key) {
                continue;
            }
            let a = Available {
                installed: have.iter().find(|h| h.0 == p.key).map(|h| h.1.clone()),
                key: p.key,
                name: p.name,
                description: p.description,
                author: p.author,
                version: v.version,
                url: v.url,
                sha256: v.sha256,
                catalog: catalog.clone(),
                icon: p.icon,
                screenshots: p.screenshots,
                links: p.links,
                readme: p.readme,
                changelog: p.changelog,
                license: p.license,
                access: p.access,
                provides: p.provides,
                hosts: p.hosts,
                categories: p.categories,
                size_bytes: v.size.filter(|s| *s > 0),
                updated_at: v.date.filter(|d| d.len() <= 40),
            };
            match out.iter_mut().find(|x| x.key == a.key) {
                Some(x) if compare(&x.version, &a.version).is_lt() => *x = a,
                Some(_) => {}
                None => out.push(a),
            }
        }
    }
    out.sort_by_key(|a| a.name.to_lowercase());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newest_version_with_a_checked_sum() {
        let sum = "ab".repeat(32);
        let raw = format!(
            r#"{{"name": "Дом", "plugins": [
                {{"key": "demo", "name": "Демо", "versions": [
                    {{"version": "1.9.0", "url": "demo-1.9.wasm", "sha256": "{sum}"}},
                    {{"version": "1.10.0", "url": "https://cdn.example/demo.wasm", "sha256": "{}"}},
                    {{"version": "2.0.0", "url": "demo-2.wasm", "sha256": "коротко"}},
                    {{"version": "3.0.0", "url": "http://a.example/demo.wasm", "sha256": "{sum}"}}]}},
                {{"key": "empty", "name": "Пусто"}}]}}"#,
            sum.to_uppercase()
        );
        let d = parse("https://a.example/plugins/catalog.json", raw.as_bytes(), false).unwrap();
        assert_eq!(d.plugins.len(), 1);
        assert_eq!(d.plugins[0].versions[1].url, "https://a.example/plugins/demo-1.9.wasm");
        let mut other = d.clone();
        other.plugins[0].versions[0].version = "1.10".into();
        let found =
            newest(vec![(false, "Дом".into(), d.clone()), (false, "Чужой".into(), other.clone())], &[("demo".into(), "1.9.0".into())]);
        assert_eq!((found[0].version.as_str(), found[0].catalog.as_str(), found[0].installed.as_deref()), ("1.10.0", "Дом", Some("1.9.0")));
        assert_eq!((found[0].sha256.as_str(), found.len()), (sum.as_str(), 1));
        // Чужая версия новее нашей, но под именем нашего плагина её не предложат
        other.plugins[0].versions[0].version = "9.0.0".into();
        let found = newest(vec![(true, "Свой".into(), d), (false, "Чужой".into(), other)], &[]);
        assert_eq!((found.len(), found[0].catalog.as_str(), found[0].version.as_str()), (1, "Свой", "1.10.0"));
        for bad in ["[]", "{}", "<html>"] {
            assert!(parse("https://a.example/", bad.as_bytes(), false).is_err(), "{bad}");
        }
    }
}
