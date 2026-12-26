//! Когда фильм выйдет в хорошем качестве: дни цифрового и дискового выпуска у TMDB и то, что уже видели в раздачах.
//!
//! Отсюда полки «Уже в хорошем качестве» и «Пока только в кино» и весть тем, кто просил сказать. Ради этого ничего не
//! ищется и не скачивается: раздачи смотрим только те, что нашлись при обычном поиске.

use std::collections::HashMap;

use chrono::{NaiveDate, TimeDelta, Utc};
use serde::Serialize;
use sqlx::{AssertSqlSafe, PgPool, types::Json};
use uuid::Uuid;

use crate::{
    AppState,
    metadata::{Hit, Premiere, tmdb::Tmdb},
    notices::{self, Data, Event, Kind},
};

/// Дело в расписании
pub const TASK: &str = "premieres";
/// Новинка — столько дней после выхода
const FRESH: i64 = 120;
/// За раз: дни выхода спрашиваются по одному фильму
const CHECKS: i64 = 100;
/// Поставщик не отвечает: дальше спрашивать незачем
const PATIENCE: usize = 5;
const SHELF: i64 = 60;

/// Уже вышел в хорошем качестве. Через полгода после премьеры — наверняка, даже если дня никто не назвал.
const OUT: &str = "(p.found_at IS NOT NULL OR coalesce(p.home <= current_date, false) OR p.cinema < current_date - 180)";
/// Запись не с экрана уже лежит на сервере.
const HERE: &str = "EXISTS (SELECT 1 FROM files f WHERE f.title_id = t.id AND f.kind = 'video' AND f.state = 'matched' AND NOT f.missing AND coalesce(f.guess->>'source', '') <> 'CAM')";

/// Фильм, который ещё не вышел в хорошем качестве.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Soon {
    /// Уже идёт в кино
    pub showing: bool,
    pub cinema: NaiveDate,
    pub home: Option<NaiveDate>,
    /// Человек просил сказать, когда выйдет
    pub waiting: bool,
}

/// Кто из этих фильмов ещё не вышел: номер TMDB → когда ждать.
pub async fn soon(db: &PgPool, user: Uuid, tmdb: &[i64]) -> sqlx::Result<HashMap<i64, Soon>> {
    let rows: Vec<(i64, NaiveDate, Option<NaiveDate>, bool)> = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT p.tmdb_id, p.cinema, p.home, EXISTS (SELECT 1 FROM release_waits w WHERE w.title_id = t.id AND w.user_id = $1)
         FROM premieres p LEFT JOIN titles t ON t.kind = 'movie' AND t.tmdb_id = p.tmdb_id
         WHERE p.tmdb_id = ANY($2) AND p.checked_at IS NOT NULL AND NOT {OUT} AND NOT {HERE}"
    )))
    .bind(user)
    .bind(tmdb)
    .fetch_all(db)
    .await?;
    let today = Utc::now().date_naive();
    Ok(rows.into_iter().map(|(id, cinema, home, waiting)| (id, Soon { showing: cinema <= today, cinema, home, waiting })).collect())
}

/// Полка новинок: `out` — уже вышедшие, иначе — те, что пока только в кино. `None` — полка не отсюда.
pub async fn shelf(db: &PgPool, id: &str, age: Option<i32>) -> Option<sqlx::Result<Vec<Hit>>> {
    let which = match id {
        "movies-out" => format!("{OUT} AND (p.home > current_date - {FRESH} OR p.found_at > now() - interval '{FRESH} days')"),
        "movies-cinema" => format!("NOT {OUT} AND p.cinema <= current_date"),
        _ => return None,
    };
    let rows: sqlx::Result<Vec<Json<Hit>>> = sqlx::query_scalar(AssertSqlSafe(format!(
        "SELECT p.hit FROM premieres p WHERE p.hit IS NOT NULL AND p.checked_at IS NOT NULL AND ($1::int IS NULL OR age_years(p.age_rating) <= $1) AND {which}
         ORDER BY p.popularity DESC, p.tmdb_id LIMIT {SHELF}"
    )))
    .bind(age)
    .fetch_all(db)
    .await;
    // Возраст уже проверен здесь
    Some(rows.map(|r| r.into_iter().map(|h| Hit { certified: age.is_some(), ..h.0 }).collect()))
}

