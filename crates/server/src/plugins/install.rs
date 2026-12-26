//! Установка, настройки, прежние версии и удаление.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use chrono::{DateTime, Utc};
use dalycinema_indexers::hosts;
use dalycinema_plugin::{About, Access, Can, Code, Error, SettingKind, wire::Call};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sqlx::types::Json;
use uuid::Uuid;

use super::{COLUMNS, Plugin, about, art, call, lock, oauth, one, sweep};
use crate::{
    AppState,
    crypto::random_token,
    error::{AppError, AppResult, bad, field},
};

/// Сколько предложение ждёт решения администратора
const OFFER: Duration = Duration::from_secs(15 * 60);
const OFFERS: usize = 8;
/// Столько прошлых версий хранится
const VERSIONS: i64 = 3;

/// Проверенный файл, который ждёт, пока администратор согласится его поставить.
#[derive(Clone)]
pub struct Offer {
    at: Instant,
    about: About,
    abi: u32,
    wasm: Arc<Vec<u8>>,
    pub sha256: String,
    /// Кто ставит себе; без него — для всех
    owner: Option<Uuid>,
}

/// Что администратор увидит до установки.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Shown {
    pub token: String,
    #[serde(flatten)]
    about: Value,
    pub sha256: String,
    size_bytes: usize,
    /// Когда вышла, файл не говорит
    updated_at: Option<DateTime<Utc>>,
    /// Установленная версия, если это обновление
    pub replaces: Option<String>,
    pub new_hosts: Vec<String>,
    pub new_access: Vec<Access>,
}

/// Описание, договор и сумма файла — после всех проверок.
pub async fn describe(st: &AppState, wasm: &Arc<Vec<u8>>) -> AppResult<(About, u32, String)> {
    let sha256 = hex::encode(crate::crypto::sha256(&wasm[..]));
    let refuse = |e: Error| bad(e.text);
    let bytes = wasm.clone();
    let ready = st.plugins.ready(&sha256, async move || Ok(bytes.to_vec())).await.map_err(refuse)?;
    let sandbox = st.plugins.sandbox.clone();
    // Место для описания в пуле одно
    let one = st.plugins.compiling.lock().await;
    let about = tokio::task::spawn_blocking(move || sandbox.describe(&ready)).await.map_err(|e| AppError::Internal(e.into()))?;
    drop(one);
    let (mut about, abi) = about.map_err(refuse)?;
    about::check(&about, st.config.plugins_home).map_err(bad)?;
    art::keep(st, &mut about).await?;
    Ok((about, abi, sha256))
}
/// Проверяет файл и запоминает его до решения администратора.
pub async fn inspect(st: &AppState, wasm: Vec<u8>, owner: Option<Uuid>) -> AppResult<Shown> {
    let wasm = Arc::new(wasm);
    let (about, abi, sha256) = describe(st, &wasm).await?;
    let size_bytes = wasm.len();
    let old: Option<Json<About>> = sqlx::query_scalar("SELECT about FROM plugins WHERE key = $1 AND owner_id IS NOT DISTINCT FROM $2")
        .bind(&about.key)
        .bind(owner)
        .fetch_optional(&st.db)
        .await?;
    let token = random_token()?;
    {
        let mut offers = lock(&st.plugins.offers);
        offers.retain(|_, o| o.at.elapsed() < OFFER);
        if offers.len() >= OFFERS {
            let oldest = offers.iter().min_by_key(|(_, o)| o.at).map(|(k, _)| k.clone());
            oldest.and_then(|k| offers.remove(&k));
        }
        offers.insert(token.clone(), Offer { at: Instant::now(), about: about.clone(), abi, wasm, sha256: sha256.clone(), owner });
    }
    sweep(st).await?;
    let new_hosts = old.as_ref().map(|o| hosts::added(&o.hosts, &about.hosts)).unwrap_or_default();
    let new_access = old.as_ref().map(|o| about.access.iter().filter(|a| !o.access.contains(a)).copied().collect()).unwrap_or_default();
    let replaces = old.map(|o| o.version.clone());
    Ok(Shown { token, about: about::whole(&about), sha256, size_bytes, updated_at: None, replaces, new_hosts, new_access })
}

