//! Сериалы, которые человек смотрит: что из вышедшего ещё впереди, что из этого есть на сервере и чего ждать.

use chrono::{DateTime, NaiveDate, Utc};
use serde::Serialize;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use super::{
    follow::choice::{self, Ep, Out},
    queue_metadata,
};
use crate::{AppState, auth::User, metadata::TitleMeta, routes::catalog::SKIPPED};

pub const TASK: &str = "watching";
/// Больше на полке не нужно: дальше никто не долистает
const LIMIT: usize = 60;
/// Столько описаний обновляем за один раз
const ROUND: i64 = 100;

/// Сериал ещё выходит. У аниме статус тайтла — от первого сезона, а он давно окончен.
const GOING: &str = "(title_going(t.kind, t.status) OR EXISTS (SELECT 1 FROM anime_seasons a WHERE a.title_id = t.id AND a.going))";

#[derive(Debug, sqlx::FromRow)]
pub struct Show {
    pub id: Uuid,
    pub going: bool,
    pub at: Option<DateTime<Utc>>,
}
#[derive(Clone, Debug, sqlx::FromRow)]
pub struct Row {
    title_id: Uuid,
    season: i32,
    number: i32,
    title: Option<String>,
    air_date: Option<NaiveDate>,
    watched: bool,
    /// Филлер, а человек их пропускает
    skip: bool,
    have: bool,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Place {
    pub season: i32,
    pub episode: i32,
    pub title: Option<String>,
    pub date: Option<NaiveDate>,
}
impl From<&Row> for Place {
    fn from(r: &Row) -> Self {
        Self { season: r.season, episode: r.number, title: r.title.clone(), date: r.air_date }
    }
}

/// Что у сериала впереди.
#[derive(Debug, Default, PartialEq)]
pub struct Ahead {
    /// Вышло и не просмотрено; `ready` из них можно включить
    pub left: usize,
    pub ready: usize,
    /// Первая из тех, которых на сервере нет
    pub absent: Option<Place>,
    /// Ближайшая ещё не вышедшая
    pub next: Option<Place>,
}

/// `eps` — обычные серии одного сериала по порядку номеров.
pub fn ahead(eps: &[Row], going: bool, today: NaiveDate) -> Ahead {
    let dates: Vec<(Ep, Option<NaiveDate>)> = eps.iter().map(|e| ((e.season, e.number), e.air_date)).collect();
    let mut all = Ahead::default();
    let need = eps.iter().zip(choice::out(&dates, going, today)).filter(|(e, _)| !e.watched && !e.skip);
    for (e, out) in need {
        // Файл уже есть — значит, вышла, что бы ни говорила дата
        if e.have || out == Out::Yes {
            all.left += 1;
            all.ready += usize::from(e.have);
            if !e.have && all.absent.is_none() {
                all.absent = Some(e.into());
            }
        } else if e.air_date.is_some_and(|d| all.next.as_ref().is_none_or(|n| n.date > Some(d))) {
            all.next = Some(e.into());
        }
    }
    all
}

/// Сериалы, начатые человеком или отмеченные «Смотрю», последние — первыми. Просмотренное целиком тоже здесь: на сервере бывает не всё,
/// что вышло. Отложенного, брошенного и убранного из «Продолжить» нет.
pub async fn shows(db: &PgPool, u: &User, anime: Option<bool>) -> sqlx::Result<Vec<Show>> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT t.id, {GOING} AS going, greatest(s.at, x.status_at) AS at
         FROM titles t LEFT JOIN user_titles x ON x.user_id = $1 AND x.title_id = t.id
         CROSS JOIN LATERAL (
            SELECT max(w.updated_at) AS at, coalesce(bool_or(w.watched OR w.position_ms > 0), false) AS started
            FROM watch_state w WHERE w.user_id = $1 AND w.title_id = t.id) s
         WHERE t.kind = 'series' AND ($2::bool IS NULL OR t.anime = $2) AND {} AND NOT coalesce(x.hidden, false)
            AND t.id IN (SELECT title_id FROM watch_state WHERE user_id = $1 UNION SELECT title_id FROM user_titles WHERE user_id = $1 AND status = 'watching')
            AND shelf_status(x.status, x.status_at, x.status_by, false, s.started, s.at, false, true) = 'watching'
         ORDER BY at DESC NULLS LAST, t.id",
        u.sees()
    )))
    .bind(u.id)
    .bind(anime)
    .fetch_all(db)
    .await
}

