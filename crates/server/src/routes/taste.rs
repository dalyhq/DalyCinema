//! Вкус: ответы на советы, показы, знакомство, «Мой вкус», «Что посмотреть», поиск по описанию и управление моделью.

use std::sync::Arc;

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    routing::{get, patch, post, put},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use super::{
    discover::{Owned, owned},
    explore::scored,
    safety::MEETS,
};
use crate::{
    AppState, access,
    auth::{Admin, User, Viewer},
    error::{AppError, AppResult, Body, bad, field},
    library::{
        meaning, network,
        recommend::{self, Key, Person, Scope, World, about, find, shelves},
        themes::Mood,
        universe,
    },
    metadata::Hit,
    say::{Lang, lang},
};

const FOUND: usize = 20;
/// Тайтлов в знакомстве
const FAMOUS: usize = 30;
/// Столько всего известно о человеке — знакомиться уже незачем
const ACQUAINTED: usize = 5;
/// За столом больше не поместится
const COMPANY: usize = 7;
const MANY: usize = 100;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/search/meaning", get(search))
        .route("/api/feedback", put(feedback))
        .route("/api/impressions", post(impressions))
        .route("/api/onboarding", get(onboarding).post(acquaint))
        .route("/api/taste", get(portrait).delete(forget))
        .route("/api/taste/facets/{key}", patch(mute))
        .route("/api/pick", post(pick))
        .route("/api/pick/people", get(companions))
        .route("/api/admin/taste", get(admin))
        .route("/api/admin/taste/model", post(model_on).delete(model_off))
        .route("/api/admin/taste/train", post(train))
}

// ─── О каком тайтле речь ───

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Target {
    title_id: Option<Uuid>,
    external: Option<External>,
}
#[derive(Deserialize, Clone)]
struct External {
    source: String,
    id: i64,
    kind: String,
}

/// Имя своего тайтла в `feedback` и `impressions`.
pub(super) async fn own_key(db: &PgPool, id: Uuid) -> AppResult<Key> {
    let (kind, tmdb, anilist, tvmaze): (String, Option<i64>, Option<i64>, Option<i64>) =
        sqlx::query_as("SELECT kind, tmdb_id, anilist_id, tvmaze_id FROM titles WHERE id = $1").bind(id).fetch_one(db).await?;
    Ok(Key::own(&kind, [tmdb, anilist, tvmaze], id))
}

impl Target {
    /// Чужой номер своего тайтла приводится к его имени. Закрытый человеку тайтл отвечает, как несуществующий.
    async fn key(&self, st: &AppState, u: &User) -> AppResult<Key> {
        if let Some(id) = self.title_id {
            access::title(&st.db, u, id).await?;
            return own_key(&st.db, id).await;
        }
        let e = self.external.as_ref().ok_or_else(|| bad("нужен titleId или external"))?;
        if !matches!(e.kind.as_str(), "movie" | "series") {
            return Err(field("external.kind", "вид — movie или series"));
        }
        let known = matches!(e.source.as_str(), "tmdb" | "anilist" | "tvmaze") || e.source.starts_with("plugin:");
        if !known || e.source.len() > 80 || e.id < 0 {
            return Err(field("external.source", "неизвестный поставщик"));
        }
        let own: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM titles WHERE CASE $1 WHEN 'tmdb' THEN kind = $2 AND tmdb_id = $3 WHEN 'anilist' THEN anilist_id = $3 WHEN 'tvmaze' THEN tvmaze_id = $3 ELSE false END",
        )
        .bind(&e.source)
        .bind(&e.kind)
        .bind(e.id)
        .fetch_optional(&st.db)
        .await?;
        match own {
            Some(id) => own_key(&st.db, id).await,
            None => Ok(Key::new(&e.source, &e.kind, e.id)),
        }
    }
}

// ─── Ответы и показы ───

