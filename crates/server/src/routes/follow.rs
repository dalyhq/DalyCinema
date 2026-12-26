//! Слежение за тайтлами, календарь, недостающее, профили качества, чёрный список и журнал.

use std::collections::HashMap;

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{delete, get, patch, post},
};
use chrono::{DateTime, Days, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgPool, types::Json as Db};
use uuid::Uuid;

use super::catalog::{self, Card, cards, episodes_by_ids, visible};
use crate::{
    AppState, access,
    auth::{Admin, Downloader, Viewer, merge},
    error::{AppError, AppResult, Body, bad},
    library::follow::{
        self, Follow, New, Outcome, Title,
        choice::{Out, Rules},
    },
};

/// Календарь нужен и без загрузок: в нём даты того, что люди смотрят.
pub fn dates() -> Router<AppState> {
    Router::new().route("/api/calendar", get(calendar))
}
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/titles/{id}/follow", get(one).put(start).delete(stop))
        .route("/api/titles/{id}/follow/search", post(search))
        .route("/api/missing", get(missing))
        .route("/api/admin/profiles", get(profiles).post(add_profile))
        .route("/api/admin/profiles/{id}", patch(edit_profile).delete(delete_profile))
        .route("/api/admin/blocklist", get(blocklist).delete(clear_blocklist))
        .route("/api/admin/blocklist/{id}", delete(unblock))
        .route("/api/admin/history", get(history))
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FollowView {
    mode: String,
    season: Option<i32>,
    /// Сезоны, которые нужны и помимо режима: их попросили заявками
    seasons: Vec<i32>,
    action: String,
    profile_id: Option<Uuid>,
    checked_at: Option<DateTime<Utc>>,
    next_at: DateTime<Utc>,
    last_result: Option<String>,
    missing: usize,
}
fn view(f: &Follow, t: Option<&Title>) -> FollowView {
    FollowView {
        mode: f.mode.clone(),
        season: f.seasons.first().copied().filter(|_| f.mode == "season"),
        seasons: f.seasons.clone(),
        action: f.action.clone(),
        profile_id: f.profile_id,
        checked_at: f.checked_at,
        next_at: f.next_at,
        last_result: f.last_result.clone(),
        missing: t.map_or(0, |t| t.missing(Some(f)).len()),
    }
}
pub async fn of_title(db: &PgPool, title: Uuid) -> sqlx::Result<Option<FollowView>> {
    let Some(f) = follow::load(db, title).await? else { return Ok(None) };
    Ok(Some(view(&f, follow::titles(db, &[title]).await?.first())))
}

