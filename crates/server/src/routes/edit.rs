//! Правка каталога администратором: описания, картинки, файлы и действия над несколькими тайтлами.
//! Исправленное руками закрепляется: обновление описания его не трогает.

use std::collections::BTreeMap;

use axum::{
    Json, Router,
    body::Bytes,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    routing::{get, patch, post, put},
};
use chrono::NaiveDate;
use dalycinema_naming::normalize;
use dalycinema_plugin::Ids;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Postgres, QueryBuilder, types::Json as Db};
use uuid::Uuid;

use super::{
    bulk::{self, Bulk, Done},
    catalog, double,
};
use crate::{
    AppState, access, audit,
    auth::{Admin, User},
    error::{AppError, AppResult, Body, bad, field},
    images,
    library::{self, disk, follow::choice::ended, nfo_write, options},
    metadata::{self, Offer, TitleMeta, way::Way},
    settings::parse,
};

const KINDS: [&str; 3] = ["poster", "backdrop", "logo"];

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/admin/titles/bulk", post(many))
        .route("/api/admin/titles/{id}", patch(save).delete(delete))
        .route("/api/admin/titles/{id}/edit", get(form))
        .route("/api/admin/titles/{id}/images", get(offers))
        .route("/api/admin/titles/{id}/images/{kind}", put(set_image).delete(reset_image))
        .route("/api/admin/episodes/{id}", patch(save_episode))
        .route("/api/admin/files/{id}", get(file).delete(delete_file))
}

// ─── Описание ───

#[derive(sqlx::FromRow)]
struct Row {
    title: String,
    original_title: Option<String>,
    native_title: Option<String>,
    sort_title: Option<String>,
    tagline: Option<String>,
    overview: Option<String>,
    year: Option<i32>,
    end_year: Option<i32>,
    release_date: Option<NaiveDate>,
    rating: Option<f64>,
    age_rating: Option<String>,
    status: Option<String>,
    genres: Vec<String>,
    keywords: Vec<String>,
    studios: Vec<String>,
    countries: Vec<String>,
    anime: bool,
    tmdb_id: Option<i64>,
    imdb_id: Option<String>,
    anilist_id: Option<i64>,
    tvmaze_id: Option<i64>,
    poster_id: Option<Uuid>,
    backdrop_id: Option<Uuid>,
    logo_id: Option<Uuid>,
    locked: Vec<String>,
}
#[derive(Serialize, Deserialize, sqlx::FromRow)]
struct Credit {
    name: String,
    job: String,
    #[serde(default)]
    role: Option<String>,
}

async fn edit_json(st: &AppState, id: Uuid) -> AppResult<Json<Value>> {
    let t: Row = sqlx::query_as(
        "SELECT title, original_title, native_title, sort_title, tagline, overview, year, end_year, release_date, round(rating::numeric, 1)::float8 AS rating, age_rating, status,
            genres, keywords, studios, countries, anime, tmdb_id, imdb_id, anilist_id, tvmaze_id, poster_id, backdrop_id, logo_id, locked FROM titles WHERE id = $1",
    )
    .bind(id)
    .fetch_one(&st.db)
    .await?;
    let people: Vec<Credit> = sqlx::query_as(
        "SELECT p.name, c.job, nullif(c.role, '') AS role FROM credits c JOIN people p ON p.id = c.person_id WHERE c.title_id = $1 ORDER BY c.ord",
    )
    .bind(id)
    .fetch_all(&st.db)
    .await?;
    let ids: BTreeMap<&str, String> = [
        ("tmdb", t.tmdb_id.map(|v| v.to_string())),
        ("imdb", t.imdb_id),
        ("anilist", t.anilist_id.map(|v| v.to_string())),
        ("tvmaze", t.tvmaze_id.map(|v| v.to_string())),
    ]
    .into_iter()
    .filter_map(|(k, v)| Some((k, v?)))
    .collect();
    let status = ended(t.status.as_deref()).map(|e| if e { "ended" } else { "continuing" });
    Ok(Json(json!({
        "title": t.title, "originalTitle": t.original_title, "nativeTitle": t.native_title, "sortTitle": t.sort_title, "tagline": t.tagline, "overview": t.overview,
        "year": t.year, "endYear": t.end_year, "releaseDate": t.release_date, "rating": t.rating, "ageRating": t.age_rating, "status": status,
        "genres": t.genres, "tags": t.keywords, "studios": t.studios, "countries": t.countries, "anime": t.anime, "people": people, "externalIds": ids,
        "images": {"poster": images::url(t.poster_id), "backdrop": images::url(t.backdrop_id), "logo": images::url(t.logo_id)}, "locked": t.locked,
    })))
}
async fn form(State(st): State<AppState>, Admin(_): Admin, Path(id): Path<Uuid>) -> AppResult<Json<Value>> {
    edit_json(&st, id).await
}

