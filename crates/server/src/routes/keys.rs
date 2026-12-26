//! Ключи API: программа действует от имени администратора, который её завёл, но только в пределах области ключа.
//!
//! Маршрут, которого нет в [`OPEN`], ключу закрыт. Так новый маршрут не откроется программам сам собой.

use axum::{
    Json, Router,
    extract::{MatchedPath, Path, State},
    http::{Method, StatusCode, request::Parts},
    routing::{delete, get},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    AppState,
    audit::{self, Change},
    auth::{Admin, USER, User},
    crypto::{random_token, sha256},
    error::{AppError, AppResult, Body, field},
};

pub fn routes() -> Router<AppState> {
    Router::new().route("/api/admin/keys", get(list).post(add)).route("/api/admin/keys/{id}", delete(remove))
}

const PREFIX: &str = "dck_";

/// Каждая следующая включает предыдущие.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Scope {
    /// Каталог и состояние сервера
    Read,
    /// Медиатеки, описания, загрузки и заявки
    Library,
    /// Люди, источники, настройки, журналы
    Admin,
}
impl Scope {
    fn parse(s: &str) -> Option<Self> {
        serde_json::from_value(s.into()).ok()
    }
}

const G: Method = Method::GET;
const P: Method = Method::POST;
const E: Method = Method::PATCH;
const U: Method = Method::PUT;
const D: Method = Method::DELETE;
/// Личного — «смотрю», списков, комнат, просмотра — здесь нет: ключ принадлежит программе, а не зрителю.
/// Нет и того, что открыло бы больше, чем дали: ключей, копии базы, установки плагинов.
const OPEN: &[(Method, &str, Scope)] = &[
    (G, "/api/libraries", Scope::Read),
    (G, "/api/titles", Scope::Read),
    (G, "/api/titles/facets", Scope::Read),
    (G, "/api/titles/ids", Scope::Read),
    (G, "/api/titles/{id}", Scope::Read),
    (G, "/api/titles/{id}/episodes", Scope::Read),
    (G, "/api/titles/{id}/similar", Scope::Read),
    (G, "/api/titles/{id}/versions", Scope::Read),
    (G, "/api/people/{id}", Scope::Read),
    (G, "/api/search", Scope::Read),
    (G, "/api/search/meaning", Scope::Read),
    (G, "/api/genres", Scope::Read),
    (G, "/api/studios", Scope::Read),
    (G, "/api/calendar", Scope::Read),
    (G, "/api/missing", Scope::Read),
    (G, "/api/images/{id}", Scope::Read),
    (G, "/api/plugins/art/{id}", Scope::Read),
    (G, "/api/downloads", Scope::Read),
    (G, "/api/admin/overview", Scope::Read),
    (G, "/api/admin/system", Scope::Read),
    (G, "/api/admin/jobs", Scope::Read),
    (G, "/api/admin/schedule", Scope::Read),
    (G, "/api/admin/taste", Scope::Read),
    (G, "/api/admin/libraries", Scope::Read),
    (G, "/api/admin/files", Scope::Read),
    (G, "/api/admin/files/{id}", Scope::Read),
    (G, "/api/admin/studios", Scope::Read),
    (P, "/api/admin/libraries/{id}/scan", Scope::Library),
    (P, "/api/admin/files/{id}/match", Scope::Library),
    (P, "/api/admin/files/{id}/ignore", Scope::Library),
    (G, "/api/admin/metadata/search", Scope::Library),
    (E, "/api/admin/titles/{id}", Scope::Library),
    (G, "/api/admin/titles/{id}/edit", Scope::Library),
    (G, "/api/admin/titles/{id}/images", Scope::Library),
    (U, "/api/admin/titles/{id}/images/{kind}", Scope::Library),
    (D, "/api/admin/titles/{id}/images/{kind}", Scope::Library),
    (E, "/api/admin/episodes/{id}", Scope::Library),
    (P, "/api/admin/titles/{id}/identify", Scope::Library),
    (P, "/api/admin/titles/{id}/refresh", Scope::Library),
    (E, "/api/admin/studios/{id}", Scope::Library),
    (P, "/api/admin/studios/{id}/merge", Scope::Library),
    (P, "/api/admin/jobs/{id}/retry", Scope::Library),
    (G, "/api/releases", Scope::Library),
    (G, "/api/releases/live", Scope::Library),
    (G, "/api/titles/{id}/releases/live", Scope::Library),
    (G, "/api/titles/{id}/releases", Scope::Library),
    (G, "/api/titles/{id}/follow", Scope::Library),
    (U, "/api/titles/{id}/follow", Scope::Library),
    (D, "/api/titles/{id}/follow", Scope::Library),
    (P, "/api/titles/{id}/follow/search", Scope::Library),
    (P, "/api/downloads/inspect", Scope::Library),
    (P, "/api/downloads", Scope::Library),
    (D, "/api/downloads/{id}", Scope::Library),
    (P, "/api/downloads/{id}/block", Scope::Library),
    (P, "/api/downloads/{id}/keep", Scope::Library),
    (P, "/api/downloads/{id}/pause", Scope::Library),
    (P, "/api/downloads/{id}/resume", Scope::Library),
    (G, "/api/requests", Scope::Library),
    (P, "/api/requests/{id}/approve", Scope::Library),
    (P, "/api/requests/{id}/decline", Scope::Library),
    (G, "/api/admin/profiles", Scope::Library),
    (G, "/api/admin/history", Scope::Library),
    (G, "/api/admin/blocklist", Scope::Library),
    (P, "/api/admin/libraries", Scope::Admin),
    (P, "/api/admin/taste/model", Scope::Admin),
    (D, "/api/admin/taste/model", Scope::Admin),
    (P, "/api/admin/taste/train", Scope::Admin),
    (E, "/api/admin/libraries/{id}", Scope::Admin),
    (D, "/api/admin/libraries/{id}", Scope::Admin),
    (D, "/api/admin/titles/{id}", Scope::Admin),
    (P, "/api/admin/titles/bulk", Scope::Admin),
    (D, "/api/admin/files/{id}", Scope::Admin),
    (G, "/api/admin/fs", Scope::Admin),
    (P, "/api/admin/profiles", Scope::Admin),
    (E, "/api/admin/profiles/{id}", Scope::Admin),
    (D, "/api/admin/profiles/{id}", Scope::Admin),
    (D, "/api/admin/blocklist", Scope::Admin),
    (D, "/api/admin/blocklist/{id}", Scope::Admin),
    (G, "/api/admin/indexers", Scope::Admin),
    (P, "/api/admin/indexers", Scope::Admin),
    (E, "/api/admin/indexers/{id}", Scope::Admin),
    (D, "/api/admin/indexers/{id}", Scope::Admin),
    (P, "/api/admin/indexers/{id}/test", Scope::Admin),
    (G, "/api/admin/plugins", Scope::Admin),
    (G, "/api/admin/plugins/{id}/log", Scope::Admin),
    (P, "/api/admin/plugins/{id}/test", Scope::Admin),
    (G, "/api/admin/providers", Scope::Admin),
    (G, "/api/admin/webhooks", Scope::Admin),
    (P, "/api/admin/webhooks", Scope::Admin),
    (E, "/api/admin/webhooks/{id}", Scope::Admin),
    (D, "/api/admin/webhooks/{id}", Scope::Admin),
    (P, "/api/admin/webhooks/{id}/test", Scope::Admin),
    (G, "/api/admin/users", Scope::Admin),
    (P, "/api/admin/users/bulk", Scope::Admin),
    (G, "/api/admin/users/{id}", Scope::Admin),
    (E, "/api/admin/users/{id}", Scope::Admin),
    (D, "/api/admin/users/{id}", Scope::Admin),
    (U, "/api/admin/users/{id}/roles", Scope::Admin),
    (G, "/api/admin/users/{id}/visible", Scope::Admin),
    (D, "/api/admin/users/{id}/sessions", Scope::Admin),
    (D, "/api/admin/users/{id}/sessions/{sid}", Scope::Admin),
    (G, "/api/admin/reports", Scope::Admin),
    (P, "/api/admin/reports/{id}/resolve", Scope::Admin),
    (G, "/api/admin/invites", Scope::Admin),
    (P, "/api/admin/invites", Scope::Admin),
    (D, "/api/admin/invites/{id}", Scope::Admin),
    (G, "/api/admin/presets", Scope::Admin),
    (P, "/api/admin/presets", Scope::Admin),
    (E, "/api/admin/presets/{id}", Scope::Admin),
    (D, "/api/admin/presets/{id}", Scope::Admin),
    (D, "/api/admin/playing/{id}", Scope::Admin),
    (P, "/api/admin/playing/{id}/message", Scope::Admin),
    (P, "/api/admin/schedule/{key}/run", Scope::Admin),
    (G, "/api/admin/search", Scope::Admin),
    (G, "/api/admin/logs", Scope::Admin),
    (G, "/api/admin/audit", Scope::Admin),
    (G, "/api/admin/flow", Scope::Admin),
    (G, "/api/admin/flow/{id}", Scope::Admin),
    (G, "/api/admin/settings", Scope::Admin),
    (E, "/api/admin/settings", Scope::Admin),
    (G, "/api/admin/settings/export", Scope::Admin),
    (P, "/api/admin/settings/import", Scope::Admin),
    (D, "/api/admin/cache", Scope::Admin),
    (G, "/api/admin/backup", Scope::Admin),
    (P, "/api/admin/backup", Scope::Admin),
];
fn needed(method: &Method, path: &str) -> Option<Scope> {
    // HEAD — тот же GET, только без тела
    let method = if *method == Method::HEAD { &G } else { method };
    OPEN.iter().find(|(m, p, _)| m == method && *p == path).map(|r| r.2)
}

