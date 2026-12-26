//! Фильмы: саги по порядку и «Сообщить, когда выйдет».

use std::collections::HashMap;

use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    routing::{get, put},
};
use chrono::{DateTime, NaiveDate, Utc};
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, PgPool};
use uuid::Uuid;

use super::{
    catalog::VISIBLE,
    discover::{LIBRARY, owned},
};
use crate::{
    AppState, access,
    auth::{User, Viewer, merge},
    error::{AppError, AppResult, bad},
    images::url,
    library::premieres,
    metadata::{Hit, feed::List, readable},
    state::ServerSettings,
};

/// Столько саг на полке
const SHOWN: usize = 20;

pub fn routes() -> Router<AppState> {
    Router::new().route("/api/titles/{id}/wait", put(wait).delete(forget)).route("/api/sagas/{id}", get(saga))
}

// ─── Сообщить, когда выйдет ───

async fn wait(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    access::title(&st.db, &u, id).await?;
    let tmdb: Option<i64> =
        sqlx::query_scalar("SELECT tmdb_id FROM titles WHERE id = $1 AND kind = 'movie'").bind(id).fetch_optional(&st.db).await?.flatten();
    let tmdb = tmdb.as_slice();
    if premieres::soon(&st.db, u.id, tmdb).await?.is_empty() {
        return Err(bad("этот фильм уже вышел"));
    }
    sqlx::query("INSERT INTO release_waits (user_id, title_id) VALUES ($1, $2) ON CONFLICT DO NOTHING")
        .bind(u.id)
        .bind(id)
        .execute(&st.db)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
async fn forget(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    access::title(&st.db, &u, id).await?;
    sqlx::query("DELETE FROM release_waits WHERE user_id = $1 AND title_id = $2").bind(u.id).bind(id).execute(&st.db).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Дописывает карточкам фильмов, которых ещё нет в хорошем качестве, когда их ждать.
pub async fn mark(db: &PgPool, u: &User, cards: Vec<&mut Value>) -> sqlx::Result<()> {
    let mut films: Vec<(i64, &mut Value)> = cards
        .into_iter()
        .filter(|c| c["provider"] == "tmdb" && c["kind"] == "movie")
        .filter_map(|c| Some((c["id"].as_i64()?, c)))
        .collect();
    let soon = premieres::soon(db, u.id, &films.iter().map(|f| f.0).collect::<Vec<_>>()).await?;
    for (id, card) in &mut films {
        card["premiere"] = json!(soon.get(id));
    }
    Ok(())
}

/// Для страницы тайтла: когда ждать и из какой он саги.
pub async fn of_title(db: &PgPool, u: &User, tmdb: Option<i64>, saga: Option<Uuid>) -> sqlx::Result<Value> {
    let soon = premieres::soon(db, u.id, tmdb.as_slice()).await?.into_values().next();
    let name: Option<String> = sqlx::query_scalar(
        "SELECT name FROM franchises WHERE id = $1 AND (key LIKE 'tmdb:%' OR (SELECT count(*) FROM titles WHERE franchise_id = $1) > 1)",
    )
    .bind(saga)
    .fetch_optional(db)
    .await?;
    Ok(json!({"premiere": soon, "saga": name.map(|n| json!({"id": saga, "name": plain(&n)}))}))
}

// ─── Саги ───

struct Part {
    hit: Hit,
    card: Value,
    date: Option<NaiveDate>,
    out: bool,
    here: bool,
    watched: bool,
    position_ms: i64,
    duration_ms: i64,
    /// Когда человек смотрел её в последний раз
    at: Option<DateTime<Utc>>,
}
struct Saga {
    id: Uuid,
    name: String,
    parts: Vec<Part>,
}
impl Part {
    fn json(&self) -> Value {
        let progress = if self.watched || self.duration_ms <= 0 { 0.0 } else { self.position_ms as f64 / self.duration_ms as f64 };
        json!({"item": self.card, "date": self.date, "out": self.out, "watched": self.watched, "progress": progress})
    }
}
impl Saga {
    fn at(&self) -> Option<DateTime<Utc>> {
        self.parts.iter().filter_map(|p| p.at).max()
    }
    fn json(&self) -> Value {
        let next = next(&self.parts.iter().map(|p| (p.out, p.watched, p.at.filter(|_| p.position_ms > 0))).collect::<Vec<_>>());
        let next = next.map(|i| &self.parts[i]);
        let art = |of: fn(&Hit) -> &Option<String>| {
            let all = next.into_iter().chain(&self.parts);
            all.filter_map(|p| of(&p.hit).clone()).next()
        };
        json!({
            "id": self.id, "name": self.name, "posterUrl": art(|h| &h.poster_url), "backdropUrl": art(|h| &h.backdrop_url),
            "total": self.parts.iter().filter(|p| p.out).count(), "watched": self.parts.iter().filter(|p| p.out && p.watched).count(), "next": next.map(Part::json),
        })
    }
}

/// Какая часть следующая: начатая, иначе первая после самой поздней из просмотренных, иначе первая из пропущенных.
/// Часть — вышла ли, просмотрена ли и когда её начали.
fn next<T: Ord + Copy>(parts: &[(bool, bool, Option<T>)]) -> Option<usize> {
    let open = |i: &usize| parts[*i].0 && !parts[*i].1;
    let started = (0..parts.len()).filter(open).filter_map(|i| Some((parts[i].2?, i))).max().map(|x| x.1);
    let after = parts.iter().rposition(|p| p.1).map_or(0, |i| i + 1);
    started.or_else(|| (after..parts.len()).find(open)).or_else(|| (0..after).find(open))
}

/// «Северный ветер (Коллекция)» → «Северный ветер»: что это сага, видно и так.
fn plain(name: &str) -> &str {
    let low = name.to_lowercase();
    for tail in ["(коллекция)", "(колекція)", "(collection)", "коллекция", "колекція", "collection"] {
        // Длина в байтах у строчных русских букв та же
        if low.len() == name.len() && low.ends_with(tail) && low.len() > tail.len() {
            return name[..name.len() - tail.len()].trim_end_matches([' ', '-', '–', '—', ':', '.']);
        }
    }
    name
}

#[derive(sqlx::FromRow)]
struct Row {
    franchise_id: Uuid,
    id: Uuid,
    kind: String,
    anime: bool,
    title: String,
    original_title: Option<String>,
    year: Option<i32>,
    overview: Option<String>,
    rating: Option<f32>,
    genres: Vec<String>,
    tmdb_id: Option<i64>,
    poster_id: Option<Uuid>,
    backdrop_id: Option<Uuid>,
    date: Option<NaiveDate>,
}
impl Row {
    fn hit(self) -> Hit {
        Hit {
            provider: LIBRARY.into(),
            ids: [(LIBRARY.to_string(), self.id.to_string())].into(),
            kind: self.kind,
            title: self.title,
            original_title: self.original_title,
            year: self.year,
            overview: self.overview,
            poster_url: url(self.poster_id),
            backdrop_url: url(self.backdrop_id),
            rating: self.rating,
            genres: self.genres,
            anime: self.anime,
            date: self.date,
            ..Hit::default()
        }
    }
}

/// Все части, и те, которых на сервере нет: их знает TMDB. Без него остаётся то, что заведено.
async fn load(st: &AppState, s: &ServerSettings, u: &User, which: Vec<(Uuid, Option<String>, String)>) -> AppResult<Vec<Saga>> {
    let ids: Vec<Uuid> = which.iter().map(|w| w.0).collect();
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT franchise_id, id, kind, anime, title, original_title, year, overview, rating, genres, tmdb_id, poster_id, backdrop_id,
            coalesce(release_date, make_date(year, 12, 31)) AS date FROM titles WHERE franchise_id = ANY($1) AND coalesce(year, 1) > 0
         ORDER BY franchise_order NULLS LAST, 14 NULLS LAST, title",
    )
    .bind(&ids)
    .fetch_all(&st.db)
    .await?;
    let known = futures_util::future::join_all(which.iter().map(|(_, key, _)| async move {
        let number = key.as_deref()?.strip_prefix("tmdb:")?;
        s.tmdb()?;
        Some(st.feeds.get(st, s, List::Tmdb { path: format!("/collection/{number}"), kind: "movie", query: vec![] }).await)
    }))
    .await;
    let mut own: HashMap<Uuid, Vec<Row>> = HashMap::new();
    for r in rows {
        own.entry(r.franchise_id).or_default().push(r);
    }
    let mut all: Vec<(Uuid, String, Vec<Hit>)> = Vec::new();
    for ((id, _, name), page) in which.into_iter().zip(known) {
        let mut hits: Vec<Hit> = page.iter().flat_map(|p| p.hits.iter().filter(|h| readable(&h.title)).cloned()).collect();
        let listed = !hits.is_empty();
        let more = own.remove(&id).unwrap_or_default().into_iter();
        let more: Vec<Hit> = more.filter(|r| !hits.iter().any(|h| r.kind == h.kind && r.tmdb_id == Some(h.id))).map(Row::hit).collect();
        hits.extend(more);
        if listed {
            hits.sort_by_key(|h| h.date.unwrap_or(NaiveDate::MAX));
        }
        all.push((id, name, hits));
    }
    let owned = owned(&st.db, u, &all.iter().flat_map(|a| &a.2).collect::<Vec<_>>()).await?;
    let titles: Vec<Uuid> = all.iter().flat_map(|a| &a.2).filter_map(|h| Some(owned.find(h)?.id)).collect();
    let seen: Vec<(Uuid, bool, i64, i64, DateTime<Utc>)> = sqlx::query_as(
        "SELECT title_id, watched, position_ms, duration_ms, updated_at FROM watch_state WHERE user_id = $1 AND title_id = ANY($2) AND episode_id IS NULL",
    )
    .bind(u.id)
    .bind(&titles)
    .fetch_all(&st.db)
    .await?;
    let seen: HashMap<Uuid, _> = seen.into_iter().map(|w| (w.0, w)).collect();
    let today = Utc::now().date_naive();
    let part = |hit: Hit| {
        let have = owned.find(&hit);
        let here = have.is_some_and(|k| k.visible);
        let state = have.and_then(|k| seen.get(&k.id));
        Part {
            card: owned.card(&hit, None),
            date: hit.date,
            out: here || hit.date.is_some_and(|d| d <= today),
            here,
            watched: state.is_some_and(|w| w.1),
            position_ms: state.map_or(0, |w| w.2),
            duration_ms: state.map_or(0, |w| w.3),
            at: state.map(|w| w.4),
            hit,
        }
    };
    let mut sagas: Vec<Saga> = all
        .into_iter()
        .map(|(id, name, hits)| Saga {
            id,
            name: plain(&name).to_string(),
            parts: hits.into_iter().filter(|h| owned.shows(u, h)).map(part).collect(),
        })
        .collect();
    mark(&st.db, u, sagas.iter_mut().flat_map(|s| &mut s.parts).map(|p| &mut p.card).collect()).await?;
    Ok(sagas)
}

/// Полка раздела «Фильмы»: сверху начатые, за ними те, что лежат на сервере хотя бы двумя частями. Просмотренные до конца не нужны.
pub async fn shelf(st: &AppState, s: &ServerSettings, u: &User, wanted: impl Fn(&Hit) -> bool) -> AppResult<Vec<Value>> {
    let which: Vec<(Uuid, Option<String>, String)> = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT f.id, f.key, f.name FROM franchises f JOIN titles t ON t.franchise_id = f.id AND t.kind = 'movie' AND NOT t.anime AND {}
         LEFT JOIN watch_state w ON w.title_id = t.id AND w.user_id = $1 AND w.episode_id IS NULL AND (w.watched OR w.position_ms > 0)
         GROUP BY f.id HAVING count(w.title_id) > 0 OR count(*) FILTER (WHERE {VISIBLE}) > 1
         ORDER BY max(w.updated_at) DESC NULLS LAST, count(*) DESC, f.name LIMIT 60",
        u.sees()
    )))
    .bind(u.id)
    .fetch_all(&st.db)
    .await?;
    let mut sagas = load(st, s, u, which).await?;
    let left = |s: &Saga| s.parts.iter().any(|p| p.out && !p.watched) && s.parts.iter().filter(|p| p.out).count() > 1;
    sagas.retain(|s| left(s) && s.parts.iter().all(|p| wanted(&p.hit)));
    sagas.sort_by_key(|s| std::cmp::Reverse((s.at(), s.parts.iter().filter(|p| p.here).count())));
    Ok(sagas.iter().take(SHOWN).map(Saga::json).collect())
}