/// `Some(None)` — поле очистили.
type Field<T> = Option<Option<T>>;
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Patch {
    title: Option<String>,
    #[serde(deserialize_with = "double")]
    original_title: Field<String>,
    #[serde(deserialize_with = "double")]
    native_title: Field<String>,
    #[serde(deserialize_with = "double")]
    sort_title: Field<String>,
    #[serde(deserialize_with = "double")]
    tagline: Field<String>,
    #[serde(deserialize_with = "double")]
    overview: Field<String>,
    #[serde(deserialize_with = "double")]
    year: Field<i32>,
    #[serde(deserialize_with = "double")]
    end_year: Field<i32>,
    #[serde(deserialize_with = "double")]
    release_date: Field<NaiveDate>,
    #[serde(deserialize_with = "double")]
    rating: Field<f32>,
    #[serde(deserialize_with = "double")]
    age_rating: Field<String>,
    #[serde(deserialize_with = "double")]
    status: Field<String>,
    genres: Option<Vec<String>>,
    tags: Option<Vec<String>>,
    studios: Option<Vec<String>>,
    countries: Option<Vec<String>>,
    anime: Option<bool>,
    people: Option<Vec<Credit>>,
    external_ids: Option<BTreeMap<String, String>>,
    unlock: Vec<String>,
}