#[derive(Deserialize)]
struct Answer {
    #[serde(flatten)]
    target: Target,
    value: Option<String>,
}
async fn feedback(State(st): State<AppState>, Viewer(u): Viewer, Body(a): Body<Answer>) -> AppResult<StatusCode> {
    if a.value.as_deref().is_some_and(|v| !matches!(v, "more" | "less" | "hide")) {
        return Err(field("value", "ответ — more, less, hide или null"));
    }
    let key = a.target.key(&st, &u).await?;
    let Some(value) = a.value else {
        sqlx::query("DELETE FROM feedback WHERE user_id = $1 AND source = $2 AND kind = $3 AND external_id = $4")
            .bind(u.id)
            .bind(&key.source)
            .bind(&key.kind)
            .bind(&key.id)
            .execute(&st.db)
            .await?;
        sqlx::query("UPDATE impressions SET hidden_at = NULL WHERE user_id = $1 AND source = $2 AND kind = $3 AND external_id = $4 AND hidden_at IS NOT NULL")
            .bind(u.id)
            .bind(&key.source)
            .bind(&key.kind)
            .bind(&key.id)
            .execute(&st.db)
            .await?;
        return Ok(StatusCode::NO_CONTENT);
    };
    remember(&st.db, u.id, std::slice::from_ref(&key), &value, false).await?;
    if value == "more" {
        universe::notice(&st, vec![key]);
    } else {
        // Последний показ и привёл к отказу
        sqlx::query(
            "UPDATE impressions SET hidden_at = now() WHERE id = (SELECT id FROM impressions WHERE user_id = $1 AND source = $2 AND kind = $3 AND external_id = $4 ORDER BY shown_at DESC LIMIT 1)",
        )
        .bind(u.id)
        .bind(key.source)
        .bind(key.kind)
        .bind(key.id)
        .execute(&st.db)
        .await?;
    }
    Ok(StatusCode::NO_CONTENT)
}
async fn remember(db: &PgPool, user: Uuid, keys: &[Key], value: &str, onboarding: bool) -> sqlx::Result<()> {
    let part = |f: fn(&Key) -> &String| keys.iter().map(f).cloned().collect::<Vec<_>>();
    sqlx::query(
        "INSERT INTO feedback (user_id, source, kind, external_id, value, onboarding) SELECT DISTINCT $1::uuid, k.source, k.kind, k.id, $5, $6 FROM unnest($2::text[], $3::text[], $4::text[]) k(source, kind, id)
         ON CONFLICT (user_id, source, kind, external_id) DO UPDATE SET value = excluded.value, onboarding = excluded.onboarding, at = now()",
    )
    .bind(user)
    .bind(part(|k| &k.source))
    .bind(part(|k| &k.kind))
    .bind(part(|k| &k.id))
    .bind(value)
    .bind(onboarding)
    .execute(db)
    .await?;
    Ok(())
}

#[derive(Deserialize)]
struct Impression {
    #[serde(flatten)]
    target: Target,
    shelf: String,
    place: i16,
    event: String,
}
async fn impressions(State(st): State<AppState>, Viewer(u): Viewer, Body(list): Body<Vec<Impression>>) -> AppResult<StatusCode> {
    if list.len() > MANY {
        return Err(bad(format!("за раз — не больше {MANY} показов")));
    }
    for i in list {
        if i.shelf.is_empty() || i.shelf.len() > 80 || !(0..=1000).contains(&i.place) {
            return Err(bad("неверная полка или место"));
        }
        let shown = match i.event.as_str() {
            "shown" => true,
            "opened" => false,
            _ => return Err(field("event", "событие — shown или opened")),
        };
        // Тайтл могли удалить или закрыть, пока страница была открыта: остальные показы от этого не пропадают
        let key = match i.target.key(&st, &u).await {
            Ok(k) => k,
            Err(AppError::NotFound) => continue,
            Err(e) => return Err(e),
        };
        // Одна карточка на одной полке за полчаса — один показ, сколько бы раз её ни пролистали. Открыли без показа — был и показ
        sqlx::query(
            "WITH old AS (UPDATE impressions SET opened_at = CASE WHEN $7 THEN opened_at ELSE coalesce(opened_at, now()) END
                WHERE id = (SELECT id FROM impressions WHERE user_id = $1 AND source = $2 AND kind = $3 AND external_id = $4 AND shelf = $5
                    AND shown_at > now() - CASE WHEN $7 THEN interval '30 minutes' ELSE interval '1 day' END ORDER BY shown_at DESC LIMIT 1) RETURNING id)
             INSERT INTO impressions (user_id, source, kind, external_id, shelf, place, opened_at)
             SELECT $1, $2, $3, $4, $5, $6, CASE WHEN $7 THEN NULL ELSE now() END WHERE NOT EXISTS (SELECT 1 FROM old)",
        )
        .bind(u.id)
        .bind(key.source)
        .bind(key.kind)
        .bind(key.id)
        .bind(i.shelf)
        .bind(i.place)
        .bind(shown)
        .execute(&st.db)
        .await?;
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Отмечает показы, после которых тайтл посмотрели.
async fn outcomes(db: &PgPool) -> sqlx::Result<()> {
    sqlx::query(
        "WITH seen AS (
            SELECT w.user_id, t.id::text AS own, t.kind, t.tmdb_id::text AS tmdb, t.anilist_id::text AS anilist, t.tvmaze_id::text AS tvmaze, max(w.updated_at) AS at
            FROM watch_state w JOIN titles t ON t.id = w.title_id WHERE w.watched AND w.updated_at > now() - interval '180 days' GROUP BY w.user_id, t.id)
         UPDATE impressions i SET watched_at = s.at FROM seen s
         WHERE i.watched_at IS NULL AND i.user_id = s.user_id AND i.kind = s.kind AND s.at BETWEEN i.shown_at AND i.shown_at + interval '30 days'
            AND i.external_id = CASE i.source WHEN 'tmdb' THEN s.tmdb WHEN 'anilist' THEN s.anilist WHEN 'tvmaze' THEN s.tvmaze ELSE s.own END",
    )
    .execute(db)
    .await?;
    Ok(())
}

