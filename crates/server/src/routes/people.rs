//! Люди глазами администратора: доступ, пределы, входы и немного статистики.

use std::collections::HashSet;

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{delete, get, post, put},
};
use chrono::{DateTime, Days, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgConnection, PgPool, types::Json as Db};
use uuid::Uuid;

use super::{
    catalog::{self, Card, cards},
    double, like, stats,
};
use crate::{
    AppState, access,
    audit::{self, Change},
    auth::{Admin, ROLES, User, merge},
    error::{AppError, AppResult, Body, bad, field},
    limits::Limits,
    playing,
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/admin/users", get(list))
        .route("/api/admin/users/bulk", post(bulk))
        .route("/api/admin/users/{id}", get(one).patch(edit).delete(remove))
        .route("/api/admin/users/{id}/roles", put(set_roles))
        .route("/api/admin/users/{id}/visible", get(visible))
        .route("/api/admin/users/{id}/sessions", delete(close_all))
        .route("/api/admin/users/{id}/sessions/{sid}", delete(close_one))
}

/// Состояние человека; таблица users — `u`.
pub const STATUS: &str =
    "CASE WHEN u.idp_admin THEN 'active' WHEN u.blocked_at IS NOT NULL OR u.hub_closed THEN 'blocked' WHEN u.access_until <= now() THEN 'expired'
    WHEN u.roles = '{}' THEN 'waiting' ELSE 'active' END";

#[derive(Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
struct Person {
    id: Uuid,
    name: String,
    email: Option<String>,
    avatar_url: Option<String>,
    roles: Vec<String>,
    idp_admin: bool,
    library_ids: Option<Vec<Uuid>>,
    max_age: Option<i32>,
    /// Что решил DalyHub: действует строгое из двух, а снять это можно только там
    hub_max_age: Option<i32>,
    hub_closed: bool,
    last_seen_at: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
    status: String,
    access_until: Option<DateTime<Utc>>,
    #[sqlx(json)]
    limits: Limits,
    note: Option<String>,
    invited_by: Option<String>,
    login: Option<String>,
    devices: i64,
    watched_ms30: i64,
    #[sqlx(skip)]
    now_playing: Option<String>,
}

const PERSON: &str = "SELECT * FROM (SELECT u.id, u.name, u.email, u.avatar_url, u.roles, u.idp_admin, u.library_ids, u.max_age, u.hub_max_age, u.hub_closed, u.last_seen_at, u.created_at, {STATUS} AS status, u.access_until, u.limits, u.note,
        (SELECT i.name FROM users i WHERE i.id = u.invited_by) AS invited_by,
        (SELECT l.login FROM logins l WHERE l.user_id = u.id) AS login,
        (SELECT count(*) FROM sessions s WHERE s.user_id = u.id AND s.expires_at > now()) AS devices,
        (SELECT coalesce(sum(l.watched_ms), 0)::bigint FROM watch_log l WHERE l.user_id = u.id AND l.started_at > now() - interval '30 days') AS watched_ms30
    FROM users u) p";

fn with_playing(st: &AppState, mut people: Vec<Person>) -> Vec<Person> {
    let live = st.sessions.live();
    for p in &mut people {
        let now: Vec<String> = live.iter().filter(|s| s.user_id == p.id).map(|s| s.shown()).collect();
        p.now_playing = (!now.is_empty()).then(|| now.join(", "));
    }
    people
}

