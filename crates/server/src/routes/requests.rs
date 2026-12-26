//! Заявки: зритель просит тайтл, загрузчик одобряет, дальше работает слежение.

use std::collections::HashMap;

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{delete, get, post},
};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use super::{
    catalog::{Card, cards},
    follow::{check, kind},
};
use crate::{
    AppState, access,
    auth::{Approver, User, Viewer},
    error::{AppError, AppResult, Body, bad},
    library::follow::{self, New},
    limits,
    notices::{self, Data, Event, Kind},
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/requests", get(list).post(create))
        .route("/api/requests/{id}", delete(cancel))
        .route("/api/requests/{id}/approve", post(approve))
        .route("/api/requests/{id}/decline", post(decline))
}

#[derive(sqlx::FromRow)]
struct Row {
    id: Uuid,
    title_id: Uuid,
    user_id: Uuid,
    name: String,
    avatar_url: Option<String>,
    seasons: Vec<i32>,
    note: Option<String>,
    state: String,
    reason: Option<String>,
    created_at: DateTime<Utc>,
}
impl Row {
    fn json(&self, title: &Card) -> Value {
        json!({
            "id": self.id, "title": title, "user": {"id": self.user_id, "name": self.name, "avatarUrl": self.avatar_url},
            "seasons": self.seasons, "note": self.note, "state": self.state, "reason": self.reason, "createdAt": self.created_at,
        })
    }
}
const SELECT: &str = "SELECT r.id, r.title_id, r.user_id, u.name, u.avatar_url, r.seasons, r.note, r.state, r.reason, r.created_at FROM requests r JOIN users u ON u.id = r.user_id";

async fn views(db: &PgPool, u: &User, rows: Vec<Row>) -> sqlx::Result<Vec<Value>> {
    let ids: Vec<Uuid> = rows.iter().map(|r| r.title_id).collect();
    let titles: HashMap<Uuid, Card> = cards(db, u, &ids).await?.into_iter().map(|c| (c.id, c)).collect();
    Ok(rows.iter().filter_map(|r| Some(r.json(titles.get(&r.title_id)?))).collect())
}
async fn row(db: &PgPool, id: Uuid) -> sqlx::Result<Row> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("{SELECT} WHERE r.id = $1"))).bind(id).fetch_one(db).await
}
async fn view(db: &PgPool, u: &User, id: Uuid) -> AppResult<Json<Value>> {
    views(db, u, vec![row(db, id).await?]).await?.pop().map(Json).ok_or(AppError::NotFound)
}

/// Заявка для страницы тайтла: своя, а тому, кто решает, — ждущая решения.
pub async fn of_title(db: &PgPool, u: &User, title: Uuid) -> sqlx::Result<Option<Value>> {
    let found: Option<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{SELECT} WHERE r.title_id = $1 AND (r.user_id = $2 OR $3 AND r.state = 'pending') ORDER BY $3 AND r.state = 'pending' DESC, r.user_id = $2 DESC, r.created_at LIMIT 1"
    )))
    .bind(title)
    .bind(u.id)
    .bind(u.has("approver"))
    .fetch_optional(db)
    .await?;
    Ok(views(db, u, found.into_iter().collect()).await?.pop())
}

/// Одобренное появилось — заявка исполнена.
pub async fn settle(st: &AppState) -> sqlx::Result<()> {
    let db = &st.db;
    // Взятое, но ещё не проверенное, может оказаться негодным
    let open: Vec<(Uuid, Uuid, Vec<i32>)> = sqlx::query_as(
        "SELECT id, title_id, seasons FROM requests r WHERE state = 'approved' AND NOT EXISTS (SELECT 1 FROM grabs g WHERE g.title_id = r.title_id AND g.checked_at IS NULL)",
    )
    .fetch_all(db)
    .await?;
    let ids: Vec<Uuid> = open.iter().map(|r| r.1).collect();
    let titles = follow::titles(db, &ids).await?;
    let done: Vec<Uuid> = open.iter().filter(|r| titles.iter().any(|t| t.id == r.1 && t.ready(&r.2))).map(|r| r.0).collect();
    // Страница заявок и слежение приходят сюда одновременно: сообщает тот, кто сменил состояние
    let done: Vec<(Uuid, Uuid)> =
        sqlx::query_as("UPDATE requests SET state = 'available' WHERE id = ANY($1) AND state = 'approved' RETURNING title_id, user_id")
            .bind(done)
            .fetch_all(db)
            .await?;
    tell(st, Kind::Available, done, None).await;
    Ok(())
}

