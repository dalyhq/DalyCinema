//! Какому тайтлу и серии принадлежит файл.
//!
//! Видео создаёт тайтлы, звук и субтитры только прикрепляются. Сомнительное остаётся на решение человека.

use std::path::Path;

use dalycinema_naming::{Hint, normalize, similarity};
use serde::Deserialize;
use sqlx::PgPool;
use uuid::Uuid;

use super::nfo;
use crate::{AppState, metadata::TitleMeta};

/// Ниже — имя файла слишком туманно, чтобы заводить по нему тайтл
const SURE: f32 = 0.5;
const SAME_NAME: f32 = 0.92;

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Guess {
    pub title: String,
    pub alt_titles: Vec<String>,
    pub year: Option<i32>,
    pub season: Option<i32>,
    pub episodes: Vec<i32>,
    pub absolute: Option<i32>,
    pub special: Option<String>,
    pub episode_title: Option<String>,
    pub confidence: f32,
    pub tmdb: Option<i64>,
    pub imdb: Option<String>,
    pub anilist: Option<i64>,
}

#[derive(sqlx::FromRow)]
struct Row {
    id: Uuid,
    path: String,
    kind: String,
    guess: serde_json::Value,
}

/// `torrent` — только файлы этой раздачи; None — только те, что лежат в папке медиатеки.
pub async fn run(st: &AppState, library: Uuid, torrent: Option<Uuid>, hint: Hint, folders: &[String]) -> anyhow::Result<Vec<Uuid>> {
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT id, path, kind, guess FROM files WHERE library_id = $1 AND torrent_id IS NOT DISTINCT FROM $2 AND state IN ('unmatched', 'uncertain') AND NOT manual AND NOT missing AND probe_error IS NULL
         ORDER BY kind = 'video' DESC, path",
    ).bind(library).bind(torrent).fetch_all(&st.db).await?;
    let read_nfo: bool = !folders.is_empty()
        && sqlx::query_scalar("SELECT coalesce((options->>'readNfo')::bool, true) FROM libraries WHERE id = $1")
            .bind(library)
            .fetch_optional(&st.db)
            .await?
            .unwrap_or(true);
    let mut touched = Vec::new();
    for r in rows {
        let mut g: Guess = serde_json::from_value(r.guess).unwrap_or_default();
        let root = Path::new(super::scan::inner(folders, &r.path).0);
        let title = match r.kind.as_str() {
            "video" => {
                let path = Path::new(&r.path);
                let mut about = if read_nfo { nfo::about(path, root, is_series(&g, hint)).await } else { None };
                // Один movie.nfo на папку с разными фильмами неизвестно о котором из них
                if about.as_ref().is_some_and(|a| a.1.ends_with("movie.nfo")) && !one_film(&st.db, library, path).await? {
                    about = None;
                }
                let known = about.is_some();
                if let Some((m, _)) = about {
                    learn(&mut g, m);
                }
                video(&st.db, r.id, &g, hint, known).await?
            }
            "extra" => bonus(&st.db, r.id, &r.path, &g, root).await?,
            _ => attach(&st.db, r.id, &r.path, &g, root).await?,
        };
        touched.extend(title);
    }
    Ok(touched)
}

pub async fn mark(db: &PgPool, file: Uuid, state: &str, title: Option<Uuid>) -> sqlx::Result<()> {
    sqlx::query("UPDATE files SET state = $2, title_id = $3 WHERE id = $1").bind(file).bind(state).bind(title).execute(db).await?;
    sqlx::query("UPDATE titles SET opened_at = NULL WHERE id = $1 AND opened_at IS NOT NULL").bind(title).execute(db).await?;
    Ok(())
}

