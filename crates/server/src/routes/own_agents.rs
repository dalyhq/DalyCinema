//! Свои компьютеры человека: у каждого имя и свой токен, отключаются они порознь.
//!
//! Приложение для Mac просит токен само: человек в нём уже вошёл. Программе на другом компьютере его выдают в обмен на
//! короткий код с сайта. Готовые программы раздаёт сам сервер, если администратор положил их в свою папку.

use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};

use axum::{
    Json, Router,
    extract::{Path, Request, State},
    http::{HeaderValue, StatusCode, header},
    response::Response,
    routing::{get, patch, post},
};
use chrono::{DateTime, Utc};
use dalycinema_indexers::wire;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    AppState, agent,
    auth::{AnyUser, ClientIp, User, short_code},
    crypto::sha256,
    error::{AppError, AppResult, Body, field},
    routes::playback::serve_file,
};

/// Больше компьютеров у одного человека не бывает
const MAX: usize = 5;
const CODE_TTL: Duration = Duration::from_secs(600);
/// Что можно положить в папку `DALYCINEMA_AGENTS_DIR`: система, процессор, имя файла
const FILES: [(&str, &str, &str); 6] = [
    ("windows", "x86_64", "dalycinema-agent-windows-x86_64.exe"),
    ("windows", "aarch64", "dalycinema-agent-windows-aarch64.exe"),
    ("linux", "x86_64", "dalycinema-agent-linux-x86_64"),
    ("linux", "aarch64", "dalycinema-agent-linux-aarch64"),
    ("macos", "aarch64", "dalycinema-agent-macos-aarch64"),
    ("macos", "x86_64", "dalycinema-agent-macos-x86_64"),
];

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/me/agents", get(list).post(add))
        .route("/api/me/agents/{id}", patch(edit).delete(remove))
        .route("/api/me/agents/code", post(code))
        .route(wire::PAIR, post(pair))
}
/// Программы уже сжаты и велики: мимо сжатия ответов.
pub fn files() -> Router<AppState> {
    Router::new().route("/api/agent/files/{name}", get(file))
}

fn allowed(u: &User) -> AppResult<()> {
    if u.may_own_agent() {
        Ok(())
    } else {
        Err(AppError::Forbidden("свой агент вам не открыт: попросите администратора"))
    }
}

// ─── Что показать ───