fn text(name: &str, v: Field<String>, max: usize) -> AppResult<Field<String>> {
    let v = v.map(|v| v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()));
    if v.iter().flatten().any(|s| s.chars().count() > max) {
        return Err(field(name, format!("не длиннее {max} знаков")));
    }
    Ok(v)
}
fn words(name: &str, v: Option<Vec<String>>) -> AppResult<Option<Vec<String>>> {
    let Some(v) = v else { return Ok(None) };
    let mut out: Vec<String> = Vec::new();
    for w in v.iter().map(|w| w.trim()).filter(|w| !w.is_empty()) {
        if w.chars().count() > 100 {
            return Err(field(name, "не длиннее 100 знаков"));
        }
        if !out.iter().any(|o| o.to_lowercase() == w.to_lowercase()) {
            out.push(w.into());
        }
    }
    if out.len() > 100 {
        return Err(field(name, "не больше сотни"));
    }
    Ok(Some(out))
}
async fn save(State(st): State<AppState>, Admin(u): Admin, Path(id): Path<Uuid>, Body(v): Body<Value>) -> AppResult<Json<Value>> {
    // Закрепляется всё присланное, даже если оно совпало с тем, что было
    let sent: Vec<String> = v.as_object().into_iter().flatten().map(|(k, _)| k.clone()).filter(|k| k != "unlock").collect();
    let b: Patch = parse(v)?;
    let known: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM titles WHERE id = $1)").bind(id).fetch_one(&st.db).await?;
    if !known {
        return Err(AppError::NotFound);
    }
    if b.title.as_deref().is_some_and(|t| t.trim().is_empty()) {
        return Err(field("title", "название не может быть пустым"));
    }
    let title = text("title", b.title.map(Some), 300)?.flatten();
    let original = text("originalTitle", b.original_title, 300)?;
    for (name, y) in [("year", b.year), ("endYear", b.end_year)] {
        if y.flatten().is_some_and(|y| !(1870..=2200).contains(&y)) {
            return Err(field(name, "год — от 1870 до 2200"));
        }
    }
    if b.rating.flatten().is_some_and(|r| !(0.0..=10.0).contains(&r)) {
        return Err(field("rating", "оценка — от 0 до 10"));
    }
    let status = text("status", b.status, 40)?;
    if status.iter().flatten().any(|s| !["ended", "continuing"].contains(&s.as_str())) {
        return Err(field("status", "ended или continuing"));
    }
    let age = text("ageRating", b.age_rating, 40)?;
    if let Some(Some(a)) = &age {
        // Непонятный возраст скрыл бы тайтл от всех, у кого есть предел
        let clear: bool = sqlx::query_scalar("SELECT age_years($1) IS NOT NULL").bind(a).fetch_one(&st.db).await?;
        if !clear {
            return Err(field("ageRating", "возраст — 0+, 6+, 12+, 16+ или 18+"));
        }
    }
    let names: Vec<String> = title.iter().chain(original.iter().flatten()).map(|t| normalize(t)).filter(|n| !n.is_empty()).collect();

    let mut tx = st.db.begin().await?;
    let mut q = QueryBuilder::<Postgres>::new("UPDATE titles SET ");
    {
        let mut set = q.separated(", ");
        macro_rules! put {
            ($($column:literal = $value:expr),* $(,)?) => {$(if let Some(v) = $value { set.push(concat!($column, " = ")).push_bind_unseparated(v); })*};
        }
        put!(
            "title" = title,
            "original_title" = original,
            "native_title" = text("nativeTitle", b.native_title, 300)?,
            "sort_title" = text("sortTitle", b.sort_title, 300)?,
            "tagline" = text("tagline", b.tagline, 500)?,
            "overview" = text("overview", b.overview, 10_000)?,
            "year" = b.year,
            "end_year" = b.end_year,
            "release_date" = b.release_date,
            "rating" = b.rating,
            "age_rating" = age,
            "status" = status,
            "genres" = words("genres", b.genres)?.map(crate::tell::genres),
            "keywords" = words("tags", b.tags)?,
            "studios" = words("studios", b.studios)?,
            "countries" = words("countries", b.countries)?.map(crate::tell::countries),
            "anime" = b.anime,
        );
        if let Some(ids) = &b.external_ids {
            let ids = external(&mut tx, id, ids).await?;
            put!("tmdb_id" = Some(ids.tmdb), "imdb_id" = Some(ids.imdb), "anilist_id" = Some(ids.anilist), "tvmaze_id" = Some(ids.tvmaze));
        }
        // По исправленному названию файлы и дальше находят свой тайтл
        set.push("search_names = array(SELECT DISTINCT unnest(search_names || ").push_bind_unseparated(names).push_unseparated("))");
        set.push("locked = array(SELECT DISTINCT l FROM unnest(locked || ")
            .push_bind_unseparated(&sent)
            .push_unseparated(") l WHERE NOT l = ANY(")
            .push_bind_unseparated(&b.unlock)
            .push_unseparated(") ORDER BY l)");
    }
    q.push(" WHERE id = ").push_bind(id).build().execute(&mut *tx).await?;
    if let Some(people) = b.people {
        credits(&mut tx, id, people).await?;
    }
    tx.commit().await?;
    nfo_write::queue(&st.db, &[id]).await?;
    access::enforce(&st).await?;
    st.taste.reset();
    Ok(Json(catalog::detail_json(&st, &u, id).await?))
}

async fn external(db: &mut sqlx::PgConnection, id: Uuid, ids: &BTreeMap<String, String>) -> AppResult<TitleMeta> {
    let mut out = TitleMeta::default();
    for (key, v) in ids.iter().filter(|(_, v)| !v.trim().is_empty()) {
        let (name, v) = (format!("externalIds.{key}"), v.trim());
        let number = || v.parse::<i64>().ok().filter(|n| *n > 0).ok_or_else(|| field(&name, "нужен номер"));
        let column = match key.as_str() {
            "tmdb" => {
                out.tmdb = Some(number()?);
                "tmdb_id"
            }
            "anilist" => {
                out.anilist = Some(number()?);
                "anilist_id"
            }
            "tvmaze" => {
                out.tvmaze = Some(number()?);
                "tvmaze_id"
            }
            "imdb" => {
                if !v.strip_prefix("tt").is_some_and(|n| (5..=12).contains(&n.len()) && n.chars().all(|c| c.is_ascii_digit())) {
                    return Err(field(&name, "номер IMDb выглядит так: tt0111161"));
                }
                out.imdb = Some(v.into());
                continue;
            }
            _ => return Err(field(&name, "такого источника нет")),
        };
        // У фильма и сериала TMDB один номер бывает у разного
        let same = if column == "tmdb_id" { "AND kind = (SELECT kind FROM titles WHERE id = $2)" } else { "" };
        let taken: Option<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT title FROM titles WHERE {column}::text = $1 AND id <> $2 {same} LIMIT 1"
        )))
        .bind(v)
        .bind(id)
        .fetch_optional(&mut *db)
        .await?;
        if let Some(t) = taken {
            return Err(field(&name, format!("этот номер уже у «{t}»")));
        }
    }
    Ok(out)
}