#[derive(Deserialize)]
struct ListQuery {
    q: Option<String>,
    status: Option<String>,
    role: Option<String>,
    sort: Option<String>,
}
async fn list(State(st): State<AppState>, Admin(_): Admin, Query(q): Query<ListQuery>) -> AppResult<Json<Value>> {
    let order = match q.sort.as_deref() {
        // Ждущие доступа — первыми: ради них сюда и заходят
        None => "p.status = 'waiting' DESC, p.created_at",
        Some("name") => "lower(p.name), p.created_at",
        Some("seen") => "p.last_seen_at DESC NULLS LAST, p.created_at",
        Some("watched") => "p.watched_ms30 DESC, lower(p.name)",
        Some(_) => return Err(bad("sort — name, seen или watched")),
    };
    let sql = format!(
        "{} WHERE ($1::text IS NULL OR p.name ILIKE $1 OR p.email ILIKE $1 OR p.login ILIKE $1 OR p.note ILIKE $1) AND ($2::text IS NULL OR p.status = $2)
            AND ($3::text IS NULL OR $3 = ANY(p.roles) OR $3 = 'admin' AND p.idp_admin) ORDER BY {order}",
        PERSON.replace("{STATUS}", STATUS)
    );
    let some = |s: Option<String>| s.filter(|s| !s.trim().is_empty());
    let items: Vec<Person> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(some(q.q).as_deref().map(like))
        .bind(some(q.status))
        .bind(some(q.role))
        .fetch_all(&st.db)
        .await?;
    let counts: (i64, i64, i64, i64) = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT count(*) FILTER (WHERE s = 'active'), count(*) FILTER (WHERE s = 'waiting'), count(*) FILTER (WHERE s = 'blocked'), count(*) FILTER (WHERE s = 'expired')
         FROM (SELECT {STATUS} AS s FROM users u) x"
    )))
    .fetch_one(&st.db)
    .await?;
    Ok(Json(json!({
        "items": with_playing(&st, items),
        "counts": {"active": counts.0, "waiting": counts.1, "blocked": counts.2, "expired": counts.3},
    })))
}
async fn person(st: &AppState, id: Uuid) -> AppResult<Person> {
    let sql = format!("{} WHERE p.id = $1", PERSON.replace("{STATUS}", STATUS));
    let row = sqlx::query_as(sqlx::AssertSqlSafe(sql)).bind(id).fetch_one(&st.db).await?;
    with_playing(st, vec![row]).pop().ok_or(AppError::NotFound)
}

// ─── Один человек ───