// ─── Карточки ───

async fn cards(st: &AppState, u: &User, w: &World, p: &Person, list: &[usize]) -> AppResult<(Vec<Hit>, Owned)> {
    let hits: Vec<Hit> = list.iter().map(|i| p.hit(w, *i)).collect();
    let owned = owned(&st.db, u, &hits.iter().collect::<Vec<_>>()).await?;
    Ok((hits, owned))
}
async fn plain(st: &AppState, u: &User, w: &World, p: &Person, list: &[usize]) -> AppResult<Vec<Value>> {
    let (hits, owned) = cards(st, u, w, p, list).await?;
    Ok(hits.iter().filter(|h| owned.shows(u, h)).map(|h| scored(&owned, h, None, None)).collect())
}
async fn busy<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> AppResult<T> {
    tokio::task::spawn_blocking(work).await.map_err(|e| AppError::Internal(e.into()))
}

// ─── Поиск по описанию ───

#[derive(Deserialize)]
struct Asked {
    #[serde(default)]
    q: String,
}
/// Вектор того, чего просили не показывать.
async fn unwanted(st: &AppState, not: &str) -> AppResult<Option<Vec<f32>>> {
    Ok(if not.is_empty() { None } else { meaning::query(st, not).await? })
}
async fn search(
    State(st): State<AppState>,
    Viewer(u): Viewer,
    Query(Asked { q }): Query<Asked>,
    headers: HeaderMap,
) -> AppResult<Json<Value>> {
    let lang = lang(&headers);
    let q = q.trim().to_string();
    // «Без лица» — название, а не просьба: отрицание слушаем, только если сказано и чего хочется
    let (want, not) = Some(find::told(&q)).filter(|t| !t.0.is_empty()).unwrap_or_else(|| (q.clone(), String::new()));
    let Some(vector) = meaning::query(&st, if want.is_empty() { "кино" } else { &want }).await? else {
        return Ok(Json(json!({"ready": false, "items": []})));
    };
    if q.chars().count() < 3 {
        return Ok(Json(json!({"ready": true, "items": []})));
    }
    let against = unwanted(&st, &not).await?;
    let (w, p) = recommend::person(&st, &u).await?;
    let (world, me) = (w.clone(), p.clone());
    let found = busy(move || {
        let asked = find::Asked::new(&world, &want, Some(&vector)).without(&world, &not, against.as_deref());
        find::search(&world, &me, &asked, FOUND)
    })
    .await?;
    let (hits, owned) = cards(&st, &u, &w, &p, &found.iter().map(|f| f.0).collect::<Vec<_>>()).await?;
    let items: Vec<Value> = found
        .iter()
        .zip(&hits)
        .filter(|(_, h)| owned.shows(&u, h))
        .map(|((_, why), h)| scored(&owned, h, shelves::text(&w, why, lang).as_deref(), None))
        .collect();
    Ok(Json(json!({"ready": true, "items": items})))
}