pub fn is_key(token: &str) -> bool {
    token.starts_with(PREFIX)
}

#[derive(sqlx::FromRow)]
struct Holder {
    #[sqlx(flatten)]
    user: User,
    scopes: Vec<String>,
}
/// Чей ключ и пускает ли он сюда. Создатель перестал быть администратором — ключ не действует.
pub async fn user(st: &AppState, token: &str, parts: &Parts) -> AppResult<User> {
    let Holder { user, scopes } = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {USER}, '{}'::uuid AS session_id, k.name AS key, k.scopes FROM api_keys k JOIN users u ON u.id = k.user_id WHERE k.key_hash = $1",
        Uuid::nil()
    )))
    .bind(sha256(token).to_vec())
    .fetch_optional(&st.db)
    .await?
    .ok_or(AppError::Unauthorized)?;
    if !user.is_admin() || user.barred().is_err() {
        return Err(AppError::Unauthorized);
    }
    sqlx::query("UPDATE api_keys SET last_used_at = now() WHERE key_hash = $1 AND (last_used_at IS NULL OR last_used_at < now() - interval '1 minute')")
        .bind(sha256(token).to_vec())
        .execute(&st.db)
        .await?;
    let need = parts.extensions.get::<MatchedPath>().and_then(|p| needed(&parts.method, p.as_str()));
    let have = scopes.iter().filter_map(|s| Scope::parse(s)).max();
    match need {
        None => Err(AppError::Forbidden("ключам API это закрыто")),
        Some(need) if have.is_some_and(|h| h >= need) => Ok(user),
        Some(_) => Err(AppError::Forbidden("у этого ключа API нет нужной области действия")),
    }
}