/// Сообщает просившим об одном и том же исходе; вебхукам о тайтле — один раз.
async fn tell(st: &AppState, kind: Kind, mut asked: Vec<(Uuid, Uuid)>, note: Option<String>) {
    asked.sort_unstable();
    for same in asked.chunk_by(|a, b| a.0 == b.0) {
        let to: Vec<Uuid> = same.iter().map(|r| r.1).collect();
        notices::tell(st, &to, Event { kind, title: Some(same[0].0), data: Data { note: note.clone(), ..Data::default() } }).await;
    }
}

#[derive(Deserialize)]
struct ListQuery {
    state: Option<String>,
}
async fn list(State(st): State<AppState>, Viewer(u): Viewer, Query(q): Query<ListQuery>) -> AppResult<Json<Vec<Value>>> {
    settle(&st).await?;
    let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{SELECT} WHERE ($1::text IS NULL OR r.state = $1) AND ($2 OR r.user_id = $3) ORDER BY r.state = 'pending' DESC, r.created_at DESC"
    )))
    .bind(q.state)
    .bind(u.has("approver"))
    .bind(u.id)
    .fetch_all(&st.db)
    .await?;
    Ok(Json(views(&st.db, &u, rows).await?))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct NewRequest {
    title_id: Uuid,
    #[serde(default)]
    seasons: Vec<i32>,
    note: Option<String>,
}
async fn create(State(st): State<AppState>, Viewer(u): Viewer, Body(b): Body<NewRequest>) -> AppResult<Json<Value>> {
    access::title(&st.db, &u, b.title_id).await?;
    let movie = kind(&st.db, b.title_id).await? == "movie";
    let mut seasons = b.seasons;
    seasons.sort_unstable();
    seasons.dedup();
    if seasons.iter().any(|s| !(0..=999).contains(s)) || movie && !seasons.is_empty() {
        return Err(bad("таких сезонов не бывает"));
    }
    if follow::titles(&st.db, &[b.title_id]).await?.iter().any(|t| t.ready(&seasons) && t.ended != Some(false)) {
        return Err(bad("всё это уже есть на сервере"));
    }
    let note = b.note.map(|n| n.trim().chars().take(500).collect::<String>()).filter(|n| !n.is_empty());
    // Ждущую заявку можно дополнять сколько угодно: место она уже заняла
    let turn = st.turns.take(u.id).await;
    let waits: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM requests WHERE title_id = $1 AND user_id = $2 AND state = 'pending')")
            .bind(b.title_id)
            .bind(u.id)
            .fetch_one(&st.db)
            .await?;
    if !waits {
        limits::request(&st.db, &u).await?;
    }
    // Просьба дополняет прежнюю, пока та не решена; решённую заменяет
    let (id, fresh): (Uuid, bool) = sqlx::query_as(
        "INSERT INTO requests (title_id, user_id, seasons, note) VALUES ($1,$2,$3,$4) ON CONFLICT (title_id, user_id) DO UPDATE
         SET seasons = CASE WHEN requests.state <> 'pending' THEN $3 WHEN requests.seasons = '{}' OR $3 = '{}' THEN '{}' ELSE array(SELECT DISTINCT s FROM unnest(requests.seasons || $3) s ORDER BY s) END,
             note = coalesce($4, CASE WHEN requests.state = 'pending' THEN requests.note END), state = 'pending', reason = NULL, created_at = now()
         RETURNING id, old.state IS DISTINCT FROM 'pending' OR old.seasons <> new.seasons",
    )
    .bind(b.title_id)
    .bind(u.id)
    .bind(&seasons)
    .bind(&note)
    .fetch_one(&st.db)
    .await?;
    if !waits {
        limits::count_request(&st.db, u.id, b.title_id).await?;
    }
    // Дальше может начаться загрузка, а у неё своя очередь к пределу
    drop(turn);
    if u.has("downloader") && st.config.downloads || u.limits().auto_approve {
        accept(&st, &row(&st.db, id).await?, "download", None, u.id).await?;
    } else if fresh {
        notices::requested(&st, &u, id, b.title_id, note).await;
    }
    view(&st.db, &u, id).await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Approve {
    action: String,
    profile_id: Option<Uuid>,
}
async fn approve(
    State(st): State<AppState>,
    Approver(u): Approver,
    Path(id): Path<Uuid>,
    Body(b): Body<Approve>,
) -> AppResult<Json<Value>> {
    check(&st.db, &b.action, b.profile_id).await?;
    let r = row(&st.db, id).await?;
    access::title(&st.db, &u, r.title_id).await?;
    if r.state == "available" {
        return Err(bad("заявка уже исполнена"));
    }
    accept(&st, &r, &b.action, b.profile_id, u.id).await?;
    view(&st.db, &u, id).await
}

