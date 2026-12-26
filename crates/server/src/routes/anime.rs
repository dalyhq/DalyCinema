//! Раздел «Аниме»: расписание, сезоны, случайное, и сведения о тайтле.

use std::collections::{HashMap, HashSet};

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::HeaderMap,
    routing::get,
};
use chrono::{DateTime, Datelike, Days, TimeDelta, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{
    anime_season,
    catalog::{Card, SEEN, VISIBLE, cards, my_status, unvoiced, visible},
    discover::{own_card, owned},
    explore,
};
use crate::{
    AppState, access,
    auth::{User, Viewer},
    error::{AppError, AppResult, bad, field},
    images::url,
    library::{
        anime::{self, WAIT, dubs},
        recommend,
    },
    metadata::{Hit, anilist, feed::List},
    say::{Lang, lang},
};

pub fn routes() -> Router<AppState> {
    Router::new().route("/api/anime/dubs", get(my_dubs)).route("/api/titles/{id}/anime", get(about))
}
/// То, что без внешних каталогов не работает.
pub fn outside() -> Router<AppState> {
    Router::new()
        .route("/api/anime/schedule", get(schedule))
        .route("/api/anime/season", get(season))
        .route("/api/anime/random", get(random))
}

// ─── Расписание ───

#[derive(Deserialize)]
struct Period {
    from: DateTime<Utc>,
    to: DateTime<Utc>,
}
/// Неделю задаёт браузер мигами: сервер не знает часов зрителя.
async fn schedule(State(st): State<AppState>, Viewer(u): Viewer, Query(q): Query<Period>) -> AppResult<Json<Value>> {
    if q.to <= q.from || q.to - q.from > TimeDelta::days(8) {
        return Err(bad("период — не больше недели"));
    }
    // Дальше года расписания нет, а чужие дни забили бы память
    if (q.from - Utc::now()).num_days().abs() > 370 {
        return Ok(Json(json!({"ready": true, "items": []})));
    }
    let last = (q.to - TimeDelta::seconds(1)).date_naive();
    let days = (0..10).filter_map(|n| q.from.date_naive().checked_add_days(Days::new(n))).take_while(|d| *d <= last).collect();
    let s = st.settings().await?;
    let (mut all, ready) = anime::airing(&st, &s, days).await?;
    all.retain(|a| a.at >= q.from && a.at < q.to);

    // Наш тайтл узнаём по записи любого сезона, а если о них ещё не спрашивали — как на витрине
    let hits: Vec<&Hit> = all.iter().flat_map(|a| [Some(&a.hit), a.local.as_ref()]).flatten().collect();
    let own = owned(&st.db, &u, &hits).await?;
    let seasons: HashMap<i64, Uuid> = sqlx::query_as::<_, (i64, Uuid)>(
        "SELECT DISTINCT ON (anilist_id) anilist_id, title_id FROM anime_seasons WHERE anilist_id = ANY($1) ORDER BY anilist_id, ord DESC",
    )
    .bind(all.iter().map(|a| a.anilist).collect::<Vec<_>>())
    .fetch_all(&st.db)
    .await?
    .into_iter()
    .collect();
    let title = |a: &anime::Airing| {
        seasons.get(&a.anilist).copied().or_else(|| own.find(&a.hit).or_else(|| own.find(a.local.as_ref()?)).map(|r| r.id))
    };
    let mut ids: Vec<Uuid> = all.iter().filter_map(title).collect();
    ids.sort_unstable();
    ids.dedup();
    let mine: HashMap<Uuid, Card> = cards(&st.db, &u, &ids).await?.into_iter().map(|c| (c.id, c)).collect();
    let set = async |cond: &str| -> sqlx::Result<HashSet<Uuid>> {
        let sql = format!("SELECT t.id FROM titles t WHERE t.id = ANY($1) AND {cond}");
        Ok(sqlx::query_scalar(sqlx::AssertSqlSafe(sql)).bind(&ids).fetch_all(&st.db).await?.into_iter().collect())
    };
    let followed = set("EXISTS (SELECT 1 FROM follows f WHERE f.title_id = t.id)").await?;
    let shown = set(VISIBLE).await?;
    let mut items = Vec::new();
    for a in &all {
        let (item, want, here) = match title(a) {
            Some(id) => {
                // Тайтл закрыт для человека — его нет и в расписании
                let Some(c) = mine.get(&id) else { continue };
                let status = c.my_status.as_deref();
                let want =
                    c.in_list && status != Some("dropped") || matches!(status, Some("watching" | "planned")) || followed.contains(&id);
                let here = shown.contains(&id) && has(&st, id, a.anilist, a.episode).await?;
                let mut item = own_card(c.clone());
                item["available"] = json!(shown.contains(&id));
                (item, want, here)
            }
            None if u.sees_unknown(false) => (own.card(a.local.as_ref().unwrap_or(&a.hit), None), false, false),
            None => continue,
        };
        items.push(json!({"airsAt": a.at, "episode": a.episode, "format": a.format, "item": item, "mine": want, "here": here}));
    }
    Ok(Json(json!({"ready": ready, "items": items})))
}
/// Есть ли на сервере эта серия.
async fn has(st: &AppState, title: Uuid, anilist: i64, n: i32) -> sqlx::Result<bool> {
    let Some((id, ..)) = anime::locate(&st.db, title, anilist, n).await? else { return Ok(false) };
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM file_episodes fe JOIN files f ON f.id = fe.file_id AND f.kind = 'video' AND f.state = 'matched' AND NOT f.missing WHERE fe.episode_id = $1)",
    )
    .bind(id)
    .fetch_one(&st.db)
    .await
}