async fn one_film(db: &PgPool, library: Uuid, file: &Path) -> sqlx::Result<bool> {
    let dir = file.parent().unwrap_or(file).display().to_string();
    let mut names: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT coalesce(guess->>'title', '') FROM files WHERE library_id = $1 AND starts_with(path, $2) AND kind = 'video' AND NOT missing",
    )
    .bind(library)
    .bind(format!("{dir}/"))
    .fetch_all(db)
    .await?;
    names.iter_mut().for_each(|n| *n = normalize(n));
    names.sort_unstable();
    names.dedup();
    Ok(names.len() < 2)
}
/// `.nfo` знает точнее, чем имя файла.
fn learn(g: &mut Guess, m: TitleMeta) {
    g.confidence = 1.0;
    g.year = m.year.or(g.year);
    g.tmdb = m.tmdb.or(g.tmdb);
    g.imdb = m.imdb.or(g.imdb.take());
    g.anilist = m.anilist.or(g.anilist);
    if let Some(t) = m.title {
        let old = std::mem::replace(&mut g.title, t);
        g.alt_titles.push(old);
    }
    g.alt_titles.extend(m.original_title);
}

fn is_series(g: &Guess, hint: Hint) -> bool {
    match g.special.as_deref() {
        Some("movie") => false,
        _ => !g.episodes.is_empty() && (hint != Hint::Movies || g.season.is_some()),
    }
}

/// `known` — о видео рассказал его `.nfo`.
async fn video(db: &PgPool, file: Uuid, g: &Guess, hint: Hint, known: bool) -> anyhow::Result<Option<Uuid>> {
    let series = is_series(g, hint);
    // В библиотеке сериалов файл без номера серии — либо фильм, либо непонятно что
    let odd = !known && !series && hint != Hint::Movies && g.special.as_deref() != Some("movie") && g.year.is_none();
    if g.title.trim().is_empty() || g.confidence < SURE || odd {
        mark(db, file, "uncertain", None).await?;
        return Ok(None);
    }
    let kind = if series { "series" } else { "movie" };
    let title = match find(db, kind, g).await? {
        Some(t) => t,
        None => create(db, kind, hint == Hint::Anime, g).await?,
    };
    link(
        db,
        file,
        title,
        series.then(|| (g.season.unwrap_or(if g.special.is_some() { 0 } else { 1 }), g.episodes.clone())),
        g.episode_title.as_deref(),
    )
    .await?;
    mark(db, file, "matched", Some(title)).await?;
    Ok(Some(title))
}

/// Привязывает файл к сериям; отсутствующие серии заводятся.
pub async fn link(db: &PgPool, file: Uuid, title: Uuid, episodes: Option<(i32, Vec<i32>)>, name: Option<&str>) -> sqlx::Result<()> {
    sqlx::query("DELETE FROM file_episodes WHERE file_id = $1").bind(file).execute(db).await?;
    let Some((season, numbers)) = episodes else { return Ok(()) };
    sqlx::query("INSERT INTO seasons (title_id, number) VALUES ($1, $2) ON CONFLICT DO NOTHING")
        .bind(title)
        .bind(season)
        .execute(db)
        .await?;
    for n in numbers {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO episodes (title_id, season, number, title) VALUES ($1,$2,$3,$4)
             ON CONFLICT (title_id, season, number) DO UPDATE SET title = coalesce(episodes.title, excluded.title) RETURNING id",
        )
        .bind(title)
        .bind(season)
        .bind(n)
        .bind(name)
        .fetch_one(db)
        .await?;
        sqlx::query("INSERT INTO file_episodes (file_id, episode_id) VALUES ($1,$2) ON CONFLICT DO NOTHING")
            .bind(file)
            .bind(id)
            .execute(db)
            .await?;
    }
    Ok(())
}

pub fn names(g: &Guess) -> Vec<String> {
    let mut v: Vec<String> = std::iter::once(&g.title).chain(&g.alt_titles).map(|t| normalize(t)).filter(|t| !t.is_empty()).collect();
    v.dedup();
    v
}