async fn saga(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>) -> AppResult<Json<Value>> {
    let which: Vec<(Uuid, Option<String>, String)> = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT f.id, f.key, f.name FROM franchises f WHERE f.id = $1 AND EXISTS (SELECT 1 FROM titles t WHERE t.franchise_id = f.id AND {})",
        u.sees()
    )))
    .bind(id)
    .fetch_all(&st.db)
    .await?;
    let s = load(&st, &st.settings().await?, &u, which).await?.pop().ok_or(AppError::NotFound)?;
    let mut out = s.json();
    merge(&mut out, json!({"parts": s.parts.iter().map(Part::json).collect::<Vec<_>>()}));
    Ok(Json(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn next_part() {
        let (seen, new, later) = ((true, true, None), (true, false, None), (false, false, None::<i32>));
        assert_eq!(next(&[seen, seen, new, new]), Some(2));
        // Третью смотрели, а первые, видимо, раньше и не здесь
        assert_eq!(next(&[new, new, seen, new]), Some(3));
        assert_eq!(next(&[new, seen, seen, later]), Some(0));
        assert_eq!(next(&[seen, (true, false, Some(5)), new, (true, false, Some(9))]), Some(3));
        assert_eq!(next(&[seen, seen, later]), None);
    }

    #[test]
    fn saga_goes_by_its_own_name() {
        assert_eq!(plain("Северный ветер (Коллекция)"), "Северный ветер");
        assert_eq!(plain("North Wind Collection"), "North Wind");
        assert_eq!(plain("Северный ветер — коллекция"), "Северный ветер");
        assert_eq!(plain("Коллекция"), "Коллекция");
    }
}