/// Обычные серии этих сериалов: спецвыпуски ни «осталось», ни «ждём» не меняют.
async fn episodes(db: &PgPool, user: Uuid, ids: &[Uuid]) -> sqlx::Result<Vec<Row>> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT e.title_id, e.season, e.number, e.title, e.air_date, coalesce(w.watched, false) AS watched, {SKIPPED} AS skip,
                EXISTS (SELECT 1 FROM file_episodes fe JOIN files f ON f.id = fe.file_id AND f.kind = 'video' AND NOT f.missing WHERE fe.episode_id = e.id) AS have
         FROM episodes e LEFT JOIN watch_state w ON w.user_id = $1 AND w.title_id = e.title_id AND w.episode_id = e.id
         WHERE e.title_id = ANY($2) AND e.season > 0 ORDER BY e.title_id, e.season, e.number"
    )))
    .bind(user)
    .bind(ids)
    .fetch_all(db)
    .await
}

/// То, что и правда впереди: сперва что включить, потом чего нет на сервере, потом чего ждём — по дате.
/// Закончившийся и досмотренный сериал уходит.
pub async fn list(db: &PgPool, u: &User, anime: Option<bool>) -> sqlx::Result<Vec<(Show, Ahead)>> {
    let shows = shows(db, u, anime).await?;
    let rows = episodes(db, u.id, &shows.iter().map(|s| s.id).collect::<Vec<_>>()).await?;
    let today = Utc::now().date_naive();
    let mut all: Vec<(Show, Ahead)> = shows
        .into_iter()
        .map(|s| {
            let from = rows.partition_point(|r| r.title_id < s.id);
            let to = rows.partition_point(|r| r.title_id <= s.id);
            let ahead = ahead(&rows[from..to], s.going, today);
            (s, ahead)
        })
        .filter(|(s, a)| a.left > 0 || a.next.is_some() || s.going)
        .collect();
    // Сортировка устойчивая: внутри — по последнему просмотру
    all.sort_by_key(|(_, a)| order(a));
    all.truncate(LIMIT);
    Ok(all)
}
fn order(a: &Ahead) -> (u8, Option<NaiveDate>) {
    match a {
        _ if a.ready > 0 => (0, None),
        _ if a.left > 0 => (1, None),
        Ahead { next: Some(n), .. } => (2, n.date),
        _ => (3, None),
    }
}

/// Продолжения того, что здесь смотрят. Каталог сезонов без файлов не заводит, а человеку важно знать, что вышел новый.
/// Сезоны до начатого не заводим: он мог видеть их не здесь.
pub async fn add_seasons(db: &PgPool, title: Uuid, m: &TitleMeta) -> sqlx::Result<()> {
    let numbers: Vec<i32> = m.seasons.iter().filter(|s| s.number > 0 && s.episode_count > 0).map(|s| s.number).collect();
    sqlx::query(
        "INSERT INTO seasons (title_id, number) SELECT $1, n FROM unnest($2::int[]) n
         WHERE n > (SELECT max(e.season) FROM watch_state w JOIN episodes e ON e.id = w.episode_id WHERE w.title_id = $1) ON CONFLICT DO NOTHING",
    )
    .bind(title)
    .bind(numbers)
    .execute(db)
    .await?;
    Ok(())
}