#[derive(Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
struct Login {
    id: Uuid,
    name: String,
    platform: String,
    created_at: DateTime<Utc>,
    last_seen_at: DateTime<Utc>,
    current: bool,
}
#[derive(Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
struct Watched {
    title_id: Uuid,
    title: String,
    episode: Option<String>,
    platform: String,
    started_at: DateTime<Utc>,
    watched_ms: i64,
    completed: bool,
}
#[derive(Deserialize)]
struct Zone {
    tz: Option<String>,
}
async fn one(State(st): State<AppState>, Admin(me): Admin, Path(id): Path<Uuid>, Query(q): Query<Zone>) -> AppResult<Json<Value>> {
    let p = person(&st, id).await?;
    let tz = stats::zone(&st.db, q.tz).await?;
    let sessions: Vec<Login> = sqlx::query_as(
        "SELECT id, name, platform, created_at, last_seen_at, id = $2 AS current FROM sessions WHERE user_id = $1 AND expires_at > now() ORDER BY last_seen_at DESC",
    )
    .bind(id)
    .bind(me.session_id)
    .fetch_all(&st.db)
    .await?;
    let now = playing::list(&st, st.sessions.live().into_iter().filter(|s| s.user_id == id).collect()).await?;
    let (total, titles): (i64, i64) = sqlx::query_as(
        "SELECT coalesce(sum(watched_ms), 0)::bigint, count(DISTINCT title_id) FROM watch_log WHERE user_id = $1 AND watched_ms > 0",
    )
    .bind(id)
    .fetch_one(&st.db)
    .await?;
    let days: Vec<(NaiveDate, i64)> = sqlx::query_as(
        "SELECT d::date, coalesce(sum(l.watched_ms), 0)::bigint FROM generate_series((now() AT TIME ZONE $2)::date - 29, (now() AT TIME ZONE $2)::date, '1 day') d
         LEFT JOIN watch_log l ON l.user_id = $1 AND l.started_at > now() - interval '32 days' AND (l.started_at AT TIME ZONE $2)::date = d GROUP BY d ORDER BY d",
    )
    .bind(id)
    .bind(&tz)
    .fetch_all(&st.db)
    .await?;
    // Время фильма с тремя жанрами делится между ними поровну
    let genres: Vec<(String, f64)> = sqlx::query_as(
        "SELECT g, sum(l.watched_ms::float8 / cardinality(t.genres)) / nullif((SELECT sum(w.watched_ms)::float8 FROM watch_log w JOIN titles x ON x.id = w.title_id WHERE w.user_id = $1 AND x.genres <> '{}'), 0)
         FROM watch_log l JOIN titles t ON t.id = l.title_id, unnest(t.genres) g WHERE l.user_id = $1 AND l.watched_ms > 0 GROUP BY g ORDER BY 2 DESC LIMIT 5",
    )
    .bind(id)
    .fetch_all(&st.db)
    .await?;
    let requests: (i64, i64, i64) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE state = 'pending'), count(*) FILTER (WHERE state IN ('approved', 'available')), count(*) FILTER (WHERE state = 'declined') FROM requests WHERE user_id = $1",
    )
    .bind(id)
    .fetch_one(&st.db)
    .await?;
    let kept: (i64, i64) = sqlx::query_as("SELECT count(*), coalesce(sum(bytes), 0)::bigint FROM kept WHERE user_id = $1 AND bytes > 0")
        .bind(id)
        .fetch_one(&st.db)
        .await?;
    // Что именно смотрел человек, администратор видит, только если на сервере так решено
    let history: Option<Vec<Watched>> = if st.settings().await?.admins_see_history {
        let rows = sqlx::query_as(
            "SELECT l.title_id, t.title, CASE WHEN e.id IS NOT NULL THEN format('S%sE%s', e.season, e.number) END AS episode, l.platform, l.started_at, l.watched_ms, l.completed
             FROM watch_log l JOIN titles t ON t.id = l.title_id LEFT JOIN episodes e ON e.id = l.episode_id WHERE l.user_id = $1 AND l.watched_ms > 0 ORDER BY l.started_at DESC LIMIT 100",
        );
        Some(rows.bind(id).fetch_all(&st.db).await?)
    } else {
        None
    };
    let mut v = json!(p);
    merge(
        &mut v,
        json!({
            "sessions": sessions, "playing": now, "history": history,
            "stats": {
                "totalMs": total, "titles": titles, "days": days.iter().map(|(d, ms)| json!({"date": d, "ms": ms})).collect::<Vec<_>>(),
                "topGenres": genres.iter().map(|(name, share)| json!({"name": name, "share": (share * 1000.0).round() / 1000.0})).collect::<Vec<_>>(),
            },
            "requests": {"pending": requests.0, "approved": requests.1, "declined": requests.2},
            "downloads": {"count": kept.0, "bytes": kept.1},
        }),
    );
    Ok(Json(v))
}

#[derive(Deserialize)]
struct Search {
    q: Option<String>,
}
/// Каталог глазами человека: видно то же, что ему, но его отметок «просмотрено» здесь нет — это личное.
async fn visible(
    State(st): State<AppState>,
    Admin(me): Admin,
    Path(id): Path<Uuid>,
    Query(q): Query<Search>,
) -> AppResult<Json<Vec<Card>>> {
    let u = User::load(&st.db, &[id]).await?.pop().ok_or(AppError::NotFound)?;
    let ids: Vec<Uuid> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT t.id FROM titles t WHERE {} AND ($1::text IS NULL OR t.title ILIKE $1 OR t.original_title ILIKE $1) ORDER BY lower(t.title), t.id LIMIT 60",
        catalog::visible(&u)
    )))
    .bind(q.q.as_deref().filter(|q| !q.trim().is_empty()).map(like))
    .fetch_all(&st.db)
    .await?;
    Ok(Json(cards(&st.db, &me, &ids).await?))
}

// ─── Правка ───

/// Чего в теле нет, остаётся прежним. Набор ложится первым, поля рядом с ним его уточняют.
#[derive(Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Patch {
    preset_id: Option<Uuid>,
    roles: Option<Vec<String>>,
    #[serde(deserialize_with = "double")]
    library_ids: Option<Option<Vec<Uuid>>>,
    #[serde(deserialize_with = "double")]
    max_age: Option<Option<i32>>,
    blocked: Option<bool>,
    #[serde(deserialize_with = "double")]
    access_until: Option<Option<DateTime<Utc>>>,
    limits: Option<Value>,
    #[serde(deserialize_with = "double")]
    note: Option<Option<String>>,
}