async fn credits(db: &mut sqlx::PgConnection, id: Uuid, people: Vec<Credit>) -> AppResult<()> {
    if people.len() > 200 {
        return Err(field("people", "не больше двухсот человек"));
    }
    // Тот же человек остаётся собой: у него фотография и другие фильмы
    let had: Vec<(String, Uuid)> =
        sqlx::query_as("SELECT lower(p.name), p.id FROM credits c JOIN people p ON p.id = c.person_id WHERE c.title_id = $1")
            .bind(id)
            .fetch_all(&mut *db)
            .await?;
    sqlx::query("DELETE FROM credits WHERE title_id = $1").bind(id).execute(&mut *db).await?;
    for (i, p) in people.into_iter().enumerate() {
        let (name, job) = (p.name.trim(), p.job.trim());
        if name.is_empty() || job.is_empty() || name.chars().count() > 200 || job.chars().count() > 60 {
            return Err(field(format!("people.{i}"), "нужны имя и работа"));
        }
        let low = name.to_lowercase();
        let person: Uuid =
            match had.iter().find(|h| h.0 == low) {
                Some(h) => h.1,
                None => match sqlx::query_scalar("SELECT id FROM people WHERE lower(name) = $1 ORDER BY photo_id IS NULL, id LIMIT 1")
                    .bind(&low)
                    .fetch_optional(&mut *db)
                    .await?
                {
                    Some(p) => p,
                    None => sqlx::query_scalar(
                        "INSERT INTO people (name, key) VALUES ($1, $2) ON CONFLICT (key) DO UPDATE SET name = people.name RETURNING id",
                    )
                    .bind(name)
                    .bind(format!("name:{low}"))
                    .fetch_one(&mut *db)
                    .await?,
                },
            };
        sqlx::query("INSERT INTO credits (title_id, person_id, job, role, ord) VALUES ($1,$2,$3,$4,$5) ON CONFLICT DO NOTHING")
            .bind(id)
            .bind(person)
            .bind(job)
            .bind(p.role.as_deref().unwrap_or("").trim())
            .bind(i as i32)
            .execute(&mut *db)
            .await?;
    }
    Ok(())
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct EpisodePatch {
    #[serde(deserialize_with = "double")]
    title: Field<String>,
    #[serde(deserialize_with = "double")]
    overview: Field<String>,
    #[serde(deserialize_with = "double")]
    air_date: Field<NaiveDate>,
    season: Option<i32>,
    number: Option<i32>,
    unlock: Vec<String>,
}
async fn save_episode(State(st): State<AppState>, Admin(u): Admin, Path(id): Path<Uuid>, Body(v): Body<Value>) -> AppResult<Json<Value>> {
    let sent: Vec<String> = v
        .as_object()
        .into_iter()
        .flatten()
        .map(|(k, _)| k.clone())
        .filter(|k| ["title", "overview", "airDate"].contains(&k.as_str()))
        .collect();
    let b: EpisodePatch = parse(v)?;
    let (title, season, number): (Uuid, i32, i32) =
        sqlx::query_as("SELECT title_id, season, number FROM episodes WHERE id = $1").bind(id).fetch_one(&st.db).await?;
    let (to_season, to_number) = (b.season.unwrap_or(season), b.number.unwrap_or(number));
    for (name, n) in [("season", to_season), ("number", to_number)] {
        if !(0..=9999).contains(&n) {
            return Err(field(name, "от 0 до 9999"));
        }
    }
    let mut tx = st.db.begin().await?;
    if (season, number) != (to_season, to_number) {
        // Место могла занять серия без файлов: её завёл поставщик описаний, и она уступает
        sqlx::query(
            "DELETE FROM episodes e WHERE title_id = $1 AND season = $2 AND number = $3 AND NOT EXISTS (SELECT 1 FROM file_episodes f WHERE f.episode_id = e.id)
                AND NOT EXISTS (SELECT 1 FROM watch_state w WHERE w.episode_id = e.id)",
        )
        .bind(title)
        .bind(to_season)
        .bind(to_number)
        .execute(&mut *tx)
        .await?;
        let taken: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM episodes WHERE title_id = $1 AND season = $2 AND number = $3)")
            .bind(title)
            .bind(to_season)
            .bind(to_number)
            .fetch_one(&mut *tx)
            .await?;
        if taken {
            return Err(field("number", "такая серия уже есть"));
        }
        sqlx::query("INSERT INTO seasons (title_id, number) VALUES ($1, $2) ON CONFLICT DO NOTHING")
            .bind(title)
            .bind(to_season)
            .execute(&mut *tx)
            .await?;
        // Иначе следующий обход вернул бы файл по его имени
        sqlx::query("UPDATE files SET manual = true WHERE id IN (SELECT file_id FROM file_episodes WHERE episode_id = $1)")
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    let mut q = QueryBuilder::<Postgres>::new("UPDATE episodes SET season = ");
    q.push_bind(to_season).push(", number = ").push_bind(to_number);
    if let Some(v) = text("title", b.title, 300)? {
        q.push(", title = ").push_bind(v);
    }
    if let Some(v) = text("overview", b.overview, 10_000)? {
        q.push(", overview = ").push_bind(v);
    }
    if let Some(v) = b.air_date {
        q.push(", air_date = ").push_bind(v);
    }
    q.push(", locked = array(SELECT DISTINCT l FROM unnest(locked || ").push_bind(sent).push(") l WHERE NOT l = ANY(").push_bind(b.unlock);
    q.push(")) WHERE id = ").push_bind(id).build().execute(&mut *tx).await?;
    tx.commit().await?;
    nfo_write::queue(&st.db, &[title]).await?;
    let e = catalog::episodes_by_ids(&st.db, u.id, vec![id]).await?.remove(&id);
    Ok(Json(json!(e)))
}

async fn delete_many(st: &AppState, ids: &[Uuid]) -> AppResult<()> {
    let mut tx = st.db.begin().await?;
    sqlx::query("UPDATE files SET state = 'ignored', manual = true, grab_id = NULL WHERE title_id = ANY($1)")
        .bind(ids)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM titles WHERE id = ANY($1)").bind(ids).execute(&mut *tx).await?;
    tx.commit().await?;
    st.taste.reset();
    Ok(())
}
/// Убирает из каталога; файлы на диске остаются.
async fn delete(State(st): State<AppState>, Admin(_): Admin, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    delete_many(&st, &[id]).await?;
    Ok(StatusCode::NO_CONTENT)
}

// ─── Картинки ───

#[derive(Deserialize)]
struct KindQuery {
    kind: String,
}
fn image_kind(kind: &str) -> AppResult<&'static str> {
    KINDS.into_iter().find(|k| *k == kind).ok_or_else(|| field("kind", "poster, backdrop или logo"))
}
async fn offers(
    State(st): State<AppState>,
    Admin(_): Admin,
    Path(id): Path<Uuid>,
    Query(q): Query<KindQuery>,
) -> AppResult<Json<Vec<Offer>>> {
    let what = image_kind(&q.kind)?;
    let (kind, tmdb, anilist, tvmaze, Db(ext)): (String, Option<i64>, Option<i64>, Option<i64>, Db<Ids>) =
        sqlx::query_as("SELECT kind, tmdb_id, anilist_id, tvmaze_id, external_ids FROM titles WHERE id = $1")
            .bind(id)
            .fetch_one(&st.db)
            .await?;
    let way = Way::of_title(&st, id).await?;
    let ids = TitleMeta { tmdb, anilist, tvmaze, ext, ..TitleMeta::default() };
    Ok(Json(metadata::all_offers(&st, &way, &ids, &kind, what).await))
}