// ─── Сезоны ───

const SEASONS: [&str; 4] = ["WINTER", "SPRING", "SUMMER", "FALL"];

#[derive(Deserialize)]
struct Season {
    season: Option<String>,
    year: Option<i32>,
    sort: Option<String>,
    format: Option<String>,
    page: Option<i64>,
}
async fn season(State(st): State<AppState>, Viewer(u): Viewer, Query(q): Query<Season>, headers: HeaderMap) -> AppResult<Json<Value>> {
    let (now, year) = explore::season(Utc::now().date_naive());
    let season = match q.season.as_deref().filter(|s| !s.is_empty()) {
        Some(s) => {
            *SEASONS.iter().find(|x| x.eq_ignore_ascii_case(s)).ok_or_else(|| field("season", "сезон — winter, spring, summer или fall"))?
        }
        None => now,
    };
    let year = q.year.unwrap_or(year);
    if !(1950..=Utc::now().year() + 2).contains(&year) {
        return Err(field("year", "за этот год сезонов нет"));
    }
    let formats = match q.format.as_deref().unwrap_or_default() {
        "" => "TV, TV_SHORT, ONA, OVA, SPECIAL, MOVIE",
        "tv" => "TV, TV_SHORT",
        "movie" => "MOVIE",
        "ova" => "ONA, OVA, SPECIAL",
        _ => return Err(field("format", "формат — tv, movie или ova")),
    };
    let sort = match q.sort.as_deref().unwrap_or_default() {
        "" | "popular" => "POPULARITY_DESC",
        "rating" => "SCORE_DESC",
        "taste" => return taste(&st, &u, (season, year), formats, lang(&headers)).await,
        _ => return Err(field("sort", "сортировка — popular, rating или taste")),
    };
    let page = q.page.unwrap_or(1).clamp(1, 50);
    let choice = anilist::Choice { sort, season: Some((season, year)), formats, page, ..Default::default() };
    let s = st.settings().await?;
    let found = st.feeds.get(&st, &s, List::Anime(choice)).await;
    let hits: Vec<&Hit> = found.hits.iter().filter(|h| h.poster_url.is_some()).collect();
    let own = owned(&st.db, &u, &hits).await?;
    let items: Vec<Value> = hits.into_iter().filter(|h| own.shows(&u, h)).map(|h| own.card(h, None)).collect();
    Ok(Json(json!({"title": "", "season": season.to_lowercase(), "year": year, "items": items, "page": page, "pages": found.pages.max(1)})))
}

