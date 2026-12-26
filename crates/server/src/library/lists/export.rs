//! Вывезти своё: файл пишется кусками прямо в ответ, сколько бы тайтлов в нём ни было.

use bytes::Bytes;
use chrono::{DateTime, Utc};
use futures_util::{Stream, stream};
use serde::Deserialize;
use sqlx::types::Json;
use uuid::Uuid;

use super::{
    Ids, Mark, Seen, mal,
    own::{self, Item, Said},
    table::line,
};
use crate::{
    AppState,
    auth::User,
    library::anime::places,
    routes::catalog::{SEEN, my_status},
};

const STEP: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    /// Свой, без потерь
    Json,
    Mal,
    Letterboxd,
    Imdb,
}
pub const FORMATS: [Format; 4] = [Format::Json, Format::Mal, Format::Letterboxd, Format::Imdb];
impl Format {
    pub fn key(self) -> &'static str {
        ["json", "mal", "letterboxd", "imdb"][self as usize]
    }
    /// Имя файла и его вид.
    pub fn file(self, now: DateTime<Utc>) -> (String, &'static str) {
        let (name, ext, mime) = match self {
            Self::Json => ("dalycinema", "json", "application/json"),
            Self::Mal => ("myanimelist", "xml", "application/xml"),
            Self::Letterboxd => ("letterboxd", "csv", "text/csv; charset=utf-8"),
            Self::Imdb => ("imdb", "csv", "text/csv; charset=utf-8"),
        };
        (format!("{name}-{}.{ext}", now.format("%Y-%m-%d")), mime)
    }
    /// Что в этот файл попадает. Letterboxd и IMDb принимают просмотренное и оценённое, а «в планах» сочли бы просмотренным.
    fn takes(self) -> &'static str {
        match self {
            Self::Json => "true",
            Self::Mal => "anime AND mal AND (shelf IS NOT NULL OR score IS NOT NULL)",
            Self::Letterboxd => "kind = 'movie' AND (shelf = 'completed' OR score IS NOT NULL)",
            Self::Imdb => "imdb_id IS NOT NULL AND (shelf = 'completed' OR score IS NOT NULL)",
        }
    }
}

/// Всё, о чём человек что-то сказал или что начал. Закрытого для него здесь нет, как и во всём остальном каталоге.
fn mine(u: &User) -> String {
    format!(
        "SELECT t.id, t.kind, t.anime, t.imdb_id, t.sort_key, {} AS shelf, exact(coalesce(ut.liked, 0::smallint), ut.score) AS score,
            EXISTS (SELECT 1 FROM anime_seasons a WHERE a.title_id = t.id AND a.mal_id IS NOT NULL) AS mal
         FROM titles t {SEEN}
         WHERE t.id IN (SELECT title_id FROM user_titles WHERE user_id = $1 AND (in_list OR status IS NOT NULL OR score IS NOT NULL OR liked <> 0)
            UNION SELECT title_id FROM watch_state WHERE user_id = $1) AND {}",
        my_status(true),
        u.sees()
    )
}
/// Сколько тайтлов попадёт в каждый файл.
pub async fn counts(st: &AppState, u: &User) -> sqlx::Result<Vec<i64>> {
    let each: Vec<String> = FORMATS.iter().map(|f| format!("count(*) FILTER (WHERE {})", f.takes())).collect();
    let sql = format!("SELECT array[{}] FROM ({}) x", each.join(", "), mine(u));
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql)).bind(u.id).fetch_one(&st.db).await
}
pub async fn titles(st: &AppState, u: &User, format: Format) -> sqlx::Result<Vec<Uuid>> {
    let sql = format!("SELECT id FROM ({}) x WHERE {} ORDER BY sort_key, id", mine(u), format.takes());
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql)).bind(u.id).fetch_all(&st.db).await
}

