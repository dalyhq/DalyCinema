//! Управление: библиотеки, несопоставленные файлы, метаданные, задачи, настройки. Люди — в [`super::people`], обзор — в [`super::overview`].

use std::path::{Path as FsPath, PathBuf};

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{get, patch, post},
};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::types::Json as Db;
use uuid::Uuid;

use super::{Page, apps, catalog, like, offset, overview};
use crate::{
    AppState,
    auth::{Admin, merge},
    error::{AppError, AppResult, Body, bad, field},
    library::{self, matching, options::Options},
    media::hw,
    metadata::{self, Ask, Hit, way::Way},
    plugins::info,
    secrets,
    settings::{self, parse},
    state::ServerSettings,
    upscale, words,
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/admin/libraries", get(libraries).post(add_library))
        .route("/api/admin/libraries/{id}", patch(edit_library).delete(delete_library))
        .route("/api/admin/libraries/{id}/scan", post(scan))
        .route("/api/admin/fs", get(fs))
        .route("/api/admin/files", get(files))
        .route("/api/admin/files/{id}/match", post(match_file))
        .route("/api/admin/files/{id}/ignore", post(ignore_file))
        .route("/api/admin/metadata/search", get(search))
        .route("/api/admin/titles/{id}/identify", post(identify))
        .route("/api/admin/titles/{id}/refresh", post(refresh))
        .route("/api/admin/studios", get(studios))
        .route("/api/admin/studios/{id}", patch(edit_studio))
        .route("/api/admin/studios/{id}/merge", post(merge_studio))
        .route("/api/admin/jobs", get(jobs))
        .route("/api/admin/jobs/{id}/retry", post(retry))
        .route("/api/admin/system", get(system))
        .route("/api/admin/cache", axum::routing::delete(clear_cache))
        .route("/api/admin/settings", get(settings).patch(edit_settings))
}

// ─── Библиотеки ───

type LibraryRow = (Uuid, String, String, Vec<String>, Db<Options>, bool, Option<DateTime<Utc>>, i64, i64, bool);
async fn library_list(st: &AppState, id: Option<Uuid>) -> AppResult<Vec<Value>> {
    let rows: Vec<LibraryRow> = sqlx::query_as(
        "SELECT l.id, l.name, l.kind, ARRAY[l.path] || l.extra_paths, l.options, l.enabled, l.last_scan_at, (SELECT count(DISTINCT f.title_id) FROM files f WHERE f.library_id = l.id AND f.kind = 'video' AND NOT f.missing),
                (SELECT count(*) FROM files f WHERE f.library_id = l.id AND NOT f.missing), EXISTS (SELECT 1 FROM jobs j WHERE j.kind = 'scan' AND j.key = l.id::text AND j.state <> 'failed')
         FROM libraries l WHERE $1::uuid IS NULL OR l.id = $1 ORDER BY l.created_at",
    ).bind(id).fetch_all(&st.db).await?;
    let order = info::order(st, &st.settings().await?).await;
    let shown = |mut o: Options| {
        o.providers.get_or_insert_with(|| order.clone());
        o.image_providers.get_or_insert_with(|| order.clone());
        o
    };
    Ok(rows.into_iter().map(|(id, name, kind, paths, Db(options), enabled, at, titles, files, scanning)| json!({"id": id, "name": name, "kind": kind, "path": paths[0], "paths": paths, "options": shown(options), "enabled": enabled, "titleCount": titles, "fileCount": files, "lastScanAt": at, "scanning": scanning})).collect())
}
async fn one_library(st: &AppState, id: Uuid) -> AppResult<Json<Value>> {
    library_list(st, Some(id)).await?.pop().map(Json).ok_or(AppError::NotFound)
}
async fn libraries(State(st): State<AppState>, Admin(_): Admin) -> AppResult<Json<Vec<Value>>> {
    Ok(Json(library_list(&st, None).await?))
}