pub async fn find(db: &PgPool, kind: &str, g: &Guess) -> sqlx::Result<Option<Uuid>> {
    let by_id: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM titles WHERE (kind = $1 AND tmdb_id = $2) OR imdb_id = $3 OR anilist_id = $4 LIMIT 1")
            .bind(kind)
            .bind(g.tmdb)
            .bind(&g.imdb)
            .bind(g.anilist)
            .fetch_optional(db)
            .await?;
    if by_id.is_some() {
        return Ok(by_id);
    }
    // Год у разных источников гуляет на единицу. Более поздний год бывает годом сезона, но не первого:
    // «One Piece (2023)» — это не сериал 1999 года
    let year_ok = "($3::int IS NULL OR year IS NULL OR abs(year - $3) <= 1 OR ($4 AND kind = 'series' AND year < $3))";
    let later = g.season.is_some_and(|s| s > 1);
    let names = names(g);
    let exact: Option<Uuid> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT id FROM titles WHERE kind = $1 AND search_names && $2 AND {year_ok} ORDER BY abs(coalesce(year, 0) - coalesce($3, 0)) LIMIT 1")))
        .bind(kind).bind(&names).bind(g.year).bind(later).fetch_optional(db).await?;
    if exact.is_some() {
        return Ok(exact);
    }
    let near: Vec<(Uuid, Vec<String>)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT id, search_names FROM titles WHERE kind = $1 AND {year_ok} AND (title % $2 OR original_title % $2) LIMIT 50"
    )))
    .bind(kind)
    .bind(&g.title)
    .bind(g.year)
    .bind(later)
    .fetch_all(db)
    .await?;
    Ok(near
        .into_iter()
        .map(|(id, have)| (id, have.iter().flat_map(|a| names.iter().map(move |b| similarity(a, b))).fold(0.0, f32::max)))
        .filter(|(_, s)| *s >= SAME_NAME)
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(id, _)| id))
}

async fn create(db: &PgPool, kind: &str, anime: bool, g: &Guess) -> sqlx::Result<Uuid> {
    sqlx::query_scalar("INSERT INTO titles (kind, anime, title, search_names, year, tmdb_id, imdb_id, anilist_id) VALUES ($1,$2,$3,$4,$5,$6,$7,$8) RETURNING id")
        .bind(kind).bind(anime).bind(&g.title).bind(names(g)).bind(g.year).bind(g.tmdb).bind(&g.imdb).bind(g.anilist).fetch_one(db).await
}

/// Трейлеры и прочее к фильму. Лежат рядом с видео («Фильм-trailer.mkv») или в папке внутри его папки.
async fn bonus(db: &PgPool, file: Uuid, path: &str, g: &Guess, root: &Path) -> anyhow::Result<Option<Uuid>> {
    let mut near: Vec<(Uuid, String)> = Vec::new();
    let mut dir = Path::new(path).parent();
    while let Some(d) = dir.filter(|d| d.starts_with(root) && near.is_empty()) {
        near = sqlx::query_as("SELECT DISTINCT ON (f.title_id) f.title_id, f.path FROM files f WHERE f.kind = 'video' AND f.state = 'matched' AND starts_with(f.path, $1) ORDER BY f.title_id, f.path")
            .bind(format!("{}/", d.display())).fetch_all(db).await?;
        dir = d.parent();
    }
    let stem = |p: &str| Path::new(p).file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
    let own = stem(path);
    let title = match near.as_slice() {
        [one] => Some(one.0),
        [] => None,
        many => match many.iter().filter(|v| own.starts_with(&stem(&v.1))).max_by_key(|v| stem(&v.1).len()) {
            Some(v) => Some(v.0),
            None => {
                let mut found = None;
                for kind in ["movie", "series"] {
                    found = found.or(find(db, kind, g).await?.filter(|id| many.iter().any(|n| n.0 == *id)));
                }
                found
            }
        },
    };
    mark(db, file, if title.is_some() { "matched" } else { "unmatched" }, title).await?;
    Ok(title)
}

