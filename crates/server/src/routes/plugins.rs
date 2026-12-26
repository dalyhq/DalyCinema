//! Плагины: установка, настройки, проверка, журнал и каталоги. Только для администратора.

use axum::{
    Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, FromRequest, Path, Query, Request, State, rejection::BytesRejection},
    http::{StatusCode, header},
    routing::{delete, get, post},
};
use chrono::{DateTime, Utc};
use dalycinema_plugin::{ActionResult, Visit};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::{
    AppState,
    auth::{Admin, Viewer, merge},
    error::{AppResult, Body, bad},
    plugins::{
        self, Change, Plugin, Shown,
        catalog::{self, Available, MAX_WASM},
        compare, connect,
        info::{self, Provider},
        menu, section, trial,
    },
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/admin/plugins", get(list).post(install))
        .route("/api/admin/plugins/available", get(available))
        .route("/api/admin/plugins/catalogs", get(catalogs).post(add_catalog))
        .route("/api/admin/plugins/catalogs/{id}", delete(remove_catalog))
        .route("/api/admin/plugins/{id}", axum::routing::patch(edit).delete(remove))
        .route("/api/admin/plugins/{id}/test", post(test))
        .route("/api/admin/plugins/{id}/try", post(attempt))
        .route("/api/admin/plugins/{id}/rollback", post(rollback))
        .route("/api/admin/plugins/{id}/log", get(log))
        .route("/api/admin/providers", get(providers))
        .route("/api/plugins/art/{id}", get(plugins::art::serve))
        .route("/api/plugins/actions", get(actions))
        .route("/api/plugins/{id}/actions/{key}", post(act))
        .route("/api/plugins/pages", get(doors))
        .route("/api/plugins/sections", get(sections))
        .route("/api/plugins/{id}/page", get(page).post(submit))
}
/// Отдельно: файл плагина больше, чем разрешено остальным запросам.
pub fn upload() -> Router<AppState> {
    Router::new().route("/api/admin/plugins/inspect", post(inspect).layer(DefaultBodyLimit::max(MAX_WASM)))
}

/// Что нужно карточкам всех плагинов сразу.
struct Around {
    available: Vec<Available>,
    versions: Vec<plugins::Version>,
    abilities: Vec<Ability>,
    people: Vec<Person>,
}
#[derive(Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
struct Ability {
    #[serde(skip)]
    plugin_id: Uuid,
    ability: String,
    calls: i64,
    failures: i64,
    last_at: DateTime<Utc>,
    last_ms: i32,
    error: Option<String>,
}
/// Кто подключил свой аккаунт. Под каким именем он на сайте и что ввёл — его дело.
#[derive(Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
struct Person {
    #[serde(skip)]
    plugin_id: Uuid,
    user_id: Uuid,
    name: String,
    state: String,
    watching: bool,
}
async fn around(st: &AppState) -> AppResult<Around> {
    plugins::flush(st).await;
    let abilities = "SELECT plugin_id, ability, calls, failures, last_at, last_ms, error FROM plugin_abilities";
    let people = "SELECT x.plugin_id, x.user_id, u.name, x.watching,
            CASE WHEN x.account IS NULL AND x.secrets IS NULL AND x.settings = '{}' THEN 'none' WHEN x.needs_login THEN 'login' ELSE 'connected' END AS state
         FROM plugin_people x JOIN users u ON u.id = x.user_id ORDER BY u.name";
    Ok(Around {
        available: catalog::available(st, None).await?,
        versions: plugins::versions(st).await?,
        abilities: sqlx::query_as(abilities).fetch_all(&st.db).await?,
        people: sqlx::query_as(people).fetch_all(&st.db).await?,
    })
}

