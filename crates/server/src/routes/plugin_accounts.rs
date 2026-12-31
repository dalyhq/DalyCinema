//! Аккаунты на сайтах плагинов: свои — у каждого в его настройках, общий — у администратора.

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    response::Redirect,
    routing::{delete, get, patch, post, put},
};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::plugins::one as card;
use crate::{
    AppState, audit,
    auth::{Admin, ClientIp, User, Viewer},
    error::{AppError, AppResult, Body, bad},
    plugins::{self, Plugin, connect, oauth, trial},
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/me/plugins", get(list).post(take))
        .route("/api/me/plugins/catalog", get(catalog))
        .route("/api/me/plugins/inspect", post(inspect))
        .route("/api/me/plugins/{id}", patch(change).delete(remove))
        .route("/api/admin/users/{id}/plugins", get(of_person))
        .route("/api/admin/users/{id}/plugins/{plugin}", patch(switch_of).delete(remove_of))
        .route("/api/admin/users/{id}/agents/{agent}", delete(remove_agent))
        .route("/api/me/plugins/{id}/account", put(connect_own).delete(disconnect_own))
        .route("/api/me/plugins/{id}/test", post(test))
        .route("/api/me/plugins/{id}/oauth", post(start_own))
        .route("/api/me/plugins/{id}/oauth/finish", post(finish_own))
        .route("/api/admin/plugins/{id}/account", put(connect_common).delete(disconnect_common))
        .route("/api/admin/plugins/{id}/oauth", post(start_common))
        .route("/api/admin/plugins/{id}/oauth/finish", post(finish_common))
        .route(oauth::CALLBACK, get(arrived))
}

/// Плагин, которым этот человек может пользоваться.
async fn open(st: &AppState, u: &User, id: Uuid) -> AppResult<Plugin> {
    // Свой выключенный — тоже его: иначе не включить
    let p = plugins::seen(&st.db, id, Some(u.id)).await?.filter(|p| p.owner_id.is_some() || p.enabled);
    p.filter(connect::offers).ok_or(AppError::NotFound)
}
async fn mine(st: &AppState, u: &User, id: Uuid) -> AppResult<Json<Value>> {
    let own = plugins::account::Own::load(st, id, u.id).await?;
    let p = plugins::one(&st.db, id).await?;
    let mut v = connect::mine(st, &p, own.as_ref(), connect::Near::of(st, u.id).await);
    renew(st, u, &p, &mut v).await?;
    Ok(Json(v))
}
/// Есть ли в каталоге версия новее: личный плагин обновляет сам хозяин, если автоматически не вышло.
async fn renew(st: &AppState, u: &User, p: &Plugin, v: &mut Value) -> AppResult<()> {
    if p.owner_id.is_some() {
        let all = plugins::catalog::available(st, Some(u.id)).await?;
        let newer = all.iter().find(|a| a.key == p.about.key && plugins::compare(&p.about.version, &a.version).is_lt());
        v["update"] = json!(newer.map(|a| &a.version));
    }
    Ok(())
}

async fn list(State(st): State<AppState>, Viewer(u): Viewer) -> AppResult<Json<Vec<Value>>> {
    let own = plugins::account::Own::of(&st, u.id).await?;
    let mut all = plugins::open_to(&st.db, Some(u.id)).await?;
    all.extend(plugins::owned(&st.db, Some(u.id)).await?.into_iter().filter(|p| !p.enabled));
    all.sort_by_key(|p| (p.owner_id.is_none(), p.about.name.to_lowercase()));
    let of = |id: Uuid| own.iter().find(|o| o.0 == id).map(|o| &o.1);
    let near = connect::Near::of(&st, u.id).await;
    let mut out = Vec::new();
    for p in all.iter().filter(|p| connect::offers(p)) {
        let mut v = connect::mine(&st, p, of(p.id), near);
        renew(&st, &u, p, &mut v).await?;
        out.push(v);
    }
    Ok(Json(out))
}
async fn change(
    State(st): State<AppState>,
    Viewer(u): Viewer,
    Path(id): Path<Uuid>,
    Body(c): Body<connect::Mine>,
) -> AppResult<Json<Value>> {
    connect::change(&st, &open(&st, &u, id).await?, u.id, c).await?;
    mine(&st, &u, id).await
}
// ─── Свои плагины ───

