//! Журнал действий: что меняли администраторы.
//!
//! Правки строк в таблицах замечает общий слой [`watch`]: он сравнивает строку до и после запроса, поэтому маршрутам
//! ничего писать не нужно — новый добавляется строкой в [`RULES`]. Остальное пишут сами обработчики через [`write`].
//! Секреты в журнал не попадают: о них остаётся только «изменён».

use std::sync::{Arc, OnceLock};

use axum::{
    body::Body,
    extract::{MatchedPath, Request, State},
    http::{Method, request::Parts},
    middleware::Next,
    response::Response,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgPool, types::Json};
use uuid::Uuid;

use crate::{
    AppState,
    auth::User,
    say::{Lang, fill},
};

/// Длинные тексты в журнале не нужны целиком
const SHOWN: usize = 200;
const MAX_CHANGES: usize = 60;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Change {
    pub field: String,
    pub from: Value,
    pub to: Value,
}
impl Change {
    pub fn new(field: impl Into<String>, from: impl Serialize, to: impl Serialize) -> Self {
        Self { field: field.into(), from: json!(from), to: json!(to) }
    }
    /// Поле, значение которого показывать нельзя.
    pub fn hidden(field: impl Into<String>) -> Self {
        Self { field: field.into(), from: Value::Null, to: json!({"hidden": true}) }
    }
    pub fn is_hidden(&self) -> bool {
        self.to.get("hidden").is_some()
    }
}

/// Кто действует.
#[derive(Clone, Debug)]
pub struct By {
    id: Uuid,
    name: String,
    via: Option<String>,
}
impl From<&User> for By {
    fn from(u: &User) -> Self {
        Self { id: u.id, name: u.name.clone(), via: u.key.clone() }
    }
}

/// Сбой журнала не отменяет уже сделанного.
pub async fn write(db: &PgPool, by: impl Into<By>, kind: &str, target: Option<&str>, id: Option<Uuid>, changes: Vec<Change>) {
    let By { id: user, name, via } = by.into();
    let done = sqlx::query("INSERT INTO audit (user_id, user_name, via, kind, target, target_id, changes) VALUES ($1,$2,$3,$4,$5,$6,$7)")
        .bind(user)
        .bind(name)
        .bind(via)
        .bind(kind)
        .bind(target)
        .bind(id)
        .bind(Json(changes))
        .execute(db);
    if let Err(e) = done.await {
        tracing::error!(error = %e, kind, "cannot write to the audit log");
    }
}

// ─── Слова ───

/// Фразы лежат в разделе `audit` под видом действия. Вид из старой версии мог и не остаться — тогда он сам.
pub fn words(kind: &str, target: Option<&str>, via: Option<&str>, lang: Lang) -> String {
    let text = fill(lang.look(&format!("audit.{kind}")).unwrap_or(kind), &[("name", &target.unwrap_or("—"))]);
    match via {
        Some(key) => lang.fill("audit.via", &[("text", &text), ("key", &key)]),
        None => text,
    }
}

// ─── Правки строк ───

/// Таблица, за строками которой следим. Тяжёлые столбцы выбирать незачем, поэтому вместо таблицы бывает запрос.
struct Table {
    from: &'static str,
    /// Как называть строку
    name: &'static str,
    /// Значения этих полей не показываем: внутри бывают ключи
    opaque: &'static [&'static str],
}
const LIBRARIES: Table = Table { from: "libraries", name: "name", opaque: &[] };
const SOURCES: Table = Table { from: "indexers", name: "name", opaque: &["config"] };
const PROFILES: Table = Table { from: "profiles", name: "name", opaque: &[] };
const WEBHOOKS: Table = Table { from: "webhooks", name: "name", opaque: &["url", "chat_id"] };
const PLUGINS: Table = Table {
    from: "(SELECT id, about->>'name' AS name, about->>'version' AS version, enabled, home, via_agent, auto_update, shared_account, settings, secrets, account, oauth_app FROM plugins)",
    name: "name",
    opaque: &["settings", "secrets", "account", "oauth_app"],
};
const CATALOGS: Table = Table { from: "(SELECT id, name, url FROM plugin_catalogs)", name: "name", opaque: &["url"] };
const TITLES: Table = Table { from: "titles", name: "title", opaque: &[] };
const EPISODES: Table = Table {
    from: "(SELECT e.id, format('%s · S%sE%s', t.title, e.season, e.number) AS name, e.title, e.overview, e.air_date, e.season, e.number FROM episodes e JOIN titles t ON t.id = e.title_id)",
    name: "name",
    opaque: &[],
};
const STUDIOS: Table = Table { from: "studios", name: "name", opaque: &[] };
const FILES: Table = Table {
    from: "(SELECT f.id, regexp_replace(f.path, '^.*/', '') AS name, f.state, t.title FROM files f LEFT JOIN titles t ON t.id = f.title_id)",
    name: "name",
    opaque: &[],
};
const BLOCKLIST: Table = Table { from: "(SELECT id, name FROM blocklist)", name: "name", opaque: &[] };
const SETTINGS: Table = Table {
    from: "(SELECT '00000000-0000-0000-0000-000000000000'::uuid AS id, ''::text AS name, data FROM server_settings)",
    name: "name",
    opaque: &[],
};