/// Файл по частям. Оборвалось на середине — оборвётся и загрузка: неполный файл не выдаёт себя за целый.
pub fn write(st: AppState, user: Uuid, format: Format, ids: Vec<Uuid>) -> impl Stream<Item = sqlx::Result<Bytes>> {
    let head = match format {
        Format::Json => own::head(Utc::now()),
        Format::Mal => mal::HEAD.into(),
        Format::Letterboxd => line(&["tmdbID", "imdbID", "Title", "Year", "Rating10", "WatchedDate"]),
        Format::Imdb => line(&IMDB),
    };
    // (какая часть следующая, писали ли уже хоть один тайтл)
    stream::try_unfold((0, false), move |(n, begun)| {
        let (st, head) = (st.clone(), if n == 0 { head.clone() } else { String::new() });
        let part: Vec<Uuid> = ids.iter().skip(n * STEP).take(STEP).copied().collect();
        async move {
            if part.is_empty() {
                let tail = match format {
                    _ if n == usize::MAX / STEP => return Ok(None),
                    Format::Json => own::TAIL,
                    Format::Mal => mal::TAIL,
                    _ => "",
                };
                return Ok(Some((Bytes::from(head + tail), (usize::MAX / STEP, true))));
            }
            let rows = load(&st, user, &part).await?;
            let text = match format {
                Format::Json => {
                    let items: Vec<String> = rows.into_iter().map(|r| serde_json::to_string(&item(r)).unwrap_or_default()).collect();
                    let gap = if begun && !items.is_empty() { ",\n" } else { "" };
                    return Ok(Some((Bytes::from(head + gap + &items.join(",\n")), (n + 1, begun || !items.is_empty()))));
                }
                Format::Mal => anime(&st, user, &rows).await?,
                Format::Letterboxd => rows.iter().map(letterboxd).collect(),
                Format::Imdb => rows.iter().map(imdb).collect(),
            };
            Ok(Some((Bytes::from(head + &text), (n + 1, true))))
        }
    })
}

#[derive(sqlx::FromRow)]
struct Row {
    id: Uuid,
    kind: String,
    anime: bool,
    title: String,
    original_title: Option<String>,
    native_title: Option<String>,
    year: Option<i32>,
    runtime_ms: Option<i64>,
    tmdb_id: Option<i64>,
    imdb_id: Option<String>,
    anilist_id: Option<i64>,
    tvmaze_id: Option<i64>,
    mal_id: Option<i64>,
    shelf: Option<String>,
    in_list: bool,
    listed_at: Option<DateTime<Utc>>,
    status: Option<String>,
    status_at: Option<DateTime<Utc>>,
    status_by: Option<String>,
    score: Option<i16>,
    score_at: Option<DateTime<Utc>>,
    score_by: Option<String>,
    /// Оценка, если «нравится» её не отменило
    told: Option<i16>,
    liked: i16,
    liked_at: Option<DateTime<Utc>>,
    hidden: bool,
    history: Json<Vec<Seen>>,
}
impl Row {
    fn shelf(&self) -> Option<Mark> {
        mark(self.shelf.as_deref())
    }
    /// Когда досмотрели.
    fn seen_at(&self) -> Option<DateTime<Utc>> {
        self.history.iter().filter(|s| s.watched).map(|s| s.at).max()
    }
}
fn mark(s: Option<&str>) -> Option<Mark> {
    [Mark::Watching, Mark::Planned, Mark::Completed, Mark::Paused, Mark::Dropped].into_iter().find(|m| Some(m.key()) == s)
}

async fn load(st: &AppState, user: Uuid, ids: &[Uuid]) -> sqlx::Result<Vec<Row>> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT t.id, t.kind, t.anime, t.title, t.original_title, t.native_title, t.year, t.runtime_ms, t.tmdb_id, t.imdb_id, t.anilist_id, t.tvmaze_id,
            (SELECT a.mal_id FROM anime_seasons a WHERE a.title_id = t.id ORDER BY a.ord LIMIT 1) AS mal_id, {} AS shelf,
            coalesce(ut.in_list, false) AS in_list, ut.listed_at, ut.status, ut.status_at, ut.status_by, ut.score, ut.score_at, ut.score_by,
            exact(coalesce(ut.liked, 0::smallint), ut.score) AS told, coalesce(ut.liked, 0::smallint) AS liked, ut.liked_at, coalesce(ut.hidden, false) AS hidden,
            (SELECT coalesce(jsonb_agg(jsonb_build_object('season', p.season, 'episode', p.number, 'watched', w.watched, 'positionMs', w.position_ms,
                'durationMs', w.duration_ms, 'plays', w.plays, 'at', w.updated_at) ORDER BY p.season, p.number), '[]')
             FROM watch_state w LEFT JOIN episodes p ON p.id = w.episode_id WHERE w.user_id = $1 AND w.title_id = t.id) AS history
         FROM unnest($2::uuid[]) WITH ORDINALITY o(id, n) JOIN titles t ON t.id = o.id {SEEN} ORDER BY o.n",
        my_status(true)
    )))
    .bind(user)
    .bind(ids)
    .fetch_all(&st.db)
    .await
}

