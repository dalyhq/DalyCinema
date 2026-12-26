//! Раздачи для тайтла: запросы ступенями и ручной поиск администратора с причинами отказа.

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use axum::{
    Json, Router,
    extract::{Path, Query as Params, State},
    response::IntoResponse,
    routing::get,
};
use dalycinema_naming::{DubType, Hint};
use dalycinema_plugin::Query;
use futures_util::{StreamExt, stream::FuturesUnordered};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::mpsc;
use uuid::Uuid;

use super::{
    live,
    releases::{Failed, Outcome, Pace, Release, Seeker, seekers},
};
use crate::{
    AppState, access,
    auth::{Admin, Finder},
    error::AppResult,
    library::{
        anime::dubs::{self, Heard},
        inside, looks, matching, premieres,
        releases::{Found, Picked, Review, SeasonName, Wanted, enough, heard, ladder, review, voiced_queries},
        scan,
    },
};

/// После этого более широкие запросы не начинаются: человек ждёт
const PATIENCE: Duration = Duration::from_secs(25);

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/titles/{id}/releases", get(of_title))
        .route("/api/titles/{id}/releases/live", get(of_title_live))
        .route("/api/titles/{id}/releases/look", get(look_inside))
        .route("/api/admin/titles/{id}/releases", get(by_hand))
}

pub struct Search {
    pub review: Review<Release>,
    pub failed: Vec<Failed>,
    /// Сколько источников включено
    pub indexers: usize,
    /// Что спрашивали
    pub queries: Vec<String>,
}

/// Найденное для тайтла за последнее время. Раздача «1–12», попавшаяся при поиске одиннадцатой серии, годится и для
/// двенадцатой, хотя запросы у них разные.
#[derive(Default)]
pub struct Pool(Mutex<HashMap<Uuid, Vec<Kept>>>);
struct Kept {
    at: Instant,
    source: (Uuid, String),
    release: Release,
}
impl Pool {
    /// Сами раздачи помнятся два часа, а ответы источников — час
    const TTL: Duration = Duration::from_secs(45 * 60);
    const EACH: usize = 1000;

    fn get(&self, title: Uuid, seekers: &[Seeker]) -> Vec<Release> {
        let all = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let known = |k: &&Kept| seekers.iter().any(|s| s.rev() == (k.source.0, k.source.1.as_str())) && k.at.elapsed() < Self::TTL;
        all.get(&title).into_iter().flatten().filter(known).map(|k| k.release.clone()).collect()
    }
    fn put(&self, title: Uuid, seeker: &Seeker, found: &[Release]) {
        let mut all = self.0.lock().unwrap_or_else(|e| e.into_inner());
        all.values_mut().for_each(|v| v.retain(|k| k.at.elapsed() < Self::TTL));
        all.retain(|_, v| !v.is_empty());
        let (id, rev) = seeker.rev();
        let list = all.entry(title).or_default();
        for r in found {
            // Свои находки человека общих не вытесняют
            list.retain(|k| {
                k.source.0 != id
                    || k.source.1 != rev
                    || (&k.release.indexer, &k.release.title, k.release.size_bytes) != (&r.indexer, &r.title, r.size_bytes)
            });
            list.push(Kept { at: Instant::now(), source: (id, rev.to_string()), release: r.clone() });
        }
        let extra = list.len().saturating_sub(Self::EACH);
        list.drain(..extra);
    }
}

#[derive(sqlx::FromRow)]
struct Title {
    kind: String,
    anime: bool,
    title: String,
    original_title: Option<String>,
    search_names: Vec<String>,
    year: Option<i32>,
    end_year: Option<i32>,
    tmdb_id: Option<i64>,
    imdb_id: Option<String>,
    anilist_id: Option<i64>,
}

/// Что искать для тайтла из каталога и как называются его сезоны.
pub async fn wanted(st: &AppState, id: Uuid, season: Option<i32>, episode: Option<i32>) -> AppResult<(Wanted, Vec<SeasonName>)> {
    let t: Title = sqlx::query_as(
        "SELECT kind, anime, title, original_title, search_names, year, end_year, tmdb_id, imdb_id, anilist_id FROM titles WHERE id = $1",
    )
    .bind(id)
    .fetch_one(&st.db)
    .await?;
    let movie = t.kind == "movie";
    let w = Wanted {
        title: t.title,
        original_title: t.original_title,
        aliases: t.search_names,
        year: t.year,
        end_year: t.end_year,
        movie,
        anime: t.anime,
        season: season.filter(|_| !movie),
        episode: episode.filter(|_| !movie),
        seasons: matching::seasons(&st.db, id).await?,
        tmdb: t.tmdb_id,
        imdb: t.imdb_id,
        anilist: t.anilist_id,
        studios: vec![],
    };
    Ok((w, matching::season_names(&st.db, id).await?))
}

