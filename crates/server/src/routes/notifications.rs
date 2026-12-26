//! Уведомления человека и вебхуки, которые настраивает админ.

use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    routing::{get, patch, post},
};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    AppState,
    auth::{Admin, User, Viewer},
    error::{AppError, AppResult, Body, bad},
    images::url,
    notices::{Data, Kind, href, words},
    say::{Lang, lang},
    secrets,
    webhooks::{self, Format},
};

const PAGE: i64 = 100;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/notifications", get(list))
        .route("/api/notifications/read", post(read))
        .route("/api/admin/webhooks", get(hooks).post(add))
        .route("/api/admin/webhooks/{id}", patch(edit).delete(remove))
        .route("/api/admin/webhooks/{id}/test", post(test))
}

#[derive(sqlx::FromRow)]
struct Row {
    id: Uuid,
    kind: Kind,
    title_id: Option<Uuid>,
    name: Option<String>,
    poster_id: Option<Uuid>,
    data: sqlx::types::Json<Data>,
    at: DateTime<Utc>,
    read: bool,
}
impl Row {
    fn json(self, lang: Lang) -> Value {
        let (title, text) = words(self.kind, self.name, &self.data, lang);
        json!({
            "id": self.id, "kind": self.kind, "title": title, "text": text, "href": href(self.title_id, &self.data),
            "image": url(self.poster_id), "at": self.at, "read": self.read,
        })
    }
}
/// Уведомления человека. Тайтл могли закрыть уже после уведомления.
fn from(u: &User) -> String {
    format!("FROM notifications n LEFT JOIN titles t ON t.id = n.title_id WHERE n.user_id = $1 AND (n.title_id IS NULL OR {})", u.sees())
}
const COLUMNS: &str = "n.id, n.kind, n.title_id, t.title AS name, t.poster_id, n.data, n.at, n.read";

/// Уведомление для отправки на устройство: непрочитанное и всё ещё доступное человеку. С ним — вид и время.
pub(crate) async fn one(st: &AppState, u: &User, id: Uuid, lang: Lang) -> AppResult<Option<(Kind, DateTime<Utc>, Value)>> {
    let row: Option<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT {COLUMNS} {} AND NOT n.read AND n.id = $2", from(u))))
        .bind(u.id)
        .bind(id)
        .fetch_optional(&st.db)
        .await?;
    Ok(row.map(|r| (r.kind, r.at, r.json(lang))))
}
/// Непрочитанное, что появилось после `since`, но не старше пяти минут: остальное покажет список.
pub(super) async fn news(st: &AppState, u: &User, lang: Lang, since: DateTime<Utc>) -> AppResult<Vec<(Uuid, DateTime<Utc>, Value)>> {
    let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} {} AND NOT n.read AND n.at >= greatest($2, now() - interval '5 minutes') ORDER BY n.at, n.id LIMIT 20",
        from(u)
    )))
    .bind(u.id)
    .bind(since)
    .fetch_all(&st.db)
    .await?;
    Ok(rows.into_iter().map(|r| (r.id, r.at, r.json(lang))).collect())
}
async fn list(State(st): State<AppState>, Viewer(u): Viewer, headers: HeaderMap) -> AppResult<Json<Value>> {
    let from = from(&u);
    let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT {COLUMNS} {from} ORDER BY n.at DESC, n.id DESC LIMIT {PAGE}")))
        .bind(u.id)
        .fetch_all(&st.db)
        .await?;
    let unread: i64 =
        sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) {from} AND NOT n.read"))).bind(u.id).fetch_one(&st.db).await?;
    let lang = lang(&headers);
    Ok(Json(json!({"unread": unread, "items": rows.into_iter().map(|r| r.json(lang)).collect::<Vec<_>>()})))
}

#[derive(Deserialize)]
struct Read {
    ids: Option<Vec<Uuid>>,
}
async fn read(State(st): State<AppState>, Viewer(u): Viewer, Body(b): Body<Read>) -> AppResult<StatusCode> {
    sqlx::query("UPDATE notifications SET read = true WHERE user_id = $1 AND NOT read AND ($2::uuid[] IS NULL OR id = ANY($2))")
        .bind(u.id)
        .bind(b.ids)
        .execute(&st.db)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

// ─── Вебхуки ───

#[derive(sqlx::FromRow)]
struct Hook {
    id: Uuid,
    name: String,
    url: String,
    format: Format,
    chat_id: Option<String>,
    events: Vec<Kind>,
    enabled: bool,
    last_error: Option<String>,
}
impl Hook {
    /// Адрес — секрет: виден только узел сайта.
    fn json(&self, st: &AppState) -> Value {
        let url = st.vault.open(&secrets::place("webhook", self.id, "url"), &self.url);
        let host = url.and_then(|u| url::Url::parse(&u).ok()).and_then(|u| u.host_str().map(str::to_string));
        json!({
            "id": self.id, "name": self.name, "url": host, "format": self.format, "chatId": self.chat_id, "events": self.events,
            "enabled": self.enabled, "lastError": self.last_error,
        })
    }
}
const SELECT: &str = "SELECT id, name, url, format, chat_id, events, enabled, last_error FROM webhooks";

async fn hook(st: &AppState, id: Uuid) -> AppResult<Hook> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!("{SELECT} WHERE id = $1"))).bind(id).fetch_one(&st.db).await?)
}
async fn hooks(State(st): State<AppState>, Admin(_): Admin) -> AppResult<Json<Vec<Value>>> {
    let all: Vec<Hook> = sqlx::query_as(sqlx::AssertSqlSafe(format!("{SELECT} ORDER BY created_at"))).fetch_all(&st.db).await?;
    Ok(Json(all.iter().map(|h| h.json(&st)).collect()))
}