fn shown(st: &AppState, p: &Plugin, all: &Around) -> Value {
    let Around { available, versions, abilities, people } = all;
    let newer = |a: &&Available| a.key == p.about.key && compare(&p.about.version, &a.version).is_lt();
    let worked = p.calls - p.failures;
    let mut v = plugins::whole(&p.about);
    merge(
        &mut v,
        json!({
            "id": p.id, "sha256": p.sha256, "sizeBytes": p.size, "updatedAt": p.installed_at, "values": p.settings, "enabled": p.enabled, "home": p.home, "viaAgent": p.via_agent, "autoUpdate": p.auto_update,
            "hasSecrets": p.secrets(st).into_keys().collect::<std::collections::BTreeSet<_>>(),
            "update": available.iter().find(newer).map(|a| &a.version), "lastError": p.last_error, "needsLogin": p.needs_login, "lastOkAt": p.last_ok_at,
            "stats": {"calls": p.calls, "failures": p.failures, "avgMs": (worked > 0).then(|| p.total_ms / worked), "lastMs": p.last_ms},
            "versions": versions.iter().filter(|x| x.plugin_id == p.id).collect::<Vec<_>>(),
            "hasPage": p.about.page.is_some(), "restingUntil": p.resting_until.filter(|t| *t > Utc::now()),
            "abilities": abilities.iter().filter(|x| x.plugin_id == p.id).collect::<Vec<_>>(),
            "people": people.iter().filter(|x| x.plugin_id == p.id).collect::<Vec<_>>(), "sharedAccount": p.shared_account,
            "personal": plugins::account::personal(&p.about), "account": p.about.sign_in.as_ref().map(|_| connect::state(st, p, None)),
            "oauth": plugins::oauth::way(p).map(|w| json!({
                "redirect": plugins::oauth::redirect(st), "own": w.client.is_some(), "clientId": plugins::oauth::app(st, p).map(|a| a.id),
            })),
        }),
    );
    v
}
pub async fn one(st: &AppState, id: Uuid) -> AppResult<Json<Value>> {
    let all = around(st).await?;
    Ok(Json(shown(st, &plugins::common(&st.db, id).await?, &all)))
}

async fn list(State(st): State<AppState>, Admin(_): Admin) -> AppResult<Json<Vec<Value>>> {
    // О новых версиях узнаём заодно, но страница этого не ждёт
    let later = st.clone();
    tokio::spawn(async move {
        if let Err(e) = catalog::refresh(&later).await {
            tracing::error!(error = %e, "cannot refresh plugin catalogs");
        }
    });
    let all = around(&st).await?;
    Ok(Json(plugins::all(&st.db).await?.iter().map(|p| shown(&st, p, &all)).collect()))
}

#[derive(Deserialize)]
struct Back {
    version: String,
}
async fn rollback(State(st): State<AppState>, Admin(_): Admin, Path(id): Path<Uuid>, Body(b): Body<Back>) -> AppResult<Json<Value>> {
    plugins::common(&st.db, id).await?;
    plugins::rollback(&st, id, &b.version).await?;
    one(&st, id).await
}

#[derive(Deserialize)]
struct From {
    url: String,
    sha256: Option<String>,
}
async fn inspect(State(st): State<AppState>, Admin(_): Admin, r: Request) -> AppResult<Json<Shown>> {
    let is = |r: &Request, kind: &str| r.headers().get(header::CONTENT_TYPE).is_some_and(|t| t.as_bytes().starts_with(kind.as_bytes()));
    let wasm = if is(&r, "application/json") {
        let Body(From { url, sha256 }) = Body::from_request(r, &st).await?;
        catalog::file(&st, &url, sha256.as_deref()).await?
    } else {
        let raw: Result<Bytes, BytesRejection> = Bytes::from_request(r, &st).await;
        raw.map_err(|_| bad("файл плагина — не больше 20 МБ"))?.to_vec()
    };
    Ok(Json(plugins::inspect(&st, wasm, None).await?))
}