/// Показ найденного по ходу поиска.
struct Show {
    tell: live::Tell,
    started: Instant,
    seen: HashSet<Uuid>,
    counts: HashMap<Uuid, usize>,
}
impl Show {
    /// Раздачи источника, которых ещё не показывали. Рекомендация решается, когда ответят все.
    async fn found(&mut self, s: &Seeker, review: &Review<Release>) {
        let new = |p: &&Picked<Release>| p.found.indexer == s.name() && !self.seen.contains(&p.found.extra.id);
        let new: Vec<Picked<Release>> = review.picked.iter().filter(new).cloned().collect();
        if new.is_empty() {
            return;
        }
        self.seen.extend(new.iter().map(|p| p.found.extra.id));
        *self.counts.entry(s.id()).or_default() += new.len();
        let items: Vec<Value> = new.into_iter().map(|p| shown(Picked { recommended: false, ..p })).collect();
        self.tell.items(&s.id().to_string(), &items, self.started.elapsed()).await;
    }
    async fn source(&self, s: &Seeker, state: &Outcome) {
        let count = self.counts.get(&s.id()).copied().unwrap_or(0);
        self.tell.source(&s.id().to_string(), state.as_str(), count, self.started.elapsed(), state.error()).await;
    }
}

/// Спрашивает источники от точного запроса к широкому, пока годного мало. `by_hand` — запрос человека вместо своих.
/// `person` — чьими источниками и аккаунтами; без него — общими.
#[allow(clippy::too_many_arguments)]
pub async fn search(
    st: &AppState,
    person: Option<Uuid>,
    title: Uuid,
    w: &Wanted,
    names: &[SeasonName],
    by_hand: Option<&str>,
    pace: Pace,
) -> AppResult<Search> {
    let all = seekers(st, person).await?;
    hunt(st, title, &all, w, names, by_hand, pace, None).await
}
/// Каждый источник идёт по ступеням сам: медленный не задерживает остальных.
#[allow(clippy::too_many_arguments)]
async fn hunt(
    st: &AppState,
    title: Uuid,
    seekers: &[Seeker],
    w: &Wanted,
    names: &[SeasonName],
    by_hand: Option<&str>,
    pace: Pace,
    mut show: Option<&mut Show>,
) -> AppResult<Search> {
    let kind = match (w.movie, w.anime) {
        (true, _) => "movie",
        (_, true) => "anime",
        _ => "series",
    };
    let mut steps = by_hand.map_or_else(|| ladder(w, names), |q| vec![vec![q.to_string()]]);
    // Последняя ступень — только ради озвучки
    let voiced = Some(voiced_queries(w)).filter(|q| by_hand.is_none() && !q.is_empty());
    let last = steps.len();
    steps.extend(voiced);
    let hint = hint(w);
    let dict = scan::studio_dict(&st.db).await?;
    // Источникам по правилам сезон и серия уже даны в словах — там, где с ними находится больше
    let asks: Vec<Query> = steps
        .iter()
        .enumerate()
        .map(|(n, step)| Query {
            words: step.clone(),
            studios: if n == last { w.studios.clone() } else { vec![] },
            kind: Some(kind.into()),
            year: w.year,
            tmdb: w.tmdb,
            imdb: w.imdb.clone(),
            anilist: w.anilist,
            ..Query::default()
        })
        .collect();
    // Страницы, которые источник показал, не закончив поиск
    let (part, mut parts) = mpsc::unbounded_channel::<(usize, Arc<Vec<Release>>)>();
    // `again` — вернулись к вопросу, на который он не успел ответить: теперь ждём дольше
    let ask = |s: usize, n: usize, again: bool| {
        let (seeker, ask) = (&seekers[s], &asks[n]);
        let pace = if again { Pace::Late } else { pace };
        let part = part.clone();
        async move {
            let a = seeker.ask(st, ask, pace, |items| drop(part.send((s, items)))).await;
            (s, a.items, Some((n, again, a.state)))
        }
    };
    let started = Instant::now();
    let mut out = Search { review: Review { picked: vec![], rejected: vec![] }, failed: vec![], indexers: seekers.len(), queries: vec![] };
    let (mut all, mut seen, mut asked) = (Vec::<Found<Release>>::new(), HashSet::new(), 0);
    let small = |n: Option<i64>| n.map(|n| n.clamp(0, i32::MAX.into()) as i32);
    let mut add = |all: &mut Vec<Found<Release>>, items: &[Release]| {
        let before = all.len();
        for r in items {
            if seen.insert((r.indexer.clone(), r.title.clone(), r.size_bytes)) {
                let (title, indexer, size) = (r.title.clone(), r.indexer.clone(), r.size_bytes);
                all.push(Found {
                    title,
                    indexer,
                    size,
                    seeders: small(r.seeders),
                    leechers: small(r.leechers),
                    known: None,
                    extra: r.clone(),
                });
            }
        }
        all.len() > before
    };
    // Слежению нужны новинки, а у запроса человека свои находки
    if by_hand.is_none() && pace != Pace::Calm && add(&mut all, &st.found.get(title, seekers)) {
        looks::recall(st, &mut all, hint, &dict).await;
        out.review = review(w, names, all.clone(), &dict);
        if let Some(show) = &mut show {
            for s in seekers {
                show.found(s, &out.review).await;
            }
        }
    }
    let mut late: Vec<Vec<usize>> = vec![vec![]; seekers.len()];
    let mut running: FuturesUnordered<_> = (0..seekers.len()).filter(|_| !asks.is_empty()).map(|s| ask(s, 0, false)).collect();
    let mut ready = None;
    loop {
        let (s, items, done) = tokio::select! {
            biased;
            Some((s, items)) = parts.recv() => (s, items, None),
            next = running.next() => match next { Some(done) => done, None => break },
        };
        if !items.is_empty() {
            st.found.put(title, &seekers[s], &items);
        }
        if add(&mut all, &items) {
            looks::recall(st, &mut all, hint, &dict).await;
            out.review = review(w, names, all.clone(), &dict);
            if let Some(show) = &mut show {
                show.found(&seekers[s], &out.review).await;
                // Есть из чего выбрать — готовим лучшую, пока остальные ещё ищут
                if ready.is_none() && enough(w, &out.review.picked) {
                    ready = best(&out.review);
                    prepare(st, &out.review);
                }
            }
        }
        let Some((n, again, state)) = done else { continue };
        asked = asked.max(n + 1);
        // Самые точные запросы находят не всё: в названии раздачи часто нет года. После терпения человека
        // более широкие запросы не начинаются
        let done = n > 0 && enough(w, &out.review.picked);
        // Озвучка уже есть, а больше последняя ступень ничего не даст
        let enough = done || n + 1 == last && heard(w, &out.review.picked);
        let more = !enough && started.elapsed() < PATIENCE;
        let slow = matches!(state, Outcome::Slow);
        // Не успел с одним вопросом — ещё не значит, что не ответит на другой, покороче
        if slow && !again {
            late[s].push(n);
        }
        if more && (slow || matches!(state, Outcome::Done)) {
            if !again && n + 1 < asks.len() {
                running.push(ask(s, n + 1, false));
                continue;
            }
            if !(slow && again)
                && let Some(n) = late[s].pop()
            {
                running.push(ask(s, n, true));
                continue;
            }
        }
        let state = if !enough && !late[s].is_empty() && matches!(state, Outcome::Done) { Outcome::Slow } else { state };
        if let Some(show) = &mut show {
            show.source(&seekers[s], &state).await;
        }
        out.failed.extend(state.failed(seekers[s].name()));
    }
    if show.is_some() && best(&out.review) != ready {
        prepare(st, &out.review);
    }
    let good = |p: &Picked<Release>| premieres::good(p.rip) && p.found.seeders.is_some_and(|n| n > 0);
    if let Some(tmdb) = w.tmdb.filter(|_| w.movie && by_hand.is_none() && out.review.picked.iter().any(good)) {
        premieres::found(st, tmdb).await;
    }
    // Искать негде — всё равно видно, что бы искали
    let asked = if seekers.is_empty() { steps.len() } else { asked };
    out.queries = steps.into_iter().take(asked).flatten().collect();
    Ok(out)
}