// ─── Знакомство ───

async fn onboarding(State(st): State<AppState>, Viewer(u): Viewer) -> AppResult<Json<Value>> {
    let (w, p) = recommend::person(&st, &u).await?;
    let met: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM taste_state WHERE user_id = $1 AND onboarded_at IS NOT NULL)")
        .bind(u.id)
        .fetch_one(&st.db)
        .await?;
    let needed = !met && p.count() < ACQUAINTED;
    let (world, me) = (w.clone(), p.clone());
    let list = busy(move || find::famous(&world, &me, FAMOUS)).await?;
    let items = plain(&st, &u, &w, &p, &list).await?;
    // Показывать пару тайтлов и спрашивать о вкусе — только сердить
    Ok(Json(json!({"needed": needed && items.len() >= 8, "items": items})))
}

#[derive(Deserialize)]
struct Acquaintance {
    #[serde(default)]
    liked: Vec<Target>,
    #[serde(default)]
    disliked: Vec<Target>,
}
async fn acquaint(State(st): State<AppState>, Viewer(u): Viewer, Body(a): Body<Acquaintance>) -> AppResult<StatusCode> {
    if a.liked.len() + a.disliked.len() > MANY {
        return Err(bad(format!("не больше {MANY} ответов")));
    }
    let mut keys = [vec![], vec![]];
    for (to, from) in keys.iter_mut().zip([a.liked, a.disliked]) {
        for t in from {
            to.push(t.key(&st, &u).await?);
        }
    }
    let [liked, disliked] = keys;
    remember(&st.db, u.id, &disliked, "disliked", true).await?;
    remember(&st.db, u.id, &liked, "liked", true).await?;
    sqlx::query(
        "INSERT INTO taste_state (user_id, onboarded_at) VALUES ($1, now()) ON CONFLICT (user_id) DO UPDATE SET onboarded_at = now()",
    )
    .bind(u.id)
    .execute(&st.db)
    .await?;
    if !liked.is_empty() {
        universe::notice(&st, liked);
    }
    Ok(StatusCode::NO_CONTENT)
}

// ─── Мой вкус ───

async fn portrait(State(st): State<AppState>, Viewer(u): Viewer, headers: HeaderMap) -> AppResult<Json<Value>> {
    Ok(Json(profile(&st, &u, lang(&headers)).await?))
}
async fn profile(st: &AppState, u: &User, lang: Lang) -> AppResult<Value> {
    let (w, p) = recommend::person(st, u).await?;
    let (world, me) = (w.clone(), p.clone());
    let about = busy(move || about::portrait(&world, &me, lang)).await?;
    let mut all: Vec<usize> = about.sides.iter().flat_map(|s| s.examples.iter().copied()).collect();
    all.sort_unstable();
    all.dedup();
    let (hits, owned) = cards(st, u, &w, &p, &all).await?;
    let card = |i: &usize| {
        let h = &hits[all.binary_search(i).ok()?];
        owned.shows(u, h).then(|| scored(&owned, h, None, None))
    };
    let facets: Vec<Value> = about
        .sides
        .iter()
        .map(|s| {
            let examples: Vec<Value> = s.examples.iter().filter_map(card).collect();
            json!({"key": s.key, "kind": s.kind.name(), "name": s.name, "share": s.share, "examples": examples, "muted": s.muted})
        })
        .collect();
    let network = network::admin(st).await?;
    let network = network["state"].as_str().filter(|s| ["on", "learning"].contains(s)).unwrap_or("off");
    Ok(json!({
        "facets": facets,
        "people": about.people.iter().map(|(name, role, count)| json!({"name": name, "role": role, "count": count})).collect::<Vec<_>>(),
        "decades": about.decades.iter().map(|(decade, share)| json!({"decade": decade, "share": share})).collect::<Vec<_>>(),
        "notes": about.notes,
        "signals": p.count(),
        "network": network,
    }))
}