/// Звук и субтитры. Папка надёжнее имени: «Rus Sound/[AniLibria]/07.mka» лежит внутри папки сериала,
/// поэтому сначала ищем ближайшую папку вверх, где есть опознанное видео.
async fn attach(db: &PgPool, file: Uuid, path: &str, g: &Guess, root: &Path) -> anyhow::Result<Option<Uuid>> {
    let mut near: Vec<(Uuid, String)> = Vec::new();
    let mut dir = Path::new(path).parent();
    while let Some(d) = dir.filter(|d| *d != root && d.starts_with(root)) {
        near = sqlx::query_as("SELECT DISTINCT t.id, t.kind FROM files f JOIN titles t ON t.id = f.title_id WHERE f.kind = 'video' AND f.state = 'matched' AND starts_with(f.path, $1)")
            .bind(format!("{}/", d.display())).fetch_all(db).await?;
        if !near.is_empty() {
            break;
        }
        dir = d.parent();
    }
    let mut candidate = match near.as_slice() {
        [one] => Some(one.clone()),
        _ => None,
    };
    if candidate.is_none() {
        for kind in ["series", "movie"] {
            if let Some(id) = find(db, kind, g).await?.filter(|id| near.is_empty() || near.iter().any(|n| n.0 == *id)) {
                candidate = Some((id, kind.to_string()));
                break;
            }
        }
    }
    let Some((title, kind)) = candidate else {
        mark(db, file, "unmatched", None).await?;
        return Ok(None);
    };
    if kind == "movie" {
        mark(db, file, "matched", Some(title)).await?;
        return Ok(Some(title));
    }
    let Some(number) = g.episodes.first().copied() else {
        mark(db, file, "uncertain", None).await?;
        return Ok(None);
    };
    // Сквозной номер: видео с ним уже могло переехать в свой сезон
    if let (None, Some(absolute)) = (g.season, g.absolute) {
        let same: Vec<(i32, i32)> = sqlx::query_as(
            "SELECT DISTINCT e.season, e.number FROM files f JOIN file_episodes fe ON fe.file_id = f.id JOIN episodes e ON e.id = fe.episode_id
             WHERE f.kind = 'video' AND e.title_id = $1 AND f.guess->>'season' IS NULL AND (f.guess->>'absolute')::int = $2",
        )
        .bind(title)
        .bind(absolute)
        .fetch_all(db)
        .await?;
        if let [(season, number)] = same.as_slice() {
            link(db, file, title, Some((*season, vec![*number])), None).await?;
            mark(db, file, "matched", Some(title)).await?;
            return Ok(Some(title));
        }
    }
    // Сезон из имени, иначе — сезон видео из той же папки, иначе единственный с такой серией
    let season =
        match g.season {
            Some(s) => Some(s),
            None => {
                let base = dir.map(|d| format!("{}/", d.display())).unwrap_or_default();
                let seasons: Vec<i32> = sqlx::query_scalar(
                "SELECT DISTINCT e.season FROM files f JOIN file_episodes fe ON fe.file_id = f.id JOIN episodes e ON e.id = fe.episode_id
                 WHERE f.kind = 'video' AND e.title_id = $1 AND e.number = $2 AND ($3 = '' OR starts_with(f.path, $3))",
            ).bind(title).bind(number).bind(base).fetch_all(db).await?;
                match seasons.as_slice() {
                    [s] => Some(*s),
                    _ => None,
                }
            }
        };
    let Some(season) = season else {
        mark(db, file, "uncertain", None).await?;
        return Ok(None);
    };
    link(db, file, title, Some((season, g.episodes.clone())), None).await?;
    mark(db, file, "matched", Some(title)).await?;
    Ok(Some(title))
}

/// Серия сменила номер: место остановки и история переезжают вместе с ней.
async fn keep_progress(db: &PgPool, title: Uuid, old: &[Uuid], season: i32, number: i32) -> sqlx::Result<()> {
    // Старый номер ещё занят другим видео — это другая серия
    const MOVED: &str = "= ANY($1) AND NOT EXISTS (SELECT 1 FROM file_episodes fe JOIN files f ON f.id = fe.file_id AND f.kind = 'video' WHERE fe.episode_id";
    let new: Uuid = sqlx::query_scalar("SELECT id FROM episodes WHERE title_id = $1 AND season = $2 AND number = $3")
        .bind(title)
        .bind(season)
        .bind(number)
        .fetch_one(db)
        .await?;
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "UPDATE watch_state w SET episode_id = $2 WHERE w.episode_id {MOVED} = w.episode_id)
         AND NOT EXISTS (SELECT 1 FROM watch_state x WHERE x.user_id = w.user_id AND x.episode_id = $2)"
    )))
    .bind(old)
    .bind(new)
    .execute(db)
    .await?;
    sqlx::query(sqlx::AssertSqlSafe(format!("UPDATE watch_log w SET episode_id = $2 WHERE w.episode_id {MOVED} = w.episode_id)")))
        .bind(old)
        .bind(new)
        .execute(db)
        .await?;
    Ok(())
}

