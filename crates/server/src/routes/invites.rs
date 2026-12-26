//! Приглашения и наборы доступа. Ссылка говорит, что человеку открыть, а входит он как принято на сервере: через
//! провайдера или со своим именем и паролем (`accounts.rs`).

use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    routing::{get, patch},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgConnection, types::Json as Db};
use uuid::Uuid;

use super::{
    double,
    people::{check, in_days},
};
use crate::{
    AppState,
    audit::{self, diff},
    auth::{Admin, ClientIp, User},
    crypto::{random_token, sha256},
    error::{AppError, AppResult, Body, field},
    limits::Limits,
};

pub const GONE: &str = "приглашение больше не действует: его отозвали, использовали или вышел срок";

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/invites/{code}", get(show))
        .route("/api/admin/invites", get(list).post(add))
        .route("/api/admin/invites/{id}", axum::routing::delete(revoke))
        .route("/api/admin/presets", get(presets).post(add_preset))
        .route("/api/admin/presets/{id}", patch(edit_preset).delete(remove_preset))
}

// ─── Приглашения ───

#[derive(Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
struct Invite {
    id: Uuid,
    name: Option<String>,
    roles: Vec<String>,
    library_ids: Option<Vec<Uuid>>,
    max_age: Option<i32>,
    #[sqlx(json)]
    limits: Limits,
    access_days: Option<i32>,
    uses: Option<i32>,
    used: i32,
    expires_at: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
    created_by: Option<String>,
    #[sqlx(json)]
    people: Value,
}
const SELECT: &str = "SELECT i.id, i.name, i.roles, i.library_ids, i.max_age, i.limits, i.access_days, i.uses, i.used, i.expires_at, i.created_at,
        (SELECT u.name FROM users u WHERE u.id = i.created_by) AS created_by,
        (SELECT coalesce(jsonb_agg(jsonb_build_object('id', u.id, 'name', u.name) ORDER BY p.at), '[]') FROM invite_people p JOIN users u ON u.id = p.user_id WHERE p.invite_id = i.id) AS people
     FROM invites i";

async fn list(State(st): State<AppState>, Admin(_): Admin) -> AppResult<Json<Vec<Invite>>> {
    let all = sqlx::query_as(sqlx::AssertSqlSafe(format!("{SELECT} ORDER BY i.created_at DESC"))).fetch_all(&st.db).await?;
    Ok(Json(all))
}