/// Дни выхода пришли вместе с описанием тайтла.
pub async fn learn(db: &PgPool, title: Uuid, p: &Premiere) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO premieres (tmdb_id, cinema, home, age_rating, checked_at)
         SELECT tmdb_id, $2, $3, age_rating, now() FROM titles WHERE id = $1 AND kind = 'movie' AND tmdb_id IS NOT NULL
         ON CONFLICT (tmdb_id) DO UPDATE SET cinema = excluded.cinema, home = excluded.home, checked_at = now()",
    )
    .bind(title)
    .bind(p.cinema)
    .bind(p.home)
    .execute(db)
    .await?;
    Ok(())
}

/// Так подписаны записи не с экрана. «HDRip» и «DVDScr» новинок слишком часто оказываются той же съёмкой из зала.
pub fn good(rip: Option<&str>) -> bool {
    matches!(rip, Some("Remux" | "BDRip" | "BluRay" | "WEB-DL" | "WEB-DLRip" | "WEBRip"))
}
/// При обычном поиске нашлась запись не с экрана: фильм вышел, что бы ни говорил поставщик.
pub async fn found(st: &AppState, tmdb: i64) {
    let done = async {
        let news = sqlx::query(AssertSqlSafe(format!(
            "UPDATE premieres p SET found_at = now() WHERE tmdb_id = $1 AND cinema <= current_date AND NOT {OUT}"
        )))
        .bind(tmdb)
        .execute(&st.db)
        .await?;
        if news.rows_affected() > 0 { settle(st).await } else { Ok(()) }
    };
    if let Err(e) = done.await {
        tracing::error!(error = %e, tmdb, "cannot note a release");
    }
}

/// Говорит тем, кто ждал. Каждому — один раз: дождавшийся больше не ждёт.
pub async fn settle(st: &AppState) -> sqlx::Result<()> {
    let mut done: Vec<(Uuid, bool, bool, Uuid)> = sqlx::query_as(AssertSqlSafe(format!(
        "DELETE FROM release_waits w USING titles t LEFT JOIN premieres p ON p.tmdb_id = t.tmdb_id
         WHERE t.id = w.title_id AND (coalesce({OUT}, false) OR {HERE})
         RETURNING t.id, {HERE}, p.found_at IS NULL AND coalesce(p.home > current_date, true), w.user_id"
    )))
    .fetch_all(&st.db)
    .await?;
    done.sort_unstable();
    for same in done.chunk_by(|a, b| a.0 == b.0) {
        let (title, here, overdue, _) = same[0];
        let to: Vec<Uuid> = same.iter().map(|r| r.3).collect();
        let kind = if here { Kind::Available } else { Kind::Released };
        notices::tell(st, &to, Event { kind, title: Some(title), data: Data { overdue: overdue && !here, ..Data::default() } }).await;
    }
    Ok(())
}

// ─── По расписанию ───

pub async fn run(st: &AppState) -> anyhow::Result<()> {
    let s = st.settings().await?;
    let asked = match s.tmdb() {
        Some(key) => ask(st, &Tmdb::new(st, key, &s.metadata_lang)).await,
        None => Ok(()),
    };
    // День выхода мог просто наступить: сказать об этом можно и без поставщика
    settle(st).await?;
    sqlx::query(
        "DELETE FROM premieres p WHERE cinema < now() - interval '400 days' AND NOT EXISTS (SELECT 1 FROM titles t WHERE t.kind = 'movie' AND t.tmdb_id = p.tmdb_id)",
    )
    .execute(&st.db)
    .await?;
    asked
}