/// Сезон, номер первой и последней серии. У длинных аниме TMDB не начинает счёт заново: второй сезон — с 62-й серии.
pub type Season = (i32, i32, i32);

pub async fn seasons(db: &PgPool, title: Uuid) -> sqlx::Result<Vec<Season>> {
    sqlx::query_as("SELECT season, min(number), max(number) FROM episodes WHERE title_id = $1 GROUP BY season")
        .bind(title)
        .fetch_all(db)
        .await
}

/// Свои названия сезонов: ими раздачи называют чаще, чем номером.
pub async fn season_names(db: &PgPool, title: Uuid) -> sqlx::Result<Vec<(i32, String)>> {
    sqlx::query_as("SELECT number, name FROM seasons WHERE title_id = $1 AND name <> ''").bind(title).fetch_all(db).await
}

/// Сквозной номер → сезон и номер серии в каталоге.
pub fn place(seasons: &[Season], absolute: i32) -> Option<(i32, i32)> {
    let mut order: Vec<_> = seasons.iter().filter(|s| s.0 > 0).collect();
    order.sort_unstable();
    let mut before = 0;
    for (season, first, last) in order {
        let number = if *first > 1 { absolute } else { absolute - before };
        if (*first..=*last).contains(&number) {
            return Some((*season, number));
        }
        before += last - first + 1;
    }
    None
}

/// Сквозная нумерация аниме: «Title - 27» при 25 сериях первого сезона — это 2 серия второго.
/// Вызывается, когда из метаданных известно, сколько серий в сезонах.
pub async fn resolve_absolute(db: &PgPool, title: Uuid, seasons: &[Season]) -> sqlx::Result<()> {
    let first = seasons.iter().find(|s| s.0 == 1).map_or(0, |s| s.2);
    if first == 0 || seasons.iter().filter(|s| s.0 > 0).count() < 2 {
        return Ok(());
    }
    let rows: Vec<(Uuid, i32)> = sqlx::query_as(
        "SELECT id, (guess->>'absolute')::int FROM files WHERE title_id = $1 AND NOT manual AND guess->>'absolute' IS NOT NULL AND guess->>'season' IS NULL AND (guess->>'absolute')::int > $2",
    ).bind(title).bind(first).fetch_all(db).await?;
    for (file, absolute) in rows {
        let Some((season, number)) = place(seasons, absolute) else { continue };
        let old: Vec<Uuid> = sqlx::query_scalar("SELECT episode_id FROM file_episodes WHERE file_id = $1").bind(file).fetch_all(db).await?;
        link(db, file, title, Some((season, vec![number])), None).await?;
        keep_progress(db, title, &old, season, number).await?;
    }
    // Серии, на которые больше никто не ссылается, были заведены по ошибочному номеру
    sqlx::query("DELETE FROM episodes e WHERE title_id = $1 AND season = 1 AND number > $2 AND NOT EXISTS (SELECT 1 FROM file_episodes fe WHERE fe.episode_id = e.id)")
        .bind(title).bind(first).execute(db).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::place;

    #[test]
    fn absolute_numbers() {
        let own = [(0, 1, 3), (2, 1, 10), (1, 1, 28)];
        assert_eq!([1, 28, 29, 38, 39].map(|n| place(&own, n)), [Some((1, 1)), Some((1, 28)), Some((2, 1)), Some((2, 10)), None]);
        let running = [(1, 1, 61), (2, 62, 77), (3, 78, 91)];
        assert_eq!([61, 62, 80].map(|n| place(&running, n)), [Some((1, 61)), Some((2, 62)), Some((3, 80))]);
        assert_eq!(place(&[(1, 1, 0)], 1), None);
    }
}