#[derive(Deserialize)]
struct Link {
    url: String,
}
/// `{ "url": … }` или сам файл картинки.
async fn set_image(
    State(st): State<AppState>,
    Admin(_): Admin,
    Path((id, kind)): Path<(Uuid, String)>,
    headers: HeaderMap,
    body: Bytes,
) -> AppResult<Json<Value>> {
    let kind = image_kind(&kind)?;
    let json = headers.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).is_some_and(|t| t.starts_with("application/json"));
    let found = if json {
        let link: Link = serde_json::from_slice(&body).map_err(|_| field("url", "нужен адрес картинки"))?;
        images::fetch_link(&st, link.url.trim()).await
    } else {
        images::save(&st, &format!("upload:{}", hex::encode(Sha256::digest(&body))), body.to_vec()).await
    };
    let image = found.map_err(|e| {
        tracing::warn!(error = format!("{e:#}"), "cannot use image");
        field(
            if json { "url" } else { "file" },
            if json {
                "по этому адресу нет картинки JPEG, PNG или WebP"
            } else {
                "нужна картинка JPEG, PNG или WebP"
            },
        )
    })?;
    let done = sqlx::query(sqlx::AssertSqlSafe(format!(
        "UPDATE titles SET {kind}_id = $2, locked = array(SELECT DISTINCT unnest(locked || $3)) WHERE id = $1"
    )))
    .bind(id)
    .bind(image)
    .bind(vec![format!("images.{kind}")])
    .execute(&st.db)
    .await?;
    if done.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    edit_json(&st, id).await
}
/// Снимает закрепление: картинку вернёт обновление описания, до него тайтл побудет без неё.
async fn reset_image(State(st): State<AppState>, Admin(_): Admin, Path((id, kind)): Path<(Uuid, String)>) -> AppResult<Json<Value>> {
    let kind = image_kind(&kind)?;
    sqlx::query(sqlx::AssertSqlSafe(format!("UPDATE titles SET {kind}_id = NULL, locked = array_remove(locked, $2) WHERE id = $1")))
        .bind(id)
        .bind(format!("images.{kind}"))
        .execute(&st.db)
        .await?;
    library::queue_metadata(&st.db, id, json!({})).await?;
    edit_json(&st, id).await
}