/// Путь внутри разрешённых корней — после раскрытия ссылок, иначе ссылка вывела бы наружу.
async fn inside_roots(st: &AppState, path: &str) -> AppResult<PathBuf> {
    let real = tokio::fs::canonicalize(path).await.map_err(|_| bad("такой папки нет"))?;
    for root in &st.config.media_roots {
        if let Ok(r) = tokio::fs::canonicalize(root).await
            && real.starts_with(&r)
        {
            return Ok(real);
        }
    }
    Err(bad("папка вне разрешённых: см. DALYCINEMA_MEDIA_ROOTS"))
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct LibraryBody {
    name: Option<String>,
    kind: Option<String>,
    /// Первая из `paths`: туда складываются загрузки
    path: Option<String>,
    paths: Option<Vec<String>>,
    enabled: Option<bool>,
    options: Option<Value>,
}
/// Папки медиатеки: настоящие пути, разные и не вложенные ни друг в друга, ни в чужие. `had` — уже её папки:
/// среди них может быть отключённый диск, и мешать остальному он не должен.
async fn folders(st: &AppState, own: Option<Uuid>, had: &[String], asked: Vec<String>) -> AppResult<Vec<String>> {
    if asked.is_empty() || asked.len() > 50 {
        return Err(field("paths", "нужна хотя бы одна папка"));
    }
    let mut out: Vec<String> = Vec::new();
    for (i, p) in asked.iter().enumerate() {
        let name = format!("paths.{i}");
        if had.contains(p) {
            out.push(p.clone());
            continue;
        }
        let path = inside_roots(st, p).await.map_err(|e| field(&name, e.to_string()))?;
        if !path.is_dir() {
            return Err(field(&name, "это не папка"));
        }
        out.push(path.to_str().ok_or_else(|| field(&name, "путь не в UTF-8"))?.to_string());
    }
    let nested = |a: &str, b: &str| std::path::Path::new(a).starts_with(b) || std::path::Path::new(b).starts_with(a);
    for (i, p) in out.iter().enumerate() {
        if out[..i].iter().any(|o| nested(p, o)) {
            return Err(field(format!("paths.{i}"), "эта папка уже есть в списке или лежит внутри другой"));
        }
    }
    // Вложенные библиотеки делили бы одни и те же файлы
    let others: Vec<(String, Vec<String>)> =
        sqlx::query_as("SELECT name, ARRAY[path] || extra_paths FROM libraries WHERE id IS DISTINCT FROM $1")
            .bind(own)
            .fetch_all(&st.db)
            .await?;
    if let Some((c, _)) = others.iter().find(|(_, theirs)| theirs.iter().any(|t| out.iter().any(|p| nested(p, t)))) {
        return Err(AppError::Conflict {
            code: "library_overlap", message: format!("папка пересекается с библиотекой «{c}»")
        });
    }
    Ok(out)
}
/// Присланное поверх того, что было. Порядок сервера, вернувшийся без изменений, своим для медиатеки не становится.
fn options(had: &Options, sent: Option<Value>, order: &[String]) -> AppResult<Options> {
    let Some(sent) = sent else { return Ok(had.clone()) };
    let mut all = json!(had);
    let Value::Object(sent) = sent else { return Err(field("options", "нужны настройки")) };
    if let Some(odd) = sent.keys().find(|k| all.get(k.as_str()).is_none()) {
        return Err(field(format!("options.{odd}"), "такой настройки нет"));
    }
    for (k, v) in sent {
        let same = k.ends_with("roviders") && all[&k].is_null() && v == json!(order);
        all[k] = if same { Value::Null } else { v };
    }
    let mut o: Options = parse(json!({"options": all})).map(|w: Wrapped| w.options)?;
    o.validate()?;
    Ok(o)
}
#[derive(Deserialize)]
struct Wrapped {
    options: Options,
}
async fn add_library(State(st): State<AppState>, Admin(_): Admin, Body(b): Body<LibraryBody>) -> AppResult<Json<Value>> {
    let name = b.name.map(|n| n.trim().to_string()).filter(|n| !n.is_empty()).ok_or_else(|| field("name", "нужно название"))?;
    let kind = b
        .kind
        .filter(|k| ["movies", "series", "anime"].contains(&k.as_str()))
        .ok_or_else(|| field("kind", "вид — movies, series или anime"))?;
    let paths = folders(&st, None, &[], b.paths.unwrap_or_else(|| b.path.into_iter().collect())).await?;
    let o = options(&Options::default(), b.options, &info::order(&st, &st.settings().await?).await)?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO libraries (name, kind, path, extra_paths, options, enabled) VALUES ($1,$2,$3,$4,$5,$6) RETURNING id",
    )
    .bind(name)
    .bind(kind)
    .bind(&paths[0])
    .bind(&paths[1..])
    .bind(Db(o))
    .bind(b.enabled.unwrap_or(true))
    .fetch_one(&st.db)
    .await?;
    library::queue_scan(&st.db, id).await?;
    one_library(&st, id).await
}
async fn edit_library(
    State(st): State<AppState>,
    Admin(_): Admin,
    Path(id): Path<Uuid>,
    Body(b): Body<LibraryBody>,
) -> AppResult<Json<Value>> {
    let (kind, had, Db(was)): (String, Vec<String>, Db<Options>) =
        sqlx::query_as("SELECT kind, ARRAY[path] || extra_paths, options FROM libraries WHERE id = $1").bind(id).fetch_one(&st.db).await?;
    if b.kind.is_some_and(|k| k != kind) {
        return Err(field("kind", "вид изменить нельзя: создайте новую библиотеку"));
    }
    // Одна `path` меняет главную папку, остальные остаются
    let asked = b.paths.or_else(|| b.path.map(|p| std::iter::once(p).chain(had[1..].iter().cloned()).collect()));
    let paths = match asked {
        Some(p) => folders(&st, Some(id), &had, p).await?,
        None => had.clone(),
    };
    let o = options(&was, b.options, &info::order(&st, &st.settings().await?).await)?;
    sqlx::query("UPDATE libraries SET name = coalesce($2, name), enabled = coalesce($3, enabled), path = $4, extra_paths = $5, options = $6 WHERE id = $1")
        .bind(id)
        .bind(b.name.map(|n| n.trim().to_string()).filter(|n| !n.is_empty()))
        .bind(b.enabled)
        .bind(&paths[0])
        .bind(&paths[1..])
        .bind(Db(&o))
        .execute(&st.db)
        .await?;
    // Папка могла и уйти: её файлы пропадут из каталога при обходе, на диске останутся
    if paths != had || o != was || b.enabled == Some(true) {
        library::queue_scan(&st.db, id).await?;
    }
    if o.write_nfo && !was.write_nfo {
        library::nfo_write::queue_library(&st.db, id).await?;
    }
    one_library(&st, id).await
}
async fn delete_library(State(st): State<AppState>, Admin(_): Admin, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    // Файлы на диске не трогаем; тайтлы без файлов просто перестают показываться
    sqlx::query("DELETE FROM libraries WHERE id = $1").bind(id).execute(&st.db).await?;
    sqlx::query("DELETE FROM jobs WHERE kind = 'scan' AND key = $1").bind(id.to_string()).execute(&st.db).await?;
    st.taste.reset();
    Ok(StatusCode::NO_CONTENT)
}
async fn scan(State(st): State<AppState>, Admin(_): Admin, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    library::queue_scan(&st.db, id).await?;
    Ok(StatusCode::ACCEPTED)
}

