//! Мои списки: «Смотрю», «В планах», «Просмотрено», «Отложено», «Брошено» и оценка 1–10.
//!
//! «В планах» и «Мой список» — одно и то же. «Смотрю» и «Просмотрено» ставятся сами по просмотрам, а поставленное рукой держится,
//! пока человек его не сменит. Считает действующий статус база: `shelf_status` в миграции 0021.

use std::collections::{BTreeMap, HashSet};

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    routing::{get, put},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use super::{
    catalog::{SEEN, VISIBLE, cards, my_status},
    discover::own_card,
    taste,
};
use crate::{
    AppState, access,
    auth::{User, Viewer},
    error::{AppResult, Body, field},
    library::universe,
};

const PAGE: usize = 60;
const STATUSES: [&str; 5] = ["watching", "planned", "completed", "paused", "dropped"];

pub fn routes() -> Router<AppState> {
    Router::new().route("/api/titles/{id}/status", put(status)).route("/api/titles/{id}/score", put(score)).route("/api/my", get(mine))
}

/// «Мой список» рукой. Положить в него брошенное — передумать, убрать задуманное — тоже.
pub async fn set_list(db: &PgPool, user: Uuid, ids: &[Uuid], on: bool) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO user_titles (user_id, title_id, in_list, listed_at, status_by) SELECT $1, t, $3, now(), 'hand' FROM unnest($2::uuid[]) t
         ON CONFLICT (user_id, title_id) DO UPDATE SET in_list = $3, status_by = 'hand',
            listed_at = CASE WHEN user_titles.in_list <> $3 THEN now() ELSE user_titles.listed_at END,
            status = CASE WHEN user_titles.status = CASE WHEN $3 THEN 'dropped' ELSE 'planned' END THEN NULL ELSE user_titles.status END,
            hidden = user_titles.hidden AND NOT ($3 AND user_titles.status IS NOT DISTINCT FROM 'dropped')",
    )
    .bind(user)
    .bind(ids)
    .bind(on)
    .execute(db)
    .await?;
    Ok(())
}

#[derive(Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
struct Marks {
    my_status: Option<String>,
    my_score: Option<i16>,
    liked: i16,
    in_list: bool,
}
async fn marks(db: &PgPool, user: Uuid, id: Uuid) -> sqlx::Result<Marks> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {} AS my_status, ut.score AS my_score, thumb(coalesce(ut.liked, 0::smallint), ut.score) AS liked, coalesce(ut.in_list, false) AS in_list FROM titles t {SEEN} WHERE t.id = $2",
        my_status(true)
    )))
    .bind(user)
    .bind(id)
    .fetch_one(db)
    .await
}

#[derive(Deserialize)]
struct NewStatus {
    /// `null` — убрать из списков: останется то, что видно по просмотрам
    status: Option<String>,
}
async fn status(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>, Body(b): Body<NewStatus>) -> AppResult<Json<Marks>> {
    access::title(&st.db, &u, id).await?;
    let asked = b.status.as_deref();
    if asked.is_some_and(|s| !STATUSES.contains(&s)) {
        return Err(field("status", "статус — watching, planned, completed, paused или dropped"));
    }
    // Каким статус был бы сам по себе: совпало — закреплять нечего, и дальше его ведут просмотры
    let (alone, started): (Option<String>, bool) =
        sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT {}, s.started FROM titles t {SEEN} WHERE t.id = $2", my_status(false))))
            .bind(u.id)
            .bind(id)
            .fetch_one(&st.db)
            .await?;
    let own = asked.filter(|s| if *s == "planned" { started } else { alone.as_deref() != Some(s) });
    let list = match asked {
        Some("planned") => Some(true),
        Some("dropped") | None => Some(false),
        _ => None,
    };
    sqlx::query(
        "INSERT INTO user_titles (user_id, title_id, status, status_at, status_by, in_list, listed_at, hidden)
         VALUES ($1, $2, $3, now(), 'hand', coalesce($4, false), CASE WHEN $4 THEN now() END, $5)
         ON CONFLICT (user_id, title_id) DO UPDATE SET status = $3, status_at = now(), status_by = 'hand', in_list = coalesce($4, user_titles.in_list),
            listed_at = CASE WHEN $4 AND NOT user_titles.in_list THEN now() ELSE user_titles.listed_at END, hidden = $5",
    )
    .bind(u.id)
    .bind(id)
    .bind(own)
    .bind(list)
    // О новых сериях брошенного не сообщаем
    .bind(asked == Some("dropped"))
    .execute(&st.db)
    .await?;
    st.hub.shelves(&[u.id]);
    Ok(Json(marks(&st.db, u.id, id).await?))
}