async fn one(State(st): State<AppState>, Downloader(u): Downloader, Path(id): Path<Uuid>) -> AppResult<Json<Option<FollowView>>> {
    access::title(&st.db, &u, id).await?;
    Ok(Json(of_title(&st.db, id).await?))
}
pub async fn kind(db: &PgPool, title: Uuid) -> sqlx::Result<String> {
    sqlx::query_scalar("SELECT kind FROM titles WHERE id = $1").bind(title).fetch_one(db).await
}
pub async fn check(db: &PgPool, action: &str, profile: Option<Uuid>) -> AppResult<()> {
    if !["download", "watch"].contains(&action) {
        return Err(bad("действие — download или watch"));
    }
    if let Some(p) = profile {
        let there: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM profiles WHERE id = $1)").bind(p).fetch_one(db).await?;
        if !there {
            return Err(bad("такого профиля нет"));
        }
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Start {
    mode: String,
    season: Option<i32>,
    action: String,
    profile_id: Option<Uuid>,
}
async fn start(
    State(st): State<AppState>,
    Downloader(u): Downloader,
    Path(id): Path<Uuid>,
    Body(b): Body<Start>,
) -> AppResult<Json<Option<FollowView>>> {
    access::title(&st.db, &u, id).await?;
    let movie = kind(&st.db, id).await? == "movie";
    check(&st.db, &b.action, b.profile_id).await?;
    let seasons = match b.mode.as_str() {
        "all" | "future" | "missing" => vec![],
        "season" if movie => return Err(bad("у фильма нет сезонов")),
        "season" => vec![b.season.filter(|s| *s >= 0).ok_or_else(|| bad("какой сезон нужен?"))?],
        _ => return Err(bad("режим — all, future, missing или season")),
    };
    let new = New { title: id, mode: &b.mode, seasons, action: &b.action, profile: b.profile_id, user: u.id };
    follow::start(&st, &new).await?;
    Ok(Json(of_title(&st.db, id).await?))
}
/// Взятое остаётся: перестаём только искать.
async fn stop(State(st): State<AppState>, Downloader(u): Downloader, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    access::title(&st.db, &u, id).await?;
    sqlx::query("DELETE FROM follows WHERE title_id = $1").bind(id).execute(&st.db).await?;
    Ok(StatusCode::NO_CONTENT)
}
async fn search(State(st): State<AppState>, Downloader(u): Downloader, Path(id): Path<Uuid>) -> AppResult<Json<Outcome>> {
    access::title(&st.db, &u, id).await?;
    // Отдельной задачей: ушедшая со страницы вкладка не должна оборвать загрузку на полпути
    let found = tokio::spawn(async move { follow::search(&st, id).await }).await.map_err(anyhow::Error::from)??;
    Ok(Json(found))
}

// ─── Календарь и недостающее ───

#[derive(Deserialize)]
struct Period {
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
}
async fn calendar(State(st): State<AppState>, Viewer(u): Viewer, Query(q): Query<Period>) -> AppResult<Json<Vec<Value>>> {
    let from = q.from.unwrap_or_else(|| Utc::now().date_naive());
    let to = q.to.or_else(|| from.checked_add_days(Days::new(30))).unwrap_or(from);
    if !(0..=100).contains(&(to - from).num_days()) {
        return Err(bad("период — не больше ста дней"));
    }
    let ids: Vec<Uuid> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT t.id FROM titles t WHERE (t.kind = 'movie' AND t.release_date BETWEEN $1 AND $2 OR t.kind = 'series' AND EXISTS (SELECT 1 FROM episodes e WHERE e.title_id = t.id AND e.season > 0 AND e.air_date BETWEEN $1 AND $2))
         AND (EXISTS (SELECT 1 FROM follows f WHERE f.title_id = t.id) OR EXISTS (SELECT 1 FROM user_titles l WHERE l.title_id = t.id AND l.user_id = $3 AND l.in_list) OR {})",
        visible(&u)
    )))
    .bind(from)
    .bind(to)
    .bind(u.id)
    .fetch_all(&st.db)
    .await?;
    let list = follow::titles(&st.db, &ids).await?;
    let follows = follow::load_all(&st.db, &ids).await?;
    let card: HashMap<Uuid, Card> = cards(&st.db, &u, &ids).await?.into_iter().map(|c| (c.id, c)).collect();
    let mut days: Vec<(NaiveDate, &Title, &follow::Episode)> = list
        .iter()
        .flat_map(|t| t.episodes.iter().filter(|e| t.movie || e.at.0 > 0).filter_map(move |e| Some((e.date?, t, e))))
        .filter(|(d, ..)| (from..=to).contains(d))
        .collect();
    days.sort_by(|a, b| (a.0, &a.1.name, a.2.at).cmp(&(b.0, &b.1.name, b.2.at)));
    let episodes = episodes_by_ids(&st.db, u.id, days.iter().filter_map(|d| d.2.id).collect()).await?;
    let state = |e: &follow::Episode| match e.out {
        _ if e.have => "available",
        Out::Yes => "missing",
        _ => "upcoming",
    };
    let items = days.iter().filter_map(|(date, t, e)| {
        Some(json!({"date": date, "title": card.get(&t.id)?, "episode": e.id.and_then(|i| episodes.get(&i)), "state": state(e), "followed": follows.contains_key(&t.id)}))
    });
    Ok(Json(items.collect()))
}