/// Годятся ли роли, медиатеки и возраст: у человека, набора и приглашения правила одни.
pub(super) async fn check(db: &PgPool, roles: &[String], libraries: Option<&[Uuid]>, max_age: Option<i32>, admin: bool) -> AppResult<()> {
    if roles.iter().any(|r| !ROLES.contains(&r.as_str())) {
        return Err(field("roles", "неизвестная роль"));
    }
    if !admin && roles.iter().any(|r| r == "admin") {
        return Err(field("roles", "права администратора выдаются только человеку на его странице"));
    }
    if max_age.is_some_and(|a| ![0, 6, 12, 16, 18].contains(&a)) {
        return Err(field("maxAge", "возраст — 0, 6, 12, 16 или 18"));
    }
    if let Some(ids) = libraries {
        let known: i64 = sqlx::query_scalar("SELECT count(*) FROM libraries WHERE id = ANY($1)").bind(ids).fetch_one(db).await?;
        if known != ids.iter().collect::<HashSet<_>>().len() as i64 {
            return Err(field("libraryIds", "такой медиатеки нет"));
        }
    }
    Ok(())
}

#[derive(Clone, sqlx::FromRow)]
struct Access {
    name: String,
    roles: Vec<String>,
    idp_admin: bool,
    library_ids: Option<Vec<Uuid>>,
    max_age: Option<i32>,
    blocked: bool,
    hub_closed: bool,
    access_until: Option<DateTime<Utc>>,
    #[sqlx(json)]
    limits: Limits,
    note: Option<String>,
}
impl Access {
    /// Администратор, который останется им и завтра.
    fn rules(&self) -> bool {
        self.idp_admin || self.roles.iter().any(|r| r == "admin") && !self.blocked && !self.hub_closed && self.access_until.is_none()
    }
}
pub const RULES: &str = "(u.idp_admin OR 'admin' = ANY(u.roles) AND u.blocked_at IS NULL AND NOT u.hub_closed AND u.access_until IS NULL)";

fn no(code: &'static str, message: &str) -> AppError {
    AppError::Conflict { code, message: message.into() }
}

/// Открывает правку одного человека. Замок общий на всех: двое администраторов, которые разом снимают права друг
/// с друга, оставили бы сервер без хозяина.
async fn open(tx: &mut PgConnection, me: &User, id: Uuid) -> AppResult<Access> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('people'))").execute(&mut *tx).await?;
    // Пока ждали замка, права могли снять и с нас
    let still: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT EXISTS (SELECT 1 FROM users u WHERE u.id = $1 AND (u.idp_admin OR 'admin' = ANY(u.roles)) AND {STATUS} = 'active')"
    )))
    .bind(me.id)
    .fetch_one(&mut *tx)
    .await?;
    if !still {
        return Err(AppError::Forbidden("нужны права администратора"));
    }
    Ok(sqlx::query_as(
        "SELECT name, roles, idp_admin, library_ids, max_age, blocked_at IS NOT NULL AS blocked, hub_closed, access_until, limits, note FROM users WHERE id = $1 FOR UPDATE",
    )
    .bind(id)
    .fetch_one(tx)
    .await?)
}
pub async fn others_rule(tx: &mut PgConnection, id: Uuid) -> AppResult<()> {
    let other: bool =
        sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT EXISTS (SELECT 1 FROM users u WHERE u.id <> $1 AND {RULES})")))
            .bind(id)
            .fetch_one(tx)
            .await?;
    if other {
        Ok(())
    } else {
        Err(no("last_admin", "это последний администратор: сначала назначьте другого"))
    }
}

