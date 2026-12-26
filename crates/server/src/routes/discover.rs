//! Поиск вне библиотеки: тайтл заводится с описанием и сезонами, а видео к нему находится потом.

use std::{
    collections::{HashMap, HashSet},
    sync::LazyLock,
    time::{Duration, Instant},
};

use axum::{
    Json, Router,
    extract::{Query, State},
    response::IntoResponse,
    routing::get,
};
use dalycinema_naming::{normalize, similarity};
use futures_util::{StreamExt, future::join_all, stream::FuturesUnordered};
use regex::Regex;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::sync::Mutex;
use uuid::Uuid;

use super::{
    catalog::{self, Card, VISIBLE},
    live,
};
use crate::{
    AppState, access,
    auth::{User, Viewer},
    error::{AppError, AppResult, Body, bad},
    images,
    library::{self, anime::dubs, spelling},
    metadata::{self, Ask, EpisodeMeta, Hit, TitleMeta, anilist, near_year, same_name, tvmaze, way::Way},
    plugins::info,
    state::ServerSettings,
};

/// Свой каталог среди поставщиков
pub(crate) const LIBRARY: &str = "library";
const SHOWN: usize = 40;
const MAX_SEASONS: i32 = 60;
const MAX_EPISODES: i32 = 3000;

pub fn routes() -> Router<AppState> {
    Router::new().route("/api/discover", get(search).post(add)).route("/api/discover/live", get(search_live))
}

#[derive(Deserialize)]
struct SearchQuery {
    #[serde(default)]
    q: String,
}
async fn search(State(st): State<AppState>, Viewer(u): Viewer, Query(SearchQuery { q }): Query<SearchQuery>) -> AppResult<Json<Value>> {
    let asked = spelling::read(&q);
    let q = asked.text.as_str();
    if q.is_empty() {
        return Ok(Json(json!({"items": []})));
    }
    let s = st.settings().await?;
    let mut found = order(q, look(&st, &s, q, asked.year).await);
    if found.is_empty() {
        found = guess(&st, &s, q, asked.year).await;
    }
    let owned = owned(&st.db, &u, &found.iter().collect::<Vec<_>>()).await?;
    let items: Vec<Value> =
        found.iter().filter(|h| owned.shows(&u, h) && owned.find(h).is_none_or(|k| !k.visible)).map(|h| owned.card(h, None)).collect();
    Ok(Json(json!({"items": items})))
}

/// Запрос с опечаткой или в чужой раскладке: ищем догадки и берём похожее на то, что набрали.
async fn guess(st: &AppState, s: &ServerSettings, q: &str, year: Option<i32>) -> Vec<Hit> {
    let attempts = spelling::attempts(q);
    let near: Vec<_> = attempts.iter().map(|a| spelling::far(&a.text)).collect();
    let guesses = spelling::guesses(q);
    let answers = join_all(guesses.iter().map(|g| look(st, s, g, year))).await;
    let mut lists = [vec![], vec![], vec![]];
    for (to, from) in answers.into_iter().flat_map(|a| a.into_iter().enumerate()) {
        lists[to].extend(from.into_iter().filter(|h| h.all_names().any(|n| near.iter().any(|far| far(n).is_some()))));
    }
    order(q, lists)
}

/// Спрашивает одного поставщика о фильмах и сериалах. Обычные сериалы у TVmaze нужны, только когда нет TMDB.
async fn look_at(st: &AppState, way: &Way, provider: &str, q: &str, year: Option<i32>) -> anyhow::Result<[Vec<Hit>; 3]> {
    let ask = async |kind, anime| {
        let ask = Ask { q, kind, year, anime };
        match (provider, way.tmdb(st)) {
            ("tmdb", Some(t)) => t.search(&ask).await,
            ("anilist", _) => anilist::search(st, &ask).await,
            ("tvmaze", _) if kind == "series" => tvmaze::search(st, &ask).await,
            (p, _) if p.starts_with(info::PREFIX) => info::search(st, way, p, &ask).await,
            _ => Ok(vec![]),
        }
    };
    let anime = provider != "tvmaze";
    let (movies, series) = tokio::try_join!(ask("movie", anime), ask("series", anime))?;
    Ok([movies, series, vec![]])
}
/// Столько находки остальных ждут TMDB: он знает русские названия, а показанное уже не заменить
const TMDB_FIRST: Duration = Duration::from_millis(1500);
/// Дольше человек ждать не станет
const PATIENCE: Duration = Duration::from_secs(12);