/// Весь сезон сразу, по вкусу человека. Вкус ещё неизвестен — самое популярное.
async fn taste(st: &AppState, u: &User, (season, year): (&'static str, i32), formats: &'static str, lang: Lang) -> AppResult<Json<Value>> {
    let s = st.settings().await?;
    let hits = anime_season::whole(st, &s, anilist::Choice { season: Some((season, year)), formats, ..Default::default() }).await;
    let (w, p) = recommend::person(st, u).await?;
    let list = match anime_season::fitting(st, u, &w, &p, hits.clone(), lang).await? {
        Some(list) => list,
        None => explore::plain(hits),
    };
    let own = owned(&st.db, u, &list.iter().map(|x| &x.0).collect::<Vec<_>>()).await?;
    let shown = list.iter().filter(|x| own.shows(u, &x.0));
    let items: Vec<Value> = shown.map(|(h, why, part)| explore::scored(&own, h, why.as_deref(), *part)).collect();
    Ok(Json(json!({"title": "", "season": season.to_lowercase(), "year": year, "items": items, "page": 1, "pages": 1})))
}

// ─── Своя озвучка ───

/// Любимые студии и та, которую стоит в них предложить.
async fn my_dubs(State(st): State<AppState>, Viewer(u): Viewer) -> AppResult<Json<Value>> {
    let named = |(id, name): (Uuid, String)| json!({"id": id, "name": name});
    let studios: Vec<(Uuid, String)> = sqlx::query_as("SELECT id, name FROM studios WHERE id = ANY($1) ORDER BY array_position($1, id)")
        .bind(u.settings().audio_studios)
        .fetch_all(&st.db)
        .await?;
    let suggest = dubs::suggest(&st.db, &u).await?.map(named);
    Ok(Json(json!({"studios": studios.into_iter().map(named).collect::<Vec<_>>(), "suggest": suggest})))
}

// ─── Случайное ───

/// Своё, чего человек ещё не видел; нечего выбрать — из популярного.
async fn random(State(st): State<AppState>, Viewer(u): Viewer) -> AppResult<Json<Value>> {
    let id: Option<Uuid> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT id FROM (SELECT t.id, {} AS status, opinion(coalesce(ut.liked, 0::smallint), ut.score, ut.status) AS opinion FROM titles t {SEEN} WHERE t.anime AND {}) x
         WHERE opinion >= 0 AND (status IS NULL OR status IN ('planned', 'paused')) ORDER BY random() LIMIT 1",
        my_status(true),
        visible(&u)
    )))
    .bind(u.id)
    .fetch_optional(&st.db)
    .await?;
    if let Some(id) = id
        && let Some(card) = cards(&st.db, &u, &[id]).await?.pop()
    {
        return Ok(Json(own_card(card)));
    }
    let s = st.settings().await?;
    let mut lucky = [0; 2];
    getrandom::fill(&mut lucky)?;
    let choice = anilist::Choice { page: 1 + i64::from(lucky[0] % 5), ..Default::default() };
    let found = st.feeds.get(&st, &s, List::Anime(choice)).await;
    let hits: Vec<&Hit> = found.hits.iter().collect();
    let own = owned(&st.db, &u, &hits).await?;
    let open: Vec<&Hit> = hits.into_iter().filter(|h| h.poster_url.is_some() && own.shows(&u, h)).collect();
    if open.is_empty() {
        return Err(AppError::Missing("сейчас выбрать не из чего"));
    }
    Ok(Json(own.card(open[usize::from(lucky[1]) % open.len()], None)))
}

// ─── Страница тайтла ───