#[derive(sqlx::FromRow)]
struct Row {
    id: Uuid,
    name: Option<String>,
    host: Option<String>,
    version: Option<String>,
    os: Option<String>,
    is_main: bool,
    created_at: DateTime<Utc>,
    last_seen_at: Option<DateTime<Utc>>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Computer {
    id: Uuid,
    name: String,
    version: Option<String>,
    os: Option<String>,
    main: bool,
    online: bool,
    created_at: DateTime<Utc>,
    last_seen_at: Option<DateTime<Utc>>,
    since: Option<DateTime<Utc>>,
    took_ms: Option<u32>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Program {
    os: &'static str,
    arch: &'static str,
    file: &'static str,
    size_bytes: u64,
}

/// Компьютеры человека для его карточки у администратора.
pub async fn of(st: &AppState, user: Uuid) -> AppResult<Vec<Value>> {
    let all = mine(st, user).await?;
    Ok(all.into_iter().map(|c| serde_json::to_value(c).map_err(anyhow::Error::from)).collect::<Result<_, _>>()?)
}
async fn mine(st: &AppState, user: Uuid) -> sqlx::Result<Vec<Computer>> {
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT id, name, host, version, os, is_main, created_at, last_seen_at FROM home_agent WHERE user_id = $1 ORDER BY is_main DESC, id",
    )
    .bind(user)
    .fetch_all(&st.db)
    .await?;
    let one = |r: Row| {
        let pulse = st.agent.pulse(r.id);
        Computer {
            id: r.id,
            name: r.name.or(r.host).unwrap_or_default(),
            version: r.version,
            os: r.os,
            main: r.is_main,
            online: pulse.is_some(),
            created_at: r.created_at,
            // Отметка в базе отстаёт на минуту, а он на связи прямо сейчас
            last_seen_at: if pulse.is_some() { Some(Utc::now()) } else { r.last_seen_at },
            since: pulse.map(|p| p.0),
            took_ms: pulse.and_then(|p| p.1),
        }
    };
    Ok(rows.into_iter().map(one).collect())
}
async fn programs(st: &AppState) -> Vec<Program> {
    let mut out = Vec::new();
    for (os, arch, file) in FILES {
        if let Ok(m) = tokio::fs::metadata(st.config.agents_dir.join(file)).await
            && m.is_file()
        {
            out.push(Program { os, arch, file, size_bytes: m.len() });
        }
    }
    out
}
async fn list(State(st): State<AppState>, AnyUser(u): AnyUser) -> AppResult<Json<Value>> {
    // Чужая машина — чужое дело: ни имени, ни системы, только есть ли она и на связи ли
    let shared: Option<Option<DateTime<Utc>>> =
        sqlx::query_scalar("SELECT last_seen_at FROM home_agent WHERE user_id IS NULL").fetch_optional(&st.db).await?;
    let online = st.agent.online();
    Ok(Json(json!({
        "allowed": u.may_own_agent(),
        "max": MAX,
        "computers": mine(&st, u.id).await?,
        "shared": shared.map(|seen| json!({"online": online, "lastSeenAt": if online { Some(Utc::now()) } else { seen }})),
        "programs": programs(&st).await,
        "hub": crate::hub::computer(&st, Some(u.id)).await?,
    })))
}

// ─── Подключить ───

fn tidy(name: &str) -> AppResult<String> {
    let name: String = name.chars().filter(|c| !c.is_control()).collect::<String>().trim().chars().take(60).collect();
    if name.is_empty() { Err(field("name", "назовите компьютер")) } else { Ok(name) }
}
#[derive(Deserialize)]
struct Named {
    name: String,
}
/// Новый компьютер человека. Токен виден один раз.
async fn create(st: &AppState, user: Uuid, name: &str) -> AppResult<Json<Value>> {
    let (name, token) = (tidy(name)?, agent::new_token()?);
    let mut tx = st.db.begin().await?;
    // Два подключения сразу не должны пройти туда, где место одно
    sqlx::query("SELECT 1 FROM users WHERE id = $1 FOR UPDATE").bind(user).execute(&mut *tx).await?;
    let have: i64 = sqlx::query_scalar("SELECT count(*) FROM home_agent WHERE user_id = $1").bind(user).fetch_one(&mut *tx).await?;
    if have >= MAX as i64 {
        return Err(AppError::Conflict {
            code: "agents_limit",
            message: format!("больше {MAX} компьютеров не подключить: отключите лишний"),
        });
    }
    let id: Uuid = sqlx::query_scalar("INSERT INTO home_agent (user_id, name, token_hash) VALUES ($1, $2, $3) RETURNING id")
        .bind(user)
        .bind(&name)
        .bind(sha256(&token).to_vec())
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Json(json!({"id": id, "token": token})))
}
async fn add(State(st): State<AppState>, AnyUser(u): AnyUser, Body(b): Body<Named>) -> AppResult<Json<Value>> {
    allowed(&u)?;
    create(&st, u.id, &b.name).await
}

/// Коды, которые ещё можно обменять: живут минуты, поэтому базе они ни к чему.
#[derive(Default)]
pub struct Codes(Mutex<HashMap<[u8; 32], (Uuid, Instant)>>);
impl Codes {
    fn make(&self, user: Uuid) -> AppResult<String> {
        let code = short_code()?;
        let mut all = self.0.lock().unwrap_or_else(|e| e.into_inner());
        // Новый код отменяет прежний
        all.retain(|_, (u, until)| *u != user && *until > Instant::now());
        all.insert(sha256(&code), (user, Instant::now() + CODE_TTL));
        Ok(code)
    }
    /// Код срабатывает один раз.
    fn take(&self, code: &str) -> Option<Uuid> {
        let code: String = code.chars().filter(char::is_ascii_alphanumeric).map(|c| c.to_ascii_uppercase()).collect();
        let (user, until) = self.0.lock().unwrap_or_else(|e| e.into_inner()).remove(&sha256(&code))?;
        (until > Instant::now()).then_some(user)
    }
}
async fn code(State(st): State<AppState>, AnyUser(u): AnyUser) -> AppResult<Json<Value>> {
    allowed(&u)?;
    st.limiter.person(u.id, "agent_code", 20)?;
    Ok(Json(json!({"code": st.agent_codes.make(u.id)?, "expiresAt": Utc::now() + CODE_TTL})))
}
#[derive(Deserialize)]
struct Pair {
    code: String,
    name: String,
}
/// Без входа: кто знает код, тот и прислан человеком.
async fn pair(State(st): State<AppState>, ClientIp(ip): ClientIp, Body(b): Body<Pair>) -> AppResult<Json<Value>> {
    st.limiter.check(ip, "agent_pair", 10)?;
    let wrong = || AppError::Missing("код неверный или уже не действует: возьмите новый на сайте");
    let user = st.agent_codes.take(&b.code).ok_or_else(wrong)?;
    let user = User::load(&st.db, &[user]).await?.pop().ok_or_else(wrong)?;
    allowed(&user)?;
    create(&st, user.id, &b.name).await
}