fn best(r: &Review<Release>) -> Option<Uuid> {
    r.picked.iter().find(|p| p.recommended).map(|p| p.found.extra.id)
}
/// Лучшую раздачу сервер получает заранее: выберут её — ждать источник уже не придётся.
fn prepare(st: &AppState, r: &Review<Release>) {
    if let Some(p) = r.picked.iter().find(|p| p.recommended) {
        let (st, r) = (st.clone(), p.found.extra.clone());
        tokio::spawn(async move { looks::prepare(&st, &r).await });
    }
}

fn hint(w: &Wanted) -> Hint {
    match (w.movie, w.anime) {
        (true, _) => Hint::Movies,
        (_, true) => Hint::Anime,
        _ => Hint::Series,
    }
}

pub(super) fn shown(p: Picked<Release>) -> Value {
    let inside = p.found.known.as_ref().and_then(|k| k.inside.as_ref()).map(inside::shown);
    let mut v = json!(Release {
        height: p.height,
        sd: p.sd,
        rip: p.rip,
        hdr: p.hdr,
        codec: p.codec,
        voice: p.voice.map(DubType::as_str),
        original: p.original,
        langs: p.langs,
        subs: p.subs,
        studios: p.studios,
        ..p.found.extra
    });
    v["seasons"] = json!(p.seasons);
    v["episodes"] = json!(p.episodes.map(|(from, to)| json!({"from": from, "to": to})));
    v["recommended"] = json!(p.recommended);
    v["score"] = json!(p.score);
    v["inside"] = json!(inside);
    v
}