/// Тот же поиск потоком: свой сервер, TMDB, AniList и плагины отвечают каждый в своё время.
async fn search_live(
    State(st): State<AppState>,
    Viewer(u): Viewer,
    Query(SearchQuery { q }): Query<SearchQuery>,
) -> AppResult<impl IntoResponse> {
    let (asked, s) = (spelling::read(&q), st.settings().await?);
    let own = |id: &str, name: &str| live::Asker { id: id.into(), name: name.into(), icon: None };
    let mut sources = vec![own("library", &s.server_name)];
    if !asked.text.is_empty() && st.config.catalogs {
        sources.push(if s.tmdb().is_some() { own("tmdb", "TMDB") } else { own("tvmaze", "TVmaze") });
        sources.push(own("anilist", "AniList"));
    }
    if !asked.text.is_empty() {
        sources.extend(info::askers(&st).await);
    }
    Ok(live::stream(move |tell: live::Tell| async move {
        tell.start(&sources).await;
        let mut show = Show { st: &st, u: &u, q: &asked.text, tell: &tell, kept: vec![], total: 0 };
        let started = Instant::now();
        match catalog::found(&st, &u, &asked).await {
            Ok(items) => show.library(items, started.elapsed()).await,
            Err(e) => {
                tracing::error!(error = %e, "live search");
                tell.source("library", "failed", 0, started.elapsed(), Some("внутренняя ошибка сервера".into())).await;
            }
        }
        let way = Way::of_server(&st, &s).await;
        let (stm, set, text) = (&st, &way, asked.text.as_str());
        let mut running: FuturesUnordered<_> = sources[1..]
            .iter()
            .map(|a| async move {
                let id = &a.id;
                let done = tokio::time::timeout(PATIENCE, look_at(stm, set, id, text, asked.year)).await;
                (id.as_str(), done, started.elapsed())
            })
            .collect();
        let (mut waiting, mut hold) = (Vec::new(), s.tmdb().is_some());
        let first = tokio::time::sleep(TMDB_FIRST);
        tokio::pin!(first);
        loop {
            tokio::select! {
                () = &mut first, if hold => hold = false,
                next = running.next() => match next {
                    None => break,
                    Some((id, Ok(Ok(found)), took)) => {
                        hold &= id != "tmdb";
                        // Сам TMDB — впереди тех, кто его ждал
                        waiting.insert(if id == "tmdb" { 0 } else { waiting.len() }, (id, found, took));
                    }
                    Some((id, Ok(Err(e)), took)) => {
                        hold &= id != "tmdb";
                        tracing::warn!(provider = id, error = format!("{e:#}"), "live search failed");
                        // Подробности — в журнале: зрителю в них нет толку, а в тексте бывают адреса
                        tell.source(id, "failed", 0, took, Some("не ответил".into())).await;
                    }
                    Some((id, Err(_), took)) => {
                        hold &= id != "tmdb";
                        tell.source(id, "slow", 0, took, Some("отвечает слишком долго".into())).await;
                    }
                },
            }
            if !hold {
                for (id, found, took) in waiting.drain(..) {
                    show.found(id, found, took).await;
                }
            }
        }
        for (id, found, took) in waiting {
            show.found(id, found, took).await;
        }
        if show.total == 0 && !asked.text.is_empty() {
            let found = guess(&st, &s, &asked.text, asked.year).await;
            for id in sources[1..].iter().map(|a| &a.id) {
                show.hits(id, found.iter().filter(|h| h.provider == *id).cloned().collect(), started.elapsed()).await;
            }
        }
        let total = show.total;
        tell.end(json!({"total": total})).await;
    }))
}
/// Показанное: второй раз тот же тайтл от другого поставщика не приходит.
struct Show<'a> {
    st: &'a AppState,
    u: &'a User,
    q: &'a str,
    tell: &'a live::Tell,
    kept: Vec<Hit>,
    total: usize,
}
impl Show<'_> {
    async fn library(&mut self, items: Vec<Card>, took: Duration) {
        let items: Vec<Value> = items.into_iter().map(own_card).collect();
        if !items.is_empty() {
            self.tell.items("library", &items, took).await;
        }
        self.total += items.len();
        self.tell.source("library", "done", items.len(), took, None).await;
    }
    async fn found(&mut self, id: &str, found: [Vec<Hit>; 3], took: Duration) {
        let count = self.hits(id, order(self.q, found), took).await;
        self.tell.source(id, "done", count, took, None).await;
    }
    async fn hits(&mut self, id: &str, mut found: Vec<Hit>, took: Duration) -> usize {
        found.retain(|h| !self.kept.iter().any(|k| k.kind == h.kind && (same(k, h) || sequel(k, h))));
        let owned = match owned(&self.st.db, self.u, &found.iter().collect::<Vec<_>>()).await {
            Ok(o) => o,
            Err(e) => {
                tracing::error!(error = %e, "live search");
                return 0;
            }
        };
        // То, что уже можно смотреть, пришло от своего сервера
        let shown = |h: &&Hit| owned.shows(self.u, h) && owned.find(h).is_none_or(|k| !k.visible);
        let items: Vec<Value> = found.iter().filter(shown).map(|h| owned.card(h, None)).collect();
        if !items.is_empty() {
            self.tell.items(id, &items, took).await;
        }
        self.kept.extend(found);
        self.total += items.len();
        items.len()
    }
}
/// Тайтл своего сервера в том же виде, что находка вне его.
pub(super) fn own_card(c: Card) -> Value {
    json!({
        "provider": "library", "id": 0, "kind": c.kind, "anime": c.anime, "title": c.title, "originalTitle": c.original_title,
        "year": c.year, "overview": c.overview, "posterUrl": c.poster, "backdropUrl": c.backdrop, "rating": c.rating, "genres": c.genres,
        "titleId": c.id, "available": true, "reason": null, "inList": c.in_list, "myScore": c.my_score, "dub": c.dub,
    })
}