/// Даты и новые сезоны приходят из описания, поэтому у того, что смотрят, оно свежее: у выходящего — суточное,
/// у закончившегося — недельное, потому что закрытые сериалы иногда возвращают.
pub async fn round(st: &AppState) -> anyhow::Result<()> {
    let old: Vec<Uuid> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT t.id FROM titles t WHERE t.kind = 'series' AND t.metadata_at < now() - CASE WHEN {GOING} THEN interval '1 day' ELSE interval '7 days' END
            AND (EXISTS (SELECT 1 FROM watch_state w WHERE w.title_id = t.id) OR EXISTS (SELECT 1 FROM user_titles x WHERE x.title_id = t.id AND x.status = 'watching'))
         ORDER BY t.metadata_at LIMIT $1"
    )))
    .bind(ROUND)
    .fetch_all(&st.db)
    .await?;
    for t in old {
        queue_metadata(&st.db, t, json!({})).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: NaiveDate = NaiveDate::from_ymd_opt(2026, 12, 23).expect("date");
    /// Серии одного сезона раз в неделю: первая вышла `from` дней назад.
    fn season(season: i32, count: i32, from: i64, watched: i32, have: i32) -> Vec<Row> {
        let row = |number: i32| Row {
            title_id: Uuid::nil(),
            season,
            number,
            title: None,
            air_date: Some(DAY + chrono::TimeDelta::days(i64::from(number - 1) * 7 - from)),
            watched: number <= watched,
            skip: false,
            have: number <= have,
        };
        (1..=count).map(row).collect()
    }
    fn at(p: &Option<Place>) -> Option<Ep> {
        p.as_ref().map(|p| (p.season, p.episode))
    }

    #[test]
    fn counts_what_is_out() {
        // Вышло пять серий из восьми, три из них есть, две просмотрены
        let a = ahead(&season(1, 8, 28, 2, 3), true, DAY);
        assert_eq!((a.left, a.ready, at(&a.absent), at(&a.next)), (3, 1, Some((1, 4)), Some((1, 6))));
        assert_eq!(a.next.and_then(|n| n.date), Some(DAY + chrono::TimeDelta::days(7)));
    }

    #[test]
    fn waiting_is_not_left() {
        let a = ahead(&season(1, 8, 28, 5, 5), true, DAY);
        assert_eq!((a.left, a.ready, at(&a.next)), (0, 0, Some((1, 6))));
        // Объявлено без дат: ждать есть чего, но когда — неизвестно
        let mut eps = season(1, 4, 400, 4, 4);
        eps.extend(season(2, 4, 0, 0, 0).into_iter().map(|e| Row { air_date: None, ..e }));
        assert_eq!(ahead(&eps, true, DAY), Ahead::default());
    }

    #[test]
    fn new_season_and_skipped_episodes() {
        let mut eps = [season(1, 3, 400, 3, 3), season(2, 2, 60, 0, 0)].concat();
        let a = ahead(&eps, false, DAY);
        assert_eq!((a.left, a.ready, at(&a.absent)), (2, 0, Some((2, 1))));
        eps[3].skip = true;
        assert_eq!(ahead(&eps, false, DAY).left, 1);
        // Файл раньше даты выхода: включить можно
        let early = ahead(&season(1, 1, -5, 0, 1), true, DAY);
        assert_eq!((early.left, early.ready, early.next), (1, 1, None));
    }

    #[test]
    fn what_can_be_watched_goes_first() {
        let place = |d| Some(Place { season: 1, episode: 1, title: None, date: Some(DAY + chrono::TimeDelta::days(d)) });
        let mut all = [
            Ahead::default(),
            Ahead { next: place(9), ..Ahead::default() },
            Ahead { next: place(2), ..Ahead::default() },
            Ahead { left: 2, ..Ahead::default() },
            Ahead { left: 1, ready: 1, ..Ahead::default() },
        ];
        all.sort_by_key(order);
        assert_eq!(
            all.iter().map(|a| (a.left, a.next.is_some())).collect::<Vec<_>>(),
            [(1, false), (2, false), (0, true), (0, true), (0, false)]
        );
        assert_eq!(all[2].next, place(2));
    }
}