// ─── Строка каждого файла ───

fn item(r: Row) -> Item {
    let by = |who: &Option<String>| who.as_deref() == Some("hand");
    Item {
        status: r.shelf(),
        ids: Ids { tmdb: r.tmdb_id, imdb: r.imdb_id, anilist: r.anilist_id, mal: r.mal_id, tvmaze: r.tvmaze_id },
        listed_at: r.listed_at.filter(|_| r.in_list),
        own_status: r.status_by.is_some().then(|| Said { value: mark(r.status.as_deref()), at: r.status_at, by_hand: by(&r.status_by) }),
        score: r.score.map(|value| Said { value, at: r.score_at, by_hand: by(&r.score_by) }),
        liked: (r.liked != 0).then_some(Said { value: r.liked, at: r.liked_at, by_hand: true }),
        kind: r.kind,
        anime: r.anime,
        title: r.title,
        original_title: r.original_title,
        native_title: r.native_title,
        year: r.year,
        in_list: r.in_list,
        hidden: r.hidden,
        history: r.history.0,
    }
}

fn day(at: Option<DateTime<Utc>>) -> String {
    at.map(|d| d.format("%Y-%m-%d").to_string()).unwrap_or_default()
}
fn text(v: Option<impl ToString>) -> String {
    v.map(|v| v.to_string()).unwrap_or_default()
}

/// Столбцы, которые понимает импорт Letterboxd: letterboxd.com/about/importing-data.
fn letterboxd(r: &Row) -> String {
    let title = r.original_title.as_ref().unwrap_or(&r.title);
    line(&[&text(r.tmdb_id), &text(r.imdb_id.as_ref()), title, &text(r.year), &text(r.told), &day(r.seen_at())])
}

/// Столбцы выгрузки оценок IMDb. Чего мы не знаем точно — чужую оценку, число голосов, — остаётся пустым.
const IMDB: [&str; 14] = [
    "Const",
    "Your Rating",
    "Date Rated",
    "Title",
    "Original Title",
    "URL",
    "Title Type",
    "IMDb Rating",
    "Runtime (mins)",
    "Year",
    "Genres",
    "Num Votes",
    "Release Date",
    "Directors",
];
fn imdb(r: &Row) -> String {
    let id = r.imdb_id.as_deref().unwrap_or_default();
    let original = r.original_title.as_ref().unwrap_or(&r.title);
    let kind = if r.kind == "movie" { "Movie" } else { "TV Series" };
    let rated = day(r.score_at.filter(|_| r.told.is_some()).or(r.seen_at()));
    let url = format!("https://www.imdb.com/title/{id}/");
    let minutes = text(r.runtime_ms.map(|m| m / 60_000).filter(|m| *m > 0));
    line(&[id, &text(r.told), &rated, &r.title, original, &url, kind, "", &minutes, &text(r.year), "", "", "", ""])
}

