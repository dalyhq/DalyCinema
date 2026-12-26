//! Свои аккаунты: имя и пароль на этом сервере. Нужны тем, у кого нет провайдера входа, и по умолчанию включены только у них.
//!
//! Первый, кто откроет пустой сервер, становится администратором. Остальные приходят по приглашению и сами придумывают имя
//! и пароль. Забытый пароль меняется по одноразовой ссылке от администратора: писем сервер не рассылает.

use std::sync::LazyLock;

use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::Response,
    routing::{get, post, put},
};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::{
    AppState, access, audit,
    auth::{Admin, AnyUser, ClientIp, check_foreign},
    crypto::{Password, random_token, sha256},
    error::{AppError, AppResult, Body, field},
    guests::{Device, enter},
    routes::invites,
    say::Lang,
};

/// Столько часов работает ссылка для нового пароля
const LINK_HOURS: i32 = 48;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/auth/setup", post(setup))
        .route("/api/auth/link/{code}", get(link).post(follow))
        .route("/api/invites/{code}/account", post(join))
        .route("/api/me/password", put(change))
        .route("/api/admin/users/{id}/password-link", post(new_link))
}

fn on(st: &AppState) -> AppResult<()> {
    if st.config.accounts { Ok(()) } else { Err(AppError::NotFound) }
}

/// Сервер ещё ничей: на экране входа — мастер первого запуска. Кто раньше входил аварийным паролем, тот уже хозяин.
pub async fn empty(st: &AppState) -> AppResult<bool> {
    Ok(st.config.accounts && nobody(&st.db).await?)
}
async fn nobody(db: impl sqlx::PgExecutor<'_>) -> sqlx::Result<bool> {
    sqlx::query_scalar("SELECT NOT EXISTS (SELECT 1 FROM users WHERE NOT guest)").fetch_one(db).await
}
pub async fn login_of(db: &PgPool, user: Uuid) -> sqlx::Result<Option<String>> {
    sqlx::query_scalar("SELECT login FROM logins WHERE user_id = $1").bind(user).fetch_optional(db).await
}

// ─── Имя и пароль ───

/// Имя для входа набирают и пультом: большие буквы значения не имеют.
fn clean_login(text: &str) -> AppResult<String> {
    let login = text.trim().to_lowercase();
    let fits = login.chars().all(|c| c.is_alphanumeric() || matches!(c, '.' | '_' | '-' | '@'));
    if !(2..=40).contains(&login.chars().count()) || !fits {
        return Err(field("login", "имя для входа — от 2 до 40 букв, цифр и знаков . _ - @"));
    }
    Ok(login)
}
fn clean_name(text: &str, login: &str) -> String {
    let name: String = text.trim().chars().filter(|c| !c.is_control()).take(60).collect();
    if name.is_empty() { login.to_string() } else { name }
}
async fn hashed(password: String) -> AppResult<String> {
    if !(8..=200).contains(&password.chars().count()) {
        return Err(field("password", "пароль — не короче 8 знаков"));
    }
    Ok(tokio::task::spawn_blocking(move || Password::new(&password)).await.map_err(anyhow::Error::from)??.stored())
}
async fn set_login(tx: &mut PgConnection, user: Uuid, login: &str, hash: &str) -> AppResult<()> {
    let done = sqlx::query("INSERT INTO logins (user_id, login, password) VALUES ($1, $2, $3) ON CONFLICT (user_id) DO UPDATE SET password = $3, changed_at = now()")
        .bind(user)
        .bind(login)
        .bind(hash)
        .execute(tx)
        .await;
    match done {
        Err(sqlx::Error::Database(e)) if e.is_unique_violation() => Err(field("login", "это имя уже занято")),
        other => other.map(|_| ()).map_err(Into::into),
    }
}

/// Чей это пароль. Считаем и для незнакомого имени: по времени ответа не узнать, есть ли такое.
pub async fn check(st: &AppState, login: &str, password: String) -> AppResult<Option<Uuid>> {
    static NOBODY: LazyLock<Option<Password>> = LazyLock::new(|| Password::new("nobody").ok());
    if !st.config.accounts {
        return Ok(None);
    }
    let known: Option<(Uuid, String)> = sqlx::query_as("SELECT user_id, password FROM logins WHERE login = $1")
        .bind(login.trim().to_lowercase())
        .fetch_optional(&st.db)
        .await?;
    let (id, hash) = known.unzip();
    let hash = hash.as_deref().and_then(Password::read);
    let right = move || hash.or_else(|| NOBODY.clone()).is_some_and(|h| h.matches(&password));
    let right = tokio::task::spawn_blocking(right).await.map_err(anyhow::Error::from)?;
    Ok(id.filter(|_| right))
}

