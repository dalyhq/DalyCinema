//! Статистика и история просмотров.

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{delete, get},
};
use chrono::{DateTime, Datelike, Days, Months, NaiveDate, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{
    Page,
    catalog::{cards, episodes_by_ids},
    offset,
};
use crate::{
    AppState,
    auth::Viewer,
    error::{AppResult, bad},
};

pub fn routes() -> Router<AppState> {
    Router::new().route("/api/stats", get(stats)).route("/api/history", get(history)).route("/api/history/{id}", delete(forget))
}

#[derive(Deserialize)]
struct StatsQuery {
    period: Option<String>,
    /// Часовой пояс человека: «вечер» у каждого свой
    tz: Option<String>,
}

const MONTHS: [&str; 12] = ["Янв", "Фев", "Мар", "Апр", "Май", "Июн", "Июл", "Авг", "Сен", "Окт", "Ноя", "Дек"];

/// Часовой пояс, который знает база; не назван — UTC.
pub(super) async fn zone(db: &sqlx::PgPool, tz: Option<String>) -> AppResult<String> {
    let tz = tz.filter(|t| t.len() < 64).unwrap_or_else(|| "UTC".into());
    let known: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_timezone_names WHERE name = $1)").bind(&tz).fetch_one(db).await?;
    if known { Ok(tz) } else { Err(bad("неизвестный часовой пояс")) }
}

async fn stats(State(st): State<AppState>, Viewer(u): Viewer, Query(q): Query<StatsQuery>) -> AppResult<Json<Value>> {
    let tz = zone(&st.db, q.tz).await?;
    let today: NaiveDate = sqlx::query_scalar("SELECT (now() AT TIME ZONE $1)::date").bind(&tz).fetch_one(&st.db).await?;
    let period = q.period.as_deref().unwrap_or("month");
    let first: Option<NaiveDate> = sqlx::query_scalar("SELECT min((started_at AT TIME ZONE $2)::date) FROM watch_log WHERE user_id = $1")
        .bind(u.id)
        .bind(&tz)
        .fetch_one(&st.db)
        .await?;
    let month = |d: NaiveDate| d.with_day(1).unwrap_or(d);
    let (from, daily) = match period {
        "month" => (today - Days::new(29), true),
        "year" => (month(today) - Months::new(11), false),
        "all" => (month(first.unwrap_or(today)), false),
        _ => return Err(bad("period — month, year или all")),
    };
    let where_ = "l.user_id = $1 AND (l.started_at AT TIME ZONE $2)::date >= $3 AND l.watched_ms > 0";
    let (ms, titles, movies, episodes): (i64, i64, i64, i64) = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT coalesce(sum(l.watched_ms), 0)::bigint, count(DISTINCT l.title_id), count(DISTINCT l.title_id) FILTER (WHERE t.kind = 'movie' AND l.completed), count(DISTINCT l.episode_id) FILTER (WHERE l.completed)
         FROM watch_log l JOIN titles t ON t.id = l.title_id WHERE {where_}"
    ))).bind(u.id).bind(&tz).bind(from).fetch_one(&st.db).await?;
    let unit = if daily { "day" } else { "month" };
    let sums: std::collections::HashMap<NaiveDate, i64> = sqlx::query_as::<_, (NaiveDate, i64)>(sqlx::AssertSqlSafe(format!("SELECT date_trunc('{unit}', l.started_at AT TIME ZONE $2)::date, sum(l.watched_ms)::bigint FROM watch_log l WHERE {where_} GROUP BY 1")))
        .bind(u.id).bind(&tz).bind(from).fetch_all(&st.db).await?.into_iter().collect();
    // Пустые дни и месяцы тоже нужны: иначе график врёт о ритме
    let mut timeline = Vec::new();
    let mut d = from;
    while d <= today {
        let label = if daily { d.day().to_string() } else { MONTHS[d.month0() as usize].to_string() };
        timeline.push(json!({"label": label, "date": d, "ms": sums.get(&d).copied().unwrap_or(0)}));
        d = if daily { d + Days::new(1) } else { d + Months::new(1) };
    }
    // Время фильма с тремя жанрами делится между ними поровну
    let genres: Vec<(String, i64)> = sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT g, sum(l.watched_ms / cardinality(t.genres))::bigint FROM watch_log l JOIN titles t ON t.id = l.title_id, unnest(t.genres) g WHERE {where_} GROUP BY g ORDER BY 2 DESC LIMIT 8")))
        .bind(u.id).bind(&tz).bind(from).fetch_all(&st.db).await?;
    let mut hours = vec![vec![0i64; 24]; 7];
    let cells: Vec<(i32, i32, i64)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT extract(isodow FROM l.started_at AT TIME ZONE $2)::int, extract(hour FROM l.started_at AT TIME ZONE $2)::int, sum(l.watched_ms)::bigint FROM watch_log l WHERE {where_} GROUP BY 1, 2"
    ))).bind(u.id).bind(&tz).bind(from).fetch_all(&st.db).await?;
    for (day, hour, ms) in cells {
        hours[(day - 1) as usize][hour as usize] = ms;
    }
    let top: Vec<(Uuid, i64)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT l.title_id, sum(l.watched_ms)::bigint FROM watch_log l WHERE {where_} GROUP BY 1 ORDER BY 2 DESC LIMIT 10"
    )))
    .bind(u.id)
    .bind(&tz)
    .bind(from)
    .fetch_all(&st.db)
    .await?;
    let top: Vec<Value> = cards(&st.db, &u, &top.iter().map(|t| t.0).collect::<Vec<_>>())
        .await?
        .into_iter()
        .map(|c| json!({"ms": top.iter().find(|t| t.0 == c.id).map(|t| t.1), "title": c}))
        .collect();
    let days: Vec<NaiveDate> = sqlx::query_scalar(
        "SELECT (started_at AT TIME ZONE $2)::date AS d FROM watch_log WHERE user_id = $1 GROUP BY d HAVING sum(watched_ms) >= 60000 ORDER BY d DESC",
    )
    .bind(u.id)
    .bind(&tz)
    .fetch_all(&st.db)
    .await?;
    Ok(Json(json!({
        "watchedMs": ms, "movies": movies, "episodes": episodes, "titles": titles, "streakDays": streak(&days, today), "timeline": timeline,
        "genres": genres.into_iter().map(|(name, ms)| json!({"name": name, "ms": ms})).collect::<Vec<_>>(), "hours": hours, "top": top,
    })))
}