#[derive(Deserialize)]
struct Which {
    season: Option<i32>,
    episode: Option<i32>,
}
async fn of_title(
    State(st): State<AppState>,
    Finder(u): Finder,
    Path(id): Path<Uuid>,
    Params(Which { season, episode }): Params<Which>,
) -> AppResult<Json<Value>> {
    access::title(&st.db, &u, id).await?;
    let (mut w, names) = wanted(&st, id, season, episode).await?;
    w.studios = dubs::loved(&st.db, &u, id).await?;
    let found = search(&st, Some(u.id), id, &w, &names, None, Pace::Page).await?;
    dubs::learn(&st, id, found.review.picked.iter().map(Heard::of).collect(), Some(u.id)).await;
    let items: Vec<Value> = found.review.picked.into_iter().map(shown).collect();
    Ok(Json(json!({"items": items, "failed": found.failed, "indexers": found.indexers})))
}

/// То же потоком. Рекомендация и порядок известны, только когда ответили все: они приходят в `end`.
async fn of_title_live(
    State(st): State<AppState>,
    Finder(u): Finder,
    Path(id): Path<Uuid>,
    Params(Which { season, episode }): Params<Which>,
) -> AppResult<impl IntoResponse> {
    access::title(&st.db, &u, id).await?;
    let (mut w, names) = wanted(&st, id, season, episode).await?;
    w.studios = dubs::loved(&st.db, &u, id).await?;
    let all = seekers(&st, Some(u.id)).await?;
    Ok(live::stream(move |tell: live::Tell| async move {
        tell.start(&all.iter().map(Seeker::asker).collect::<Vec<_>>()).await;
        let mut show = Show { tell, started: Instant::now(), seen: HashSet::new(), counts: HashMap::new() };
        let end = match hunt(&st, id, &all, &w, &names, None, Pace::Live, Some(&mut show)).await {
            Ok(done) => {
                dubs::learn(&st, id, done.review.picked.iter().map(Heard::of).collect(), Some(u.id)).await;
                outcome(&done.review)
            }
            Err(e) => {
                tracing::error!(error = %e, "live search");
                json!({"total": 0, "order": [], "best": null})
            }
        };
        show.tell.end(end).await;
    }))
}

/// Столько лучших раздач должны быть осмотрены
const BEST: usize = 8;
/// Если часть из них оказалась не тем, что обещали, на их место смотрим следующие — но не больше стольких за раз
const MOST: usize = 12;
/// И не дольше: человек уже выбирает
const WHILE: Duration = Duration::from_secs(60);