#[derive(Deserialize)]
struct NewAccount {
    #[serde(default)]
    name: String,
    login: String,
    password: String,
    /// Язык названий и описаний на новом сервере
    language: Option<String>,
}
async fn create(tx: &mut PgConnection, name: &str, login: &str, hash: &str, roles: &[&str]) -> AppResult<Uuid> {
    let id: Uuid = sqlx::query_scalar("INSERT INTO users (name, roles, last_seen_at) VALUES ($1, $2, now()) RETURNING id")
        .bind(clean_name(name, login))
        .bind(roles)
        .fetch_one(&mut *tx)
        .await?;
    set_login(tx, id, login, hash).await?;
    Ok(id)
}

// ─── Первый запуск ───

async fn setup(State(st): State<AppState>, ClientIp(ip): ClientIp, headers: HeaderMap, Body(b): Body<NewAccount>) -> AppResult<Response> {
    on(&st)?;
    check_foreign(&headers, &st)?;
    st.limiter.check(ip, "setup", 10)?;
    let taken =
        || AppError::Conflict { code: "already_set_up", message: "администратор уже есть: войдите".into() };
    if !empty(&st).await? {
        return Err(taken());
    }
    let login = clean_login(&b.login)?;
    let hash = hashed(b.password).await?;
    let mut tx = st.db.begin().await?;
    // Двое открыли пустой сервер разом: хозяином станет один
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('people'))").execute(&mut *tx).await?;
    if !nobody(&mut *tx).await? {
        return Err(taken());
    }
    let id = create(&mut tx, &b.name, &login, &hash, &["admin"]).await?;
    if let Some(l) = b.language.as_deref().and_then(Lang::find) {
        sqlx::query("UPDATE server_settings SET data = data || jsonb_build_object('metadataLang', $1::text)")
            .bind(l.code())
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    tracing::info!("the first administrator is created");
    enter(&st, id, &headers, &Device::default()).await
}

// ─── По приглашению ───

async fn join(
    State(st): State<AppState>,
    ClientIp(ip): ClientIp,
    headers: HeaderMap,
    Path(code): Path<String>,
    Body(b): Body<NewAccount>,
) -> AppResult<Response> {
    on(&st)?;
    check_foreign(&headers, &st)?;
    st.limiter.check(ip, "join", 10)?;
    // Пароль считается долго: сперва убеждаемся, что приглашение вообще есть
    invites::view(&st, &code).await?;
    let login = clean_login(&b.login)?;
    let hash = hashed(b.password).await?;
    let mut tx = st.db.begin().await?;
    let id = create(&mut tx, &b.name, &login, &hash, &[]).await?;
    if !invites::accept(&mut tx, &code, id).await? {
        return Err(AppError::Missing(invites::GONE));
    }
    tx.commit().await?;
    enter(&st, id, &headers, &Device::default()).await
}

// ─── Смена пароля ───

