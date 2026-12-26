//! Каталог глазами плагина: названия, годы и номера в базах. Людей, просмотров и файлов здесь нет.

use dalycinema_naming::normalize;
use dalycinema_plugin::{Ids, TitleCtx};
use sqlx::{PgPool, types::Json};
use uuid::Uuid;

use crate::routes::like;

#[derive(sqlx::FromRow)]
struct Row {
    id: Uuid,
    kind: String,
    anime: bool,
    title: String,
    original_title: Option<String>,
    year: Option<i32>,
    tmdb_id: Option<i64>,
    imdb_id: Option<String>,
    anilist_id: Option<i64>,
    tvmaze_id: Option<i64>,
    external_ids: Json<Ids>,
    season: Option<i32>,
    number: Option<i32>,
}
/// Номера под одними и теми же именами: `tmdb`, `imdb`, `anilist`, `tvmaze`, а у плагинов — их ключ.
pub fn ids(tmdb: Option<i64>, imdb: Option<String>, anilist: Option<i64>, tvmaze: Option<i64>, more: Ids) -> Ids {
    let mut ids: Ids = more.into_iter().map(|(k, v)| (k.strip_prefix("plugin:").unwrap_or(&k).to_string(), v)).collect();
    let own = [
        ("tmdb", tmdb.map(|n| n.to_string())),
        ("imdb", imdb),
        ("anilist", anilist.map(|n| n.to_string())),
        ("tvmaze", tvmaze.map(|n| n.to_string())),
    ];
    ids.extend(own.into_iter().filter_map(|(k, v)| Some((k.to_string(), v?))));
    ids
}
impl From<Row> for TitleCtx {
    fn from(r: Row) -> Self {
        Self {
            id: r.id.to_string(),
            kind: r.kind,
            anime: r.anime,
            title: r.title,
            original_title: r.original_title,
            year: r.year,
            ids: ids(r.tmdb_id, r.imdb_id, r.anilist_id, r.tvmaze_id, r.external_ids.0),
            season: r.season,
            episode: r.number,
        }
    }
}
const COLUMNS: &str =
    "t.id, t.kind, t.anime, t.title, t.original_title, t.year, t.tmdb_id, t.imdb_id, t.anilist_id, t.tvmaze_id, t.external_ids";

pub async fn one(db: &PgPool, id: Uuid, episode: Option<Uuid>) -> sqlx::Result<Option<TitleCtx>> {
    let sql = format!(
        "SELECT {COLUMNS}, e.season, e.number FROM titles t LEFT JOIN episodes e ON e.id = $2 AND e.title_id = t.id WHERE t.id = $1"
    );
    let row: Option<Row> = sqlx::query_as(sqlx::AssertSqlSafe(sql)).bind(id).bind(episode).fetch_optional(db).await?;
    // Серия чужого тайтла — ошибка того, кто спросил
    Ok(row.filter(|r| episode.is_none() || r.season.is_some()).map(Into::into))
}
pub async fn find(db: &PgPool, q: &str) -> sqlx::Result<Vec<TitleCtx>> {
    let q = q.trim();
    if q.is_empty() {
        return Ok(vec![]);
    }
    let sql = format!(
        "SELECT {COLUMNS}, NULL::int AS season, NULL::int AS number FROM titles t
         WHERE t.title ILIKE $1 OR t.original_title ILIKE $1 OR $2 = ANY(t.search_names) ORDER BY length(t.title), t.id LIMIT 20"
    );
    let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(sql)).bind(like(q)).bind(normalize(q)).fetch_all(db).await?;
    Ok(rows.into_iter().map(Into::into).collect())
}