/// Ставит или обновляет плагин из предложения. Настройки, которые ему ещё подходят, остаются.
pub async fn install(st: &AppState, token: &str, owner: Option<Uuid>) -> AppResult<Uuid> {
    let offer = lock(&st.plugins.offers).remove(token).filter(|o| o.at.elapsed() < OFFER && o.owner == owner);
    put(st, offer.ok_or_else(|| bad("предложение устарело, выберите файл ещё раз"))?).await
}
/// Предложение не пригодилось.
pub fn drop_offer(st: &AppState, token: &str) {
    lock(&st.plugins.offers).remove(token);
}
async fn put(st: &AppState, Offer { mut about, abi, wasm, sha256, owner, .. }: Offer) -> AppResult<Uuid> {
    about::personalize(&mut about, abi, owner.is_some());
    let mut tx = st.db.begin().await?;
    let old: Option<Plugin> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM plugins WHERE key = $1 AND owner_id IS NOT DISTINCT FROM $2 FOR UPDATE"
    )))
    .bind(&about.key)
    .bind(owner)
    .fetch_optional(&mut *tx)
    .await?;
    let id = old.as_ref().map_or_else(Uuid::now_v7, |p| p.id);
    if old.as_ref().is_some_and(|p| p.sha256 != sha256) {
        sqlx::query(
            "INSERT INTO plugin_versions (plugin_id, about, abi, wasm, sha256, installed_at) SELECT id, about, abi, wasm, sha256, installed_at FROM plugins WHERE id = $1
             ON CONFLICT (plugin_id, sha256) DO UPDATE SET installed_at = excluded.installed_at",
        )
        .bind(id)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "DELETE FROM plugin_versions WHERE plugin_id = $1 AND (sha256 = $2 OR sha256 NOT IN
                (SELECT sha256 FROM plugin_versions WHERE plugin_id = $1 AND sha256 <> $2 ORDER BY installed_at DESC LIMIT $3))",
        )
        .bind(id)
        .bind(&sha256)
        .bind(VERSIONS)
        .execute(&mut *tx)
        .await?;
    }
    let settings = old.as_ref().map(|p| about::keep(&about, p.settings.0.clone(), false)).unwrap_or_default();
    let secrets = old.as_ref().map(|p| p.secrets(st).into_iter().map(|(k, v)| (k, v.into())).collect()).unwrap_or_default();
    let secrets = seal(st, id, &about::keep(&about, secrets, true))?;
    sqlx::query(
        "INSERT INTO plugins (id, key, about, wasm, sha256, settings, secrets, abi, owner_id, enabled, auto_update)
            VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$9::uuid IS NOT NULL,$9::uuid IS NOT NULL)
         ON CONFLICT (id) DO UPDATE SET about = $3, wasm = $4, sha256 = $5, settings = $6, secrets = $7, abi = $8, last_error = NULL, needs_login = false,
            resting_until = NULL, installed_at = now(), refused = NULL",
    )
    .bind(id)
    .bind(&about.key)
    .bind(Json(&about))
    .bind(&*wasm)
    .bind(&sha256)
    .bind(Json(settings))
    .bind(secrets)
    .bind(abi as i32)
    .bind(owner)
    .execute(&mut *tx)
    .await?;
    // У источника-плагина своя строка среди источников: в ней порядок, пауза и статистика
    if about.provides.contains(&Can::Indexer) {
        sqlx::query(
            "INSERT INTO indexers (name, url, kind, plugin_id) VALUES ($1, '', 'plugin', $2)
             ON CONFLICT (plugin_id) DO UPDATE SET name = $1, streak = 0, paused_until = NULL",
        )
        .bind(about.name.trim())
        .bind(id)
        .execute(&mut *tx)
        .await?;
    } else {
        sqlx::query("DELETE FROM indexers WHERE plugin_id = $1").bind(id).execute(&mut *tx).await?;
    }
    // Дела, которых в новой версии нет
    let ticks: Vec<&str> = about.schedule.iter().map(|t| t.key.as_str()).collect();
    sqlx::query("DELETE FROM plugin_ticks WHERE plugin_id = $1 AND key <> ALL($2)").bind(id).bind(ticks).execute(&mut *tx).await?;
    tx.commit().await?;
    st.plugins.forget(id);
    sweep(st).await?;
    Ok(id)
}
fn seal(st: &AppState, id: Uuid, secrets: &Map<String, Value>) -> anyhow::Result<Option<String>> {
    let text = serde_json::to_string(secrets)?;
    (!secrets.is_empty()).then(|| st.vault.seal(&format!("plugin:{id}:secrets"), &text)).transpose()
}