/// Чего в теле нет, берётся из набора, а без него — не ограничено.
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct NewInvite {
    name: Option<String>,
    preset_id: Option<Uuid>,
    roles: Option<Vec<String>>,
    #[serde(deserialize_with = "double")]
    library_ids: Option<Option<Vec<Uuid>>>,
    #[serde(deserialize_with = "double")]
    max_age: Option<Option<i32>>,
    limits: Option<Value>,
    access_days: Option<i32>,
    uses: Option<i32>,
    expires_in_days: Option<i32>,
}
async fn add(State(st): State<AppState>, Admin(me): Admin, Body(b): Body<NewInvite>) -> AppResult<Json<Value>> {
    let from = match b.preset_id {
        Some(id) => preset(&st, id).await.map_err(|_| field("presetId", "такого набора доступа нет"))?,
        None => Preset::blank(),
    };
    let mut roles = b.roles.unwrap_or(from.roles);
    roles.sort();
    roles.dedup();
    if roles.is_empty() {
        return Err(field("roles", "приглашение без ролей ничего не откроет"));
    }
    let (libraries, max_age) = (b.library_ids.unwrap_or(from.library_ids), b.max_age.unwrap_or(from.max_age));
    check(&st.db, &roles, libraries.as_deref(), max_age, false).await?;
    let limits = from.limits.patched(b.limits.unwrap_or_else(|| json!({})))?;
    let within = |v: Option<i32>, max: i32, name: &str, message: &str| match v {
        Some(n) if !(1..=max).contains(&n) => Err(field(name, message)),
        _ => Ok(()),
    };
    within(b.uses, 1000, "uses", "вход по одной ссылке — от 1 до 1000 раз")?;
    within(b.access_days, 3650, "accessDays", "срок доступа — от 1 до 3650 дней")?;
    within(b.expires_in_days, 365, "expiresInDays", "ссылка живёт от 1 до 365 дней")?;
    let name = b.name.map(|n| n.trim().chars().take(100).collect::<String>()).filter(|n| !n.is_empty()).or(from.id.map(|_| from.name));
    let code = random_token()?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO invites (code_hash, name, roles, library_ids, max_age, limits, access_days, uses, expires_at, created_by) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10) RETURNING id",
    )
    .bind(sha256(&code).to_vec())
    .bind(&name)
    .bind(&roles)
    .bind(libraries)
    .bind(max_age)
    .bind(Db(limits))
    .bind(b.access_days)
    .bind(b.uses)
    .bind(in_days(b.expires_in_days))
    .bind(me.id)
    .fetch_one(&st.db)
    .await?;
    audit::write(&st.db, &me, "invite.add", name.as_deref(), Some(id), vec![]).await;
    let new: Invite = sqlx::query_as(sqlx::AssertSqlSafe(format!("{SELECT} WHERE i.id = $1"))).bind(id).fetch_one(&st.db).await?;
    let mut v = json!(new);
    v["url"] = format!("{}/join/{code}", st.config.public_url).into();
    Ok(Json(v))
}
async fn revoke(State(st): State<AppState>, Admin(me): Admin, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    let name: Option<String> = sqlx::query_scalar("DELETE FROM invites WHERE id = $1 RETURNING name").bind(id).fetch_one(&st.db).await?;
    audit::write(&st.db, &me, "invite.remove", name.as_deref(), Some(id), vec![]).await;
    Ok(StatusCode::NO_CONTENT)
}

/// Страница приглашения: кто зовёт и куда. Что именно откроется, до входа не говорим.
async fn show(State(st): State<AppState>, ClientIp(ip): ClientIp, Path(code): Path<String>) -> AppResult<Json<Value>> {
    st.limiter.check(ip, "invite", 20)?;
    view(&st, &code).await.map(Json)
}
/// Что видит пришедший по ссылке. Приглашение не действует — отказ.
pub async fn view(st: &AppState, code: &str) -> AppResult<Value> {
    let found: Option<(Option<String>, Option<DateTime<Utc>>)> = sqlx::query_as(
        "SELECT u.name, i.expires_at FROM invites i LEFT JOIN users u ON u.id = i.created_by
         WHERE i.code_hash = $1 AND (i.expires_at IS NULL OR i.expires_at > now()) AND (i.uses IS NULL OR i.used < i.uses)",
    )
    .bind(sha256(code).to_vec())
    .fetch_optional(&st.db)
    .await?;
    let (by, expires) = found.ok_or(AppError::Missing(GONE))?;
    Ok(json!({"serverName": st.settings().await?.server_name, "invitedBy": by, "expiresAt": expires}))
}