#[derive(Deserialize)]
struct Token {
    token: String,
}
async fn install(State(st): State<AppState>, Admin(_): Admin, Body(Token { token }): Body<Token>) -> AppResult<Json<Value>> {
    let id = plugins::install(&st, &token, None).await?;
    one(&st, id).await
}
async fn edit(State(st): State<AppState>, Admin(_): Admin, Path(id): Path<Uuid>, Body(c): Body<Change>) -> AppResult<Json<Value>> {
    plugins::common(&st.db, id).await?;
    plugins::change(&st, id, c).await?;
    one(&st, id).await
}
async fn remove(State(st): State<AppState>, Admin(_): Admin, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    plugins::common(&st.db, id).await?;
    plugins::remove(&st, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Ask {
    q: Option<String>,
}
async fn test(State(st): State<AppState>, Admin(_): Admin, Path(id): Path<Uuid>, Body(b): Body<Ask>) -> AppResult<Json<Value>> {
    let p = plugins::common(&st.db, id).await?;
    Ok(Json(match plugins::test(&st, &p, b.q.as_deref()).await {
        Ok(items) => json!({"ok": true, "error": null, "items": items}),
        Err(e) => json!({"ok": false, "error": e.text, "items": null, "code": trial::code(&e)}),
    }))
}
/// Одна возможность: что ушло и что пришло.
async fn attempt(State(st): State<AppState>, Admin(_): Admin, Path(id): Path<Uuid>, Body(a): Body<trial::Ask>) -> AppResult<Json<Value>> {
    let p = plugins::common(&st.db, id).await?;
    Ok(Json(trial::run(&st, &p, a).await))
}

#[derive(Serialize, sqlx::FromRow)]
struct Line {
    at: DateTime<Utc>,
    level: String,
    text: String,
}
#[derive(Deserialize)]
struct After {
    after: Option<DateTime<Utc>>,
}
/// Свежие строки сверху. `after` — только новее этого времени: так журнал идёт вживую.
async fn log(State(st): State<AppState>, Admin(_): Admin, Path(id): Path<Uuid>, Query(q): Query<After>) -> AppResult<Json<Vec<Line>>> {
    plugins::common(&st.db, id).await?;
    let lines =
        "SELECT at, level, text FROM plugin_log WHERE plugin_id = $1 AND ($2::timestamptz IS NULL OR at > $2) ORDER BY id DESC LIMIT 200";
    Ok(Json(sqlx::query_as(lines).bind(id).bind(q.after).fetch_all(&st.db).await?))
}

async fn providers(State(st): State<AppState>, Admin(_): Admin) -> AppResult<Json<Vec<Provider>>> {
    Ok(Json(info::providers(&st).await?))
}

// ─── Для всех ───

#[derive(Deserialize)]
struct About {
    title: Uuid,
    episode: Option<Uuid>,
}
async fn actions(State(st): State<AppState>, Viewer(u): Viewer, Query(q): Query<About>) -> AppResult<Json<Vec<menu::Item>>> {
    Ok(Json(menu::actions(&st, &u, q.title, q.episode).await?))
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Act {
    title_id: Uuid,
    episode_id: Option<Uuid>,
}
async fn act(
    State(st): State<AppState>,
    Viewer(u): Viewer,
    Path((id, key)): Path<(Uuid, String)>,
    Body(a): Body<Act>,
) -> AppResult<Json<ActionResult>> {
    Ok(Json(menu::run(&st, &u, id, key, a.title_id, a.episode_id).await?))
}
async fn doors(State(st): State<AppState>, Viewer(u): Viewer) -> AppResult<Json<Vec<menu::Door>>> {
    Ok(Json(menu::doors(&st, &u).await?))
}
async fn sections(State(st): State<AppState>, Viewer(u): Viewer, Query(q): Query<About>) -> AppResult<Json<Vec<Value>>> {
    Ok(Json(section::all(&st, &u, q.title).await?))
}
#[derive(Deserialize)]
#[serde(default)]
struct Place {
    path: String,
    q: String,
    page: u32,
}
impl Default for Place {
    fn default() -> Self {
        Self { path: String::new(), q: String::new(), page: 1 }
    }
}
async fn page(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>, Query(q): Query<Place>) -> AppResult<Json<Value>> {
    Ok(Json(menu::page(&st, &u, id, Visit { path: q.path, form: None, q: q.q, page: q.page.max(1) }).await?))
}
#[derive(Deserialize)]
struct Sent {
    #[serde(default)]
    path: String,
    #[serde(default)]
    form: Map<String, Value>,
}
async fn submit(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>, Body(s): Body<Sent>) -> AppResult<Json<Value>> {
    Ok(Json(menu::page(&st, &u, id, Visit { path: s.path, form: Some(s.form), page: 1, ..Visit::default() }).await?))
}

// ─── Каталоги ───

fn card(st: &AppState, c: &catalog::Catalog) -> Value {
    json!({"id": c.id, "url": c.url, "name": c.name, "error": c.error, "official": c.official(st)})
}
async fn catalogs(State(st): State<AppState>, Admin(_): Admin) -> AppResult<Json<Vec<Value>>> {
    Ok(Json(catalog::all(&st).await?.iter().map(|c| card(&st, c)).collect()))
}
#[derive(Deserialize)]
struct Address {
    url: String,
}
async fn add_catalog(State(st): State<AppState>, Admin(_): Admin, Body(Address { url }): Body<Address>) -> AppResult<Json<Value>> {
    let added = catalog::add(&st, &url).await.map_err(|e| bad(format!("не получилось добавить каталог: {e:#}")))?;
    Ok(Json(card(&st, &added)))
}
async fn remove_catalog(State(st): State<AppState>, Admin(_): Admin, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    catalog::remove(&st, id).await?;
    Ok(StatusCode::NO_CONTENT)
}
async fn available(State(st): State<AppState>, Admin(_): Admin) -> AppResult<Json<Vec<Available>>> {
    catalog::refresh(&st).await?;
    Ok(Json(catalog::available(&st, None).await?))
}