/// Сезон так, как его знает AniList.
#[derive(sqlx::FromRow)]
struct Part {
    title_id: Uuid,
    mal_id: Option<i64>,
    episodes: Option<i32>,
    going: bool,
}
#[derive(sqlx::FromRow)]
struct Episode {
    title_id: Uuid,
    season: i32,
    number: i32,
    seen_at: Option<DateTime<Utc>>,
}
/// У MyAnimeList каждый сезон — отдельная запись: сериал раскладывается по ним.
async fn anime(st: &AppState, user: Uuid, rows: &[Row]) -> sqlx::Result<String> {
    let ids: Vec<Uuid> = rows.iter().map(|r| r.id).collect();
    let parts: Vec<Part> =
        sqlx::query_as("SELECT title_id, mal_id, episodes, going FROM anime_seasons WHERE title_id = ANY($1) ORDER BY title_id, ord")
            .bind(&ids)
            .fetch_all(&st.db)
            .await?;
    let episodes: Vec<Episode> = sqlx::query_as(
        "SELECT e.title_id, e.season, e.number, w.updated_at AS seen_at FROM episodes e
         LEFT JOIN watch_state w ON w.user_id = $1 AND w.title_id = e.title_id AND w.episode_id = e.id AND w.watched
         WHERE e.title_id = ANY($2) AND e.season > 0 ORDER BY e.title_id, e.season, e.number",
    )
    .bind(user)
    .bind(&ids)
    .fetch_all(&st.db)
    .await?;
    let mut out = String::new();
    for r in rows {
        let chain: Vec<&Part> = parts.iter().filter(|p| p.title_id == r.id).collect();
        let mut seen = vec![(0, None); chain.len()];
        if r.kind == "movie" {
            if let Some(first) = seen.first_mut().filter(|_| r.shelf() == Some(Mark::Completed)) {
                *first = (1, r.seen_at());
            }
        } else {
            let own: Vec<&Episode> = episodes.iter().filter(|e| e.title_id == r.id).collect();
            let place = places(
                &chain.iter().map(|p| p.episodes).collect::<Vec<_>>(),
                &own.iter().map(|e| (e.season, e.number)).collect::<Vec<_>>(),
            );
            for (e, at) in own.iter().zip(place) {
                if let (Some(day), Some(s)) = (e.seen_at, at.and_then(|a| seen.get_mut(a.0))) {
                    *s = (s.0 + 1, s.1.max(Some(day)));
                }
            }
        }
        let known: Vec<(Option<i32>, bool, i32)> = chain.iter().zip(&seen).map(|(p, s)| (p.episodes, p.going, s.0)).collect();
        // Оценённое без статуса считаем просмотренным: пустого статуса MyAnimeList не принимает
        let shelf = r.shelf().unwrap_or(Mark::Completed);
        for (((p, s), mark), (total, ..)) in chain.iter().zip(&seen).zip(by_season(shelf, &known)).zip(&known) {
            let (Some(mal), Some((mark, watched))) = (p.mal_id, mark) else { continue };
            let finished = s.1.filter(|_| mark == Mark::Completed);
            let title = r.original_title.as_ref().unwrap_or(&r.title);
            out +=
                &mal::write(&mal::Season { mal, title, film: r.kind == "movie", episodes: *total, watched, mark, score: r.told, finished });
        }
    }
    Ok(out)
}
/// Статус и число серий каждого сезона по статусу сериала. Сезон — (сколько в нём серий, идёт ли сейчас, сколько видели);
/// нетронутый сезон не пишется.
fn by_season(shelf: Mark, seasons: &[(Option<i32>, bool, i32)]) -> Vec<Option<(Mark, i32)>> {
    let untouched = seasons.iter().all(|s| s.2 == 0);
    let one = |(i, (total, going, seen)): (usize, &(Option<i32>, bool, i32))| {
        let whole = total.filter(|_| !going);
        match (shelf, whole) {
            // Досмотрел всё, что вышло, — или сказал это сам
            (Mark::Completed, Some(all)) => Some((Mark::Completed, all)),
            (_, Some(all)) if *seen >= all && all > 0 => Some((Mark::Completed, all)),
            _ if *seen > 0 => Some((if matches!(shelf, Mark::Paused | Mark::Dropped) { shelf } else { Mark::Watching }, *seen)),
            _ => (untouched && i == 0).then_some((shelf, 0)),
        }
    };
    seasons.iter().enumerate().map(one).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_series_is_told_season_by_season() {
        use Mark::*;
        let (full, open) = (Some(12), None);
        // Первый досмотрен, во втором остановился, третьего не касался
        assert_eq!(
            by_season(Watching, &[(full, false, 12), (full, false, 3), (full, false, 0)]),
            [Some((Completed, 12)), Some((Watching, 3)), None]
        );
        assert_eq!(by_season(Dropped, &[(full, false, 12), (full, false, 3)]), [Some((Completed, 12)), Some((Dropped, 3))]);
        // Перенесённое «просмотрено» серий не знает, а идущий сезон досмотреть нельзя
        assert_eq!(by_season(Completed, &[(full, false, 0), (open, true, 0)]), [Some((Completed, 12)), None]);
        assert_eq!(by_season(Planned, &[(full, false, 0), (full, false, 0)]), [Some((Planned, 0)), None]);
        assert_eq!(by_season(Watching, &[(open, true, 5)]), [Some((Watching, 5))]);
    }
}