// ─── Файлы ───

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Gone {
    path: String,
    kind: String,
    size_bytes: i64,
    title_id: Option<Uuid>,
    title: Option<String>,
    episodes: Vec<String>,
    /// Другого видео у тайтла (у серий — у этих серий) нет: смотреть станет нечего
    last: bool,
}
async fn gone(st: &AppState, id: Uuid) -> AppResult<Gone> {
    let (path, kind, size_bytes, title_id, title, torrent): (String, String, i64, Option<Uuid>, Option<String>, bool) = sqlx::query_as(
        "SELECT f.path, f.kind, f.size_bytes, f.title_id, t.title, f.torrent_id IS NOT NULL FROM files f LEFT JOIN titles t ON t.id = f.title_id WHERE f.id = $1",
    )
    .bind(id)
    .fetch_one(&st.db)
    .await?;
    if torrent {
        return Err(bad("этот файл ещё скачивается: уберите загрузку"));
    }
    let episodes = sqlx::query_scalar(
        "SELECT e.season || '×' || lpad(e.number::text, 2, '0') || coalesce(' ' || e.title, '') FROM file_episodes fe JOIN episodes e ON e.id = fe.episode_id WHERE fe.file_id = $1 ORDER BY e.season, e.number",
    )
    .bind(id)
    .fetch_all(&st.db)
    .await?;
    let last = kind == "video"
        && sqlx::query_scalar(
            "SELECT NOT EXISTS (SELECT 1 FROM files o WHERE o.title_id = $2 AND o.id <> $1 AND o.kind = 'video' AND NOT o.missing
                AND (NOT EXISTS (SELECT 1 FROM file_episodes WHERE file_id = $1)
                    OR EXISTS (SELECT 1 FROM file_episodes a JOIN file_episodes b ON b.episode_id = a.episode_id WHERE a.file_id = $1 AND b.file_id = o.id)))",
        )
        .bind(id)
        .bind(title_id)
        .fetch_one(&st.db)
        .await?;
    Ok(Gone { path, kind, size_bytes, title_id, title, episodes, last })
}
/// Что исчезнет, если файл удалить.
async fn file(State(st): State<AppState>, Admin(_): Admin, Path(id): Path<Uuid>) -> AppResult<Json<Gone>> {
    Ok(Json(gone(&st, id).await?))
}
/// Удаляет с диска один этот файл. Отвечает тем, что исчезло.
async fn delete_file(State(st): State<AppState>, Admin(u): Admin, Path(id): Path<Uuid>) -> AppResult<Json<Gone>> {
    let g = gone(&st, id).await?;
    let library: Uuid = sqlx::query_scalar("SELECT library_id FROM files WHERE id = $1").bind(id).fetch_one(&st.db).await?;
    disk::erase(&st, &g.path, &options::folders(&st.db, library).await?).await.map_err(|e| {
        tracing::warn!(error = format!("{e:#}"), "cannot delete file");
        bad(e.to_string())
    })?;
    tracing::info!(path = g.path, by = %u.id, "file deleted from disk");
    st.taste.reset();
    Ok(Json(g))
}