#[derive(Deserialize)]
struct FsQuery {
    #[serde(default)]
    path: String,
}
async fn fs(State(st): State<AppState>, Admin(_): Admin, Query(q): Query<FsQuery>) -> AppResult<Json<Value>> {
    let dir_json = |p: &FsPath, name: String| json!({"name": name, "path": p.to_string_lossy()});
    if q.path.is_empty() {
        let mut dirs = Vec::new();
        for r in &st.config.media_roots {
            if let Ok(p) = tokio::fs::canonicalize(r).await {
                dirs.push(dir_json(&p, r.to_string_lossy().into_owned()));
            }
        }
        return Ok(Json(json!({"path": "", "parent": null, "dirs": dirs})));
    }
    let path = inside_roots(&st, &q.path).await?;
    let mut dirs = Vec::new();
    let mut read = tokio::fs::read_dir(&path).await?;
    while let Some(e) = read.next_entry().await? {
        let name = e.file_name().to_string_lossy().into_owned();
        if !name.starts_with('.') && e.path().is_dir() {
            dirs.push((name.to_lowercase(), dir_json(&e.path(), name)));
        }
    }
    dirs.sort_by(|a, b| a.0.cmp(&b.0));
    let parent = match path.parent() {
        Some(p) if inside_roots(&st, &p.to_string_lossy()).await.is_ok() => p.to_string_lossy().into_owned(),
        _ => String::new(),
    };
    Ok(Json(json!({"path": path.to_string_lossy(), "parent": parent, "dirs": dirs.into_iter().map(|d| d.1).collect::<Vec<_>>()})))
}