#[derive(Serialize)]
struct Missing {
    title: Card,
    episodes: Vec<catalog::Episode>,
    follow: Option<FollowView>,
}
async fn missing(State(st): State<AppState>, Downloader(u): Downloader) -> AppResult<Json<Vec<Missing>>> {
    let ids: Vec<Uuid> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT t.id FROM titles t WHERE EXISTS (SELECT 1 FROM follows f WHERE f.title_id = t.id) OR {}",
        visible(&u)
    )))
    .fetch_all(&st.db)
    .await?;
    let follows = follow::load_all(&st.db, &ids).await?;
    let all = follow::titles(&st.db, &ids).await?;
    let mut gaps: Vec<(&Title, Vec<Uuid>)> = Vec::new();
    for t in &all {
        let list = t.missing(follows.get(&t.id));
        if !list.is_empty() {
            gaps.push((t, list.iter().filter_map(|e| e.id).collect()));
        }
    }
    gaps.sort_by(|a, b| a.0.name.cmp(&b.0.name));
    let mut episodes = episodes_by_ids(&st.db, u.id, gaps.iter().flat_map(|g| g.1.iter().copied()).collect()).await?;
    let mut cards: HashMap<Uuid, Card> =
        cards(&st.db, &u, &gaps.iter().map(|g| g.0.id).collect::<Vec<_>>()).await?.into_iter().map(|c| (c.id, c)).collect();
    let items = gaps.into_iter().filter_map(|(t, ids)| {
        Some(Missing {
            title: cards.remove(&t.id)?,
            episodes: ids.iter().filter_map(|id| episodes.remove(id)).collect(),
            follow: follows.get(&t.id).map(|f| view(f, Some(t))),
        })
    });
    Ok(Json(items.collect()))
}

// ─── Профили качества ───

#[derive(Clone, sqlx::FromRow)]
pub(super) struct Profile {
    id: Uuid,
    pub(super) name: String,
    is_default: bool,
    rules: Db<Rules>,
}
impl Profile {
    pub(super) fn json(&self) -> Value {
        let mut v = json!(self.rules.0);
        v["id"] = json!(self.id);
        v["name"] = json!(self.name);
        v["isDefault"] = json!(self.is_default);
        v
    }
}
async fn profile(db: &PgPool, id: Uuid) -> sqlx::Result<Profile> {
    sqlx::query_as("SELECT id, name, is_default, rules FROM profiles WHERE id = $1").bind(id).fetch_one(db).await
}
/// Загрузчику список нужен, чтобы выбрать профиль при слежении.
async fn profiles(State(st): State<AppState>, Downloader(_): Downloader) -> AppResult<Json<Vec<Value>>> {
    let all = all_profiles(&st).await?;
    Ok(Json(all.into_iter().map(|p| Profile { name: crate::tell::given(p.name), ..p }.json()).collect()))
}
pub(super) async fn all_profiles(st: &AppState) -> sqlx::Result<Vec<Profile>> {
    sqlx::query_as("SELECT id, name, is_default, rules FROM profiles ORDER BY is_default DESC, name").fetch_all(&st.db).await
}
pub(super) fn new_profile() -> Profile {
    Profile { id: Uuid::now_v7(), name: String::new(), is_default: false, rules: Db(Rules::default()) }
}
/// Накладывает присланные поля на прежние и проверяет, что получилось.
pub(super) fn checked_profile(mut p: Profile, body: Value) -> AppResult<Profile> {
    let was_default = p.is_default;
    let mut v = p.json();
    merge(&mut v, body);
    let wrong = |e: serde_json::Error| bad(e.to_string());
    p.is_default = serde_json::from_value(v["isDefault"].take()).map_err(wrong)?;
    p.name = serde_json::from_value::<String>(v["name"].take()).map_err(wrong)?.trim().to_string();
    let mut r: Rules = serde_json::from_value(v).map_err(wrong)?;
    if p.name.is_empty() {
        return Err(bad("нужно название"));
    }
    if was_default && !p.is_default {
        return Err(bad("сначала назначьте основным другой профиль"));
    }
    if r.heights.is_empty() || r.heights.iter().any(|h| !(240..=4320).contains(h)) {
        return Err(bad("нужна хотя бы одна высота, от 240 до 4320"));
    }
    if r.min_seeders < 0 || r.max_gb_per_hour.is_some_and(|g| g <= 0.0) {
        return Err(bad("раздающих и гигабайт меньше нуля не бывает"));
    }
    if let Some(s) = r.sources.iter().find(|s| !["bluray", "web", "hdtv", "dvd"].contains(&s.as_str())) {
        return Err(bad(format!("неизвестное происхождение записи {s}")));
    }
    for list in [&mut r.words.require, &mut r.words.ban, &mut r.words.prefer] {
        *list = list.iter().map(|w| w.trim().to_string()).filter(|w| !w.is_empty()).collect();
    }
    p.rules = Db(r);
    Ok(p)
}
pub(super) async fn save_profile(st: &AppState, p: Profile, body: Value) -> AppResult<Json<Value>> {
    let p = checked_profile(p, body)?;
    let taken: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM profiles WHERE name = $1 AND id <> $2)")
        .bind(&p.name)
        .bind(p.id)
        .fetch_one(&st.db)
        .await?;
    if taken {
        return Err(AppError::Conflict {
            code: "name_taken", message: "профиль с таким названием уже есть".into()
        });
    }
    let mut tx = st.db.begin().await?;
    if p.is_default {
        sqlx::query("UPDATE profiles SET is_default = false WHERE is_default AND id <> $1").bind(p.id).execute(&mut *tx).await?;
    }
    sqlx::query("INSERT INTO profiles (id, name, is_default, rules) VALUES ($1,$2,$3,$4) ON CONFLICT (id) DO UPDATE SET name = $2, is_default = $3, rules = $4")
        .bind(p.id).bind(&p.name).bind(p.is_default).bind(&p.rules).execute(&mut *tx).await?;
    // По новым правилам подойдёт другое: проверим скоро, но не все тайтлы разом
    sqlx::query("UPDATE follows SET next_at = least(next_at, now() + random() * make_interval(secs => $3)) WHERE profile_id = $1 OR profile_id IS NULL AND $2")
        .bind(p.id).bind(p.is_default).bind(st.config.follow.every.as_secs_f64()).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(Json(profile(&st.db, p.id).await?.json()))
}
async fn add_profile(State(st): State<AppState>, Admin(_): Admin, Body(b): Body<Value>) -> AppResult<Json<Value>> {
    save_profile(&st, new_profile(), b).await
}
async fn edit_profile(State(st): State<AppState>, Admin(_): Admin, Path(id): Path<Uuid>, Body(b): Body<Value>) -> AppResult<Json<Value>> {
    save_profile(&st, profile(&st.db, id).await?, b).await
}
async fn delete_profile(State(st): State<AppState>, Admin(_): Admin, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    if profile(&st.db, id).await?.is_default {
        return Err(bad("основной профиль удалить нельзя"));
    }
    sqlx::query("DELETE FROM profiles WHERE id = $1").bind(id).execute(&st.db).await?;
    Ok(StatusCode::NO_CONTENT)
}