// ─── Управление ───

#[derive(Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
struct Key {
    id: Uuid,
    name: String,
    scopes: Vec<String>,
    created_at: DateTime<Utc>,
    last_used_at: Option<DateTime<Utc>>,
}
async fn list(State(st): State<AppState>, Admin(_): Admin) -> AppResult<Json<Vec<Key>>> {
    let keys = sqlx::query_as("SELECT id, name, scopes, created_at, last_used_at FROM api_keys ORDER BY created_at DESC, id DESC");
    Ok(Json(keys.fetch_all(&st.db).await?))
}
#[derive(Deserialize)]
struct NewKey {
    name: String,
    scopes: Vec<String>,
}
async fn add(State(st): State<AppState>, Admin(me): Admin, Body(b): Body<NewKey>) -> AppResult<Json<Value>> {
    let name: String = b.name.trim().chars().take(60).collect();
    if name.is_empty() {
        return Err(field("name", "нужно название"));
    }
    let mut scopes = b.scopes;
    scopes.sort();
    scopes.dedup();
    if scopes.is_empty() || scopes.iter().any(|s| Scope::parse(s).is_none()) {
        return Err(field("scopes", "области действия — read, library, admin"));
    }
    let key = format!("{PREFIX}{}", random_token()?);
    let new: Key = sqlx::query_as(
        "INSERT INTO api_keys (name, key_hash, scopes, user_id) VALUES ($1,$2,$3,$4) RETURNING id, name, scopes, created_at, last_used_at",
    )
    .bind(&name)
    .bind(sha256(&key).to_vec())
    .bind(&scopes)
    .bind(me.id)
    .fetch_one(&st.db)
    .await?;
    audit::write(&st.db, &me, "key.add", Some(&name), Some(new.id), vec![Change::new("scopes", Value::Null, &scopes)]).await;
    let mut v = json!(new);
    v["key"] = key.into();
    Ok(Json(v))
}
async fn remove(State(st): State<AppState>, Admin(me): Admin, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    let name: String = sqlx::query_scalar("DELETE FROM api_keys WHERE id = $1 RETURNING name").bind(id).fetch_one(&st.db).await?;
    audit::write(&st.db, &me, "key.remove", Some(&name), Some(id), vec![]).await;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn personal_and_dangerous_routes_are_closed() {
        for path in ["/api/me", "/api/history", "/api/playback", "/api/rooms", "/api/stats", "/api/admin/keys", "/api/admin/backup/file"] {
            assert_eq!(needed(&G, path), None, "{path}");
        }
        assert_eq!(needed(&P, "/api/admin/plugins"), None);
        assert_eq!(needed(&Method::HEAD, "/api/titles"), Some(Scope::Read));
        assert!(Scope::Admin > Scope::Library && Scope::Library > Scope::Read);
        for (i, a) in OPEN.iter().enumerate() {
            assert!(!OPEN[..i].iter().any(|b| b.0 == a.0 && b.1 == a.1), "{} дважды", a.1);
            assert!(a.0 == G || a.2 > Scope::Read, "{} меняет данные", a.1);
        }
    }
}