/// Фильмы, сериалы и, без TMDB, обычные сериалы.
async fn look(st: &AppState, s: &ServerSettings, q: &str, year: Option<i32>) -> [Vec<Hit>; 3] {
    let ask = |kind, anime| Ask { q, kind, year, anime };
    let (movies, series, plain) = (ask("movie", true), ask("series", true), ask("series", false));
    let tmdb = s.tmdb_key.as_deref().is_some_and(|k| !k.is_empty());
    let way = &Way::of_server(st, s).await;
    let (a, b, c) = tokio::join!(metadata::search(st, way, &movies), metadata::search(st, way, &series), async {
        // Без ключа TMDB обычные сериалы знает только TVmaze
        if tmdb { vec![] } else { metadata::search(st, way, &plain).await }
    });
    [a, b, c]
}

/// Общий порядок для разных выдач: сначала совпадение названия, потом известность.
fn order(q: &str, lists: [Vec<Hit>; 3]) -> Vec<Hit> {
    let asked = normalize(q);
    let have_tmdb = lists.iter().flatten().any(|h| h.provider == "tmdb");
    let mut all: Vec<(f32, usize, Hit)> = lists
        .into_iter()
        .flat_map(|l| l.into_iter().enumerate())
        .filter_map(|(rank, h)| {
            let name = h.all_names().map(|n| closeness(&asked, &normalize(n))).fold(0.0, f32::max);
            // TMDB ищет и по переводам, которых в ответе нет; остальные на незнакомый запрос отвечают чем попало
            let name = if h.provider == "tmdb" { name.max(0.7) } else { name };
            (name >= 0.6).then_some((name, rank, h))
        })
        .collect();
    // Повторы убираем в пользу TMDB, а среди остальных — в пользу первого сезона
    all.sort_by_key(|(_, _, h)| (h.provider != "tmdb", h.year.unwrap_or(i32::MAX)));
    let mut kept: Vec<(f32, usize, Hit)> = Vec::new();
    for (name, rank, h) in all {
        // Точное совпадение важнее продолжения: «Наруто: Ураганные хроники» — не сезон «Наруто»
        let at = [same, sequel].iter().find_map(|like| kept.iter().position(|(_, _, k)| k.kind == h.kind && like(k, &h)));
        match at {
            // Название из запроса может знать только AniList
            Some(i) => kept[i].0 = kept[i].0.max(name),
            None => kept.push((name, rank, h)),
        }
    }
    let score = |(name, rank, h): &(f32, usize, Hit)| {
        // Чего нет в TMDB, то обычно мелочь: ролики, пилоты, спецпоказы
        let extra = if have_tmdb && h.provider != "tmdb" { 0.4 } else { 0.0 };
        name + fame(h.votes) - extra - (*rank as f32 * 0.01).min(0.2)
    };
    kept.sort_by(|a, b| score(b).total_cmp(&score(a)));
    kept.into_iter().take(SHOWN).map(|k| k.2).collect()
}
fn fame(votes: i64) -> f32 {
    ((votes.max(0) as f32).ln_1p() / 10.0).min(1.0) * 0.5
}
fn closeness(asked: &str, name: &str) -> f32 {
    if asked == name {
        1.0
    } else if name.starts_with(&format!("{asked} ")) {
        0.9
    } else if format!(" {name}").contains(&format!(" {asked}")) {
        0.75
    } else {
        similarity(asked, name) * 0.7
    }
}