/// Чего в теле нет, остаётся прежним.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct HookBody {
    name: Option<String>,
    url: Option<String>,
    format: Option<Format>,
    chat_id: Option<String>,
    events: Option<Vec<Kind>>,
    enabled: Option<bool>,
}
async fn save(st: &AppState, mut h: Hook, b: HookBody) -> AppResult<Json<Value>> {
    h.name = b.name.map_or(h.name, |n| n.trim().chars().take(100).collect());
    h.format = b.format.unwrap_or(h.format);
    h.chat_id = b.chat_id.map(|c| c.trim().to_string()).or(h.chat_id).filter(|c| !c.is_empty() && h.format == Format::Telegram);
    h.events = b.events.unwrap_or(h.events);
    h.events.sort_unstable_by_key(|k| *k as u8);
    h.events.dedup();
    h.events.retain(|k| !k.personal());
    h.enabled = b.enabled.unwrap_or(h.enabled);
    if h.name.is_empty() {
        return Err(bad("нужно название"));
    }
    if h.format == Format::Telegram && h.chat_id.is_none() {
        return Err(bad("для Telegram нужен chatId"));
    }
    if let Some(url) = b.url {
        let mut url = url::Url::parse(url.trim()).map_err(|_| bad("нужен полный адрес https"))?;
        webhooks::check(&url, st.config.webhooks_home).map_err(|e| bad(e.to_string()))?;
        // Хватит и адреса бота
        if h.format == Format::Telegram && !url.path().ends_with("/sendMessage") {
            url.set_path(&format!("{}/sendMessage", url.path().trim_end_matches('/')));
        }
        h.url = st.vault.seal(&secrets::place("webhook", h.id, "url"), url.as_str())?;
    }
    if h.url.is_empty() {
        return Err(bad("нужен адрес"));
    }
    sqlx::query(
        "INSERT INTO webhooks (id, name, url, format, chat_id, events, enabled) VALUES ($1,$2,$3,$4,$5,$6,$7)
         ON CONFLICT (id) DO UPDATE SET name = $2, url = $3, format = $4, chat_id = $5, events = $6, enabled = $7, last_error = NULL",
    )
    .bind(h.id)
    .bind(&h.name)
    .bind(&h.url)
    .bind(h.format)
    .bind(&h.chat_id)
    .bind(&h.events)
    .bind(h.enabled)
    .execute(&st.db)
    .await?;
    Ok(Json(hook(st, h.id).await?.json(st)))
}
async fn add(State(st): State<AppState>, Admin(_): Admin, Body(b): Body<HookBody>) -> AppResult<Json<Value>> {
    let blank = Hook {
        id: Uuid::now_v7(),
        name: String::new(),
        url: String::new(),
        format: Format::Json,
        chat_id: None,
        events: vec![],
        enabled: true,
        last_error: None,
    };
    save(&st, blank, b).await
}
async fn edit(State(st): State<AppState>, Admin(_): Admin, Path(id): Path<Uuid>, Body(b): Body<HookBody>) -> AppResult<Json<Value>> {
    save(&st, hook(&st, id).await?, b).await
}
async fn remove(State(st): State<AppState>, Admin(_): Admin, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    let gone = sqlx::query("DELETE FROM webhooks WHERE id = $1").bind(id).execute(&st.db).await?;
    if gone.rows_affected() == 0 { Err(AppError::NotFound) } else { Ok(StatusCode::NO_CONTENT) }
}
async fn test(State(st): State<AppState>, Admin(_): Admin, Path(id): Path<Uuid>) -> AppResult<Json<Value>> {
    Ok(Json(match webhooks::test(&st, id).await? {
        None => json!({"ok": true}),
        Some(e) => json!({"ok": false, "error": e}),
    }))
}