#[derive(Deserialize)]
struct Mute {
    muted: bool,
}
async fn mute(
    State(st): State<AppState>,
    Viewer(u): Viewer,
    Path(key): Path<String>,
    headers: HeaderMap,
    Body(m): Body<Mute>,
) -> AppResult<Json<Value>> {
    let known = key.split_once(':').is_some_and(|(kind, name)| {
        recommend::Facet::ALL.iter().any(|f| f.name() == kind)
            && !name.is_empty()
            && name.chars().count() <= 100
            && !name.contains(char::is_control)
    });
    if !known {
        return Err(AppError::NotFound);
    }
    let key = key.to_lowercase();
    sqlx::query(
        "INSERT INTO taste_state (user_id, muted) VALUES ($1, CASE WHEN $3 THEN ARRAY[$2] ELSE '{}' END) ON CONFLICT (user_id) DO UPDATE SET
            muted = CASE WHEN $3 AND cardinality(taste_state.muted) < 100 THEN array_append(array_remove(taste_state.muted, $2), $2) ELSE array_remove(taste_state.muted, $2) END",
    )
    .bind(u.id)
    .bind(&key)
    .bind(m.muted)
    .execute(&st.db)
    .await?;
    Ok(Json(profile(&st, &u, lang(&headers)).await?))
}
/// Начать заново: история просмотров и оценки остаются на месте, но во вкус больше не идут.
async fn forget(State(st): State<AppState>, Viewer(u): Viewer) -> AppResult<StatusCode> {
    let mut tx = st.db.begin().await?;
    sqlx::query("DELETE FROM feedback WHERE user_id = $1").bind(u.id).execute(&mut *tx).await?;
    sqlx::query("INSERT INTO taste_state (user_id, since) VALUES ($1, now()) ON CONFLICT (user_id) DO UPDATE SET since = now(), muted = '{}', onboarded_at = NULL")
        .bind(u.id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

// ─── Что посмотреть ───

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Request {
    minutes: Option<i64>,
    mood: Option<String>,
    kind: Option<String>,
    with_users: Vec<Uuid>,
    text: Option<String>,
    skip: Vec<Target>,
    available: bool,
}
/// Кто разрешил подбирать кино вместе с ним и сейчас может смотреть.
const WILLING: &str =
    "u.settings->'companions' = 'true' AND u.blocked_at IS NULL AND NOT u.hub_closed AND (u.access_until IS NULL OR u.access_until > now())
    AND (cardinality(u.roles) > 0 OR u.idp_admin)";

async fn companions(State(st): State<AppState>, Viewer(u): Viewer) -> AppResult<Json<Vec<Value>>> {
    if u.guest {
        return Ok(Json(vec![]));
    }
    let rows: Vec<(Uuid, String)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT u.id, u.name FROM users u WHERE {WILLING} AND {MEETS} AND u.id <> $1 ORDER BY lower(u.name), u.id"
    )))
    .bind(u.id)
    .fetch_all(&st.db)
    .await?;
    Ok(Json(rows.into_iter().map(|(id, name)| json!({"id": id, "name": name})).collect()))
}