#[derive(Deserialize)]
struct NewScore {
    score: Option<i16>,
}
async fn score(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>, Body(b): Body<NewScore>) -> AppResult<Json<Marks>> {
    access::title(&st.db, &u, id).await?;
    if b.score.is_some_and(|s| !(1..=10).contains(&s)) {
        return Err(field("score", "оценка — от 1 до 10"));
    }
    // Оценка — то же мнение, что и «нравится», только точнее: прежнее слово она заменяет
    sqlx::query(
        "INSERT INTO user_titles (user_id, title_id, score, score_at, score_by) VALUES ($1, $2, $3, now(), 'hand')
         ON CONFLICT (user_id, title_id) DO UPDATE SET score = $3, score_at = now(), score_by = 'hand', liked = 0",
    )
    .bind(u.id)
    .bind(id)
    .bind(b.score)
    .execute(&st.db)
    .await?;
    if b.score.is_some_and(|s| s >= 8) {
        universe::notice(&st, vec![taste::own_key(&st.db, id).await?]);
    }
    Ok(Json(marks(&st.db, u.id, id).await?))
}

// ─── Вкладки «Моего списка» ───

#[derive(Deserialize)]
struct Tab {
    status: Option<String>,
    anime: Option<bool>,
    sort: Option<String>,
    page: Option<usize>,
}
#[derive(sqlx::FromRow)]
struct Row {
    id: Uuid,
    status: String,
    score: Option<i16>,
    rating: Option<f32>,
    sort_key: String,
}

/// Всё, что есть в списках человека, и то, чего на сервере нет: перенесённый список состоит в основном из такого.
async fn listed(db: &PgPool, u: &User, anime: Option<bool>) -> sqlx::Result<Vec<Row>> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT * FROM (SELECT t.id, {} AS status, ut.score, t.rating, t.sort_key, greatest(s.at, ut.status_at, ut.listed_at) AS at
            FROM titles t {SEEN}
            WHERE t.id IN (SELECT title_id FROM user_titles WHERE user_id = $1 AND (in_list OR status IS NOT NULL) UNION SELECT title_id FROM watch_state WHERE user_id = $1)
                AND ($2::bool IS NULL OR t.anime = $2) AND {}) x
         WHERE status IS NOT NULL ORDER BY at DESC NULLS LAST, id",
        my_status(true),
        u.sees()
    )))
    .bind(u.id)
    .bind(anime)
    .fetch_all(db)
    .await
}
async fn mine(State(st): State<AppState>, Viewer(u): Viewer, Query(q): Query<Tab>) -> AppResult<Json<Value>> {
    let status = q.status.as_deref().unwrap_or("watching");
    if !STATUSES.contains(&status) {
        return Err(field("status", "неизвестный статус"));
    }
    let all = listed(&st.db, &u, q.anime).await?;
    let counts: BTreeMap<&str, usize> = STATUSES.iter().map(|s| (*s, all.iter().filter(|r| r.status == *s).count())).collect();
    let mut rows: Vec<&Row> = all.iter().filter(|r| r.status == status).collect();
    match q.sort.as_deref().unwrap_or("updated") {
        "updated" => {}
        "title" => rows.sort_by(|a, b| a.sort_key.cmp(&b.sort_key)),
        // Без оценки — в конце
        "score" => rows.sort_by_key(|r| std::cmp::Reverse(r.score)),
        "rating" => rows.sort_by(|a, b| b.rating.unwrap_or(0.0).total_cmp(&a.rating.unwrap_or(0.0))),
        _ => return Err(field("sort", "неизвестная сортировка")),
    }
    let (page, pages) = (q.page.unwrap_or(1).max(1), rows.len().div_ceil(PAGE).max(1));
    let ids: Vec<Uuid> = rows.iter().skip((page - 1).saturating_mul(PAGE)).take(PAGE).map(|r| r.id).collect();
    let here: HashSet<Uuid> =
        sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT t.id FROM titles t WHERE t.id = ANY($1) AND {VISIBLE}")))
            .bind(&ids)
            .fetch_all(&st.db)
            .await?
            .into_iter()
            .collect();
    let items: Vec<Value> = cards(&st.db, &u, &ids)
        .await?
        .into_iter()
        .map(|c| {
            let available = here.contains(&c.id);
            let mut item = own_card(c);
            item["available"] = json!(available);
            item
        })
        .collect();
    Ok(Json(json!({"title": "", "items": items, "page": page, "pages": pages, "total": rows.len(), "counts": counts})))
}