/// Описания, сделанные до личных настроек, переписываются при запуске: установленный раньше плагин открывает людям вход сразу.
pub async fn settle(st: &AppState) -> sqlx::Result<()> {
    for table in ["plugins", "plugin_versions"] {
        let owned = if table == "plugins" { "owner_id IS NOT NULL" } else { "false" };
        let sql = format!("SELECT sha256, about, abi FROM {table} WHERE abi < 3 AND NOT {owned}");
        let old: Vec<(String, Json<About>, i32)> = sqlx::query_as(sqlx::AssertSqlSafe(sql)).fetch_all(&st.db).await?;
        for (sha256, was, abi) in old {
            let mut about = was.0.clone();
            about::personalize(&mut about, abi as u32, false);
            if about != was.0 {
                let sql = format!("UPDATE {table} SET about = $2 WHERE sha256 = $1 AND NOT {owned}");
                sqlx::query(sqlx::AssertSqlSafe(sql)).bind(sha256).bind(Json(about)).execute(&st.db).await?;
            }
        }
    }
    Ok(())
}

// ─── Прежние версии ───

#[derive(Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Version {
    pub version: String,
    pub installed_at: DateTime<Utc>,
    #[serde(skip)]
    pub plugin_id: Uuid,
}
pub async fn versions(st: &AppState) -> sqlx::Result<Vec<Version>> {
    sqlx::query_as("SELECT about->>'version' AS version, installed_at, plugin_id FROM plugin_versions ORDER BY installed_at DESC")
        .fetch_all(&st.db)
        .await
}
pub async fn rollback(st: &AppState, id: Uuid, version: &str) -> AppResult<()> {
    type Row = (Json<About>, i32, Vec<u8>, String);
    let old: Option<Row> = sqlx::query_as(
        "SELECT about, abi, wasm, sha256 FROM plugin_versions WHERE plugin_id = $1 AND about->>'version' = $2 ORDER BY installed_at DESC LIMIT 1",
    )
    .bind(id)
    .bind(version)
    .fetch_optional(&st.db)
    .await?;
    let owner = one(&st.db, id).await?.owner_id;
    let (Json(about), abi, wasm, sha256) = old.ok_or_else(|| bad("такой версии на сервере уже нет"))?;
    let (abi, wasm) = (abi as u32, Arc::new(wasm));
    put(st, Offer { at: Instant::now(), about, abi, wasm, sha256, owner }).await?;
    Ok(())
}