fn same(k: &Hit, h: &Hit) -> bool {
    let numbered = |a: &Hit, b: &Hit| a.ids.get(&b.provider).is_some_and(|id| *id == b.id.to_string());
    let shared = k.ids.iter().any(|(base, id)| h.ids.get(base) == Some(id));
    k.provider != h.provider && (shared || numbered(k, h) || numbered(h, k))
        || k.provider != h.provider && near_year(k.year, h.year) && k.all_names().any(|a| h.all_names().any(|b| same_name(a, b)))
}
/// `h` — следующий сезон или довесок к `k`: у AniList это отдельные записи, у TMDB — один сериал.
fn sequel(k: &Hit, h: &Hit) -> bool {
    static SEASON: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^(season \d+|\d+(st|nd|rd|th) season|(final|last) season|part \d+|cour \d+|\d$|第)").expect("regex"));
    let begins = |a: &str, b: &str| {
        let rest = b.strip_prefix(a).and_then(|r| r.strip_prefix(' '));
        !a.is_empty() && rest.is_some_and(|r| k.provider == "tmdb" || SEASON.is_match(r))
    };
    // «無職転生 …» и «無職転生Ⅱ …»: у японских названий общим остаётся первое слово
    let first = |s: &str| s.split(' ').next().filter(|w| w.chars().count() > 2).map(str::to_string);
    let names: Vec<String> = h.all_names().map(normalize).collect();
    let related = |a: &str| k.provider == "tmdb" && h.sequel && first(a).is_some_and(|w| names.iter().any(|b| b.starts_with(&w)));
    h.provider == "anilist" && k.anime && k.all_names().map(normalize).any(|a| related(&a) || names.iter().any(|b| begins(&a, b)))
}

type Ids = [Option<i64>; 3];
fn ids(provider: &str, id: i64) -> Ids {
    ["tmdb", "anilist", "tvmaze"].map(|p| (p == provider).then_some(id))
}

#[derive(sqlx::FromRow)]
struct Known {
    id: Uuid,
    visible: bool,
    /// Описание только что обновлялось
    fresh: bool,
}
/// Заведённый тайтл: по номеру провайдера, а если его номера у тайтла нет — по названию и году.
async fn known<'a>(
    db: &PgPool,
    kind: &str,
    [tmdb, anilist, tvmaze]: Ids,
    names: impl Iterator<Item = &'a str>,
    year: Option<i32>,
) -> sqlx::Result<Option<Known>> {
    let names: Vec<String> = names.map(normalize).filter(|n| !n.is_empty()).collect();
    let same = "coalesce((t.kind = $1 AND t.tmdb_id = $2) OR t.anilist_id = $3 OR t.tvmaze_id = $4, false)";
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT t.id, {VISIBLE} AS visible, coalesce(t.metadata_at > now() - interval '1 day', false) AS fresh FROM titles t
         WHERE {same} OR (t.kind = $1 AND t.search_names && $5 AND abs(t.year - $6) <= 1
            AND ($2::bigint IS NULL OR t.tmdb_id IS NULL) AND ($3::bigint IS NULL OR t.anilist_id IS NULL) AND ($4::bigint IS NULL OR t.tvmaze_id IS NULL))
         ORDER BY {same} DESC, 2 DESC LIMIT 1"
    ))).bind(kind).bind(tmdb).bind(anilist).bind(tvmaze).bind(names).bind(year).fetch_optional(db).await
}

