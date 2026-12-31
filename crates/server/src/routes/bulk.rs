//! Действия сразу над несколькими тайтлами: отмеченными в каталоге.

use std::collections::HashSet;

use axum::{Json, Router, extract::State, routing::post};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use super::{collections, marks, playlists};
use crate::{
    AppState,
    auth::{User, Viewer},
    error::{AppResult, Body, field},
};

const MANY: usize = 5000;

pub fn routes() -> Router<AppState> {
    Router::new().route("/api/titles/bulk", post(mine))
}

#[derive(Deserialize)]
pub struct Bulk {
    pub ids: Vec<Uuid>,
    pub action: String,
    #[serde(default)]
    pub value: Value,
}
#[derive(Default, Serialize)]
pub struct Done {
    pub done: usize,
    skipped: Vec<Skipped>,
}
#[derive(Serialize)]
struct Skipped {
    id: Uuid,
    reason: String,
}
impl Done {
    pub fn add(&mut self, id: Uuid, result: Result<(), String>) {
        match result {
            Ok(()) => self.done += 1,
            Err(reason) => self.skipped.push(Skipped { id, reason }),
        }
    }
}

/// Отделяет тайтлы, которых для этого человека нет.
pub async fn split(st: &AppState, u: &User, ids: &[Uuid]) -> AppResult<(Vec<Uuid>, Done)> {
    if ids.is_empty() || ids.len() > MANY {
        return Err(field("ids", format!("выберите от одного до {MANY} тайтлов")));
    }
    let open: HashSet<Uuid> =
        sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT t.id FROM titles t WHERE t.id = ANY($1) AND {}", u.sees())))
            .bind(ids)
            .fetch_all(&st.db)
            .await?
            .into_iter()
            .collect();
    let mut seen = HashSet::new();
    let (here, gone): (Vec<Uuid>, Vec<Uuid>) = ids.iter().copied().filter(|i| seen.insert(*i)).partition(|i| open.contains(i));
    Ok((here, Done { done: 0, skipped: gone.into_iter().map(|id| Skipped { id, reason: "не найдено".into() }).collect() }))
}

/// Действия с тем, что человек ведёт сам. `None` — такого действия здесь нет.
pub async fn own(st: &AppState, u: &User, ids: &[Uuid], action: &str, value: &Value) -> AppResult<Option<()>> {
    let target = || value.as_str().and_then(|v| v.parse::<Uuid>().ok()).ok_or_else(|| field("value", "не выбрано, куда добавить"));
    match action {
        "list" | "unlist" => {
            marks::set_list(&st.db, u.id, ids, action == "list").await?;
        }
        "watched" | "unwatched" => playlists::mark(&st.db, u, ids, action == "watched").await?,
        "collection" => collections::add_titles(st, u, target()?, ids).await?,
        "playlist" => playlists::add_titles(st, u, target()?, ids).await?,
        _ => return Ok(None),
    }
    st.hub.shelves(&[u.id]);
    Ok(Some(()))
}

async fn mine(State(st): State<AppState>, Viewer(u): Viewer, Body(b): Body<Bulk>) -> AppResult<Json<Done>> {
    let (here, mut done) = split(&st, &u, &b.ids).await?;
    own(&st, &u, &here, &b.action, &b.value).await?.ok_or_else(|| field("action", "неизвестное действие"))?;
    done.done = here.len();
    Ok(Json(done))
}