/// Заглядывает внутрь лучших из найденного только что. Раздача, о которой стало известно больше, приходит заново;
/// негодная — с причиной в `rejected`. Закрыли — осмотр прекращается.
async fn look_inside(
    State(st): State<AppState>,
    Finder(u): Finder,
    Path(id): Path<Uuid>,
    Params(Which { season, episode }): Params<Which>,
) -> AppResult<impl IntoResponse> {
    access::title(&st.db, &u, id).await?;
    let (mut w, names) = wanted(&st, id, season, episode).await?;
    w.studios = dubs::loved(&st.db, &u, id).await?;
    let on = st.settings().await?.look_inside;
    Ok(live::stream(move |tell: live::Tell| async move {
        let end = match look_around(&st, id, &w, &names, u.id, on, &tell).await {
            Ok(end) => end,
            Err(e) => {
                tracing::error!(error = %e, "looking into releases");
                json!({"total": 0, "order": [], "best": null})
            }
        };
        tell.end(end).await;
    }))
}
async fn look_around(
    st: &AppState,
    title: Uuid,
    w: &Wanted,
    names: &[SeasonName],
    user: Uuid,
    on: bool,
    tell: &live::Tell,
) -> AppResult<Value> {
    let (dict, hint, started) = (scan::studio_dict(&st.db).await?, hint(w), Instant::now());
    let goal = Arc::new(looks::goal(st, w, title, Some(user)).await?);
    let small = |n: Option<i64>| n.map(|n| n.clamp(0, i32::MAX.into()) as i32);
    let mut all: Vec<Found<Release>> = (st.found.get(title, &seekers(st, Some(user)).await?).into_iter())
        .map(|r| Found {
            title: r.title.clone(),
            indexer: r.indexer.clone(),
            size: r.size_bytes,
            seeders: small(r.seeders),
            leechers: small(r.leechers),
            known: None,
            extra: r,
        })
        .collect();
    looks::recall(st, &mut all, hint, &dict).await;
    let mut now = review(w, names, all.clone(), &dict);
    let mut tried: HashSet<Uuid> = HashSet::new();
    let mut running = FuturesUnordered::new();
    let mut done = 0;
    loop {
        let fresh = |p: &&Picked<Release>| {
            let unseen = p.found.known.as_ref().is_none_or(|k| k.inside.is_none());
            unseen && p.found.seeders != Some(0) && !tried.contains(&p.found.extra.id)
        };
        let next: Vec<Picked<Release>> = if on && started.elapsed() < WHILE {
            now.picked.iter().take(BEST).filter(fresh).take(MOST.saturating_sub(tried.len())).cloned().collect()
        } else {
            vec![]
        };
        let total = tried.len() + next.len();
        // Очередь держит сам осмотр: сразу идёт столько, сколько сервер позволяет
        for p in next {
            tried.insert(p.found.extra.id);
            let goal = goal.clone();
            running.push(async move { (p.found.extra.id, looks::look(st, &p.found.extra, &p.seasons, &goal).await) });
        }
        if total > 0 {
            tell.look(done, total).await;
        }
        let Some((id, known)) = running.next().await else { break };
        done += 1;
        let Ok(known) = known else { continue };
        if let Some(f) = all.iter_mut().find(|f| f.extra.id == id) {
            f.known = Some(known);
        }
        now = review(w, names, all.clone(), &dict);
        let row = match now.picked.iter().find(|p| p.found.extra.id == id) {
            Some(p) => Some(shown(Picked { recommended: false, ..p.clone() })),
            None => now.rejected.iter().find(|r| r.0.extra.id == id).map(|(f, why)| refused(f, why)),
        };
        if let Some(row) = row {
            tell.items("look", &[row], started.elapsed()).await;
        }
    }
    if done > 0 {
        dubs::learn(st, title, now.picked.iter().map(Heard::of).collect(), Some(user)).await;
    }
    Ok(outcome(&now))
}
/// Порядок и лучшая — когда известно всё.
fn outcome(r: &Review<Release>) -> Value {
    let ids: Vec<Uuid> = r.picked.iter().map(|p| p.found.extra.id).collect();
    json!({"total": ids.len(), "order": ids, "best": best(r)})
}
fn refused(f: &Found<Release>, why: &str) -> Value {
    let mut v = json!(f.extra);
    v["seasons"] = json!([]);
    v["episodes"] = Value::Null;
    v["recommended"] = json!(false);
    v["rejected"] = json!(why);
    v["inside"] = json!(f.known.as_ref().and_then(|k| k.inside.as_ref()).map(inside::shown));
    v
}

#[derive(Deserialize)]
struct ByHand {
    #[serde(default)]
    q: String,
    season: Option<i32>,
    episode: Option<i32>,
}
async fn by_hand(
    State(st): State<AppState>,
    Admin(u): Admin,
    Path(id): Path<Uuid>,
    Params(ByHand { q, season, episode }): Params<ByHand>,
) -> AppResult<Json<Value>> {
    let (w, names) = wanted(&st, id, season, episode).await?;
    let q = q.trim();
    let Search { review, failed, indexers, queries } =
        search(&st, Some(u.id), id, &w, &names, Some(q).filter(|q| !q.is_empty()), Pace::Page).await?;
    let picked = review.picked.into_iter().map(|p| {
        let mut v = shown(p);
        v["rejected"] = Value::Null;
        v
    });
    let rejected = review.rejected.iter().map(|(f, why)| refused(f, why));
    let items: Vec<Value> = picked.chain(rejected).collect();
    Ok(Json(json!({"items": items, "failed": failed, "indexers": indexers, "queries": queries})))
}