/// Заведённые тайтлы из длинной выдачи — одним запросом. Правила те же, что у `known`.
pub(crate) struct Owned(Vec<OwnedRow>, HashMap<Uuid, usize>, HashMap<Uuid, dubs::Mark>);
#[derive(sqlx::FromRow)]
pub(crate) struct OwnedRow {
    pub id: Uuid,
    pub visible: bool,
    /// Доступ человека этот тайтл пускает
    open: bool,
    kind: String,
    tmdb_id: Option<i64>,
    anilist_id: Option<i64>,
    tvmaze_id: Option<i64>,
    external_ids: sqlx::types::Json<dalycinema_plugin::Ids>,
    search_names: Vec<String>,
    year: Option<i32>,
}
pub(crate) async fn owned(db: &PgPool, u: &User, hits: &[&Hit]) -> sqlx::Result<Owned> {
    let (mut names, mut numbers) = (HashSet::new(), [vec![], vec![], vec![]]);
    // Своё находится по id: искать его ещё и по названиям незачем
    for h in hits.iter().filter(|h| ours(h).is_none()) {
        names.extend(h.all_names().map(normalize).filter(|n| !n.is_empty()));
        ids(&h.provider, h.id).into_iter().zip(&mut numbers).for_each(|(id, list)| list.extend(id));
    }
    let [tmdb, anilist, tvmaze] = numbers;
    let rows: Vec<OwnedRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT t.id, {VISIBLE} AS visible, {} AS open, t.kind, t.tmdb_id, t.anilist_id, t.tvmaze_id, t.external_ids, t.search_names, t.year FROM titles t
         WHERE t.tmdb_id = ANY($1) OR t.anilist_id = ANY($2) OR t.tvmaze_id = ANY($3) OR t.search_names && $4 OR t.id = ANY($5)
         ORDER BY 2 DESC, t.id",
        u.sees()
    )))
    .bind(tmdb)
    .bind(anilist)
    .bind(tvmaze)
    .bind(names.into_iter().collect::<Vec<_>>())
    .bind(hits.iter().filter_map(|h| ours(h)).collect::<Vec<_>>())
    .fetch_all(db)
    .await?;
    let places = rows.iter().enumerate().map(|(i, r)| (r.id, i)).collect();
    let marks = dubs::marks(db, u, &rows.iter().map(|r| r.id).collect::<Vec<_>>()).await?;
    Ok(Owned(rows, places, marks))
}
/// Находка взята из своего каталога, и её тайтл известен точно.
fn ours(h: &Hit) -> Option<Uuid> {
    h.ids.get(LIBRARY)?.parse().ok()
}
impl Owned {
    pub(crate) fn find(&self, h: &Hit) -> Option<&OwnedRow> {
        if let Some(id) = ours(h) {
            return self.0.get(*self.1.get(&id)?);
        }
        let own = |r: &OwnedRow| match h.provider.as_str() {
            "tmdb" => r.tmdb_id,
            "anilist" => r.anilist_id,
            "tvmaze" => r.tvmaze_id,
            p => r.external_ids.get(p).map(|ext| info::number(p, ext)),
        };
        let number = |r: &&OwnedRow| own(r) == Some(h.id) && (h.provider != "tmdb" || r.kind == h.kind);
        self.0.iter().find(number).or_else(|| {
            let near = |r: &OwnedRow| r.year.zip(h.year).is_some_and(|(a, b)| (a - b).abs() <= 1);
            let mut like = self.0.iter().filter(|r| r.kind == h.kind && own(r).is_none() && near(r)).peekable();
            // Названия чистятся, только если есть с чем сравнивать: находок на витрине сотни
            like.peek()?;
            let names: Vec<String> = h.all_names().map(normalize).filter(|n| !n.is_empty()).collect();
            like.find(|r| r.search_names.iter().any(|n| names.contains(n)))
        })
    }
    /// Можно ли включить прямо сейчас.
    pub(super) fn here(&self, h: &Hit) -> bool {
        self.find(h).is_some_and(|k| k.visible)
    }
    /// Можно ли показать находку: у заведённых решает их метка, у остальных — проверка провайдера.
    pub(crate) fn shows(&self, u: &User, h: &Hit) -> bool {
        self.find(h).map_or_else(|| u.sees_unknown(h.certified), |k| k.open)
    }
    /// Что из этого человек уже начал, посмотрел или отметил: перенесённое из чужих списков — тоже.
    pub(super) async fn begun(&self, db: &PgPool, u: &User) -> sqlx::Result<HashSet<Uuid>> {
        let ids: Vec<Uuid> = self.0.iter().map(|r| r.id).collect();
        let sql = format!("SELECT t.id FROM unnest($1::uuid[]) t (id) WHERE {}", super::filters::begun_by(u));
        Ok(sqlx::query_scalar(sqlx::AssertSqlSafe(sql)).bind(ids).fetch_all(db).await?.into_iter().collect())
    }
    /// Карточка тайтла, который может лежать на сервере, а может и нет.
    pub(super) fn card(&self, h: &Hit, reason: Option<&str>) -> Value {
        let have = self.find(h);
        let mut v = json!(h);
        v["titleId"] = json!(have.map(|k| k.id));
        v["available"] = json!(have.is_some_and(|k| k.visible));
        v["reason"] = json!(reason);
        v["dub"] = json!(have.and_then(|k| self.2.get(&k.id)));
        v
    }
}