// ─── Файлы ───

#[derive(Deserialize)]
struct FilesQuery {
    state: Option<String>,
    q: Option<String>,
    cursor: Option<String>,
}
#[derive(sqlx::FromRow)]
struct FileRow {
    id: Uuid,
    path: String,
    kind: String,
    size_bytes: i64,
    duration_ms: Option<i64>,
    state: String,
    guess: Value,
    title_id: Option<Uuid>,
    title_name: Option<String>,
}
async fn files(State(st): State<AppState>, Admin(_): Admin, Query(q): Query<FilesQuery>) -> AppResult<Json<Page<Value>>> {
    let from = offset(q.cursor.as_deref());
    let mask = q.q.as_deref().filter(|q| !q.trim().is_empty()).map(like);
    let where_ = "NOT f.missing AND ($1::text IS NULL OR f.state = $1) AND ($2::text IS NULL OR f.path ILIKE $2)";
    let total: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) FROM files f WHERE {where_}")))
        .bind(&q.state)
        .bind(&mask)
        .fetch_one(&st.db)
        .await?;
    let rows: Vec<FileRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT f.id, f.path, f.kind, f.size_bytes, f.duration_ms, f.state, f.guess, f.title_id, t.title AS title_name FROM files f LEFT JOIN titles t ON t.id = f.title_id WHERE {where_} ORDER BY f.path LIMIT 100 OFFSET $3")))
        .bind(&q.state).bind(&mask).bind(from).fetch_all(&st.db).await?;
    let next = from + rows.len() as i64;
    let items = rows.into_iter().map(|r| json!({
        "id": r.id, "path": r.path, "kind": r.kind, "sizeBytes": r.size_bytes, "durationMs": r.duration_ms, "state": r.state, "titleId": r.title_id, "titleName": r.title_name,
        "guess": {"title": r.guess["title"], "year": r.guess["year"], "season": r.guess["season"], "episode": r.guess["episode"], "studio": r.guess["studio"]},
    })).collect();
    Ok(Json(Page { items, next_cursor: (next < total).then(|| next.to_string()), total: Some(total) }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MatchBody {
    title_id: Option<Uuid>,
    create: Option<Hit>,
    season: Option<i32>,
    episode: Option<i32>,
}
async fn match_file(State(st): State<AppState>, Admin(_): Admin, Path(id): Path<Uuid>, Body(b): Body<MatchBody>) -> AppResult<StatusCode> {
    let (kind, library): (String, String) =
        sqlx::query_as("SELECT f.kind, l.kind FROM files f JOIN libraries l ON l.id = f.library_id WHERE f.id = $1")
            .bind(id)
            .fetch_one(&st.db)
            .await?;
    let (title, fresh) = match (b.title_id, &b.create) {
        (Some(t), _) => (t, None),
        (None, Some(hit)) => {
            let column = match hit.provider.as_str() {
                "tmdb" => "tmdb_id",
                "anilist" => "anilist_id",
                "tvmaze" => "tvmaze_id",
                p if p.starts_with(info::PREFIX) => "",
                _ => return Err(bad("неизвестный источник")),
            };
            if !["movie", "series"].contains(&hit.kind.as_str()) {
                return Err(bad("неизвестный вид"));
            }
            let known: Option<Uuid> = if column.is_empty() {
                info::owner(&st, &hit.provider, hit.id).await?
            } else {
                sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT id FROM titles WHERE {column} = $1 AND kind = $2")))
                    .bind(hit.id)
                    .bind(&hit.kind)
                    .fetch_optional(&st.db)
                    .await?
            };
            match known {
                Some(t) => (t, None),
                None => {
                    let names = vec![dalycinema_naming::normalize(&hit.title)];
                    let t: Uuid = sqlx::query_scalar(
                        "INSERT INTO titles (kind, anime, title, search_names, year) VALUES ($1,$2,$3,$4,$5) RETURNING id",
                    )
                    .bind(&hit.kind)
                    .bind(library == "anime")
                    .bind(&hit.title)
                    .bind(names)
                    .bind(hit.year)
                    .fetch_one(&st.db)
                    .await?;
                    (t, Some(hit))
                }
            }
        }
        _ => return Err(bad("выберите тайтл")),
    };
    let title_kind: String = sqlx::query_scalar("SELECT kind FROM titles WHERE id = $1").bind(title).fetch_one(&st.db).await?;
    // Бонус принадлежит сериалу целиком
    let episodes = if title_kind == "series" && kind != "extra" {
        let n = b.episode.ok_or_else(|| bad("нужен номер серии"))?;
        Some((b.season.unwrap_or(1), vec![n]))
    } else {
        None
    };
    matching::link(&st.db, id, title, episodes, None).await?;
    matching::mark(&st.db, id, "matched", Some(title)).await?;
    sqlx::query("UPDATE files SET manual = true WHERE id = $1").bind(id).execute(&st.db).await?;
    if kind == "video" {
        let payload = fresh.map_or_else(|| json!({}), |h| json!(h));
        library::queue_metadata(&st.db, title, payload).await?;
        // Анализ файла прошёл, когда тайтла ещё не было: опенинг и титры никто не искал
        if st.settings().await?.markers_enabled {
            library::markers::queue(&st.db, id).await?;
        }
    }
    st.taste.reset();
    Ok(StatusCode::NO_CONTENT)
}
async fn ignore_file(State(st): State<AppState>, Admin(_): Admin, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    sqlx::query("DELETE FROM file_episodes WHERE file_id = $1").bind(id).execute(&st.db).await?;
    sqlx::query("UPDATE files SET state = 'ignored', manual = true, title_id = NULL WHERE id = $1").bind(id).execute(&st.db).await?;
    Ok(StatusCode::NO_CONTENT)
}

// ─── Метаданные ───

#[derive(Deserialize)]
struct SearchQuery {
    q: String,
    kind: Option<String>,
    year: Option<i32>,
    anime: Option<bool>,
}
async fn search(State(st): State<AppState>, Admin(_): Admin, Query(q): Query<SearchQuery>) -> AppResult<Json<Vec<Hit>>> {
    let s = st.settings().await?;
    let kind = q.kind.as_deref().unwrap_or("movie");
    Ok(Json(
        metadata::search(&st, &Way::of_server(&st, &s).await, &Ask { q: &q.q, kind, year: q.year, anime: q.anime.unwrap_or(false) }).await,
    ))
}
async fn identify(State(st): State<AppState>, Admin(_): Admin, Path(id): Path<Uuid>, Body(hit): Body<Hit>) -> AppResult<StatusCode> {
    library::queue_metadata(&st.db, id, json!(hit)).await?;
    Ok(StatusCode::ACCEPTED)
}
async fn refresh(State(st): State<AppState>, Admin(_): Admin, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    library::queue_metadata(&st.db, id, json!({})).await?;
    Ok(StatusCode::ACCEPTED)
}

// ─── Студии ───

type StudioRow = (Uuid, String, Vec<String>, i64);
const STUDIO: &str = "SELECT s.id, s.name, s.aliases, (SELECT count(*) FROM tracks t WHERE t.studio_id = s.id) FROM studios s";
fn studio_json((id, name, aliases, count): StudioRow) -> Value {
    json!({"id": id, "name": name, "aliases": aliases, "trackCount": count})
}
async fn studios(State(st): State<AppState>, Admin(_): Admin) -> AppResult<Json<Vec<Value>>> {
    let rows: Vec<StudioRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!("{STUDIO} ORDER BY 4 DESC, s.name"))).fetch_all(&st.db).await?;
    Ok(Json(rows.into_iter().map(studio_json).collect()))
}
#[derive(Deserialize)]
struct StudioPatch {
    name: Option<String>,
    aliases: Option<Vec<String>>,
}
async fn edit_studio(
    State(st): State<AppState>,
    Admin(_): Admin,
    Path(id): Path<Uuid>,
    Body(b): Body<StudioPatch>,
) -> AppResult<Json<Value>> {
    let name = b.name.map(|n| n.trim().to_string()).filter(|n| !n.is_empty());
    if let Some(n) = &name {
        let taken: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM studios WHERE lower(name) = lower($1) AND id <> $2)")
            .bind(n)
            .bind(id)
            .fetch_one(&st.db)
            .await?;
        if taken {
            return Err(AppError::Conflict {
                code: "studio_exists", message: "такая студия уже есть: объедините их".into()
            });
        }
    }
    // Старое имя остаётся псевдонимом: иначе следующий обход завёл бы студию заново
    sqlx::query("UPDATE studios SET aliases = (SELECT coalesce(array_agg(DISTINCT a), '{}') FROM unnest(coalesce($3, aliases) || CASE WHEN $2::text IS NOT NULL AND $2 <> name THEN ARRAY[name] ELSE '{}' END) a WHERE a <> coalesce($2, name)), name = coalesce($2, name) WHERE id = $1")
        .bind(id).bind(name).bind(b.aliases).execute(&st.db).await?;
    let row: StudioRow = sqlx::query_as(sqlx::AssertSqlSafe(format!("{STUDIO} WHERE s.id = $1"))).bind(id).fetch_one(&st.db).await?;
    Ok(Json(studio_json(row)))
}
#[derive(Deserialize)]
struct MergeBody {
    into: Uuid,
}
async fn merge_studio(
    State(st): State<AppState>,
    Admin(_): Admin,
    Path(id): Path<Uuid>,
    Body(b): Body<MergeBody>,
) -> AppResult<StatusCode> {
    if id == b.into {
        return Err(bad("нужны две разные студии"));
    }
    let mut tx = st.db.begin().await?;
    let (name, aliases): (String, Vec<String>) =
        sqlx::query_as("SELECT name, aliases FROM studios WHERE id = $1").bind(id).fetch_one(&mut *tx).await?;
    sqlx::query("SELECT 1 FROM studios WHERE id = $1").bind(b.into).fetch_one(&mut *tx).await?;
    sqlx::query("UPDATE tracks SET studio_id = $2 WHERE studio_id = $1").bind(id).bind(b.into).execute(&mut *tx).await?;
    sqlx::query("INSERT INTO dubs (title_id, episode_id, studio_id, here, told, at) SELECT title_id, episode_id, $2, here, told, at FROM dubs WHERE studio_id = $1 ON CONFLICT DO NOTHING")
        .bind(id)
        .bind(b.into)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM studios WHERE id = $1").bind(id).execute(&mut *tx).await?;
    sqlx::query("UPDATE studios SET aliases = (SELECT array_agg(DISTINCT a) FROM unnest(aliases || $2 || ARRAY[$3]) a) WHERE id = $1")
        .bind(b.into)
        .bind(aliases)
        .bind(name)
        .execute(&mut *tx)
        .await?;
    // Предпочтения людей указывают на удалённую студию: переносим на новую
    sqlx::query("UPDATE users SET settings = replace(settings::text, $1, $2)::jsonb WHERE settings::text LIKE '%' || $1 || '%'")
        .bind(id.to_string())
        .bind(b.into.to_string())
        .execute(&mut *tx)
        .await?;
    sqlx::query("UPDATE user_titles SET prefs = replace(prefs::text, $1, $2)::jsonb WHERE prefs::text LIKE '%' || $1 || '%'")
        .bind(id.to_string())
        .bind(b.into.to_string())
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

// ─── Задачи и сервер ───

async fn jobs(State(st): State<AppState>, Admin(_): Admin) -> AppResult<Json<Value>> {
    type JobRow = (Uuid, String, String, String, Option<f32>, Option<String>, Option<DateTime<Utc>>);
    let rows: Vec<JobRow> = sqlx::query_as("SELECT id, kind, label, state, progress, error, started_at FROM jobs WHERE state IN ('running', 'failed') ORDER BY started_at LIMIT 200").fetch_all(&st.db).await?;
    let queued: i64 = sqlx::query_scalar("SELECT count(*) FROM jobs WHERE state = 'queued'").fetch_one(&st.db).await?;
    let (running, failed): (Vec<_>, Vec<_>) = rows.into_iter().partition(|r| r.3 == "running");
    let view = |v: Vec<JobRow>| {
        v.into_iter().map(|(id, kind, label, state, progress, error, at)| json!({"id": id, "kind": kind, "label": label, "state": state, "progress": progress, "error": error, "startedAt": at, "waiting": kind == upscale::KIND && state == "running" && upscale::held()})).collect::<Vec<_>>()
    };
    Ok(Json(json!({"running": view(running), "queued": queued, "failed": view(failed)})))
}
async fn retry(State(st): State<AppState>, Admin(_): Admin, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    sqlx::query("UPDATE jobs SET state = 'queued', attempts = 0, run_at = now() WHERE id = $1 AND state = 'failed'")
        .bind(id)
        .execute(&st.db)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn system(State(st): State<AppState>, Admin(_): Admin) -> AppResult<Json<Value>> {
    let s = st.settings().await?;
    let (titles, movies, episodes, files): (i64, i64, i64, i64) = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT (SELECT count(*) FROM titles t WHERE {0}), (SELECT count(*) FROM titles t WHERE t.kind = 'movie' AND {0}),
                (SELECT count(DISTINCT fe.episode_id) FROM file_episodes fe JOIN files f ON f.id = fe.file_id AND f.kind = 'video' AND NOT f.missing), (SELECT count(*) FROM files WHERE NOT missing)", catalog::VISIBLE
    ))).fetch_one(&st.db).await?;
    let storage = overview::disks(&st).await?;
    let ffmpeg = tokio::process::Command::new("ffmpeg")
        .arg("-version")
        .output()
        .await
        .ok()
        .and_then(|o| String::from_utf8_lossy(&o.stdout).split_whitespace().nth(2).map(str::to_string));
    let cache = st.torrents.cache_used().await.ok().map(|used| json!({"usedBytes": used, "limitBytes": u64::from(s.cache_limit_gb) << 30}));
    let sessions: Vec<Value> = st.sessions.live().iter().map(|x| json!({
        "id": x.id, "user": x.user_name, "title": x.title, "episode": x.episode, "mode": if x.decision.video == crate::media::decide::How::Direct { "direct" } else { "hls" }, "decision": x.decision,
        "positionMs": x.position_ms.load(std::sync::atomic::Ordering::Relaxed), "durationMs": x.plan.duration_ms, "platform": x.platform,
    })).collect();
    Ok(Json(json!({
        "version": env!("CARGO_PKG_VERSION"), "uptimeMs": st.started.elapsed().as_millis() as u64, "ffmpeg": ffmpeg,
        "hwaccel": {"active": hw::pick(&s.hwaccel).await.name(), "available": hw::available().await.iter().map(|e| e.name()).collect::<Vec<_>>()},
        "counts": {"titles": titles, "movies": movies, "series": titles - movies, "episodes": episodes, "files": files}, "storage": storage, "sessions": sessions, "cache": cache,
        "apps": {"dir": std::path::absolute(&st.config.apps_dir).unwrap_or_else(|_| st.config.apps_dir.clone()), "items": apps::current(&st).await, "releases": st.config.releases},
        "update": st.releases.update(),
    })))
}