async fn ask(st: &AppState, tmdb: &Tmdb<'_>) -> anyhow::Result<()> {
    let day = |n: i64| (Utc::now().date_naive() + TimeDelta::days(n)).to_string();
    let cinema = |from, to| {
        vec![("with_release_type", "2|3".to_string()), ("primary_release_date.gte", day(from)), ("primary_release_date.lte", day(to))]
    };
    // Переиздания старого новинками не считаются
    let home = vec![
        ("with_release_type", "4|5".to_string()),
        ("release_date.gte", day(-FRESH)),
        ("release_date.lte", day(0)),
        ("primary_release_date.gte", day(-400)),
    ];
    for (mut query, pages) in [(home, 3), (cinema(-FRESH, 0), 3), (cinema(1, 180), 1)] {
        query.extend([("include_adult", "false".into()), ("sort_by", "popularity.desc".into())]);
        for page in 1..=pages {
            let mut query = query.clone();
            query.push(("page", page.to_string()));
            let (hits, all, _) = tmdb.list("/discover/movie", "movie", &query).await?;
            keep(&st.db, &hits).await?;
            if page >= all {
                break;
            }
        }
    }
    // Вышедшее больше не меняется, а о забытом спрашивать незачем: только ожидаемое и то, что сейчас в списках
    let due: Vec<(i64, NaiveDate)> = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT p.tmdb_id, p.cinema FROM premieres p
         CROSS JOIN LATERAL (SELECT EXISTS (SELECT 1 FROM release_waits w JOIN titles t ON t.id = w.title_id WHERE t.kind = 'movie' AND t.tmdb_id = p.tmdb_id) AS waited) w
         WHERE (p.checked_at IS NULL OR p.checked_at < now() - interval '20 hours' AND NOT {OUT}) AND (w.waited OR p.listed_at > now() - interval '2 days')
         ORDER BY w.waited DESC, p.checked_at NULLS FIRST, p.popularity DESC LIMIT {CHECKS}"
    )))
    .fetch_all(&st.db)
    .await?;
    let mut failed = 0;
    for (id, released) in due {
        match tmdb.premiere(id, Some(released)).await {
            Ok((p, age)) => {
                failed = 0;
                sqlx::query("UPDATE premieres SET cinema = coalesce($2, cinema), home = $3, age_rating = coalesce($4, age_rating), checked_at = now() WHERE tmdb_id = $1")
                    .bind(id)
                    .bind(p.map(|p| p.cinema))
                    .bind(p.and_then(|p| p.home))
                    .bind(age)
                    .execute(&st.db)
                    .await?;
            }
            // Фильм у поставщика удалили
            Err(e) if e.to_string().contains("answered 404") => {
                sqlx::query("DELETE FROM premieres WHERE tmdb_id = $1").bind(id).execute(&st.db).await?;
            }
            Err(e) => {
                failed += 1;
                if failed >= PATIENCE {
                    return Err(e);
                }
            }
        }
    }
    Ok(())
}

async fn keep(db: &PgPool, hits: &[Hit]) -> sqlx::Result<()> {
    for h in hits.iter().filter(|h| h.poster_url.is_some()) {
        let Some(date) = h.date else { continue };
        sqlx::query(
            "INSERT INTO premieres (tmdb_id, cinema, hit, popularity, listed_at) VALUES ($1, $2, $3, $4, now())
             ON CONFLICT (tmdb_id) DO UPDATE SET hit = excluded.hit, popularity = excluded.popularity, listed_at = now()",
        )
        .bind(h.id)
        .bind(date)
        .bind(Json(h))
        .bind(h.popularity)
        .execute(db)
        .await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::good;

    #[test]
    fn screen_recordings_do_not_count() {
        assert!(good(Some("WEB-DL")) && good(Some("BDRip")));
        assert!(!good(Some("CAM")) && !good(Some("HDRip")) && !good(Some("DVD")) && !good(None));
    }
}