async fn about(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>) -> AppResult<Json<Value>> {
    access::title(&st.db, &u, id).await?;
    anime::refresh(&st, id, WAIT).await?;
    Ok(Json(view(&st, &u, id).await?))
}
/// То, что уже известно; устаревшее обновится в фоне. `null` — не аниме или о нём ещё не спрашивали.
pub async fn info(st: &AppState, u: &User, id: Uuid) -> AppResult<Value> {
    view(st, u, id).await
}
/// Имя без порядка слов: «Рин Асакура» и «Асакура Рин» — одно и то же.
fn same(name: &str) -> String {
    let name = name.to_lowercase();
    let mut words: Vec<&str> = name.split_whitespace().collect();
    words.sort_unstable();
    words.join(" ")
}
async fn view(st: &AppState, u: &User, id: Uuid) -> AppResult<Value> {
    let anilist: Option<i64> =
        sqlx::query_scalar("SELECT anilist_id FROM titles WHERE id = $1 AND anime").bind(id).fetch_optional(&st.db).await?.flatten();
    let Some(anilist) = anilist else { return Ok(Value::Null) };
    let (about, stale) = anime::known(&st.db, anilist).await?;
    if stale && about.is_some() {
        let st = st.clone();
        tokio::spawn(async move {
            if let Err(e) = anime::refresh(&st, id, std::time::Duration::ZERO).await {
                tracing::warn!(error = %e, "cannot refresh anime details");
            }
        });
    }
    let Some(about) = about else { return Ok(Value::Null) };
    let seasons = about["seasons"].as_array().map(Vec::as_slice).unwrap_or_default();
    let Some(first) = seasons.first() else { return Ok(Value::Null) };
    let keys: Vec<&str> = first["characters"].as_array().into_iter().flatten().filter_map(|c| c["actor"]["key"].as_str()).collect();
    // Страница человека есть только у того, кто уже в титрах здесь
    let people: HashMap<String, Uuid> = sqlx::query_as::<_, (String, Uuid)>(sqlx::AssertSqlSafe(format!(
        "SELECT p.key, p.id FROM people p WHERE p.key = ANY($1) AND EXISTS (SELECT 1 FROM credits c JOIN titles t ON t.id = c.title_id WHERE c.person_id = p.id AND {})",
        visible(u)
    )))
    .bind(keys)
    .fetch_all(&st.db)
    .await?
    .into_iter()
    .collect();
    // Провайдер каталога пишет того же актёра по-русски, а персонажа — так же: по нему и узнаём
    let voices: HashMap<String, (Uuid, String, Option<Uuid>)> = sqlx::query_as::<_, (String, Uuid, String, Option<Uuid>)>(
        "SELECT c.role, p.id, p.name, p.photo_id FROM credits c JOIN people p ON p.id = c.person_id WHERE c.title_id = $1 AND c.role <> '' ORDER BY c.ord DESC",
    )
    .bind(id)
    .fetch_all(&st.db)
    .await?
    .into_iter()
    .map(|(role, id, name, photo)| (same(unvoiced(&role)), (id, name, photo)))
    .collect();
    let characters: Vec<Value> = first["characters"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|c| {
            let actor =
                c["actor"]["key"].as_str().map(|key| match (people.get(key), voices.get(&same(c["name"].as_str().unwrap_or("")))) {
                    (None, Some((id, name, photo))) => {
                        let photo = url(*photo).map_or_else(|| c["actor"]["photoUrl"].clone(), |u| json!(u));
                        json!({"personId": id, "name": name, "photoUrl": photo})
                    }
                    (known, _) => json!({"personId": known, "name": c["actor"]["name"], "photoUrl": c["actor"]["photoUrl"]}),
                });
            json!({"name": c["name"], "imageUrl": c["imageUrl"], "main": c["main"], "actor": actor})
        })
        .collect();
    let now = Utc::now().timestamp();
    let soon = seasons.iter().filter_map(|s| Some((s, s["next"]["at"].as_i64().filter(|at| *at > now)?))).min_by_key(|x| x.1);
    let next = match soon {
        Some((s, at)) => {
            let n = s["next"]["episode"].as_i64().unwrap_or(0) as i32;
            // Номер — как в нашем списке серий. Её самой там ещё может не быть: тогда она идёт за предыдущей
            let entry = s["anilist"].as_i64().unwrap_or(0);
            let place = match anime::locate(&st.db, id, entry, n).await? {
                None if n > 1 => anime::locate(&st.db, id, entry, n - 1).await?.map(|p| (p.1, p.2 + 1)),
                found => found.map(|p| (p.1, p.2)),
            };
            let (season, episode) = place.map_or((None, n), |p| (Some(p.0), p.1));
            Some(json!({"airsAt": DateTime::from_timestamp(at, 0), "season": season, "episode": episode}))
        }
        None => None,
    };
    let is = |s: &Value, status: &str| s["status"] == status;
    let status = ["RELEASING", "HIATUS"]
        .into_iter()
        .find(|x| seasons.iter().any(|s| is(s, x)))
        .map_or_else(|| seasons.iter().rev().find(|s| !is(s, "NOT_YET_RELEASED")).unwrap_or(first)["status"].clone(), |s| json!(s));
    // Вышло всё, но следующий сезон уже объявлен
    let announced = seasons.len() > 1 && seasons.last().is_some_and(|s| is(s, "NOT_YET_RELEASED"));
    let fillers: i64 =
        sqlx::query_scalar("SELECT count(*) FROM episodes WHERE title_id = $1 AND (filler OR recap)").bind(id).fetch_one(&st.db).await?;
    Ok(json!({
        "format": first["format"], "source": first["source"], "status": status, "announced": announced, "studios": first["studios"],
        "episodes": first["episodes"], "next": next, "characters": characters, "fillers": fillers, "malId": first["mal"], "anilistId": anilist,
    }))
}