async fn clear_cache(State(st): State<AppState>, Admin(_): Admin) -> AppResult<StatusCode> {
    st.torrents.clear_cache().await?;
    Ok(StatusCode::NO_CONTENT)
}

fn settings_json(s: &ServerSettings) -> Value {
    let mut v = json!(s);
    if let Value::Object(o) = &mut v {
        o.remove("tmdbKey");
        o.remove("gifKey");
        o.remove("meaning");
        o.insert("tmdbConfigured".into(), s.tmdb_key.is_some().into());
        o.insert("gifConfigured".into(), s.gif_key.is_some().into());
    }
    v
}
/// Настройки, которые имеют смысл и на другом сервере: без ключей и без отметок об этом.
pub(super) fn portable(s: &ServerSettings) -> Value {
    let mut v = settings_json(s);
    if let Value::Object(o) = &mut v {
        o.retain(|k, _| !["tmdbConfigured", "gifConfigured", "setupHidden"].contains(&k.as_str()));
    }
    v
}
async fn settings(State(st): State<AppState>, Admin(_): Admin) -> AppResult<Json<Value>> {
    Ok(Json(settings_json(&st.settings().await?)))
}
async fn edit_settings(State(st): State<AppState>, Admin(_): Admin, Body(patch): Body<Value>) -> AppResult<Json<Value>> {
    save_settings(&st, patch).await?;
    Ok(Json(settings_json(&st.settings().await?)))
}
/// Накладывает присланные поля на прежние и проверяет, что получилось. Ключи — уже зашифрованные.
pub(super) async fn settled(st: &AppState, patch: Value) -> AppResult<ServerSettings> {
    let before = st.settings().await?;
    let Db(mut now): Db<Value> = sqlx::query_scalar("SELECT data FROM server_settings").fetch_one(&st.db).await?;
    // Прежний ключ в базе уже зашифрован, присланный — ещё нет
    let sent = |key: &str| patch.get(key).is_some();
    let (tmdb_sent, gif_sent) = (sent("tmdbKey"), sent("gifKey"));
    merge(&mut now, patch);
    let mut s: ServerSettings = settings::parse(now)?;
    s.meaning = before.meaning;
    s.server_name = s.server_name.trim().chars().take(60).collect();
    if s.server_name.is_empty() {
        return Err(field("serverName", "нужно название сервера"));
    }
    if s.hwaccel != "auto" && !hw::Encoder::ALL.iter().any(|e| e.name() == s.hwaccel) {
        return Err(field("hwaccel", "неизвестное ускорение"));
    }
    if !(1..=32).contains(&s.max_transcodes) {
        return Err(field("maxTranscodes", "одновременных перекодирований — от 1 до 32"));
    }
    if s.chat_words.chars().count() > words::MAX {
        return Err(field("chatWords", "список слов слишком длинный"));
    }
    s.chat_words = s.chat_words.lines().map(str::trim).filter(|w| !w.is_empty()).collect::<Vec<_>>().join("\n");
    if !(1..=10_000).contains(&s.cache_limit_gb) {
        return Err(field("cacheLimitGb", "место под просмотр раздач — от 1 до 10 000 ГБ"));
    }
    info::tidy_order(&mut s.metadata_providers);
    s.playback.validate()?;
    s.trickplay.validate()?;
    s.branding.clean()?;
    if s.playback != before.playback || s.hwaccel != before.hwaccel {
        hw::check(&s.hwaccel, &s.playback).await?;
    }
    // Ключ гифок станет частью адреса
    let plain = |k: &str| k.len() <= 200 && k.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b));
    if gif_sent && s.gif_key.as_deref().is_some_and(|k| !plain(k.trim())) {
        return Err(field("gifKey", "в ключе только латинские буквы, цифры, дефис и подчёркивание"));
    }
    for (key, sent, place) in [(&mut s.tmdb_key, tmdb_sent, secrets::TMDB), (&mut s.gif_key, gif_sent, secrets::GIF)] {
        *key = key.take().map(|k| k.trim().to_string()).filter(|k| !k.is_empty());
        if sent {
            *key = key.take().map(|k| st.vault.seal(place, &k)).transpose()?;
        }
    }
    Ok(s)
}
pub(super) async fn save_settings(st: &AppState, patch: Value) -> AppResult<()> {
    let s = settled(st, patch).await?;
    let new_key = s.tmdb_key.is_some() && st.settings().await?.tmdb_key.is_none();
    sqlx::query("UPDATE server_settings SET data = $1").bind(Db(&s)).execute(&st.db).await?;
    st.torrents.set_limits(&s).await?;
    // Появился ключ: тайтлы без описания можно опознать
    if new_key {
        let bare: Vec<Uuid> =
            sqlx::query_scalar("SELECT id FROM titles WHERE tmdb_id IS NULL AND anilist_id IS NULL AND tvmaze_id IS NULL")
                .fetch_all(&st.db)
                .await?;
        for id in bare {
            library::queue_metadata(&st.db, id, json!({})).await?;
        }
        st.schedule.run(library::universe::TASK)?;
    }
    Ok(())
}