type Rule = (Method, &'static str, &'static str, Option<&'static Table>);
/// Маршрут — вид действия — где строка. Без строки пишется само действие.
const RULES: &[Rule] = &[
    (Method::POST, "/api/admin/libraries", "library.add", Some(&LIBRARIES)),
    (Method::PATCH, "/api/admin/libraries/{id}", "library.edit", Some(&LIBRARIES)),
    (Method::DELETE, "/api/admin/libraries/{id}", "library.remove", Some(&LIBRARIES)),
    (Method::POST, "/api/admin/indexers", "source.add", Some(&SOURCES)),
    (Method::PATCH, "/api/admin/indexers/{id}", "source.edit", Some(&SOURCES)),
    (Method::DELETE, "/api/admin/indexers/{id}", "source.remove", Some(&SOURCES)),
    (Method::POST, "/api/admin/profiles", "profile.add", Some(&PROFILES)),
    (Method::PATCH, "/api/admin/profiles/{id}", "profile.edit", Some(&PROFILES)),
    (Method::DELETE, "/api/admin/profiles/{id}", "profile.remove", Some(&PROFILES)),
    (Method::POST, "/api/admin/plugins", "plugin.add", Some(&PLUGINS)),
    (Method::PATCH, "/api/admin/plugins/{id}", "plugin.edit", Some(&PLUGINS)),
    (Method::DELETE, "/api/admin/plugins/{id}", "plugin.remove", Some(&PLUGINS)),
    (Method::PUT, "/api/admin/plugins/{id}/account", "plugin.edit", Some(&PLUGINS)),
    (Method::DELETE, "/api/admin/plugins/{id}/account", "plugin.edit", Some(&PLUGINS)),
    (Method::POST, "/api/admin/plugins/{id}/oauth/finish", "plugin.edit", Some(&PLUGINS)),
    (Method::POST, "/api/admin/plugins/{id}/rollback", "plugin.rollback", Some(&PLUGINS)),
    (Method::POST, "/api/admin/plugins/catalogs", "catalog.add", Some(&CATALOGS)),
    (Method::DELETE, "/api/admin/plugins/catalogs/{id}", "catalog.remove", Some(&CATALOGS)),
    (Method::POST, "/api/admin/agent/token", "agent.token", None),
    (Method::DELETE, "/api/admin/agent/token", "agent.off", None),
    (Method::POST, "/api/admin/hub/pair", "hub.pair", None),
    (Method::POST, "/api/admin/hub/move", "hub.move", None),
    (Method::DELETE, "/api/admin/hub", "hub.off", None),
    (Method::POST, "/api/admin/webhooks", "webhook.add", Some(&WEBHOOKS)),
    (Method::PATCH, "/api/admin/webhooks/{id}", "webhook.edit", Some(&WEBHOOKS)),
    (Method::DELETE, "/api/admin/webhooks/{id}", "webhook.remove", Some(&WEBHOOKS)),
    (Method::PUT, "/api/admin/push/apple", "push.on", None),
    (Method::DELETE, "/api/admin/push/apple", "push.off", None),
    (Method::PATCH, "/api/admin/titles/{id}", "title.edit", Some(&TITLES)),
    (Method::DELETE, "/api/admin/titles/{id}", "title.remove", Some(&TITLES)),
    (Method::POST, "/api/admin/titles/{id}/identify", "title.identify", Some(&TITLES)),
    (Method::PUT, "/api/admin/titles/{id}/images/{kind}", "title.image", Some(&TITLES)),
    (Method::DELETE, "/api/admin/titles/{id}/images/{kind}", "title.image", Some(&TITLES)),
    (Method::PATCH, "/api/admin/episodes/{id}", "episode.edit", Some(&EPISODES)),
    (Method::DELETE, "/api/admin/files/{id}", "file.remove", Some(&FILES)),
    (Method::POST, "/api/admin/files/{id}/match", "file.match", Some(&FILES)),
    (Method::POST, "/api/admin/files/{id}/ignore", "file.ignore", Some(&FILES)),
    (Method::PATCH, "/api/admin/studios/{id}", "studio.edit", Some(&STUDIOS)),
    (Method::POST, "/api/admin/studios/{id}/merge", "studio.merge", Some(&STUDIOS)),
    (Method::DELETE, "/api/admin/blocklist/{id}", "blocklist.remove", Some(&BLOCKLIST)),
    (Method::DELETE, "/api/admin/blocklist", "blocklist.clear", None),
    (Method::DELETE, "/api/admin/cache", "cache.clear", None),
    (Method::POST, "/api/admin/taste/model", "meaning.on", None),
    (Method::DELETE, "/api/admin/taste/model", "meaning.off", None),
    (Method::POST, "/api/admin/taste/train", "taste.train", None),
    (Method::PATCH, "/api/admin/settings", "settings.edit", Some(&SETTINGS)),
];

/// Служебное: меняется само и о действии человека не говорит.
const NOISE: &[&str] = &[
    "id",
    "session",
    "cookies",
    "searches",
    "failures",
    "streak",
    "total_ms",
    "recent_ms",
    "taken",
    "search_names",
    "locked",
    "age",
    "last_error",
    "paused_until",
];

/// Называют ли так секрет.
pub fn secret(name: &str) -> bool {
    let n = name.to_lowercase();
    ["key", "token", "secret", "password", "cookie", "username", "authorization", "pwd", "session"].iter().any(|w| n.contains(w))
}
/// `max_age` → `maxAge`.
fn camel(s: &str) -> String {
    let mut up = false;
    s.chars()
        .filter_map(|c| {
            if c == '_' {
                up = true;
                return None;
            }
            Some(if std::mem::take(&mut up) { c.to_ascii_uppercase() } else { c })
        })
        .collect()
}
/// Что можно показать: у адресов — только сайт, длинное — началом.
fn shown(v: &Value) -> Value {
    match v {
        Value::String(s) if s.contains("://") => url::Url::parse(s).ok().and_then(|u| u.host_str().map(Value::from)).unwrap_or(Value::Null),
        Value::String(s) if s.chars().count() > SHOWN => format!("{}…", s.chars().take(SHOWN).collect::<String>()).into(),
        Value::Array(a) => a.iter().map(shown).collect(),
        v => v.clone(),
    }
}
/// Чем строки отличаются. Вложенное — через точку.
pub fn diff(from: &Value, to: &Value, opaque: &[&str]) -> Vec<Change> {
    fn walk(at: &str, a: &Value, b: &Value, opaque: &[&str], out: &mut Vec<Change>) {
        if a == b || out.len() >= MAX_CHANGES {
            return;
        }
        let name = at.rsplit('.').next().unwrap_or(at);
        if opaque.contains(&at) || !at.is_empty() && secret(name) {
            return out.push(Change::hidden(camel(at)));
        }
        let empty = serde_json::Map::new();
        match (a, b) {
            (Value::Object(_) | Value::Null, Value::Object(_)) | (Value::Object(_), Value::Null) => {
                let (a, b) = (a.as_object().unwrap_or(&empty), b.as_object().unwrap_or(&empty));
                let mut keys: Vec<&String> = a.keys().chain(b.keys().filter(|k| !a.contains_key(*k))).collect();
                keys.sort_unstable();
                for k in keys {
                    if at.is_empty() && (NOISE.contains(&k.as_str()) || k.ends_with("_at")) {
                        continue;
                    }
                    // Настройки сервера лежат в одном столбце: лишнее слово в имени поля ни к чему
                    let path = if at.is_empty() || at == "data" { k.clone() } else { format!("{at}.{k}") };
                    walk(&path, a.get(k).unwrap_or(&Value::Null), b.get(k).unwrap_or(&Value::Null), opaque, out);
                }
            }
            _ => {
                let (x, y) = (shown(a), shown(b));
                // Видимая часть одинакова, а значение другое: скрытое и осталось скрытым
                out.push(if x == y { Change::hidden(camel(at)) } else { Change { field: camel(at), from: x, to: y } });
            }
        }
    }
    let mut out = Vec::new();
    walk("", from, to, opaque, &mut out);
    out
}

async fn row(db: &PgPool, t: &Table, id: Uuid) -> Option<(String, Value)> {
    let name = t.name;
    let q = format!("SELECT coalesce(r.{name}, ''), to_jsonb(r) FROM {} r WHERE r.id = $1", t.from);
    sqlx::query_as(sqlx::AssertSqlSafe(q))
        .bind(id)
        .fetch_optional(db)
        .await
        .inspect_err(|e| tracing::error!(error = %e, "cannot read a row for the audit log"))
        .ok()?
}

/// Кто прошёл проверку прав. Заполняет извлекатель, читает слой: сам он прав не проверяет.
#[derive(Clone, Default)]
struct Actor(Arc<OnceLock<By>>);
pub fn sign(parts: &Parts, u: &User) {
    if let Some(a) = parts.extensions.get::<Actor>() {
        let _ = a.0.set(u.into());
    }
}

pub async fn watch(State(st): State<AppState>, path: Option<MatchedPath>, mut req: Request, next: Next) -> Response {
    let rule = path.as_ref().and_then(|p| RULES.iter().find(|r| r.0 == *req.method() && r.1 == p.as_str()));
    let Some((method, path, kind, table)) = rule else { return next.run(req).await };
    let id = path.split('/').position(|s| s == "{id}").and_then(|n| req.uri().path().split('/').nth(n)?.parse::<Uuid>().ok());
    // У настроек строка одна
    let id = if *kind == "settings.edit" { Some(Uuid::nil()) } else { id };
    let before = match (table, id) {
        (Some(t), Some(id)) => row(&st.db, t, id).await,
        _ => None,
    };
    let actor = Actor::default();
    req.extensions_mut().insert(actor.clone());
    let mut res = next.run(req).await;
    let Some(by) = actor.0.get().cloned().filter(|_| res.status().is_success()) else { return res };
    let Some(t) = table else {
        write(&st.db, by, kind, None, None, vec![]).await;
        return res;
    };
    let id = match id {
        Some(id) => id,
        // Новая строка: её номер — в ответе
        None => {
            let (parts, body) = res.into_parts();
            let Ok(data) = axum::body::to_bytes(body, 32 << 20).await else { return Response::from_parts(parts, Body::empty()) };
            let id = serde_json::from_slice::<Value>(&data).ok().and_then(|v| v["id"].as_str()?.parse().ok());
            res = Response::from_parts(parts, Body::from(data));
            let Some(id) = id else { return res };
            id
        }
    };
    let after = if method == Method::DELETE { None } else { row(&st.db, t, id).await };
    let changes = match (&before, &after) {
        (Some(a), Some(b)) => diff(&a.1, &b.1, t.opaque),
        _ => vec![],
    };
    // «Сохранить» без правок — не действие
    if kind.ends_with(".edit") && changes.is_empty() || kind.ends_with(".remove") && before.is_none() {
        return res;
    }
    let name = before.or(after).map(|r| r.0).filter(|n| !n.is_empty());
    write(&st.db, by, kind, name.as_deref(), Some(id).filter(|id| !id.is_nil()), changes).await;
    res
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_are_only_mentioned() {
        let a =
            json!({"id": 1, "name": "A", "api_key": "v1.old", "url": "https://a.example/x?apikey=1", "config": {"q": 1}, "last_ok_at": 1});
        let b =
            json!({"id": 1, "name": "B", "api_key": "v1.new", "url": "https://a.example/x?apikey=2", "config": {"q": 2}, "last_ok_at": 2});
        let d = diff(&a, &b, &["config"]);
        let text = json!(d).to_string();
        assert!(!text.contains("v1.") && !text.contains("apikey="), "{text}");
        assert_eq!(d.iter().map(|c| c.field.as_str()).collect::<Vec<_>>(), ["apiKey", "config", "name", "url"]);
        assert!(d.iter().filter(|c| c.field != "name").all(Change::is_hidden));
        assert_eq!(d[2], Change::new("name", "A", "B"));
    }

    #[test]
    fn settings_are_flat() {
        let a = json!({"data": {"serverName": "A", "tmdbKey": null, "playback": {"crf": 20}}});
        let b = json!({"data": {"serverName": "A", "tmdbKey": "v1.x", "playback": {"crf": 22}}});
        assert_eq!(diff(&a, &b, &[]), [Change::new("playback.crf", 20, 22), Change::hidden("tmdbKey")]);
    }

    #[test]
    fn every_action_has_words() {
        for (_, path, kind, _) in RULES {
            assert!(Lang::RU.look(&format!("audit.{kind}")).is_some(), "{path}: {kind}");
        }
        assert_eq!(words("library.add", Some("Кино"), None, Lang::RU), "Добавлена медиатека «Кино»");
        assert_eq!(words("person.block", Some("Ada"), Some("Бот"), Lang::EN), "Access blocked: Ada · key «Бот»");
    }
}