#[derive(Deserialize)]
struct Pick {
    provider: String,
    id: i64,
    kind: String,
    #[serde(default)]
    anime: bool,
}
async fn add(State(st): State<AppState>, Viewer(u): Viewer, Body(p): Body<Pick>) -> AppResult<Json<Value>> {
    let id = adopt(&st, p).await?;
    access::title(&st.db, &u, id).await?;
    Ok(Json(json!({"id": id})))
}
/// По одному: второй такой же запрос дождётся первого и вернёт готовое
static ONE: Mutex<()> = Mutex::const_new(());

/// Заводит тайтл по одной карточке, без похода к провайдеру: описание придёт своей задачей. Второе — завели ли только что.
pub(crate) async fn register(st: &AppState, h: &Hit) -> AppResult<(Uuid, bool)> {
    let _one = ONE.lock().await;
    let own = ids(&h.provider, h.id);
    if let Some(k) = known(&st.db, &h.kind, own, h.all_names(), h.year).await? {
        return Ok((k.id, false));
    }
    let mut names: Vec<String> = h.all_names().map(normalize).filter(|n| !n.is_empty()).collect();
    names.sort_unstable();
    names.dedup();
    let poster = match &h.poster_url {
        // Сама картинка скачается, когда на неё посмотрят
        Some(url) => images::reserve(st, url).await.ok(),
        None => None,
    };
    let id = sqlx::query_scalar(
        "INSERT INTO titles (kind, anime, title, original_title, search_names, year, rating, genres, poster_id, tmdb_id, anilist_id, tvmaze_id, opened_at)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12, now()) RETURNING id",
    )
    .bind(&h.kind)
    .bind(h.anime)
    .bind(&h.title)
    .bind(&h.original_title)
    .bind(names)
    .bind(h.year)
    .bind(h.rating)
    .bind(&h.genres)
    .bind(poster)
    .bind(own[0])
    .bind(own[1])
    .bind(own[2])
    .fetch_one(&st.db)
    .await?;
    Ok((id, true))
}

/// Описывает заведённый тайтл сразу, со всеми сезонами и сериями. Видимый в каталоге не трогает: его ведут файлы.
pub(crate) async fn describe(st: &AppState, title: Uuid) -> AppResult<()> {
    type Row = (String, bool, Option<i64>, Option<i64>, Option<i64>);
    let (kind, anime, tmdb, anilist, tvmaze): Row =
        sqlx::query_as("SELECT kind, anime, tmdb_id, anilist_id, tvmaze_id FROM titles WHERE id = $1")
            .bind(title)
            .fetch_one(&st.db)
            .await?;
    let own = [("tmdb", tmdb), ("anilist", anilist), ("tvmaze", tvmaze)].into_iter().find_map(|(p, id)| Some((p.to_string(), id?)));
    if let Some((provider, id)) = own {
        adopt(st, Pick { provider, id, kind, anime }).await?;
    }
    Ok(())
}

