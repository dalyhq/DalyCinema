//! Вкладка «Сериалы»: что человек смотрит сейчас и что вышло целиком и ждёт его.

use std::{
    collections::{HashMap, HashSet},
    time::Duration,
};

use axum::{
    Json, Router,
    extract::{Query, State},
    routing::get,
};
use futures_util::future::join_all;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::catalog::{Card, cards, episodes_by_ids, target};
use crate::{
    AppState,
    auth::Viewer,
    error::AppResult,
    library::{
        recommend::{Person, Scope, World, shelves::choose},
        watching,
    },
    metadata::{Hit, feed::List},
    say::Lang,
    state::ServerSettings,
};

pub fn routes() -> Router<AppState> {
    Router::new().route("/api/watching", get(mine))
}

#[derive(Deserialize)]
struct Section {
    section: Option<String>,
}
async fn mine(State(st): State<AppState>, Viewer(u): Viewer, Query(q): Query<Section>) -> AppResult<Json<Vec<Value>>> {
    let anime = match q.section.as_deref() {
        Some("series") => Some(false),
        Some("anime") => Some(true),
        // Сериалов среди фильмов не бывает
        Some("movies") => return Ok(Json(vec![])),
        _ => None,
    };
    let list = watching::list(&st.db, &u, anime).await?;
    let mut targets = HashMap::new();
    for (s, _) in list.iter().filter(|(_, a)| a.ready > 0) {
        if let Some(t) = target(&st.db, u.id, s.id).await?.filter(|t| t.state != "rewatch") {
            targets.insert(s.id, t);
        }
    }
    let ids: Vec<Uuid> = list.iter().map(|(s, _)| s.id).collect();
    let mut cards: HashMap<Uuid, Card> = cards(&st.db, &u, &ids).await?.into_iter().map(|c| (c.id, c)).collect();
    let stills = episodes_by_ids(&st.db, u.id, targets.values().filter_map(|t| t.episode_id).collect()).await?;
    let items = list.into_iter().filter_map(|(s, a)| {
        let target = targets.remove(&s.id);
        let still = target.as_ref().and_then(|t| stills.get(&t.episode_id?)?.still.clone());
        Some(json!({"title": cards.remove(&s.id)?, "left": a.left, "ready": a.ready, "target": target, "still": still, "absent": a.absent, "next": a.next}))
    });
    Ok(Json(items.collect()))
}

// ─── «Можно смотреть целиком» ───

pub const WHOLE: &str = "series-whole";
/// Стольких лучших проверяем: у большинства последний сезон закончен, и на полку хватает
const ASK: usize = 48;
/// Дольше витрина не ждёт: ответ придёт и без неё, а в следующий раз он уже в памяти
const WAIT: Duration = Duration::from_millis(1500);

/// Сериалы, которые человек не начинал, а последний сезон уже вышел полностью. Лучшие для него — первыми, со словами о сезонах.
/// `skip` — то, что уже стоит на полке выше.
pub async fn whole(
    st: &AppState,
    s: &ServerSettings,
    w: &World,
    p: &Person,
    skip: &HashSet<usize>,
    lang: Lang,
) -> sqlx::Result<Vec<(Hit, Option<String>, Option<u8>)>> {
    let scope = Scope { movies: false, series: true, anime: Some(false) };
    // О новом человеке ещё ничего не известно — вперёд идёт известное всем
    let score = |i: usize| if p.profile.is_empty() { (w.entries[i].hit.votes.max(1) as f32).ln() } else { p.scores[i] };
    let all = (0..w.entries.len()).filter(|i| w.entries[*i].fits(scope) && p.may(*i) && !skip.contains(i));
    let best = choose(w, all.map(|i| (i, score(i))).collect(), ASK);
    let asks = |i: usize| s.tmdb().is_some() && w.entries[i].hit.provider == "tmdb";
    let own: Vec<Uuid> = best.iter().filter(|i| w.entries[**i].own && !asks(**i)).map(|i| w.entries[*i].id).collect();
    let own: HashMap<Uuid, i32> = sqlx::query_as::<_, (Uuid, i32)>(
        "SELECT t.id, max(e.season) FROM titles t JOIN episodes e ON e.title_id = t.id AND e.season > 0
         WHERE t.id = ANY($1) AND t.status IS NOT NULL AND NOT title_going(t.kind, t.status)
         GROUP BY t.id HAVING bool_and(coalesce(e.air_date <= current_date, false))",
    )
    .bind(own)
    .fetch_all(&st.db)
    .await?
    .into_iter()
    .collect();
    let seasons = join_all(best.iter().map(|i| {
        let (i, e, own) = (*i, &w.entries[*i], &own);
        async move {
            if !asks(i) {
                return own.get(&e.id).copied();
            }
            let list = List::Title { anime: false, kind: "series".into(), id: e.hit.id };
            tokio::time::timeout(WAIT, st.feeds.get(st, s, list)).await.ok()?.hits.first()?.whole
        }
    }))
    .await;
    let about = |n: i32| match n {
        1 => lang.say("explore.seasons.one").into(),
        n => lang.fill("explore.seasons.many", &[("n", &n)]),
    };
    Ok(best.into_iter().zip(seasons).filter_map(|(i, n)| Some((p.hit(w, i), Some(about(n?)), p.matches(i)))).collect())
}