// ─── Изменить и отключить ───

#[derive(Deserialize)]
struct Edit {
    name: Option<String>,
    main: Option<bool>,
}
async fn edit(State(st): State<AppState>, AnyUser(u): AnyUser, Path(id): Path<Uuid>, Body(b): Body<Edit>) -> AppResult<StatusCode> {
    let name = b.name.as_deref().map(tidy).transpose()?;
    let mut tx = st.db.begin().await?;
    if b.main.is_some() {
        sqlx::query("UPDATE home_agent SET is_main = false WHERE user_id = $1").bind(u.id).execute(&mut *tx).await?;
    }
    let done =
        sqlx::query("UPDATE home_agent SET name = coalesce($3, name), is_main = coalesce($4, is_main) WHERE id = $1 AND user_id = $2")
            .bind(id)
            .bind(u.id)
            .bind(name)
            .bind(b.main)
            .execute(&mut *tx)
            .await?;
    if done.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    tx.commit().await?;
    if let Some(on) = b.main {
        st.agent.set_main(u.id, on.then_some(id));
    }
    Ok(StatusCode::NO_CONTENT)
}
async fn remove(State(st): State<AppState>, AnyUser(u): AnyUser, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    drop_one(&st, u.id, id).await
}
pub async fn drop_one(st: &AppState, user: Uuid, id: Uuid) -> AppResult<StatusCode> {
    let done = sqlx::query("DELETE FROM home_agent WHERE id = $1 AND user_id = $2").bind(id).bind(user).execute(&st.db).await?;
    if done.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    st.agent.kick_one(id);
    Ok(StatusCode::NO_CONTENT)
}

/// Программа открыта всем: исходники и так открыты, а качают её и командой, без входа.
async fn file(State(st): State<AppState>, Path(name): Path<String>, req: Request) -> AppResult<Response> {
    let (.., name) = FILES.into_iter().find(|f| f.2 == name).ok_or(AppError::NotFound)?;
    let mut res = serve_file(&st.config.agents_dir.join(name), req, Some("application/octet-stream"), "no-cache").await?;
    let attach = HeaderValue::from_str(&format!("attachment; filename=\"{name}\"")).map_err(anyhow::Error::from)?;
    res.headers_mut().insert(header::CONTENT_DISPOSITION, attach);
    Ok(res)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_work_once() {
        let (codes, anna, boris) = (Codes::default(), Uuid::from_u128(1), Uuid::from_u128(2));
        let (old, other) = (codes.make(anna).unwrap(), codes.make(boris).unwrap());
        let new = codes.make(anna).unwrap();
        assert!(codes.take(&old).is_none() && codes.take("").is_none());
        // Диктуют и перепечатывают как придётся
        assert_eq!(codes.take(&format!(" {}-{} ", &new[..4], new[4..].to_lowercase())), Some(anna));
        assert!(codes.take(&new).is_none());
        assert_eq!(codes.take(&other), Some(boris));
    }

    #[test]
    fn computers_have_names() {
        assert_eq!(tidy("  Ноутбук\n ").unwrap(), "Ноутбук");
        assert!(tidy(" \t").is_err() && tidy(&"я".repeat(99)).unwrap().chars().count() == 60);
    }
}
