//! Любимое: тайтлы с оценкой «нравится», отмеченные серии и люди. И действия над несколькими тайтлами сразу.

use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    routing::{get, put},
};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::catalog::{PersonRow, cards, episodes_by_ids, visible};
use crate::{
    AppState, access,
    auth::Viewer,
    error::{AppError, AppResult, Body},
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/favorites", get(all))
        .route("/api/episodes/{id}/favorite", put(episode))
        .route("/api/people/{id}/favorite", put(person))
}

async fn all(State(st): State<AppState>, Viewer(u): Viewer) -> AppResult<Json<Value>> {
    let titles: Vec<Uuid> =
        sqlx::query_scalar("SELECT title_id FROM user_titles WHERE user_id = $1 AND thumb(liked, score) = 1 ORDER BY greatest(liked_at, score_at) DESC NULLS LAST")
            .bind(u.id)
            .fetch_all(&st.db)
            .await?;
    let found: Vec<(Uuid, Uuid, String)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT e.id, t.id, t.title FROM favorite_episodes l JOIN episodes e ON e.id = l.episode_id JOIN titles t ON t.id = e.title_id
         WHERE l.user_id = $1 AND {} ORDER BY l.at DESC",
        u.sees()
    )))
    .bind(u.id)
    .fetch_all(&st.db)
    .await?;
    let mut eps = episodes_by_ids(&st.db, u.id, found.iter().map(|f| f.0).collect()).await?;
    let episodes: Vec<Value> = found
        .into_iter()
        .filter_map(|(id, title, name)| Some(json!({"titleId": title, "titleName": name, "episode": eps.remove(&id)?})))
        .collect();
    let people: Vec<PersonRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT p.id, p.name, p.photo_id, NULL::text AS role, coalesce((SELECT c.job FROM credits c WHERE c.person_id = p.id GROUP BY c.job ORDER BY count(*) DESC LIMIT 1), '') AS job
         FROM favorite_people l JOIN people p ON p.id = l.person_id WHERE l.user_id = $1
            AND EXISTS (SELECT 1 FROM credits c JOIN titles t ON t.id = c.title_id WHERE c.person_id = p.id AND {}) ORDER BY l.at DESC",
        visible(&u)
    )))
    .bind(u.id)
    .fetch_all(&st.db)
    .await?;
    Ok(Json(json!({
        "titles": cards(&st.db, &u, &titles).await?, "episodes": episodes, "people": people.into_iter().map(PersonRow::json).collect::<Vec<_>>(),
    })))
}

#[derive(Deserialize)]
struct Mark {
    value: bool,
}
async fn episode(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>, Body(b): Body<Mark>) -> AppResult<StatusCode> {
    let title: Uuid = sqlx::query_scalar("SELECT title_id FROM episodes WHERE id = $1").bind(id).fetch_one(&st.db).await?;
    access::title(&st.db, &u, title).await?;
    let sql = if b.value {
        "INSERT INTO favorite_episodes (user_id, episode_id) VALUES ($1, $2) ON CONFLICT DO NOTHING"
    } else {
        "DELETE FROM favorite_episodes WHERE user_id = $1 AND episode_id = $2"
    };
    sqlx::query(sql).bind(u.id).bind(id).execute(&st.db).await?;
    Ok(StatusCode::NO_CONTENT)
}
async fn person(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>, Body(b): Body<Mark>) -> AppResult<StatusCode> {
    if !b.value {
        sqlx::query("DELETE FROM favorite_people WHERE user_id = $1 AND person_id = $2").bind(u.id).bind(id).execute(&st.db).await?;
        return Ok(StatusCode::NO_CONTENT);
    }
    // Кто играл только в скрытом, того для человека нет
    let open: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT EXISTS (SELECT 1 FROM credits c JOIN titles t ON t.id = c.title_id WHERE c.person_id = $1 AND {})",
        visible(&u)
    )))
    .bind(id)
    .fetch_one(&st.db)
    .await?;
    if !open {
        return Err(AppError::NotFound);
    }
    sqlx::query("INSERT INTO favorite_people (user_id, person_id) VALUES ($1, $2) ON CONFLICT DO NOTHING")
        .bind(u.id)
        .bind(id)
        .execute(&st.db)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