#[derive(sqlx::FromRow)]
struct Taken {
    id: Uuid,
    name: Option<String>,
    roles: Vec<String>,
    library_ids: Option<Vec<Uuid>>,
    max_age: Option<i32>,
    limits: Db<Limits>,
    access_days: Option<i32>,
    created_by: Option<Uuid>,
    good: bool,
}
/// Человек вошёл по ссылке. `false` — приглашение не действует.
///
/// Тому, у кого доступ уже есть, оно только добавляет роли: ни ограничений, ни срока не трогает.
/// Строка приглашения заперта до конца входа, поэтому последнее место двое сразу не займут.
pub async fn accept(tx: &mut PgConnection, code: &str, user: Uuid) -> AppResult<bool> {
    let found: Option<Taken> = sqlx::query_as(
        "SELECT id, name, roles, library_ids, max_age, limits, access_days, created_by, (expires_at IS NULL OR expires_at > now()) AND (uses IS NULL OR used < uses) AS good
         FROM invites WHERE code_hash = $1 FOR UPDATE",
    )
    .bind(sha256(code).to_vec())
    .fetch_optional(&mut *tx)
    .await?;
    let Some(i) = found else { return Ok(false) };
    let again: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM invite_people WHERE invite_id = $1 AND user_id = $2)")
        .bind(i.id)
        .bind(user)
        .fetch_one(&mut *tx)
        .await?;
    let u = User::load(&mut *tx, &[user]).await?.pop().ok_or(AppError::NotFound)?;
    // Добавить нечего или доступ закрыт администратором: место не тратим, человек просто входит
    if again || u.barred().is_err() || i.roles.iter().all(|r| u.has(r)) {
        return Ok(true);
    }
    if !i.good {
        return Ok(false);
    }
    sqlx::query("UPDATE invites SET used = used + 1 WHERE id = $1").bind(i.id).execute(&mut *tx).await?;
    sqlx::query("INSERT INTO invite_people (invite_id, user_id) VALUES ($1, $2)").bind(i.id).bind(user).execute(&mut *tx).await?;
    if u.roles.is_empty() {
        // Доступа ещё не было. Если администратор успел что-то ограничить, строже остаётся его
        sqlx::query(
            "UPDATE users SET roles = $2, library_ids = coalesce(library_ids, $3), max_age = least(max_age, $4), limits = CASE WHEN limits = '{}' THEN $5 ELSE limits END,
                access_until = coalesce(access_until, $6), invited_by = $7 WHERE id = $1",
        )
        .bind(user)
        .bind(&i.roles)
        .bind(&i.library_ids)
        .bind(i.max_age)
        .bind(&i.limits)
        .bind(in_days(i.access_days))
        .bind(i.created_by)
        .execute(&mut *tx)
        .await?;
    } else {
        sqlx::query("UPDATE users SET roles = array(SELECT DISTINCT r FROM unnest(roles || $2) r ORDER BY r) WHERE id = $1")
            .bind(user)
            .bind(&i.roles)
            .execute(&mut *tx)
            .await?;
    }
    sqlx::query("INSERT INTO audit (user_id, user_name, kind, target, target_id) VALUES ($1, $2, 'invite.used', $3, $1)")
        .bind(user)
        .bind(&u.name)
        .bind(&i.name)
        .execute(tx)
        .await?;
    Ok(true)
}

// ─── Наборы доступа ───

#[derive(Clone, Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub(super) struct Preset {
    /// Пусто — набора ещё нет в базе
    pub id: Option<Uuid>,
    pub name: String,
    pub roles: Vec<String>,
    pub library_ids: Option<Vec<Uuid>>,
    pub max_age: Option<i32>,
    #[sqlx(json)]
    pub limits: Limits,
    pub builtin: bool,
}
impl Preset {
    pub fn blank() -> Self {
        Self { id: None, name: String::new(), roles: vec![], library_ids: None, max_age: None, limits: Limits::default(), builtin: false }
    }
}
const PRESET: &str = "SELECT id, name, roles, library_ids, max_age, limits, builtin FROM presets";

pub(super) async fn all_presets(st: &AppState) -> sqlx::Result<Vec<Preset>> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("{PRESET} ORDER BY builtin DESC, created_at, id"))).fetch_all(&st.db).await
}
async fn preset(st: &AppState, id: Uuid) -> sqlx::Result<Preset> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("{PRESET} WHERE id = $1"))).bind(id).fetch_one(&st.db).await
}
async fn presets(State(st): State<AppState>, Admin(_): Admin) -> AppResult<Json<Vec<Preset>>> {
    let all = all_presets(&st).await?;
    Ok(Json(all.into_iter().map(|p| Preset { name: if p.builtin { crate::tell::given(p.name) } else { p.name }, ..p }).collect()))
}