/// Дней подряд. Сегодня ещё не смотрели — серия вчерашнего дня не сгорела.
fn streak(days: &[NaiveDate], today: NaiveDate) -> u32 {
    let mut expect = match days.first() {
        Some(d) if *d == today => today,
        Some(d) if *d == today - Days::new(1) => *d,
        _ => return 0,
    };
    let mut n = 0;
    for d in days {
        if *d != expect {
            break;
        }
        n += 1;
        expect = expect - Days::new(1);
    }
    n
}

#[derive(Deserialize)]
struct Cursor {
    cursor: Option<String>,
}
type Log = (Uuid, Uuid, Option<Uuid>, i64, DateTime<Utc>, bool);
async fn history(State(st): State<AppState>, Viewer(u): Viewer, Query(q): Query<Cursor>) -> AppResult<Json<Page<Value>>> {
    let from = offset(q.cursor.as_deref());
    let rows: Vec<Log> = sqlx::query_as("SELECT id, title_id, episode_id, watched_ms, started_at, completed FROM watch_log WHERE user_id = $1 AND watched_ms >= 10000 ORDER BY started_at DESC, id LIMIT 51 OFFSET $2")
        .bind(u.id).bind(from).fetch_all(&st.db).await?;
    let more = rows.len() > 50;
    let mut ids: Vec<Uuid> = rows.iter().map(|r| r.1).collect();
    ids.sort_unstable();
    ids.dedup();
    let titles: std::collections::HashMap<Uuid, _> = cards(&st.db, &u, &ids).await?.into_iter().map(|c| (c.id, c)).collect();
    let eps = episodes_by_ids(&st.db, u.id, rows.iter().filter_map(|r| r.2).collect()).await?;
    let items = rows.into_iter().take(50).filter_map(|(id, title, ep, ms, at, done)| Some(json!({"id": id, "title": titles.get(&title)?, "episode": ep.and_then(|e| eps.get(&e)), "watchedMs": ms, "startedAt": at, "completed": done}))).collect();
    Ok(Json(Page { items, next_cursor: more.then(|| (from + 50).to_string()), total: None }))
}
async fn forget(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    sqlx::query("DELETE FROM watch_log WHERE id = $1 AND user_id = $2").bind(id).bind(u.id).execute(&st.db).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn streak_survives_until_tomorrow() {
        let d = |n: u32| NaiveDate::from_ymd_opt(2026, 7, n).unwrap();
        assert_eq!(streak(&[d(10), d(9), d(8), d(5)], d(10)), 3);
        assert_eq!(streak(&[d(9), d(8)], d(10)), 2);
        assert_eq!(streak(&[d(8)], d(10)), 0);
        assert_eq!(streak(&[], d(10)), 0);
    }
}