async fn pick(State(st): State<AppState>, Viewer(u): Viewer, headers: HeaderMap, Body(r): Body<Request>) -> AppResult<Json<Value>> {
    let lang = lang(&headers);
    if r.minutes.is_some_and(|m| !(1..=1000).contains(&m)) {
        return Err(field("minutes", "время — от 1 до 1000 минут"));
    }
    let mood = match r.mood.as_deref() {
        None | Some("any") => None,
        Some(m) => Some(Mood::parse(m).ok_or_else(|| field("mood", "неизвестное настроение"))?),
    };
    let scope = match r.kind.as_deref() {
        None => None,
        Some("movie") => Some(Scope { series: false, anime: Some(false), ..Scope::ALL }),
        Some("series") => Some(Scope { movies: false, anime: Some(false), ..Scope::ALL }),
        Some("anime") => Some(Scope { anime: Some(true), ..Scope::ALL }),
        Some(_) => return Err(field("kind", "вид — movie, series или anime")),
    };
    if r.skip.len() > MANY {
        return Err(bad("слишком длинный список предложенного"));
    }
    let mut others = r.with_users;
    others.retain(|id| *id != u.id);
    others.sort_unstable();
    others.dedup();
    if others.len() > COMPANY {
        return Err(field("withUsers", format!("не больше {COMPANY} человек")));
    }
    // Не разрешивший — всё равно что несуществующий: по ответу не узнать, есть ли такой человек
    let willing: Vec<Uuid> =
        sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT u.id FROM users u WHERE {WILLING} AND {MEETS} AND u.id = ANY($2)")))
            .bind(u.id)
            .bind(&others)
            .fetch_all(&st.db)
            .await?;
    if willing.len() != others.len() {
        return Err(AppError::Missing("такого человека нет, или он не разрешил подбирать вместе с ним"));
    }
    let (w, me) = recommend::person(&st, &u).await?;
    let mut people: Vec<Arc<Person>> = vec![me.clone()];
    for o in User::load(&st.db, &others).await? {
        let (world, p) = recommend::person(&st, &o).await?;
        // Мир успел обновиться между людьми: их оценки не об одном и том же
        if !Arc::ptr_eq(&world, &w) {
            return Err(AppError::Unavailable("каталог обновляется, попробуйте ещё раз".into()));
        }
        people.push(p);
    }
    let mut skip = std::collections::HashSet::new();
    for t in &r.skip {
        match t.key(&st, &u).await {
            Ok(k) => skip.extend(w.at(&k)),
            Err(AppError::NotFound) => {}
            Err(e) => return Err(e),
        }
    }
    let text = r.text.map(|t| t.trim().chars().take(500).collect::<String>()).filter(|t| t.chars().count() >= 3);
    let text = text.map(|t| find::told(&t));
    let vector = match &text {
        Some((want, _)) if !want.is_empty() => meaning::query(&st, want).await?,
        _ => None,
    };
    let against = match &text {
        Some((_, not)) => unwanted(&st, not).await?,
        None => None,
    };
    let wish = find::Wish { minutes: r.minutes, mood, scope, skip, here: r.available };
    let world = w.clone();
    let found = busy(move || {
        let asked = text.map(|(want, not)| find::Asked::new(&world, &want, vector.as_deref()).without(&world, &not, against.as_deref()));
        find::pick(&world, &people, &wish, asked.as_ref())
    })
    .await?;
    let (hits, owned) = cards(&st, &u, &w, &me, &found.iter().map(|f| f.0).collect::<Vec<_>>()).await?;
    let items: Vec<Value> = found
        .iter()
        .zip(&hits)
        .filter(|(_, h)| owned.shows(&u, h))
        .map(|((i, why), h)| scored(&owned, h, why.as_ref().and_then(|r| shelves::text(&w, r, lang)).as_deref(), me.matches(*i)))
        .collect();
    Ok(Json(json!({"items": items})))
}

// ─── Управление ───

async fn admin(State(st): State<AppState>, Admin(_): Admin) -> AppResult<Json<Value>> {
    outcomes(&st.db).await?;
    let weeks: Vec<(chrono::NaiveDate, i64, i64, i64, i64)> = sqlx::query_as(
        "SELECT w::date, count(i.id), count(i.opened_at), count(i.watched_at), count(i.hidden_at)
         FROM generate_series(date_trunc('week', now()) - interval '7 weeks', date_trunc('week', now()), interval '1 week') w
         LEFT JOIN impressions i ON i.shown_at >= w AND i.shown_at < w + interval '1 week' GROUP BY w ORDER BY w",
    )
    .fetch_all(&st.db)
    .await?;
    let quality: Vec<Value> = weeks
        .into_iter()
        .map(|(week, shown, opened, watched, hidden)| json!({"week": week, "shown": shown, "opened": opened, "watched": watched, "hidden": hidden}))
        .collect();
    Ok(Json(json!({"meaning": meaning::about(&st).await?, "network": network::admin(&st).await?, "quality": quality})))
}
async fn model_on(State(st): State<AppState>, Admin(_): Admin) -> AppResult<StatusCode> {
    meaning::enable(&st).await?;
    Ok(StatusCode::ACCEPTED)
}
async fn model_off(State(st): State<AppState>, Admin(_): Admin) -> AppResult<StatusCode> {
    meaning::disable(&st).await?;
    Ok(StatusCode::NO_CONTENT)
}
async fn train(State(st): State<AppState>, Admin(_): Admin) -> AppResult<StatusCode> {
    st.schedule.run(network::TASK)?;
    Ok(StatusCode::ACCEPTED)
}