async fn adopt(st: &AppState, p: Pick) -> AppResult<Uuid> {
    let plugin = p.provider.starts_with(info::PREFIX);
    if !plugin && !info::BUILT_IN.iter().any(|b| b.0 == p.provider) {
        return Err(bad("неизвестный источник"));
    }
    if !["movie", "series"].contains(&p.kind.as_str()) {
        return Err(bad("неизвестный вид"));
    }
    let _one = ONE.lock().await;
    if plugin && let Some(id) = info::owner(st, &p.provider, p.id).await? {
        return Ok(id);
    }
    let mut have = known(&st.db, &p.kind, ids(&p.provider, p.id), std::iter::empty(), None).await?;
    if let Some(k) = have.as_ref().filter(|k| k.visible || k.fresh) {
        return Ok(k.id);
    }
    let m = match load(st, &st.settings().await?, &p).await {
        Ok(m) => m,
        Err(e) => {
            tracing::warn!(provider = p.provider, id = p.id, error = format!("{e:#}"), "cannot load title");
            return match have {
                Some(k) => Ok(k.id),
                None => Err(AppError::Unavailable("не получилось получить описание, попробуйте ещё раз".into())),
            };
        }
    };
    let title = m.title.clone().or(m.original_title.clone()).ok_or_else(|| bad("у этого тайтла нет названия"))?;
    let names: Vec<String> = [&title].into_iter().chain(&m.original_title).chain(&m.native_title).map(|n| normalize(n)).collect();
    let own = [m.tmdb, m.anilist, m.tvmaze];
    if have.is_none() {
        have = known(&st.db, &p.kind, own, names.iter().map(String::as_str), m.year).await?;
    }
    if let Some(k) = have.as_ref().filter(|k| k.visible) {
        return Ok(k.id);
    }
    let mut tx = st.db.begin().await?;
    let id = match have {
        Some(k) => k.id,
        None => sqlx::query_scalar("INSERT INTO titles (kind, anime, title, search_names, year, tmdb_id, anilist_id, tvmaze_id, opened_at) VALUES ($1,$2,$3,$4,$5,$6,$7,$8, now()) RETURNING id")
            .bind(&p.kind).bind(p.anime).bind(title).bind(names).bind(m.year).bind(own[0]).bind(own[1]).bind(own[2]).fetch_one(&mut *tx).await?,
    };
    let seasons: HashSet<i32> = m.episodes.iter().map(|e| e.season).filter(|n| (1..=MAX_SEASONS).contains(n)).collect();
    sqlx::query("INSERT INTO seasons (title_id, number) SELECT $1, n FROM unnest($2::int[]) n ON CONFLICT DO NOTHING")
        .bind(id)
        .bind(seasons.into_iter().collect::<Vec<_>>())
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    metadata::store::title(st, id, m, false).await?;
    sqlx::query("UPDATE titles SET metadata_at = now() WHERE id = $1").bind(id).execute(&st.db).await?;
    // Плагины дополнят описание, но ждать их незачем
    if !info::askers(st).await.is_empty() {
        library::queue_metadata(&st.db, id, json!({})).await?;
    }
    Ok(id)
}

async fn load(st: &AppState, s: &ServerSettings, p: &Pick) -> anyhow::Result<TitleMeta> {
    let all: Vec<i32> = (1..=MAX_SEASONS).collect();
    let way = &Way::of_server(st, s).await;
    let mut m = metadata::fetch(st, way, &p.provider, p.id, &p.kind, &all, 0).await?;
    if p.provider == "anilist" {
        if let Some(found) = metadata::twin(st, way, &m, &p.kind, &all).await {
            m = found;
        }
    } else {
        metadata::with_anilist(st, &mut m, &p.kind).await;
    }
    if let Some(anilist) = m.anilist.filter(|_| m.tmdb.is_some()) {
        match metadata::divide(st, &m, anilist).await {
            Ok(Some(divided)) => m = divided,
            Ok(None) => {}
            Err(e) => {
                // Без номера AniList и обновление описания сезоны делить не станет: счёт останется один
                tracing::warn!(error = format!("{e:#}"), "AniList did not answer");
                m.anilist = None;
            }
        }
    }
    if m.tmdb.is_none() && m.anilist.is_some() {
        number_episodes(&mut m);
    }
    Ok(m)
}