/// Больше своих плагинов у одного человека не бывает
const MAX: i64 = 20;
/// Что плагин может делать для одного человека. Остальное — описания, события, расписание, метки — работает на весь сервер.
const FOR_ONE: [&str; 7] = ["indexer", "subtitles", "shelves", "actions", "pages", "watching", "section"];

fn allowed(u: &User) -> AppResult<()> {
    if u.may_own_plugins() {
        Ok(())
    } else {
        Err(AppError::Forbidden("свои плагины вам не открыты: попросите администратора"))
    }
}
/// Каталог глазами человека: то, что пригодится ему одному, и отметка, что уже стоит у него или у всех.
async fn catalog(State(st): State<AppState>, Viewer(u): Viewer) -> AppResult<Json<Value>> {
    if !u.may_own_plugins() {
        return Ok(Json(json!({"allowed": false, "plugins": []})));
    }
    plugins::catalog::refresh(&st).await?;
    let common = plugins::open_to(&st.db, None).await?;
    let all = plugins::catalog::available(&st, Some(u.id)).await?;
    let mut out = Vec::new();
    for a in all.iter().filter(|a| a.provides.iter().any(|x| FOR_ONE.contains(&x.as_str()))) {
        let mut v = serde_json::to_value(a).map_err(anyhow::Error::from)?;
        v["common"] = json!(common.iter().any(|p| p.about.key == a.key));
        out.push(v);
    }
    Ok(Json(json!({"allowed": true, "plugins": out})))
}
#[derive(Deserialize)]
struct Which {
    key: String,
}
/// Файл — только из каталога: свой человек поставить не может, это дело администратора.
async fn inspect(
    State(st): State<AppState>,
    ClientIp(ip): ClientIp,
    Viewer(u): Viewer,
    Body(Which { key }): Body<Which>,
) -> AppResult<Json<plugins::Shown>> {
    allowed(&u)?;
    st.limiter.check(ip, "plugin", 20)?;
    let all = plugins::catalog::available(&st, Some(u.id)).await?;
    let a = all.iter().find(|a| a.key == key && a.provides.iter().any(|x| FOR_ONE.contains(&x.as_str())));
    let a = a.ok_or_else(|| bad("такого плагина в каталоге нет"))?;
    let have: i64 = sqlx::query_scalar("SELECT count(*) FROM plugins WHERE owner_id = $1 AND key <> $2")
        .bind(u.id)
        .bind(&key)
        .fetch_one(&st.db)
        .await?;
    if have >= MAX {
        return Err(bad(format!("своих плагинов — не больше {MAX}: сначала удалите ненужный")));
    }
    let wasm = plugins::catalog::file(&st, &a.url, Some(&a.sha256)).await?;
    Ok(Json(plugins::inspect(&st, wasm, Some(u.id)).await?))
}
#[derive(Deserialize)]
struct Token {
    token: String,
}
async fn take(State(st): State<AppState>, Viewer(u): Viewer, Body(Token { token }): Body<Token>) -> AppResult<Json<Value>> {
    allowed(&u)?;
    let id = plugins::install(&st, &token, Some(u.id)).await?;
    mine(&st, &u, id).await
}
async fn remove(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    drop_own(&st, u.id, id).await
}
async fn drop_own(st: &AppState, user: Uuid, id: Uuid) -> AppResult<StatusCode> {
    let p = plugins::seen(&st.db, id, Some(user)).await?.filter(|p| p.owner_id == Some(user)).ok_or(AppError::NotFound)?;
    // Сначала выход на сайте: потом его токен уже не найти
    connect::disconnect(st, &p, Some(user)).await?;
    plugins::remove(st, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

// ─── Плагины человека у администратора ───

/// Что подключено и работает ли. Ни имени на сайте, ни введённого администратор не видит.
async fn of_person(State(st): State<AppState>, Admin(_): Admin, Path(user): Path<Uuid>) -> AppResult<Json<Value>> {
    plugins::flush(&st).await;
    let own = plugins::account::Own::of(&st, user).await?;
    let mut all = plugins::owned(&st.db, Some(user)).await?;
    all.extend(plugins::all(&st.db).await?.into_iter().filter(|p| own.iter().any(|(id, _)| *id == p.id)));
    let none = plugins::account::Own::default();
    let row = |p: &Plugin| {
        let o = own.iter().find(|(id, _)| *id == p.id).map_or(&none, |(_, o)| o);
        let mine = p.owner_id.is_some();
        json!({
            "id": p.id, "key": p.about.key, "name": p.about.name, "icon": p.about.icon, "version": p.about.version, "provides": p.about.provides,
            "hosts": p.about.hosts, "own": mine, "enabled": p.enabled, "watching": o.watching, "ownAgent": o.own_agent,
            "personal": plugins::account::personal(&p.about),
            "state": if !o.connected() { "none" } else if o.needs_login { "login" } else { "connected" },
            "lastError": o.last_error, "lastOkAt": o.last_ok_at,
            "calls": mine.then_some(p.calls), "failures": mine.then_some(p.failures),
        })
    };
    Ok(Json(json!({"plugins": all.iter().map(row).collect::<Vec<_>>(), "computers": super::own_agents::of(&st, user).await?})))
}
#[derive(Deserialize)]
struct Switch {
    enabled: bool,
}
async fn switch_of(
    State(st): State<AppState>,
    Admin(me): Admin,
    Path((user, id)): Path<(Uuid, Uuid)>,
    Body(Switch { enabled }): Body<Switch>,
) -> AppResult<StatusCode> {
    let done = sqlx::query("UPDATE plugins SET enabled = $3 WHERE id = $1 AND owner_id = $2").bind(id).bind(user).bind(enabled);
    if done.execute(&st.db).await?.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    st.plugins.forget(id);
    let name = plugins::one(&st.db, id).await?.about.name.clone();
    note(&st, &me, if enabled { "person.pluginOn" } else { "person.pluginOff" }, user, &name).await
}
/// В журнал: что сделано и у кого.
async fn note(st: &AppState, me: &User, kind: &str, user: Uuid, what: &str) -> AppResult<StatusCode> {
    let person: String = sqlx::query_scalar("SELECT name FROM users WHERE id = $1").bind(user).fetch_one(&st.db).await?;
    audit::write(&st.db, me, kind, Some(&format!("{what} · {person}")), Some(user), vec![]).await;
    Ok(StatusCode::NO_CONTENT)
}
/// Свой плагин человека удаляется, в общем — отключается его аккаунт.
async fn remove_of(State(st): State<AppState>, Admin(me): Admin, Path((user, id)): Path<(Uuid, Uuid)>) -> AppResult<StatusCode> {
    let p = plugins::seen(&st.db, id, Some(user)).await?.ok_or(AppError::NotFound)?;
    let kind = if p.owner_id.is_some() {
        drop_own(&st, user, id).await?;
        "person.pluginRemove"
    } else {
        connect::disconnect(&st, &p, Some(user)).await?;
        "person.pluginLeave"
    };
    note(&st, &me, kind, user, &p.about.name).await
}

async fn remove_agent(State(st): State<AppState>, Admin(me): Admin, Path((user, id)): Path<(Uuid, Uuid)>) -> AppResult<StatusCode> {
    let name: Option<String> =
        sqlx::query_scalar("SELECT name FROM home_agent WHERE id = $1 AND user_id = $2").bind(id).bind(user).fetch_optional(&st.db).await?;
    super::own_agents::drop_one(&st, user, id).await?;
    note(&st, &me, "person.agentRemove", user, &name.unwrap_or_default()).await
}

// ─── Свой аккаунт ───

async fn connect_own(
    State(st): State<AppState>,
    Viewer(u): Viewer,
    Path(id): Path<Uuid>,
    Body(e): Body<connect::Entry>,
) -> AppResult<Json<Value>> {
    connect::connect(&st, &open(&st, &u, id).await?, Some(u.id), e).await?;
    mine(&st, &u, id).await
}
async fn disconnect_own(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>) -> AppResult<Json<Value>> {
    connect::disconnect(&st, &open(&st, &u, id).await?, Some(u.id)).await?;
    mine(&st, &u, id).await
}
async fn test(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>) -> AppResult<Json<Value>> {
    let p = open(&st, &u, id).await?;
    Ok(Json(match connect::check(&st, &p, u.id).await {
        Ok(()) => json!({"ok": true, "error": null, "code": null}),
        Err(e) => json!({"ok": false, "error": e.text, "code": trial::code(&e)}),
    }))
}
async fn start_own(
    State(st): State<AppState>,
    Viewer(u): Viewer,
    Path(id): Path<Uuid>,
    Body(s): Body<oauth::Start>,
) -> AppResult<Json<Value>> {
    let p = open(&st, &u, id).await?;
    connect::allowed(&p, Some(u.id))?;
    Ok(Json(oauth::start(&st, &u, &p, Some(u.id), s).await?))
}
async fn finish_own(
    State(st): State<AppState>,
    Viewer(u): Viewer,
    Path(id): Path<Uuid>,
    Body(f): Body<oauth::Finish>,
) -> AppResult<Json<Value>> {
    let done = connect::oauth(&st, &u, &open(&st, &u, id).await?, Some(u.id), f).await?;
    Ok(Json(json!({"done": done})))
}

async fn connect_common(
    State(st): State<AppState>,
    Admin(_): Admin,
    Path(id): Path<Uuid>,
    Body(e): Body<connect::Entry>,
) -> AppResult<Json<Value>> {
    connect::connect(&st, &plugins::common(&st.db, id).await?, None, e).await?;
    card(&st, id).await
}
async fn disconnect_common(State(st): State<AppState>, Admin(_): Admin, Path(id): Path<Uuid>) -> AppResult<Json<Value>> {
    connect::disconnect(&st, &plugins::common(&st.db, id).await?, None).await?;
    card(&st, id).await
}
async fn start_common(
    State(st): State<AppState>,
    Admin(u): Admin,
    Path(id): Path<Uuid>,
    Body(s): Body<oauth::Start>,
) -> AppResult<Json<Value>> {
    let p = plugins::common(&st.db, id).await?;
    connect::allowed(&p, None)?;
    Ok(Json(oauth::start(&st, &u, &p, None, s).await?))
}
async fn finish_common(
    State(st): State<AppState>,
    Admin(u): Admin,
    Path(id): Path<Uuid>,
    Body(f): Body<oauth::Finish>,
) -> AppResult<Json<Value>> {
    let done = connect::oauth(&st, &u, &plugins::common(&st.db, id).await?, None, f).await?;
    Ok(Json(json!({"done": done})))
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Back {
    state: String,
    code: Option<String>,
    error: Option<String>,
}
/// Сюда сайт возвращает человека. Входа в DalyCinema здесь может и не быть: приложение открывает страницу отдельно.
async fn arrived(State(st): State<AppState>, Query(b): Query<Back>) -> (StatusCode, Redirect) {
    (StatusCode::SEE_OTHER, Redirect::to(&oauth::arrived(&st, &b.state, b.code, b.error)))
}