#[derive(Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct PresetBody {
    pub name: Option<String>,
    pub roles: Option<Vec<String>>,
    #[serde(deserialize_with = "double")]
    pub library_ids: Option<Option<Vec<Uuid>>>,
    #[serde(deserialize_with = "double")]
    pub max_age: Option<Option<i32>>,
    pub limits: Option<Value>,
}
/// Накладывает присланные поля и проверяет, что получилось.
pub(super) async fn checked_preset(st: &AppState, mut p: Preset, b: PresetBody) -> AppResult<Preset> {
    p.name = b.name.map_or(p.name, |n| n.trim().chars().take(60).collect());
    p.roles = b.roles.unwrap_or(p.roles);
    p.roles.sort();
    p.roles.dedup();
    p.library_ids = b.library_ids.unwrap_or(p.library_ids);
    p.max_age = b.max_age.unwrap_or(p.max_age);
    p.limits = p.limits.patched(b.limits.unwrap_or_else(|| json!({})))?;
    if p.name.is_empty() {
        return Err(field("name", "нужно название"));
    }
    check(&st.db, &p.roles, p.library_ids.as_deref(), p.max_age, false).await?;
    Ok(p)
}
pub(super) async fn save_preset(st: &AppState, me: &User, was: Preset, b: PresetBody) -> AppResult<Preset> {
    let p = checked_preset(st, was.clone(), b).await?;
    let id = p.id.unwrap_or_else(Uuid::now_v7);
    let saved = sqlx::query(
        "INSERT INTO presets (id, name, roles, library_ids, max_age, limits) VALUES ($1,$2,$3,$4,$5,$6)
         ON CONFLICT (id) DO UPDATE SET name = $2, roles = $3, library_ids = $4, max_age = $5, limits = $6",
    )
    .bind(id)
    .bind(&p.name)
    .bind(&p.roles)
    .bind(&p.library_ids)
    .bind(p.max_age)
    .bind(Db(&p.limits))
    .execute(&st.db)
    .await;
    if let Err(sqlx::Error::Database(e)) = &saved
        && e.is_unique_violation()
    {
        return Err(AppError::Conflict {
            code: "name_taken", message: "набор с таким названием уже есть".into()
        });
    }
    saved?;
    let (kind, changes) = if was.id.is_some() { ("preset.edit", diff(&json!(was), &json!(p), &[])) } else { ("preset.add", vec![]) };
    if kind == "preset.add" || !changes.is_empty() {
        audit::write(&st.db, me, kind, Some(&p.name), Some(id), changes).await;
    }
    Ok(preset(st, id).await?)
}
async fn add_preset(State(st): State<AppState>, Admin(me): Admin, Body(b): Body<PresetBody>) -> AppResult<Json<Preset>> {
    Ok(Json(save_preset(&st, &me, Preset::blank(), b).await?))
}
async fn edit_preset(
    State(st): State<AppState>,
    Admin(me): Admin,
    Path(id): Path<Uuid>,
    Body(b): Body<PresetBody>,
) -> AppResult<Json<Preset>> {
    let was = preset(&st, id).await?;
    Ok(Json(save_preset(&st, &me, was, b).await?))
}
async fn remove_preset(State(st): State<AppState>, Admin(me): Admin, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    let p = preset(&st, id).await?;
    if p.builtin {
        return Err(AppError::Conflict {
            code: "builtin", message: "этот набор встроенный: его можно изменить, но не удалить".into()
        });
    }
    sqlx::query("DELETE FROM presets WHERE id = $1").bind(id).execute(&st.db).await?;
    audit::write(&st.db, &me, "preset.remove", Some(&p.name), Some(id), vec![]).await;
    Ok(StatusCode::NO_CONTENT)
}