// ─── Настройки ───

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Change {
    enabled: Option<bool>,
    home: Option<bool>,
    via_agent: Option<bool>,
    auto_update: Option<bool>,
    shared_account: Option<bool>,
    /// Приложение на сайте плагина; пустой номер — убрать
    oauth_app: Option<oauth::App>,
    values: Map<String, Value>,
}
impl Change {
    /// То же с карточки источника: флаг у них с плагином общий.
    pub fn via_agent(on: bool) -> Self {
        Self { via_agent: Some(on), ..Self::default() }
    }
}
pub async fn change(st: &AppState, id: Uuid, c: Change) -> AppResult<()> {
    let mut p = one(&st.db, id).await?;
    let mut secrets: Map<String, Value> = p.secrets(st).into_iter().map(|(k, v)| (k, v.into())).collect();
    let mut secret_changed = false;
    for (key, v) in &c.values {
        let s = p.about.settings.iter().find(|s| s.key == *key).ok_or_else(|| bad(format!("у плагина нет настройки «{key}»")))?;
        let secret = s.kind == SettingKind::Secret;
        secret_changed |= secret;
        let to = if secret { &mut secrets } else { &mut p.settings.0 };
        match about::value(s, v).map_err(|e| field(key, e))? {
            Some(v) => to.insert(key.clone(), v),
            None => to.remove(key),
        };
    }
    if let Some(app) = c.oauth_app {
        // Пустой секрет — оставить прежний: сам он наружу не уходит
        let kept = oauth::app(st, &p).filter(|old| app.secret.is_empty() && old.id == app.id.trim());
        let app = kept.unwrap_or(oauth::App { id: app.id.trim().into(), secret: app.secret.trim().into() });
        p.oauth_app = (!app.id.is_empty())
            .then(|| st.vault.seal(&super::account::place(id, None, "oauth"), &serde_json::to_string(&app).unwrap_or_default()))
            .transpose()?;
    }
    p.shared_account = c.shared_account.unwrap_or(p.shared_account);
    p.secrets = seal(st, id, &secrets)?;
    p.enabled = c.enabled.unwrap_or(p.enabled);
    p.home = c.home.unwrap_or(p.home);
    p.via_agent = c.via_agent.unwrap_or(p.via_agent);
    p.auto_update = c.auto_update.unwrap_or(p.auto_update);
    let missing = p.missing(st);
    if c.enabled == Some(true)
        && let Some((key, label)) = missing
    {
        return Err(field(key, format!("сначала заполните «{label}»")));
    }
    // Проверяются настройки целиком, поэтому не раньше, чем заполнено всё нужное
    if missing.is_none() && (!c.values.is_empty() || c.enabled == Some(true)) {
        match call::fresh::<Value>(st, &p, Call::CheckSettings).await {
            Ok(_) | Err(Error { code: Some(Code::Unsupported), .. }) => {}
            Err(Error { field: Some(key), text, .. }) => return Err(field(key, text)),
            // Вход подключают отдельно, и у каждого он может быть свой: включить плагин это не мешает
            Err(Error { code: Some(Code::Login | Code::Account), .. }) if p.about.sign_in.is_some() => {}
            Err(e) => return Err(bad(e.text)),
        }
    }
    // Из памяти — раньше, чем из базы: иначе вызов, который ещё идёт, вернул бы cookie прежней записи
    st.plugins.forget(id);
    sqlx::query(
        "UPDATE plugins SET enabled = $2, home = $3, settings = $4, secrets = $5, cookies = CASE WHEN $6 THEN NULL ELSE cookies END,
            auto_update = $7, via_agent = $8, shared_account = $9, oauth_app = $10, resting_until = NULL WHERE id = $1",
    )
    .bind(id)
    .bind(p.enabled)
    .bind(p.home)
    .bind(&p.settings)
    .bind(&p.secrets)
    .bind(secret_changed)
    .bind(p.auto_update)
    .bind(p.via_agent)
    .bind(p.shared_account)
    .bind(&p.oauth_app)
    .execute(&st.db)
    .await?;
    st.plugins.forget(id);
    sqlx::query("UPDATE indexers SET streak = 0, paused_until = NULL WHERE plugin_id = $1").bind(id).execute(&st.db).await?;
    if c.auto_update == Some(true) {
        let st = st.clone();
        tokio::spawn(async move {
            if let Err(e) = super::ticks::update(&st).await {
                tracing::warn!(error = format!("{e:#}"), "cannot update plugins");
            }
        });
    }
    Ok(())
}

pub async fn remove(st: &AppState, id: Uuid) -> AppResult<()> {
    let source: Option<Uuid> = sqlx::query_scalar("SELECT id FROM indexers WHERE plugin_id = $1").bind(id).fetch_optional(&st.db).await?;
    st.plugins.forget(id);
    sqlx::query("DELETE FROM plugins WHERE id = $1").bind(id).execute(&st.db).await?;
    st.plugins.forget(id);
    if let Some(source) = source {
        sqlx::query("DELETE FROM notifications WHERE key = $1").bind(format!("source:{source}")).execute(&st.db).await?;
    }
    sweep(st).await?;
    Ok(())
}
