//! «Напомнить, что было»: последние досмотренные серии перед местом, где человек остановился. Дальше этого места ничего не говорим.

use axum::{
    Json, Router,
    extract::{Path, State},
    routing::get,
};
use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::PgPool;
use uuid::Uuid;

use super::catalog::{self, Episode, Target};
use crate::{
    AppState, access,
    auth::Viewer,
    error::{AppError, AppResult},
};

/// Больше за минуту не прочесть
const LAST: usize = 4;

/// Досмотренные человеком `$1` серии `e` до серии `$2`. Пересматривает с начала — вспоминать конец ему рано.
const BEFORE: &str = "FROM episodes at JOIN episodes e ON e.title_id = at.title_id AND (e.season = 0, e.season, e.number) < (at.season = 0, at.season, at.number)
    JOIN watch_state w ON w.user_id = $1 AND w.title_id = e.title_id AND w.episode_id = e.id AND w.watched WHERE at.id = $2";
const TOLD: &str = "coalesce(e.overview ~ '\\S', false)";

pub fn routes() -> Router<AppState> {
    Router::new().route("/api/titles/{id}/recall", get(recall))
}

/// Когда человек смотрел тайтл в последний раз, если до серии `episode` есть что вспомнить.
pub async fn since(db: &PgPool, user: Uuid, title: Uuid, episode: Uuid) -> sqlx::Result<Option<DateTime<Utc>>> {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT max(updated_at) FROM watch_state WHERE user_id = $1 AND title_id = $3 AND EXISTS (SELECT 1 {BEFORE} AND {TOLD})"
    )))
    .bind(user)
    .bind(episode)
    .bind(title)
    .fetch_one(db)
    .await
}

#[derive(Serialize)]
struct Recall {
    target: Target,
    /// Последняя — первой
    episodes: Vec<Episode>,
}

async fn recall(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>) -> AppResult<Json<Recall>> {
    access::title(&st.db, &u, id).await?;
    let mut target = catalog::target(&st.db, u.id, id).await?.filter(|t| t.recall.is_some()).ok_or(AppError::NotFound)?;
    let seen: Vec<(Uuid, bool)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT e.id, {TOLD} {BEFORE} ORDER BY (e.season = 0) DESC, e.season DESC, e.number DESC"
    )))
    .bind(u.id)
    .bind(target.episode_id)
    .fetch_all(&st.db)
    .await?;
    let ids = pick(&seen);
    let mut all = catalog::episodes_by_ids(&st.db, u.id, ids.clone()).await?;
    // Название серии, которой человек ещё не видел, — тоже спойлер
    if target.state != "resume" {
        target.episode_title = None;
    }
    Ok(Json(Recall { target, episodes: ids.iter().filter_map(|id| all.remove(id)).collect() }))
}

/// Последняя досмотренная — всегда, её могут захотеть пересмотреть; остальные — только с описанием.
fn pick(seen: &[(Uuid, bool)]) -> Vec<Uuid> {
    seen.iter().enumerate().filter(|(i, (_, told))| *i == 0 || *told).map(|(_, (id, _))| *id).take(LAST).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn last_one_stays_and_silent_ones_go() {
        let list = |told: &[bool]| told.iter().enumerate().map(|(i, t)| (Uuid::from_u128(i as u128), *t)).collect::<Vec<_>>();
        let at = |told: &[bool]| pick(&list(told)).iter().map(|id| id.as_u128()).collect::<Vec<_>>();
        assert_eq!(at(&[true; 6]), [0, 1, 2, 3]);
        assert_eq!(at(&[false, false, true, false, true]), [0, 2, 4]);
    }
}