#[derive(Deserialize)]
struct Change {
    current: String,
    password: String,
}
/// Остальные входы закрываются: пароль меняют и тогда, когда его узнал кто-то ещё.
async fn change(State(st): State<AppState>, AnyUser(u): AnyUser, Body(b): Body<Change>) -> AppResult<StatusCode> {
    on(&st)?;
    st.limiter.person(u.id, "password", 5)?;
    let login = login_of(&st.db, u.id).await?.ok_or(AppError::NotFound)?;
    if check(&st, &login, b.current).await? != Some(u.id) {
        return Err(field("current", "нынешний пароль не подошёл"));
    }
    let hash = hashed(b.password).await?;
    let mut tx = st.db.begin().await?;
    set_login(&mut tx, u.id, &login, &hash).await?;
    sqlx::query("DELETE FROM sessions WHERE user_id = $1 AND id <> $2").bind(u.id).bind(u.session_id).execute(&mut *tx).await?;
    tx.commit().await?;
    access::enforce(&st).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Ссылка для человека, который забыл пароль или до сих пор входил иначе. Прежняя перестаёт работать.
async fn new_link(State(st): State<AppState>, Admin(me): Admin, Path(id): Path<Uuid>) -> AppResult<Json<Value>> {
    on(&st)?;
    let name: String = sqlx::query_scalar("SELECT name FROM users WHERE id = $1 AND NOT guest").bind(id).fetch_one(&st.db).await?;
    let code = random_token()?;
    let until: DateTime<Utc> = sqlx::query_scalar(
        "INSERT INTO login_links (user_id, code_hash, expires_at) VALUES ($1, $2, now() + make_interval(hours => $3))
         ON CONFLICT (user_id) DO UPDATE SET code_hash = $2, expires_at = excluded.expires_at RETURNING expires_at",
    )
    .bind(id)
    .bind(sha256(&code).to_vec())
    .bind(LINK_HOURS)
    .fetch_one(&st.db)
    .await?;
    audit::write(&st.db, &me, "person.link", Some(&name), Some(id), vec![]).await;
    Ok(Json(json!({"url": format!("{}/password/{code}", st.config.public_url), "expiresAt": until})))
}

#[derive(sqlx::FromRow)]
struct Owner {
    id: Uuid,
    name: String,
    login: Option<String>,
}
async fn owner(db: impl sqlx::PgExecutor<'_>, code: &str) -> AppResult<Owner> {
    let sql = "SELECT u.id, u.name, l.login FROM login_links k JOIN users u ON u.id = k.user_id LEFT JOIN logins l ON l.user_id = u.id
        WHERE k.code_hash = $1 AND k.expires_at > now() FOR UPDATE OF k";
    let found: Option<Owner> = sqlx::query_as(sql).bind(sha256(code).to_vec()).fetch_optional(db).await?;
    found.ok_or(AppError::Missing("ссылка больше не действует: попросите новую"))
}
async fn link(State(st): State<AppState>, ClientIp(ip): ClientIp, Path(code): Path<String>) -> AppResult<Json<Value>> {
    on(&st)?;
    st.limiter.check(ip, "invite", 20)?;
    let o = owner(&st.db, &code).await?;
    Ok(Json(json!({"serverName": st.settings().await?.server_name, "name": o.name, "login": o.login})))
}
#[derive(Deserialize)]
struct Follow {
    /// Нужно тому, у кого имени для входа ещё не было
    login: Option<String>,
    password: String,
    #[serde(flatten)]
    device: Device,
}
async fn follow(
    State(st): State<AppState>,
    ClientIp(ip): ClientIp,
    headers: HeaderMap,
    Path(code): Path<String>,
    Body(b): Body<Follow>,
) -> AppResult<Response> {
    on(&st)?;
    check_foreign(&headers, &st)?;
    st.limiter.check(ip, "link", 10)?;
    let o = owner(&st.db, &code).await?;
    let login = match o.login {
        Some(l) => l,
        None => clean_login(b.login.as_deref().unwrap_or_default())?,
    };
    let hash = hashed(b.password).await?;
    let mut tx = st.db.begin().await?;
    // Пока считался пароль, ссылкой могли воспользоваться
    let id = owner(&mut *tx, &code).await?.id;
    set_login(&mut tx, id, &login, &hash).await?;
    sqlx::query("DELETE FROM login_links WHERE user_id = $1").bind(id).execute(&mut *tx).await?;
    sqlx::query("DELETE FROM sessions WHERE user_id = $1").bind(id).execute(&mut *tx).await?;
    tx.commit().await?;
    access::enforce(&st).await?;
    enter(&st, id, &headers, &b.device).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn login_is_simple() {
        assert_eq!(clean_login("  Мира.92 ").unwrap(), "мира.92");
        assert_eq!(clean_login("mira@home").unwrap(), "mira@home");
        for bad in ["", "a", "два слова", "a/b", "a\nb", &"я".repeat(41)] {
            assert!(clean_login(bad).is_err(), "{bad:?}");
        }
    }
    #[test]
    fn name_falls_back_to_login() {
        assert_eq!((clean_name(" Мира ", "mira"), clean_name("  ", "mira")), ("Мира".into(), "mira".into()));
    }
}
