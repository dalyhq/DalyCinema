//! DalyHub для людей и администратора: подключение, вход телевизора, свой компьютер и саундтрек к кино.
//!
//! Сам разговор с Хабом — в [`crate::hub`], а что Хаб спрашивает у сервера — в [`super::bridge`].

use std::{
    collections::HashMap,
    sync::{Mutex, MutexGuard},
    time::{Duration, Instant},
};

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    routing::{get, post},
};
use dalyhub_protocol::{
    agent::{Register, Registered},
    bridge::Soundtrack,
    tv,
};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::bridge::works;
use crate::{
    AppState, access,
    auth::{self, Admin, AnyUser, ClientIp, Viewer, check_foreign, device_words},
    error::{AppError, AppResult, Body, bad},
    hub::{self, GLANCE, no_hub, unreachable},
    oidc::OidcError,
};

/// Сам альбом Хаб помнит у себя, а доступ к музыке человеку могли открыть или закрыть только что
const KNOWN: Duration = Duration::from_secs(60);
const SILENT: Duration = Duration::from_secs(30);

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/admin/hub", get(show).delete(unpair))
        .route("/api/admin/hub/pair", post(pair))
        .route("/api/admin/hub/move", post(move_people))
        .route("/api/auth/hub/code", post(code))
        .route("/api/me/hub", get(mine))
        .route("/api/me/hub/computer", post(computer))
        .route("/api/titles/{id}/soundtrack", get(soundtrack))
}

// ─── Администратор ───