/// Что получится, если к слежению добавить просьбу: оно только расширяется.
fn widen(now: Option<(&str, &[i32])>, asked: &[i32]) -> (&'static str, Vec<i32>) {
    let mut seasons = now.map_or(vec![], |n| n.1.to_vec());
    seasons.extend(asked);
    seasons.sort_unstable();
    seasons.dedup();
    let mode = match (now.map(|n| n.0), asked.is_empty()) {
        // Недостающее — это уже весь сериал, только без улучшений
        (Some("missing"), _) => "missing",
        (Some("all"), _) | (_, true) => "all",
        (Some("future"), _) => "future",
        _ => "season",
    };
    (mode, seasons)
}
async fn accept(st: &AppState, r: &Row, action: &str, profile: Option<Uuid>, user: Uuid) -> AppResult<()> {
    // Без загрузок искать некому: обещание исполнит человек, который кладёт файлы
    if st.config.downloads {
        watch(st, r, action, profile, user).await?;
    }
    // Заодно закрыты и просьбы других о том же
    let done: Vec<(Uuid, Uuid, Uuid, bool)> = sqlx::query_as(
        "UPDATE requests SET state = 'approved', reason = NULL WHERE id = $1 OR title_id = $2 AND state = 'pending' AND ($3 = '{}' OR seasons <> '{}' AND seasons <@ $3)
         RETURNING id, title_id, user_id, old.state <> 'approved'",
    )
    .bind(r.id).bind(r.title_id).bind(&r.seasons).fetch_all(&st.db).await?;
    for d in &done {
        notices::resolved(&st.db, d.0).await?;
    }
    // Себе о своём решении не сообщают
    let others = done.into_iter().filter(|d| d.3 && d.2 != user).map(|d| (d.1, d.2)).collect();
    tell(st, Kind::Approved, others, None).await;
    Ok(())
}
async fn watch(st: &AppState, r: &Row, action: &str, profile: Option<Uuid>, user: Uuid) -> AppResult<()> {
    let now = follow::load(&st.db, r.title_id).await?;
    let (mode, seasons) = widen(now.as_ref().map(|f| (f.mode.as_str(), f.seasons.as_slice())), &r.seasons);
    // Кто-то уже решил скачивать: просмотр без загрузки этого не отменяет
    let action = if now.as_ref().is_some_and(|f| f.action == "download") { "download" } else { action };
    let profile = profile.or(now.as_ref().and_then(|f| f.profile_id));
    follow::start(st, &New { title: r.title_id, mode, seasons, action, profile, user }).await
}

#[derive(Default, Deserialize)]
struct Decline {
    reason: Option<String>,
}
async fn decline(
    State(st): State<AppState>,
    Approver(u): Approver,
    Path(id): Path<Uuid>,
    Body(b): Body<Decline>,
) -> AppResult<Json<Value>> {
    let reason = b.reason.map(|r| r.trim().chars().take(500).collect::<String>()).filter(|r| !r.is_empty());
    let r = row(&st.db, id).await?;
    access::title(&st.db, &u, r.title_id).await?;
    let done = sqlx::query("UPDATE requests SET state = 'declined', reason = $2 WHERE id = $1 AND state = 'pending'")
        .bind(id)
        .bind(&reason)
        .execute(&st.db)
        .await?
        .rows_affected();
    if done == 0 {
        return Err(bad("заявка уже решена"));
    }
    notices::resolved(&st.db, id).await?;
    if r.user_id != u.id {
        tell(&st, Kind::Declined, vec![(r.title_id, r.user_id)], reason).await;
    }
    view(&st.db, &u, id).await
}
/// Слежение, если оно уже началось, остаётся: им распоряжается загрузчик.
async fn cancel(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    let _turn = st.turns.take(u.id).await;
    let (title, state): (Uuid, String) = sqlx::query_as("DELETE FROM requests WHERE id = $1 AND user_id = $2 RETURNING title_id, state")
        .bind(id)
        .bind(u.id)
        .fetch_one(&st.db)
        .await?;
    if state == "pending" {
        limits::return_request(&st.db, u.id, title).await?;
    }
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approval_only_widens() {
        assert_eq!(widen(None, &[]), ("all", vec![]));
        assert_eq!(widen(None, &[2]), ("season", vec![2]));
        assert_eq!(widen(Some(("season", &[1])), &[3, 1]), ("season", vec![1, 3]));
        assert_eq!(widen(Some(("season", &[1])), &[]), ("all", vec![1]));
        assert_eq!(widen(Some(("future", &[])), &[1]), ("future", vec![1]));
        assert_eq!(widen(Some(("all", &[])), &[1]), ("all", vec![1]));
        assert_eq!(widen(Some(("missing", &[])), &[]), ("missing", vec![]));
    }
}