// ─── Чёрный список и журнал ───

#[derive(Serialize, sqlx::FromRow)]
struct Blocked {
    id: Uuid,
    name: String,
    reason: String,
    at: DateTime<Utc>,
}
async fn blocklist(State(st): State<AppState>, Admin(_): Admin) -> AppResult<Json<Vec<Blocked>>> {
    Ok(Json(sqlx::query_as("SELECT id, name, reason, at FROM blocklist ORDER BY at DESC").fetch_all(&st.db).await?))
}
async fn clear_blocklist(State(st): State<AppState>, Admin(_): Admin) -> AppResult<StatusCode> {
    sqlx::query("DELETE FROM blocklist").execute(&st.db).await?;
    Ok(StatusCode::NO_CONTENT)
}
async fn unblock(State(st): State<AppState>, Admin(_): Admin, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    let title: Option<Uuid> =
        sqlx::query_scalar("DELETE FROM blocklist WHERE id = $1 RETURNING title_id").bind(id).fetch_one(&st.db).await?;
    if let Some(t) = title {
        follow::hurry(&st.db, t).await?;
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Which {
    title_id: Option<Uuid>,
}
#[derive(Serialize, sqlx::FromRow)]
struct Record {
    at: DateTime<Utc>,
    kind: String,
    title: String,
    release: String,
    indexer: String,
    reason: String,
}
async fn history(State(st): State<AppState>, Admin(_): Admin, Query(q): Query<Which>) -> AppResult<Json<Vec<Record>>> {
    let rows = sqlx::query_as(
        "SELECT at, kind, title, release, indexer, reason FROM history WHERE $1::uuid IS NULL OR title_id = $1 ORDER BY at DESC, id DESC LIMIT 300",
    )
    .bind(q.title_id)
    .fetch_all(&st.db)
    .await?;
    Ok(Json(rows))
}