async fn show(State(st): State<AppState>, Admin(_): Admin) -> AppResult<Json<Value>> {
    Ok(Json(hub::status(&st).await?))
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Pair {
    url: String,
    code: String,
    /// Адрес, по которому Хаб сам видит этот сервер: соседний контейнер, домашняя сеть
    internal_url: Option<String>,
}
async fn pair(State(st): State<AppState>, Admin(u): Admin, Body(b): Body<Pair>) -> AppResult<Json<Value>> {
    st.limiter.person(u.id, "hub-pair", 20)?;
    hub::pair(&st, &b.url, &b.code, b.internal_url.as_deref()).await?;
    Ok(Json(hub::status(&st).await?))
}
#[derive(Deserialize)]
struct Move {
    from: String,
}
async fn move_people(State(st): State<AppState>, Admin(_): Admin, Body(b): Body<Move>) -> AppResult<Json<Value>> {
    Ok(Json(json!(hub::move_people(&st, &b.from).await?)))
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Part {
    #[serde(default)]
    move_back: bool,
}
async fn unpair(State(st): State<AppState>, Admin(_): Admin, Query(q): Query<Part>) -> AppResult<StatusCode> {
    hub::unpair(&st, q.move_back).await?;
    Ok(StatusCode::NO_CONTENT)
}

// ─── Вход телевизора ───

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Code {
    code: String,
    code_verifier: String,
    name: String,
    platform: String,
}
/// Телевизор вошёл в Хаб шестью цифрами и принёс оттуда одноразовый код для этого сервера.
async fn code(State(st): State<AppState>, ClientIp(ip): ClientIp, headers: HeaderMap, Body(b): Body<Code>) -> AppResult<Json<Value>> {
    st.limiter.check(ip, "hub-code", 20)?;
    check_foreign(&headers, &st)?;
    let oidc = st.hub.link().ok_or_else(no_hub)?.oidc.clone();
    let identity = oidc.exchange(&b.code, &b.code_verifier, tv::REDIRECT, None).await.map_err(|e| {
        let refused = matches!(e, OidcError::Refused(_));
        tracing::warn!(error = format!("{:#}", anyhow::Error::from(e)), "the hub did not let a device in");
        if refused {
            let message = "DalyHub не принял вход: попробуйте войти заново";
            AppError::Hub { status: StatusCode::UNAUTHORIZED, code: "denied", message }
        } else {
            unreachable()
        }
    })?;
    let mut tx = st.db.begin().await?;
    let user = auth::enter(&mut tx, &st, &oidc, &identity, true).await?;
    tx.commit().await?;
    access::enforce(&st).await?;
    let (name, platform) = device_words(&b.name, &b.platform);
    let token = auth::new_token(&st.db, user, if name.is_empty() { "Устройство" } else { &name }, &platform).await?;
    Ok(Json(json!({"token": token})))
}

// ─── Свой компьютер ───

async fn mine(State(st): State<AppState>, AnyUser(u): AnyUser) -> AppResult<Json<Value>> {
    let Some(link) = st.hub.link() else {
        return Ok(Json(json!({"connected": false, "name": null, "url": null, "account": false, "agent": null, "sub": null})));
    };
    let sub = hub::sub(&st.db, &link, u.id).await?;
    let agent = link.ready(sub, GLANCE).await;
    Ok(Json(json!({"connected": true, "name": link.name, "url": link.url, "account": sub.is_some(), "agent": agent, "sub": sub})))
}
#[derive(Deserialize)]
struct Computer {
    fingerprint: String,
    name: String,
    os: String,
}
/// Привязывает компьютер, на котором открыто приложение. Токен моста есть только у сервера, поэтому просит он.
async fn computer(State(st): State<AppState>, AnyUser(u): AnyUser, Body(b): Body<Computer>) -> AppResult<(StatusCode, Json<Value>)> {
    st.limiter.person(u.id, "hub-computer", 20)?;
    let link = st.hub.link().ok_or_else(no_hub)?;
    let sub = hub::sub(&st.db, &link, u.id).await?.ok_or_else(|| AppError::Conflict {
        code: "no_hub_account",
        message: "вы вошли не через DalyHub: войдите через него, и компьютер можно будет подключить".into(),
    })?;
    let ask = Register { fingerprint: b.fingerprint, name: b.name, os: b.os, sub: Some(sub) };
    let done: Registered = match link.post("/api/bridge/agent/machines", &ask).await {
        Ok(r) => r,
        Err(hub::Trouble::Answered(StatusCode::BAD_REQUEST, _)) => return Err(bad("нужны имя, система и постоянный номер компьютера")),
        Err(e) => return Err(e.into()),
    };
    link.forget_ready();
    let mut v = json!(done);
    v["sub"] = json!(sub);
    Ok((StatusCode::CREATED, Json(v)))
}

// ─── Саундтрек ───

/// Что Хаб уже ответил о саундтреках, по кино и человеку: музыка дома открыта не всем.
#[derive(Default)]
pub struct Soundtracks(Mutex<Answers>);
type Answers = HashMap<(Uuid, Uuid), (Instant, Option<Value>)>;
impl Soundtracks {
    fn all(&self) -> MutexGuard<'_, Answers> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn clear(&self) {
        self.all().clear();
    }
    fn get(&self, whose: (Uuid, Uuid)) -> Option<Option<Value>> {
        self.all().get(&whose).filter(|(until, _)| *until > Instant::now()).map(|(_, v)| v.clone())
    }
    fn put(&self, whose: (Uuid, Uuid), v: Option<Value>, for_: Duration) {
        let mut all = self.all();
        all.retain(|_, (until, _)| *until > Instant::now());
        all.insert(whose, (Instant::now() + for_, v));
    }
}
async fn soundtrack(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>) -> AppResult<Json<Value>> {
    access::title(&st.db, &u, id).await?;
    let Some(link) = st.hub.link() else { return Ok(Json(json!({"soundtrack": null}))) };
    // Без аккаунта в Хабе не узнать, открыта ли человеку музыка: кнопка вела бы к закрытой двери
    let Some(sub) = hub::sub(&st.db, &link, u.id).await? else { return Ok(Json(json!({"soundtrack": null}))) };
    if let Some(known) = st.hub.soundtracks.get((id, sub)) {
        return Ok(Json(json!({"soundtrack": known})));
    }
    let title: String = sqlx::query_scalar("SELECT title FROM titles WHERE id = $1").bind(id).fetch_one(&st.db).await?;
    let w = works(&st, &[id]).await?.remove(&id).unwrap_or_default();
    let query: Vec<(&str, String)> = [
        ("sub", Some(sub.to_string())),
        ("titleId", Some(id.to_string())),
        ("title", Some(title)),
        ("originalTitle", w.original_title),
        ("year", w.year.map(|y| y.to_string())),
        ("composer", w.composer),
        ("imdbId", w.imdb_id),
        ("tmdbId", w.tmdb_id),
        ("shikimoriId", w.shikimori_id),
    ]
    .into_iter()
    .filter_map(|(k, v)| Some((k, v?)))
    .collect();
    #[derive(Deserialize)]
    struct Found {
        soundtrack: Option<Soundtrack>,
    }
    let (found, keep) = match link.get::<Found>("/api/bridge/ost", &query, Duration::from_secs(5)).await {
        Ok(Found { soundtrack: Some(s) }) => {
            // Открывают ссылку люди, поэтому чужую схему не передаём дальше
            let web = s.open.web_url.starts_with("https://") || s.open.web_url.starts_with("http://");
            let app = s.open.app_url.filter(|a| a.starts_with("dalywave://"));
            let found = json!({
                "id": s.id, "playlist": s.playlist, "title": s.title, "artist": s.artist, "year": s.year, "trackCount": s.track_count,
                "appUrl": app, "webUrl": s.open.web_url,
            });
            (web.then_some(found), KNOWN)
        }
        Ok(Found { soundtrack: None }) => (None, KNOWN),
        Err(e) => {
            tracing::debug!(error = %e, "no word about the soundtrack");
            (None, SILENT)
        }
    };
    st.hub.soundtracks.put((id, sub), found.clone(), keep);
    Ok(Json(json!({"soundtrack": found})))
}