async fn change(st: &AppState, me: &User, id: Uuid, p: &Patch) -> AppResult<()> {
    let mut tx = st.db.begin().await?;
    let was = open(&mut tx, me, id).await?;
    let mut now = was.clone();
    if let Some(preset) = p.preset_id {
        let (roles, library_ids, max_age, Db(limits)): (Vec<String>, Option<Vec<Uuid>>, Option<i32>, Db<Limits>) =
            sqlx::query_as("SELECT roles, library_ids, max_age, limits FROM presets WHERE id = $1")
                .bind(preset)
                .fetch_optional(&mut *tx)
                .await?
                .ok_or_else(|| field("presetId", "такого набора доступа нет"))?;
        // Набор не знает об администраторах и прав их не снимает
        now.roles = roles.into_iter().chain(was.roles.iter().filter(|r| *r == "admin").cloned()).collect();
        (now.library_ids, now.max_age, now.limits) = (library_ids, max_age, limits);
    }
    if let Some(roles) = &p.roles {
        now.roles.clone_from(roles);
    }
    now.roles.sort();
    now.roles.dedup();
    now.library_ids = p.library_ids.clone().unwrap_or(now.library_ids);
    now.max_age = p.max_age.unwrap_or(now.max_age);
    now.blocked = p.blocked.unwrap_or(now.blocked);
    now.access_until = p.access_until.unwrap_or(now.access_until);
    if let Some(l) = &p.limits {
        now.limits = now.limits.patched(l.clone())?;
    }
    if let Some(n) = &p.note {
        now.note = n.as_ref().map(|n| n.trim().chars().take(1000).collect::<String>()).filter(|n| !n.is_empty());
    }
    check(&st.db, &now.roles, p.library_ids.as_ref().and_then(Option::as_deref), p.max_age.flatten(), true).await?;

    let closing = now.blocked && !was.blocked || now.access_until.is_some() && now.access_until != was.access_until;
    if id == me.id && (closing || was.rules() && !now.rules()) {
        return Err(no("self", "себе доступ не закрыть и права не снять: это сделает другой администратор"));
    }
    if was.idp_admin && closing {
        return Err(no("idp_admin", "права администратора выдаёт провайдер входа: снять их можно только там"));
    }
    if was.rules() && !now.rules() {
        others_rule(&mut tx, id).await?;
    }
    if me.key.is_some() && !was.roles.contains(&"admin".into()) && now.roles.contains(&"admin".into()) {
        return Err(AppError::Forbidden("ключ API не выдаёт прав администратора"));
    }
    sqlx::query(
        "UPDATE users SET roles = $2, library_ids = $3, max_age = $4, blocked_at = CASE WHEN $5 THEN coalesce(blocked_at, now()) END, access_until = $6, limits = $7, note = $8 WHERE id = $1",
    )
    .bind(id)
    .bind(&now.roles)
    .bind(&now.library_ids)
    .bind(now.max_age)
    .bind(now.blocked)
    .bind(now.access_until)
    .bind(Db(&now.limits))
    .bind(&now.note)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

    let changes = changes(&st.db, &was, &now).await?;
    if !changes.is_empty() {
        let kind = match (was.blocked, now.blocked) {
            (false, true) => "person.block",
            (true, false) => "person.unblock",
            _ => "person.edit",
        };
        audit::write(&st.db, me, kind, Some(&was.name), Some(id), changes).await;
    }
    Ok(())
}
async fn changes(db: &PgPool, was: &Access, now: &Access) -> sqlx::Result<Vec<Change>> {
    let mut out = Vec::new();
    let mut add = |name: &str, a: Value, b: Value| {
        if a != b {
            out.push(Change::new(name, a, b));
        }
    };
    add("roles", json!(was.roles), json!(now.roles));
    if was.library_ids != now.library_ids {
        let names: Vec<(Uuid, String)> = sqlx::query_as("SELECT id, name FROM libraries").fetch_all(db).await?;
        let shown = |ids: &Option<Vec<Uuid>>| {
            json!(ids.as_ref().map(|ids| names.iter().filter(|n| ids.contains(&n.0)).map(|n| n.1.as_str()).collect::<Vec<_>>()))
        };
        add("libraries", shown(&was.library_ids), shown(&now.library_ids));
    }
    add("maxAge", json!(was.max_age), json!(now.max_age));
    add("blocked", json!(was.blocked), json!(now.blocked));
    add("accessUntil", json!(was.access_until), json!(now.access_until));
    out.extend(audit::diff(&json!({"limits": was.limits}), &json!({"limits": now.limits}), &[]));
    if was.note != now.note {
        out.push(Change::hidden("note"));
    }
    Ok(out)
}

