//! Проверка источника: что он спросил у сайта, сколько ждал, что нашёл и что сервер отбросил и почему.

use std::{
    collections::HashSet,
    sync::{Arc, Mutex},
    time::Instant,
};

use axum::{
    Json,
    extract::{Path, State},
};
use dalycinema_indexers::{Trace, Visit};
use dalycinema_naming::name_key;
use dalycinema_plugin::{self as plugin, TitleCtx};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{Heap, Indexer, Miss, Release, Watching, indexer, working};
use crate::{
    AppState,
    auth::Admin,
    error::{AppResult, Body, bad},
    library::{
        releases::{Found, Review, SeasonName, Wanted, enough, ladder, review},
        scan,
    },
    plugins::{self, titles},
    routes::title_search,
};

/// Ступеней поиска: дальше запросы всё шире, а проверке хватает и этого
const STEPS: usize = 3;
const SHOWN: usize = 100;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Ask {
    #[serde(default)]
    q: String,
    /// Тайтл каталога: тогда спрашивают ровно то, что спросили бы для него
    title_id: Option<Uuid>,
    season: Option<i32>,
    episode: Option<i32>,
}

#[derive(Serialize)]
struct Dropped {
    title: String,
    why: String,
}

/// Чего ждут от находок. По одному названию неизвестно, фильм это или сериал: годится и то и другое.
struct Goal {
    wanted: Vec<Wanted>,
    seasons: Vec<SeasonName>,
    /// Тайтл каталога, с которым сверяют
    title: Option<TitleCtx>,
    steps: Vec<Vec<String>>,
}
impl Goal {
    async fn new(st: &AppState, a: &Ask) -> AppResult<Self> {
        let q = a.q.split_whitespace().collect::<Vec<_>>().join(" ");
        // Назвали тайтл из каталога — сверяем с ним, как при обычном поиске
        let title = match a.title_id {
            Some(id) => titles::one(&st.db, id, None).await?,
            None => {
                let same = |n: &String| name_key(n) == name_key(&q);
                let mut known =
                    titles::find(&st.db, &q).await?.into_iter().filter(|t| same(&t.title) || t.original_title.as_ref().is_some_and(same));
                known.next()
            }
        };
        if let Some(id) = title.as_ref().and_then(|t| t.id.parse().ok()) {
            let (w, seasons) = title_search::wanted(st, id, a.season, a.episode).await?;
            return Ok(Self { steps: ladder(&w, &seasons), wanted: vec![w], seasons, title });
        }
        if q.is_empty() {
            return Err(bad("что искать?"));
        }
        let of = |movie| Wanted { title: q.clone(), movie, ..Wanted::default() };
        Ok(Self { wanted: vec![of(true), of(false)], seasons: vec![], title: None, steps: vec![vec![q.clone()]] })
    }
    fn query(&self, words: &[String]) -> plugin::Query {
        let mut q = plugin::Query { words: words.to_vec(), ..plugin::Query::default() };
        if let [w] = &self.wanted[..] {
            let kind = match (w.movie, w.anime) {
                (true, _) => "movie",
                (_, true) => "anime",
                _ => "series",
            };
            q = plugin::Query { kind: Some(kind.into()), year: w.year, tmdb: w.tmdb, imdb: w.imdb.clone(), anilist: w.anilist, ..q };
        }
        q
    }
    /// Что из найденного предложили бы человеку, а что нет — и почему.
    fn judge(&self, found: &[Release], dict: &dalycinema_naming::StudioDict) -> Review<Release> {
        let small = |n: Option<i64>| n.map(|n| n.clamp(0, i32::MAX.into()) as i32);
        let list = || {
            let one = |r: &Release| Found {
                title: r.title.clone(),
                indexer: r.indexer.clone(),
                size: r.size_bytes,
                seeders: small(r.seeders),
                leechers: small(r.leechers),
                known: None,
                extra: r.clone(),
            };
            found.iter().map(one).collect::<Vec<_>>()
        };
        let mut all = self.wanted.iter().map(|w| review(w, &self.seasons, list(), dict));
        let mut best = all.next().unwrap_or(Review { picked: vec![], rejected: vec![] });
        for other in all {
            let have: HashSet<Uuid> = best.picked.iter().map(|p| p.found.extra.id).collect();
            best.picked.extend(other.picked.into_iter().filter(|p| !have.contains(&p.found.extra.id)));
        }
        let have: HashSet<Uuid> = best.picked.iter().map(|p| p.found.extra.id).collect();
        best.rejected.retain(|r| !have.contains(&r.0.extra.id));
        best
    }
}