/// AniList знает число серий, но называет не все: недостающие заводятся без названий.
fn number_episodes(m: &mut TitleMeta) {
    let named: HashSet<(i32, i32)> = m.episodes.iter().map(|e| (e.season, e.number)).collect();
    for s in m.seasons.iter().filter(|s| s.number > 0) {
        let missing = (1..=s.episode_count.min(MAX_EPISODES)).filter(|n| !named.contains(&(s.number, *n)));
        m.episodes.extend(missing.map(|number| EpisodeMeta { season: s.number, number, ..EpisodeMeta::default() }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metadata::SeasonMeta;

    fn hit(provider: &str, id: i64, names: &[&str], year: i32, votes: i64) -> Hit {
        Hit {
            provider: provider.into(),
            id,
            kind: "series".into(),
            title: names[0].into(),
            original_title: names.get(1).map(|s| s.to_string()),
            year: Some(year),
            anime: provider != "tvmaze",
            names: names.iter().skip(2).map(|s| s.to_string()).collect(),
            sequel: names[0].contains("Season"),
            votes,
            ..Hit::default()
        }
    }
    fn shown(q: &str, tmdb: Vec<Hit>, anilist: Vec<Hit>) -> Vec<(String, i64)> {
        order(q, [tmdb, anilist, vec![]]).into_iter().map(|h| (h.provider, h.id)).collect()
    }

    #[test]
    fn one_title_from_two_providers() {
        let tmdb = vec![hit("tmdb", 1, &["Станция Сайто", "斉藤の駅"], 2023, 900)];
        let anilist = vec![
            hit("anilist", 12, &["Saito Station Season 2", "Saitou no Eki 2nd Season", "斉藤の駅 第2期"], 2026, 90_000),
            hit("anilist", 11, &["Saito Station", "Saitou no Eki", "斉藤の駅"], 2023, 200_000),
            hit("anilist", 13, &["Night Saito", "Yoru no Saitou", "夜の斉藤"], 2010, 500),
        ];
        assert_eq!(shown("saito", tmdb, anilist.clone()), [("tmdb".into(), 1), ("anilist".into(), 13)]);
        // Без TMDB сезоны всё равно не плодятся
        assert_eq!(shown("saito", vec![], anilist), [("anilist".into(), 11), ("anilist".into(), 13)]);
    }

    #[test]
    fn exact_and_famous_go_first() {
        let tmdb = vec![
            hit("tmdb", 1, &["Маяк на краю"], 2001, 3),
            hit("tmdb", 2, &["Маяк"], 1950, 2),
            hit("tmdb", 3, &["Маяк"], 2019, 5000),
            hit("tmdb", 4, &["Большой маяк"], 2015, 40),
        ];
        let ids: Vec<i64> = shown("маяк", tmdb, vec![hit("anilist", 9, &["Kochka"], 2000, 900_000)]).into_iter().map(|x| x.1).collect();
        assert_eq!(ids, [3, 2, 1, 4]);
    }

    #[test]
    fn nameless_episodes_are_listed() {
        let mut m = TitleMeta {
            seasons: vec![
                SeasonMeta { number: 0, episode_count: 2, ..Default::default() },
                SeasonMeta { number: 1, episode_count: 3, ..Default::default() },
            ],
            episodes: vec![EpisodeMeta { season: 1, number: 2, title: Some("Туннель".into()), ..Default::default() }],
            ..Default::default()
        };
        number_episodes(&mut m);
        let mut list: Vec<(i32, i32)> = m.episodes.iter().map(|e| (e.season, e.number)).collect();
        list.sort_unstable();
        assert_eq!(list, [(1, 1), (1, 2), (1, 3)]);
    }
}