async fn edit(State(st): State<AppState>, Admin(me): Admin, Path(id): Path<Uuid>, Body(p): Body<Patch>) -> AppResult<Json<Value>> {
    change(&st, &me, id, &p).await?;
    access::enforce(&st).await?;
    Ok(Json(json!(person(&st, id).await?)))
}
#[derive(Deserialize)]
struct RolesBody {
    roles: Vec<String>,
}
async fn set_roles(State(st): State<AppState>, me: Admin, id: Path<Uuid>, Body(b): Body<RolesBody>) -> AppResult<Json<Value>> {
    edit(State(st), me, id, Body(Patch { roles: Some(b.roles), ..Patch::default() })).await
}

#[derive(Deserialize)]
struct Bulk {
    ids: Vec<Uuid>,
    patch: Patch,
}
async fn bulk(State(st): State<AppState>, Admin(me): Admin, Body(b): Body<Bulk>) -> AppResult<Json<Value>> {
    if b.ids.len() > 500 {
        return Err(bad("не больше 500 человек за раз"));
    }
    let mut seen = HashSet::new();
    let (mut done, mut skipped) = (0, Vec::new());
    for id in b.ids.into_iter().filter(|id| seen.insert(*id)) {
        match change(&st, &me, id, &b.patch).await {
            Ok(()) => done += 1,
            // Неверное поле неверно для всех: по одному об этом говорить незачем
            Err(e @ (AppError::Field { .. } | AppError::Internal(_) | AppError::Forbidden(_))) => {
                access::enforce(&st).await?;
                return Err(e);
            }
            Err(e) => skipped.push(json!({"id": id, "reason": e.to_string()})),
        }
    }
    access::enforce(&st).await?;
    Ok(Json(json!({"done": done, "skipped": skipped})))
}

async fn remove(State(st): State<AppState>, Admin(me): Admin, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    let mut tx = st.db.begin().await?;
    let was = open(&mut tx, &me, id).await?;
    if id == me.id {
        return Err(no("self", "себя удалить нельзя"));
    }
    if was.idp_admin {
        return Err(no("idp_admin", "права администратора выдаёт провайдер входа: сначала снимите их там"));
    }
    if was.rules() {
        others_rule(&mut tx, id).await?;
    }
    sqlx::query("DELETE FROM users WHERE id = $1").bind(id).execute(&mut *tx).await?;
    tx.commit().await?;
    access::enforce(&st).await?;
    audit::write(&st.db, &me, "person.remove", Some(&was.name), Some(id), vec![]).await;
    Ok(StatusCode::NO_CONTENT)
}

// ─── Входы ───

async fn close(st: &AppState, me: &User, id: Uuid, one: Option<Uuid>) -> AppResult<StatusCode> {
    let name: String = sqlx::query_scalar("SELECT name FROM users WHERE id = $1").bind(id).fetch_one(&st.db).await?;
    // Свой текущий вход остаётся: иначе «закрыть все» выкинуло бы из управления
    let gone: Vec<String> =
        sqlx::query_scalar("DELETE FROM sessions WHERE user_id = $1 AND ($2::uuid IS NULL AND id <> $3 OR id = $2) RETURNING name")
            .bind(id)
            .bind(one)
            .bind(me.session_id)
            .fetch_all(&st.db)
            .await?;
    if gone.is_empty() && one.is_some() {
        return Err(AppError::NotFound);
    }
    access::enforce(st).await?;
    if !gone.is_empty() {
        audit::write(&st.db, me, "person.sessions", Some(&name), Some(id), vec![Change::new("devices", gone, Value::Null)]).await;
    }
    Ok(StatusCode::NO_CONTENT)
}
async fn close_one(State(st): State<AppState>, Admin(me): Admin, Path((id, sid)): Path<(Uuid, Uuid)>) -> AppResult<StatusCode> {
    close(&st, &me, id, Some(sid)).await
}
async fn close_all(State(st): State<AppState>, Admin(me): Admin, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    close(&st, &me, id, None).await
}

/// Приглашение дарит срок в днях.
pub(super) fn in_days(days: Option<i32>) -> Option<DateTime<Utc>> {
    days.and_then(|d| Utc::now().checked_add_days(Days::new(u64::try_from(d).ok()?)))
}