pub async fn run(State(st): State<AppState>, Admin(u): Admin, Path(id): Path<Uuid>, Body(a): Body<Ask>) -> AppResult<Json<Value>> {
    // Так, как источник работает у самого администратора: со своим аккаунтом, если он есть
    let mine = working(&st, Some(u.id), "priority, name").await?.into_iter().find(|i| i.id == id);
    let i = Arc::new(match mine {
        Some(i) => i,
        None => indexer(&st, id).await?,
    });
    if let Some(p) = i.plugin_id {
        plugins::wake(&st, &plugins::one(&st.db, p).await?).await;
    }
    let goal = Goal::new(&st, &a).await?;
    let dict = scan::studio_dict(&st.db).await?;
    let (trace, heap, started) = (Trace::default(), Heap::new(&st, &i, goal.query(&[]).kind.as_deref()), Instant::now());
    let lost = Mutex::new(Vec::<Dropped>::new());
    let (mut queries, mut asked, mut miss) = (Vec::new(), None, None::<Miss>);
    let mut now = Review { picked: vec![], rejected: vec![] };
    for step in goal.steps.iter().take(STEPS) {
        asked = Some(step);
        queries.extend(step.iter().cloned());
        let refused = |r: plugin::Release| {
            let why = if r.title.trim().is_empty() {
                "у находки нет названия"
            } else {
                "у находки нет ни ссылки, ни номера"
            };
            lost.lock().unwrap_or_else(|e| e.into_inner()).push(Dropped { title: r.title, why: why.into() });
        };
        let eyes = Watching { trace: Some(trace.clone()), part: None };
        match i.find(&st, &goal.query(step), eyes, &refused).await {
            Ok(found) => drop(heap.add(found)),
            Err(e) => {
                miss = Some(e);
                break;
            }
        }
        now = goal.judge(&heap.all(), &dict);
        if goal.wanted.iter().any(|w| enough(w, &now.picked)) {
            break;
        }
    }
    let took = started.elapsed();
    if let Some(step) = asked.filter(|_| miss.is_none()) {
        i.witness(&st, &goal.query(step), heap.all().len()).await;
        st.hunts.forgive(&format!("[\"{}\"", i.id));
    }
    let mut steps: Vec<Visit> = trace.steps();
    let urls = steps.iter().map(|s| s.url.clone()).chain(steps.iter().map(|s| s.error.clone().unwrap_or_default())).collect();
    let mut hidden = i.hide(&st, urls).await.into_iter();
    steps.iter_mut().for_each(|s| s.url = hidden.next().unwrap_or_default());
    steps.iter_mut().zip(hidden).for_each(|(s, e)| s.error = Some(e).filter(|e| !e.is_empty()));
    let mut dropped = lost.into_inner().unwrap_or_else(|e| e.into_inner());
    dropped.extend(now.rejected.into_iter().map(|(f, why)| Dropped { title: f.title, why }));
    let (good, bad) = (now.picked.len(), dropped.len());
    dropped.truncate(SHOWN);
    let items: Vec<Value> = now.picked.into_iter().take(SHOWN).map(title_search::shown).collect();
    let changed: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("SELECT changed_at FROM indexers WHERE id = $1").bind(id).fetch_one(&st.db).await?;
    Ok(Json(json!({
        "ok": miss.is_none(), "error": miss.as_ref().map(Miss::text), "code": miss.as_ref().and_then(Miss::code),
        "title": goal.title.as_ref().map(|t| json!({"id": t.id, "name": t.title, "year": t.year})), "tookMs": took.as_millis() as u64, "queries": queries, "steps": steps, "good": good, "bad": bad, "items": items, "dropped": dropped,
        "changedAt": changed,
    })))
}

impl Indexer {
    /// Убирает из текстов секреты источника.
    async fn hide(&self, st: &AppState, texts: Vec<String>) -> Vec<String> {
        if let Some(p) = self.plugin_id {
            return plugins::hide(st, p, self.person, texts).await;
        }
        match self.source(st, self.login(st), None) {
            Some(s) => texts.iter().map(|t| s.hide(t)).collect(),
            None => vec![],
        }
    }
}