// ─── Несколько тайтлов сразу ───

async fn many(State(st): State<AppState>, Admin(u): Admin, Body(b): Body<Bulk>) -> AppResult<Json<Done>> {
    let own = matches!(b.action.as_str(), "list" | "unlist" | "watched" | "unwatched" | "playlist");
    if own && u.key.is_some() {
        return Err(AppError::Forbidden("ключам API это закрыто"));
    }
    let action = b.action.clone();
    let done = each(&st, &u, b).await?;
    // Свои отметки и плейлисты администратора — его личное
    if !own {
        let what = vec![audit::Change::new("action", Value::Null, action)];
        audit::write(&st.db, &u, "title.many", Some(&done.done.to_string()), None, what).await;
    }
    Ok(Json(done))
}
async fn each(st: &AppState, u: &User, b: Bulk) -> AppResult<Done> {
    let (here, mut done) = bulk::split(st, u, &b.ids).await?;
    match b.action.as_str() {
        "refresh" => {
            for id in &here {
                done.add(*id, library::queue_metadata(&st.db, *id, json!({})).await.map_err(|e| e.to_string()));
            }
            return Ok(done);
        }
        "setLibrary" => {
            let to = b.value.as_str().and_then(|v| v.parse::<Uuid>().ok()).ok_or_else(|| field("value", "не выбрана медиатека"))?;
            sqlx::query("SELECT 1 FROM libraries WHERE id = $1")
                .bind(to)
                .fetch_optional(&st.db)
                .await?
                .ok_or_else(|| field("value", "такой медиатеки нет"))?;
            for id in &here {
                let moved = disk::move_title(st, *id, to).await;
                done.add(
                    *id,
                    moved.map_err(|e| {
                        tracing::warn!(title = %id, error = format!("{e:#}"), "title is not moved");
                        e.to_string()
                    }),
                );
            }
            access::enforce(st).await?;
            st.taste.reset();
            return Ok(done);
        }
        "delete" => delete_many(st, &here).await?,
        "addTags" => {
            let tags = match &b.value {
                Value::String(s) => vec![s.clone()],
                v => parse(v.clone()).map_err(|_| field("value", "нужен список тегов"))?,
            };
            let tags = words("value", Some(tags))?.unwrap_or_default();
            if tags.is_empty() {
                return Err(field("value", "нужен хотя бы один тег"));
            }
            sqlx::query(
                "UPDATE titles SET keywords = keywords || array(SELECT n FROM unnest($2::text[]) n WHERE NOT lower(n) = ANY (SELECT lower(k) FROM unnest(keywords) k)),
                    locked = array(SELECT DISTINCT unnest(locked || '{tags}')) WHERE id = ANY($1)",
            )
            .bind(&here)
            .bind(tags)
            .execute(&st.db)
            .await?;
            nfo_write::queue(&st.db, &here).await?;
            st.taste.reset();
        }
        action => bulk::own(st, u, &here, action, &b.value).await?.ok_or_else(|| field("action", "неизвестное действие"))?,
    }
    done.done = here.len();
    Ok(done)
}
