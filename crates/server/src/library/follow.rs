//! Слежение за тайтлами: сервер сам находит вышедшее, берёт лучшую раздачу и меняет её на другую, если та не качается.
//!
//! Работает своим циклом, а не через очередь задач: тайтлы проверяются по одному, чтобы источники не получали
//! десятки запросов сразу, а ждать ответов минутами, занимая исполнителя очереди, нельзя. Решения — в [`choice`].

pub mod choice;
mod settle;

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    path::Path,
    sync::{Arc, LazyLock, Mutex},
};

use choice::{Current, Ep, MOVIE, Need, Offer, Out, Rules, Waiting};
use chrono::{DateTime, Days, NaiveDate, Utc};
use dalycinema_naming::{FileKind, Hint, StudioDict, file_kind, parse_with};
use serde::Serialize;
use sqlx::PgPool;
use uuid::Uuid;

use super::{
    anime::dubs::{self, Heard},
    free_space, looks, matching, queue_metadata,
    releases::{Picked, review},
    scan, streaming,
};
use crate::media::decide::step as standard;
use crate::{
    AppState,
    error::{AppError, AppResult},
    metadata::TitleMeta,
    notices::{self, Data, Trouble},
    routes::{
        downloads::{self, Take},
        releases::Pace,
        releases::Release,
        requests, title_search,
    },
};

/// Больше раздач за одну проверку не берём: остальное — в следующую.
const MAX_TAKES: usize = 12;
/// Столько негодных раздач подряд открываем, прежде чем отложить поиск.
const MAX_MISSES: usize = 5;
/// Столько сезонов и серий ищем за одну проверку.
const MAX_ASKS: usize = 3;
/// Столько на диске должно остаться после загрузки.
const RESERVE: u64 = 2 << 30;

/// Один круг слежения, его зовёт [`crate::schedule`]. `all` — попросил человек: проверить всё, не дожидаясь срока.
pub async fn round(st: &AppState, all: bool) -> anyhow::Result<()> {
    if all {
        sqlx::query("UPDATE follows SET next_at = least(next_at, now())").execute(&st.db).await?;
    }
    settle::run(st).await?;
    requests::settle(st).await?;
    sqlx::query("DELETE FROM history WHERE at < now() - interval '180 days'").execute(&st.db).await?;
    // Отметка вперёд: если проверка сорвётся, следующая будет не сразу
    let due: Vec<Uuid> = sqlx::query_scalar(
        "UPDATE follows SET next_at = now() + make_interval(secs => $1) WHERE title_id IN (SELECT title_id FROM follows WHERE next_at <= now() ORDER BY next_at LIMIT 10) RETURNING title_id",
    )
    .bind(st.config.follow.every.as_secs_f64())
    .fetch_all(&st.db)
    .await?;
    for title in due {
        if outdated(st, title).await? {
            continue;
        }
        match search(st, title).await {
            Ok(o) => tracing::info!(%title, taken = o.taken.len(), message = o.message, "followed title checked"),
            Err(e) => tracing::warn!(%title, error = %e, "cannot check a followed title"),
        }
        settle::run(st).await?;
    }
    Ok(())
}

/// Пора обновить описание: из него узнаются новые серии и даты. Проверка подождёт его, см. [`wake`].
async fn outdated(st: &AppState, title: Uuid) -> anyhow::Result<bool> {
    let (at, status, job): (Option<DateTime<Utc>>, Option<String>, Option<String>) = sqlx::query_as(
        "SELECT metadata_at, status, (SELECT state FROM jobs WHERE kind = 'metadata' AND key = t.id::text) FROM titles t WHERE id = $1",
    )
    .bind(title)
    .fetch_one(&st.db)
    .await?;
    let fresh = st.config.follow.every * if choice::ended(status.as_deref()) == Some(true) { 1440 } else { 24 };
    if at.is_some_and(|at| (Utc::now() - at).to_std().is_ok_and(|age| age > fresh)) && job.as_deref().is_none_or(|j| j == "failed") {
        queue_metadata(&st.db, title, serde_json::json!({})).await?;
        // Прошлое обновление не удалось: ищем по тому, что знаем
        return Ok(job.is_none());
    }
    Ok(job.is_some_and(|j| j != "failed"))
}

/// Описание обновилось: могла появиться новая серия.
pub async fn wake(st: &AppState, title: Uuid) -> sqlx::Result<()> {
    sqlx::query(
        "UPDATE follows SET next_at = now() WHERE title_id = $1 AND (checked_at IS NULL OR checked_at < now() - make_interval(secs => $2))",
    )
    .bind(title)
    .bind(st.config.follow.every.as_secs_f64())
    .execute(&st.db)
    .await?;
    Ok(())
}
/// Искать для этого тайтла как можно скорее.
pub async fn hurry(db: &PgPool, title: Uuid) -> sqlx::Result<()> {
    sqlx::query("UPDATE follows SET next_at = now() WHERE title_id = $1").bind(title).execute(db).await?;
    Ok(())
}

/// Сезоны без файлов каталог сам не заводит, а слежению за всем сериалом они нужны.
pub async fn add_seasons(db: &PgPool, title: Uuid, m: &TitleMeta) -> sqlx::Result<()> {
    let numbers: Vec<i32> = m.seasons.iter().filter(|s| s.number > 0 && s.episode_count > 0).map(|s| s.number).collect();
    sqlx::query(
        "INSERT INTO seasons (title_id, number) SELECT f.title_id, n FROM follows f, unnest($2::int[]) n
         WHERE f.title_id = $1 AND (f.mode <> 'season' OR n = ANY(f.seasons)) ON CONFLICT DO NOTHING",
    )
    .bind(title)
    .bind(numbers)
    .execute(db)
    .await?;
    super::watching::add_seasons(db, title, m).await
}

// ─── Что есть и чего нет ───

#[derive(Clone, Debug, sqlx::FromRow)]
pub struct Follow {
    pub title_id: Uuid,
    pub mode: String,
    pub seasons: Vec<i32>,
    pub action: String,
    pub profile_id: Option<Uuid>,
    pub user_id: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    pub checked_at: Option<DateTime<Utc>>,
    pub next_at: DateTime<Utc>,
    pub last_result: Option<String>,
}
impl Follow {
    fn wants(&self, e: &Episode) -> bool {
        if e.at == MOVIE || self.seasons.contains(&e.at.0) {
            return true;
        }
        e.at.0 > 0
            && match self.mode.as_str() {
                "season" => false,
                "future" => e.date.map_or(e.out != Out::Yes, |d| d >= self.created_at.date_naive()),
                _ => true,
            }
    }
}

pub async fn load(db: &PgPool, title: Uuid) -> sqlx::Result<Option<Follow>> {
    sqlx::query_as("SELECT * FROM follows WHERE title_id = $1").bind(title).fetch_optional(db).await
}
pub async fn load_all(db: &PgPool, titles: &[Uuid]) -> sqlx::Result<HashMap<Uuid, Follow>> {
    let rows: Vec<Follow> = sqlx::query_as("SELECT * FROM follows WHERE title_id = ANY($1)").bind(titles).fetch_all(db).await?;
    Ok(rows.into_iter().map(|f| (f.title_id, f)).collect())
}

/// Серия каталога; у фильма — одна на весь фильм.
#[derive(Clone, Debug)]
pub struct Episode {
    pub id: Option<Uuid>,
    pub at: Ep,
    pub date: Option<NaiveDate>,
    pub out: Out,
    pub runtime_ms: Option<i64>,
    pub have: bool,
    /// Все её видео принесло слежение
    pub own: bool,
    /// Лежит в раздаче, открытой для просмотра
    pub stream: bool,
    pub height: Option<i32>,
    /// Посмотрена и удалена: сама она не возвращается
    pub seen: bool,
}

#[derive(Clone, Debug)]
pub struct Title {
    pub id: Uuid,
    pub name: String,
    pub movie: bool,
    pub anime: bool,
    pub ended: Option<bool>,
    pub episodes: Vec<Episode>,
}
impl Title {
    /// Вышло, но на сервере нет. Без слежения спецвыпуски не в счёт.
    pub fn missing(&self, f: Option<&Follow>) -> Vec<&Episode> {
        let wants = |e: &Episode| f.map_or(e.at == MOVIE || e.at.0 > 0, |f| f.wants(e));
        self.episodes.iter().filter(|e| e.out == Out::Yes && !e.have && !e.seen && wants(e)).collect()
    }
    /// Заявка на эти сезоны (пусто — на всё) исполнена: вышедшее есть.
    pub fn ready(&self, seasons: &[i32]) -> bool {
        let asked =
            |e: &&Episode| if seasons.is_empty() || e.at == MOVIE { e.at == MOVIE || e.at.0 > 0 } else { seasons.contains(&e.at.0) };
        let mut any = false;
        self.episodes.iter().filter(asked).all(|e| {
            any |= e.have;
            e.have || e.seen || e.out != Out::Yes
        }) && any
    }
    fn need(&self, f: &Follow, r: &Rules, langs: &HashMap<Ep, Vec<String>>) -> Need {
        let mut need = Need::default();
        for e in self.episodes.iter().filter(|e| f.wants(e) && e.out != Out::No) {
            if !e.have && !e.seen {
                need.missing.insert(e.at);
            }
            // Чужое не трогаем: улучшаем только то, что принесли сами
            if let Some(height) = e.height.filter(|h| e.own && f.mode != "missing" && r.upgrade_to.is_some_and(|to| *h < to)) {
                need.better.insert(e.at, Current { height, langs: langs.get(&e.at).cloned().unwrap_or_default() });
            }
        }
        need
    }
    fn hours(&self) -> f32 {
        let known: Vec<i64> = self.episodes.iter().filter_map(|e| e.runtime_ms).filter(|ms| *ms > 0).collect();
        match known.len() as i64 {
            0 if self.movie => 1.8,
            0 => 0.4,
            n => (known.iter().sum::<i64>() / n) as f32 / 3_600_000.0,
        }
    }
    fn waiting(&self, f: &Follow, need: &Need) -> Waiting {
        let dates = |at: &dyn Fn(&Ep) -> bool| self.episodes.iter().filter(|e| at(&e.at)).filter_map(|e| e.date).max();
        Waiting {
            missing: dates(&|e| need.missing.contains(e)),
            undated: self.episodes.iter().any(|e| e.date.is_none() && need.missing.contains(&e.at)),
            better: (!need.better.is_empty()).then(|| dates(&|e| need.better.contains_key(e)).unwrap_or_default()),
            upcoming: self.episodes.iter().filter(|e| e.out == Out::No && f.wants(e)).filter_map(|e| e.date).min(),
            ended: self.ended == Some(true),
        }
    }
}

#[derive(sqlx::FromRow)]
struct Row {
    title_id: Uuid,
    name: String,
    kind: String,
    anime: bool,
    status: Option<String>,
    year: Option<i32>,
    id: Option<Uuid>,
    season: i32,
    number: i32,
    date: Option<NaiveDate>,
    runtime_ms: Option<i64>,
    have: bool,
    own: bool,
    stream: bool,
    height: Option<i32>,
    seen: bool,
}

/// Начинает следить или меняет, за чем и как.
pub async fn start(st: &AppState, f: &New<'_>) -> AppResult<()> {
    sqlx::query(
        "INSERT INTO follows (title_id, mode, seasons, action, profile_id, user_id) VALUES ($1,$2,$3,$4,$5,$6) ON CONFLICT (title_id) DO UPDATE
         SET mode = $2, seasons = $3, action = $4, profile_id = $5, next_at = now(), checked_at = NULL, created_at = CASE WHEN follows.mode = $2 THEN follows.created_at ELSE now() END",
    )
    .bind(f.title)
    .bind(f.mode)
    .bind(&f.seasons)
    .bind(f.action)
    .bind(f.profile)
    .bind(f.user)
    .execute(&st.db)
    .await?;
    // Сезонов, которых нет в библиотеке, каталог ещё не знает
    queue_metadata(&st.db, f.title, serde_json::json!({})).await?;
    Ok(())
}
pub struct New<'a> {
    pub title: Uuid,
    pub mode: &'a str,
    pub seasons: Vec<i32>,
    pub action: &'a str,
    pub profile: Option<Uuid>,
    pub user: Uuid,
}

/// Состояние тайтлов: все их серии и что из них есть.
pub async fn titles(db: &PgPool, ids: &[Uuid]) -> sqlx::Result<Vec<Title>> {
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT t.id AS title_id, t.title AS name, t.kind, t.anime, t.status, t.year, e.id, coalesce(e.season, 0) AS season, coalesce(e.number, 0) AS number,
                CASE WHEN t.kind = 'movie' THEN t.release_date ELSE e.air_date END AS date, coalesce(e.runtime_ms, t.runtime_ms) AS runtime_ms,
                v.have, v.own, v.stream, v.height, NOT v.have AND EXISTS (SELECT 1 FROM watch_state w WHERE w.title_id = t.id AND w.episode_id IS NOT DISTINCT FROM e.id AND w.watched) AS seen
         FROM titles t LEFT JOIN episodes e ON e.title_id = t.id AND t.kind = 'series'
         CROSS JOIN LATERAL (
            SELECT count(*) > 0 AS have, coalesce(bool_and(f.grab_id IS NOT NULL AND NOT f.manual) FILTER (WHERE f.upscaled IS NULL), false) AS own, coalesce(bool_or(f.torrent_id IS NOT NULL), false) AS stream,
                   max(coalesce((f.upscaled->>'from')::int, (SELECT max(greatest(tr.height, tr.width * 9 / 16)) FROM tracks tr WHERE tr.file_id = f.id AND tr.kind = 'video'), (f.guess->>'height')::int)) AS height
            FROM (SELECT x.* FROM file_episodes fe JOIN files x ON x.id = fe.file_id WHERE fe.episode_id = e.id
                  UNION ALL SELECT x.* FROM files x WHERE t.kind = 'movie' AND x.title_id = t.id) f
            WHERE f.kind = 'video' AND f.state = 'matched' AND NOT f.missing) v
         WHERE t.id = ANY($1) AND (t.kind = 'movie' OR e.id IS NOT NULL) ORDER BY t.id, e.season, e.number",
    )
    .bind(ids)
    .fetch_all(db)
    .await?;
    let today = Utc::now().date_naive();
    let mut list = Vec::new();
    for group in rows.chunk_by(|a, b| a.title_id == b.title_id) {
        let t = &group[0];
        let movie = t.kind == "movie";
        let ended = choice::ended(t.status.as_deref());
        let out = if movie {
            // День выхода неизвестен — судим по году
            let year = t.year.is_none_or(|y| y <= today.format("%Y").to_string().parse().unwrap_or(y));
            vec![if t.date.map_or(year, |d| d <= today) { Out::Yes } else { Out::No }]
        } else {
            choice::out(&group.iter().map(|r| ((r.season, r.number), r.date)).collect::<Vec<_>>(), ended == Some(false), today)
        };
        let episode = |(r, out): (&Row, Out)| Episode {
            id: r.id,
            at: (r.season, r.number),
            date: r.date,
            out,
            runtime_ms: r.runtime_ms,
            have: r.have,
            own: r.own,
            stream: r.stream,
            height: r.height.map(standard),
            seen: r.seen,
        };
        let episodes = group.iter().zip(out).map(episode).collect();
        list.push(Title { id: t.title_id, name: t.name.clone(), movie, anime: t.anime, ended, episodes });
    }
    Ok(list)
}

// ─── Поиск ───

#[derive(Debug, Default, Serialize)]
pub struct Outcome {
    pub taken: Vec<String>,
    pub message: String,
}

/// Один тайтл проверяется в одном месте: цикл и кнопка «Искать сейчас» взяли бы две раздачи вместо одной.
struct Busy(Uuid);
static BUSY: LazyLock<Mutex<HashSet<Uuid>>> = LazyLock::new(Mutex::default);
impl Busy {
    fn take(title: Uuid) -> Option<Self> {
        BUSY.lock().unwrap_or_else(|e| e.into_inner()).insert(title).then_some(Self(title))
    }
}
impl Drop for Busy {
    fn drop(&mut self) {
        BUSY.lock().unwrap_or_else(|e| e.into_inner()).remove(&self.0);
    }
}

pub async fn profile(db: &PgPool, id: Option<Uuid>) -> sqlx::Result<Rules> {
    let sqlx::types::Json(r) =
        sqlx::query_scalar("SELECT rules FROM profiles WHERE id = $1 OR is_default ORDER BY id = $1 DESC NULLS LAST LIMIT 1")
            .bind(id)
            .fetch_one(db)
            .await?;
    Ok(r)
}

/// Ищет недостающее и берёт лучшее. Итог остаётся в слежении, подробности — в журнале.
pub async fn search(st: &AppState, title: Uuid) -> AppResult<Outcome> {
    let Some(_busy) = Busy::take(title) else {
        return Err(AppError::Conflict {
            code: "already_searching", message: "для этого тайтла уже идёт поиск".into()
        });
    };
    let f = load(&st.db, title).await?.ok_or(AppError::NotFound)?;
    let rules = profile(&st.db, f.profile_id).await?;
    if f.action == "download" {
        // Раньше только смотрели, теперь решили скачивать
        let open: Vec<Uuid> =
            sqlx::query_scalar("SELECT id FROM downloads WHERE title_id = $1 AND grab_id IS NOT NULL AND state = 'watch'")
                .bind(title)
                .fetch_all(&st.db)
                .await?;
        for id in open {
            downloads::keep_all(st, id, f.user_id).await?;
        }
    }
    let t = titles(&st.db, &[title]).await?.pop();
    let (outcome, answered) = match &t {
        Some(t) => look(st, t, &f, &rules).await?,
        None => (Outcome { message: "про серии пока ничего не известно".into(), ..Outcome::default() }, true),
    };
    // Состояние изменилось: взятое уже в каталоге
    let mut wait = Waiting::default();
    if let Some(t) = titles(&st.db, &[title]).await?.pop() {
        wait = t.waiting(&f, &t.need(&f, &rules, &HashMap::new()));
    }
    let every = st.config.follow.every;
    let spread = f32::from(rand_byte()) / 255.0;
    let next = if answered { choice::pause(&wait, every, Utc::now(), spread) } else { every };
    sqlx::query("UPDATE follows SET checked_at = now(), next_at = now() + make_interval(secs => $2), last_result = $3 WHERE title_id = $1")
        .bind(title)
        .bind(next.as_secs_f64())
        .bind(&outcome.message)
        .execute(&st.db)
        .await?;
    Ok(outcome)
}
fn rand_byte() -> u8 {
    crate::crypto::random_bytes::<1>().map_or(128, |b| b[0])
}

/// Второе значение — ответил ли хоть один источник: если нет, стоит повторить скоро.
async fn look(st: &AppState, t: &Title, f: &Follow, rules: &Rules) -> AppResult<(Outcome, bool)> {
    let mut need = t.need(f, rules, &voices(&st.db, t.id).await?);
    let say = |message: &str| Outcome { message: message.into(), ..Outcome::default() };
    if need.is_empty() {
        let later = t.episodes.iter().any(|e| e.out == Out::No && f.wants(e));
        return Ok((say(if later { "всё вышедшее уже есть, ждём новое" } else { "всё уже есть" }), true));
    }
    let dict = scan::studio_dict(&st.db).await?;
    let known: Vec<Ep> = t.episodes.iter().filter(|e| e.out != Out::No).map(|e| e.at).collect();
    let past = Past::load(&st.db, t.id).await?;
    let studios: Vec<String> = sqlx::query_scalar("SELECT name FROM studios WHERE id = ANY($1) ORDER BY array_position($1, id)")
        .bind(&rules.studio_ids)
        .fetch_all(&st.db)
        .await?;
    let mut pool: Vec<(Offer, Picked<Release>)> = Vec::new();
    let mut strangers: Vec<(String, String, String)> = Vec::new();
    let (mut indexers, mut answered) = (0, false);
    let mut asked: BTreeSet<Ep> = BTreeSet::new();
    for (season, episode, eps) in asks(&need, usize::from(rand_byte())) {
        if pool.iter().any(|(o, _)| !o.blocked && eps.iter().all(|e| o.covers.contains(e))) {
            continue;
        }
        asked.extend(&eps);
        let (mut wanted, names) = title_search::wanted(st, t.id, season, episode).await?;
        wanted.studios.clone_from(&studios);
        let found = title_search::search(st, f.user_id, t.id, &wanted, &names, None, Pace::Calm).await?;
        indexers = found.indexers;
        answered |= found.failed.len() < found.indexers;
        strangers.extend(found.review.rejected.into_iter().map(|(f, why)| (f.title, f.indexer, why)));
        for p in found.review.picked {
            let same =
                |x: &Picked<Release>| (&x.found.title, &x.found.indexer, x.found.size) == (&p.found.title, &p.found.indexer, p.found.size);
            if !pool.iter().any(|x| same(&x.1)) {
                pool.push((offer(&p, &known, &past, t.movie, &dict), p));
            }
        }
    }
    if indexers == 0 {
        return Ok((say("источники не настроены"), true));
    }
    if pool.is_empty() && !answered {
        return Ok((say("источники не ответили"), false));
    }
    let heard: Vec<Heard> = pool.iter().map(|p| Heard::of(&p.1)).collect();
    let hours = t.hours();
    let mut outcome = Outcome::default();
    let mut misses = 0;
    let mut looked = 0;
    let within = st.settings().await?.look_inside;
    while outcome.taken.len() < MAX_TAKES && misses < MAX_MISSES && !need.is_empty() {
        let offers: Vec<Offer> = pool.iter().map(|p| p.0.clone()).collect();
        let (best, refused) = choice::choose(rules, &studios, &need, hours, &offers);
        // Озвучка в названии не указана — ещё не значит, что её нет: пока верного не нашлось, смотрим сами
        let sure = best.as_ref().is_some_and(|c| !pool[c.index].0.silent);
        if !sure && within && looked < MAX_MISSES {
            let mute = |(o, p): &(Offer, Picked<Release>)| {
                let seen = p.found.known.as_ref().is_some_and(|k| k.inside.is_some());
                let fits = || Offer { langs: rules.langs.clone(), ..o.clone() };
                rules.require_lang && o.langs.is_empty() && !seen && choice::choose(rules, &studios, &need, hours, &[fits()]).0.is_some()
            };
            if let Some(n) = pool.iter().position(mute) {
                looked += 1;
                let (_, p) = pool.swap_remove(n);
                let eps: Vec<Ep> = need.missing.iter().copied().collect();
                if let Ok(i) = downloads::inspect_source(st, &p.found.extra.source, false).await
                    && let Ok(seen) = verify(st, t, p, &i, &eps, &dict).await?
                {
                    pool.push((offer(&seen, &known, &past, t.movie, &dict), seen));
                }
                continue;
            }
        }
        if !need.missing.is_empty() {
            let why = explain(st, t, &pool, &refused).await?;
            if best.is_none() && outcome.message.is_empty() {
                outcome.message = why;
            }
        }
        let Some(c) = best else { break };
        let (o, mut p) = pool.swap_remove(c.index);
        // Прежде чем качать, заглядываем внутрь: название бывает не о том
        let mut opened = None;
        if within && looked < MAX_MISSES && !p.found.known.as_ref().is_some_and(|k| k.inside.is_some()) {
            looked += 1;
            opened = Some(downloads::inspect_source(st, &p.found.extra.source, false).await);
            if let Some(Ok(i)) = &opened {
                match verify(st, t, p.clone(), i, &c.eps, &dict).await? {
                    Ok(seen) => {
                        let o = offer(&seen, &known, &past, t.movie, &dict);
                        let why = choice::choose(rules, &studios, &need, hours, std::slice::from_ref(&o)).1.pop();
                        if o.silent && why.is_none() && !pool.is_empty() {
                            // Может, найдётся отзывчивее; а нет — вернёмся к ней
                            pool.push((o, seen));
                            continue;
                        }
                        if let Some((_, why)) = why {
                            misses += 1;
                            outcome.message = reject(st, t, &p, &c.eps, &format!("на самом деле {why}")).await?;
                            continue;
                        }
                        p = seen;
                    }
                    Err(why) => {
                        misses += 1;
                        outcome.message = reject(st, t, &p, &c.eps, &why).await?;
                        continue;
                    }
                }
            }
        }
        match grab(st, t, f, &o, &p, opened, &c.eps, &c.reason).await? {
            Ok(got) => {
                outcome.taken.push(o.title);
                need.drop(&got);
            }
            Err(Miss::NoSpace) => {
                outcome.message = "на диске не хватает места".into();
                notices::trouble(st, "space", None, Data { trouble: Some(Trouble::Space), ..Data::default() }).await;
                break;
            }
            Err(Miss::Skip(why)) => {
                misses += 1;
                outcome.message = why;
            }
        }
    }
    if outcome.taken.is_empty() && !need.missing.is_empty() {
        for (release, indexer, why) in strangers.iter().filter(|s| near(&s.2)).take(MAX_MISSES) {
            note(&st.db, "found", Some(t.id), &t.name, release, indexer, why).await?;
        }
    }
    // После того как взято: пока раздача едет, о ней не говорят
    dubs::learn(st, t.id, heard, None).await;
    let lost = format!("lost:{}", t.id);
    if !outcome.taken.is_empty() {
        notices::mended(&st.db, &lost).await;
        let left = choice::label(need.missing.iter().copied());
        outcome.message = match left.is_empty() {
            true => format!("взято раздач: {}", outcome.taken.len()),
            false => format!("взято раздач: {}, пока нет: {left}", outcome.taken.len()),
        };
    } else if outcome.message.is_empty() {
        outcome.message = if need.missing.is_empty() {
            "лучше того, что есть, пока не нашлось"
        } else {
            "раздач пока нет"
        }
        .into();
    }
    // Свежую серию ещё выложат, поэтому беда — только то, чего нет давно
    let long_ago = Utc::now().date_naive() - Days::new(3);
    let old = |e: &&Episode| need.missing.contains(&e.at) && asked.contains(&e.at) && e.date.is_none_or(|d| d <= long_ago);
    if outcome.taken.is_empty() && answered && t.episodes.iter().any(|e| old(&e)) {
        let episodes = t.episodes.iter().filter(old).map(|e| e.at).filter(|e| *e != MOVIE).collect();
        notices::trouble(st, &lost, Some(t.id), Data { trouble: Some(Trouble::Lost), episodes, ..Data::default() }).await;
    }
    Ok((outcome, answered))
}

/// Раздача, какой она оказалась внутри. Ошибка — чем она не та, что обещало название.
async fn verify(
    st: &AppState,
    t: &Title,
    mut p: Picked<Release>,
    i: &downloads::Inspected,
    eps: &[Ep],
    dict: &StudioDict,
) -> AppResult<Result<Picked<Release>, String>> {
    let (w, names) = title_search::wanted(st, t.id, None, None).await?;
    let goal = looks::goal(st, &w, t.id, None).await?.first(eps);
    match looks::check(st, &p.found.extra, i, &p.seasons, &goal).await {
        Ok(known) => p.found.known = Some(Arc::new(known)),
        // Заглянуть не вышло — это не повод не брать
        Err(error) => {
            tracing::warn!(hash = i.info.hash, %error, "cannot look into a release");
            return Ok(Ok(p));
        }
    }
    let mut seen = review(&w, &names, vec![p.found], dict);
    Ok(match (seen.picked.pop(), seen.rejected.pop()) {
        (Some(p), _) => Ok(p),
        (_, why) => Err(why.map(|w| w.1).unwrap_or_default()),
    })
}
async fn reject(st: &AppState, t: &Title, p: &Picked<Release>, eps: &[Ep], why: &str) -> sqlx::Result<String> {
    let name = format!("{} {}", t.name, choice::label(eps.iter().copied()));
    note(&st.db, "found", Some(t.id), name.trim(), &p.found.title, &p.found.indexer, why).await?;
    Ok(format!("раздача «{}»: {why}", p.found.title))
}

/// Языки озвучек, которые уже есть у серий.
async fn voices(db: &PgPool, title: Uuid) -> sqlx::Result<HashMap<Ep, Vec<String>>> {
    let rows: Vec<(i32, i32, Vec<String>)> = sqlx::query_as(
        "SELECT coalesce(e.season, 0), coalesce(e.number, 0), array_agg(DISTINCT tr.lang) FROM files f JOIN tracks tr ON tr.file_id = f.id AND tr.kind = 'audio' AND tr.lang IS NOT NULL
         LEFT JOIN file_episodes fe ON fe.file_id = f.id LEFT JOIN episodes e ON e.id = fe.episode_id
         WHERE f.title_id = $1 AND f.kind <> 'extra' AND f.state = 'matched' AND NOT f.missing GROUP BY 1, 2",
    )
    .bind(title)
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().map(|(s, n, l)| ((s, n), l)).collect())
}

/// Чужие раздачи поиск приносит всегда, и писать о них незачем. А вот тёзка или другой год — повод проверить описание.
fn near(why: &str) -> bool {
    !["другое название", "это не видео", "нет сезона", "нет серии", "другая серия"].iter().any(|x| why.starts_with(x))
}

type Ask = (Option<i32>, Option<i32>, Vec<Ep>);
/// Что спросить у источников за одну проверку: пара серий ищется по номерам, россыпь — сезоном. Новое — всегда,
/// из остального по очереди (`turn`), чтобы не слать десятки запросов сразу.
fn asks(need: &Need, turn: usize) -> Vec<Ask> {
    let eps: BTreeSet<Ep> = need.missing.iter().chain(need.better.keys()).copied().collect();
    if eps.contains(&MOVIE) {
        return vec![(None, None, vec![MOVIE])];
    }
    let mut seasons: BTreeMap<i32, Vec<Ep>> = BTreeMap::new();
    for e in eps {
        seasons.entry(e.0).or_default().push(e);
    }
    let mut list: Vec<Ask> = Vec::new();
    for (s, eps) in seasons.into_iter().rev() {
        if eps.len() <= 2 {
            list.extend(eps.into_iter().rev().map(|e| (Some(s), Some(e.1), vec![e])));
        } else {
            list.push((Some(s), None, eps));
        }
    }
    if list.len() > MAX_ASKS {
        let rest = list.len() - 1;
        list[1..].rotate_left(turn % rest);
        list.truncate(MAX_ASKS);
    }
    list
}

/// Что с этим тайтлом уже было.
struct Past {
    families: HashSet<String>,
    blocked: Vec<(String, i64)>,
}
impl Past {
    async fn load(db: &PgPool, title: Uuid) -> sqlx::Result<Self> {
        let taken: Vec<String> =
            sqlx::query_scalar("SELECT release FROM grabs WHERE title_id = $1 AND info_hash NOT IN (SELECT info_hash FROM blocklist)")
                .bind(title)
                .fetch_all(db)
                .await?;
        let blocked: Vec<(String, i64)> = sqlx::query_as("SELECT name, size_bytes FROM blocklist").fetch_all(db).await?;
        Ok(Self {
            families: taken.iter().map(|r| choice::family(r)).collect(),
            blocked: blocked.into_iter().map(|(n, s)| (dalycinema_naming::normalize(&n), s)).collect(),
        })
    }
    /// Дополненная раздача называется так же, но весит больше: это уже другая.
    fn blocked(&self, title: &str, size: i64) -> bool {
        let name = dalycinema_naming::normalize(title);
        self.blocked.iter().any(|(n, s)| *n == name && (*s == 0 || size == 0 || (s - size).abs() <= *s.max(&size) / 50))
    }
}

fn offer(p: &Picked<Release>, known: &[Ep], past: &Past, movie: bool, dict: &StudioDict) -> Offer {
    let hint = if movie { Hint::Movies } else { Hint::Series };
    Offer {
        title: p.found.title.clone(),
        size: p.found.size,
        seeders: p.found.seeders,
        covers: choice::covers(known, &p.seasons, p.episodes),
        // «900p» в профиле — это 1080, а рип без высоты — обычное качество
        height: p.height.map(standard).or(p.sd.then_some(480)),
        codec: p.codec,
        source: parse_with(&format!("{}.mkv", p.found.title.replace('/', " ")), hint, dict).source,
        langs: p.langs.clone(),
        studios: p.studios.clone(),
        again: past.families.contains(&choice::family(&p.found.title)),
        blocked: past.blocked(&p.found.title, p.found.size),
        silent: p.found.known.as_ref().is_some_and(|k| k.silent()),
        priority: p.found.extra.priority,
    }
}

/// Записывает, почему не подошли раздачи с нужными сериями; возвращает главное одной строкой.
async fn explain(st: &AppState, t: &Title, pool: &[(Offer, Picked<Release>)], refused: &[(usize, String)]) -> sqlx::Result<String> {
    let near: Vec<_> = refused.iter().filter(|r| r.1 != choice::USELESS && r.1 != choice::NO_BETTER).collect();
    // Почему раздача в чёрном списке, в журнале уже есть
    for (i, why) in near.iter().filter(|r| r.1 != choice::BLOCKED).take(5) {
        let p = &pool[*i].1;
        let what = format!("{} {}", t.name, choice::label(pool[*i].0.covers.iter().copied()));
        note(&st.db, "found", Some(t.id), what.trim(), &p.found.title, &p.found.indexer, why).await?;
    }
    Ok(near.first().map(|(i, why)| format!("подходящих раздач пока нет: «{}» — {why}", pool[*i].0.title)).unwrap_or_default())
}

/// Строка журнала. Повтор того же «не взяли» или «не вышло» обновляет прежнюю; возвращает, который это раз.
async fn note(db: &PgPool, kind: &str, title: Option<Uuid>, name: &str, release: &str, indexer: &str, reason: &str) -> sqlx::Result<i32> {
    let again: Option<i32> = sqlx::query_scalar(
        "UPDATE history SET at = now(), tries = tries + 1 WHERE $1 IN ('found', 'failed') AND kind = $1 AND title_id = $2 AND release = $3 AND reason = $4 RETURNING tries",
    )
    .bind(kind)
    .bind(title)
    .bind(release)
    .bind(reason)
    .fetch_optional(db)
    .await?;
    if let Some(n) = again {
        return Ok(n);
    }
    sqlx::query("INSERT INTO history (kind, title_id, title, release, indexer, reason) VALUES ($1,$2,$3,$4,$5,$6)")
        .bind(kind)
        .bind(title)
        .bind(name)
        .bind(release)
        .bind(indexer)
        .bind(reason)
        .execute(db)
        .await?;
    Ok(1)
}

// ─── Взять раздачу ───

enum Miss {
    NoSpace,
    /// Не вышло с этой раздачей: пробуем следующую
    Skip(String),
}

/// Открывает раздачу, проверяет её состав и берёт нужные файлы. Возвращает серии, которые теперь есть.
#[allow(clippy::too_many_arguments)]
async fn grab(
    st: &AppState,
    t: &Title,
    f: &Follow,
    o: &Offer,
    p: &Picked<Release>,
    opened: Option<AppResult<downloads::Inspected>>,
    eps: &[Ep],
    reason: &str,
) -> AppResult<Result<Vec<Ep>, Miss>> {
    let name = |eps: &[Ep]| format!("{} {}", t.name, choice::label(eps.iter().copied())).trim().to_string();
    let source = &p.found.extra.source;
    let opened = match opened {
        Some(i) => i,
        None => downloads::inspect_source(st, source, false).await,
    };
    let i = match opened {
        Ok(i) => i,
        Err(e) => {
            let tries = note(&st.db, "failed", Some(t.id), &name(eps), &o.title, &p.found.indexer, &e.to_string()).await?;
            if tries >= 3 {
                // Хеша нет: раздача так и не открылась, узнаём её по имени
                ban(st, &format!("name:{}", dalycinema_naming::normalize(&o.title)), &o.title, o.size, Some(t.id), "ни разу не открылась")
                    .await?;
                note(&st.db, "blocked", Some(t.id), &name(eps), &o.title, &p.found.indexer, "ни разу не открылась").await?;
            }
            return Ok(Err(Miss::Skip(format!("раздача «{}» не открылась", o.title))));
        }
    };
    let known: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM blocklist WHERE info_hash = $1)").bind(&i.info.hash).fetch_one(&st.db).await?;
    if known {
        return Ok(Err(Miss::Skip(format!("раздача «{}» в чёрном списке под другим именем", o.title))));
    }
    let seasons = matching::seasons(&st.db, t.id).await?;
    let mut want: BTreeSet<Ep> = eps.iter().copied().collect();
    let watch = f.action == "watch";
    if watch && o.again {
        // Прежнюю раздачу дополнили: участники уйдут в новую, поэтому и открытые серии берём из неё
        want.extend(t.episodes.iter().filter(|e| e.own && e.stream).map(|e| e.at));
    }
    let dict = scan::studio_dict(&st.db).await?;
    let content = match inside(&i.info, t, p.seasons.as_slice(), &seasons, &want, &dict) {
        Ok(c) if c.eps.iter().any(|e| eps.contains(e)) => c,
        Ok(_) => {
            let why = "внутри нет нужных серий";
            note(&st.db, "found", Some(t.id), &name(eps), &o.title, &p.found.indexer, why).await?;
            return Ok(Err(Miss::Skip(format!("в раздаче «{}» нет нужных серий", o.title))));
        }
        Err(why) => {
            ban(st, &i.info.hash, &o.title, o.size, Some(t.id), why).await?;
            note(&st.db, "blocked", Some(t.id), &name(eps), &o.title, &p.found.indexer, why).await?;
            return Ok(Err(Miss::Skip(format!("раздача «{}»: {why}", o.title))));
        }
    };
    if !watch && !fits(st, t.id, content.size).await? {
        note(&st.db, "failed", Some(t.id), &name(eps), &o.title, &p.found.indexer, "на диске не хватает места").await?;
        return Ok(Err(Miss::NoSpace));
    }
    let grab: Uuid =
        sqlx::query_scalar("INSERT INTO grabs (title_id, info_hash, release, size_bytes, indexer) VALUES ($1,$2,$3,$4,$5) RETURNING id")
            .bind(t.id)
            .bind(&i.info.hash)
            .bind(&o.title)
            .bind(o.size)
            .bind(&p.found.indexer)
            .fetch_one(&st.db)
            .await?;
    let what = Take {
        library_id: None,
        files: content.files,
        keep: !watch,
        title_id: Some(t.id),
        season: only(&p.seasons),
        episode: None,
        user_id: f.user_id,
        grab_id: Some(grab),
    };
    let taken = downloads::take(st, source, &i, what).await;
    // Файлы добавились к уже открытой раздаче: у неё своя запись, а новая лишняя
    let extended = sqlx::query("DELETE FROM grabs g WHERE id = $1 AND NOT EXISTS (SELECT 1 FROM downloads WHERE grab_id = g.id)")
        .bind(grab)
        .execute(&st.db)
        .await?
        .rows_affected()
        > 0;
    if let Err(e) = taken {
        note(&st.db, "failed", Some(t.id), &name(eps), &o.title, &p.found.indexer, &e.to_string()).await?;
        return Ok(Err(Miss::Skip(e.to_string())));
    }
    if extended {
        sqlx::query("UPDATE grabs SET checked_at = NULL WHERE info_hash = $1").bind(&i.info.hash).execute(&st.db).await?;
    }
    let got: Vec<Ep> = content.eps.into_iter().collect();
    note(&st.db, "taken", Some(t.id), &name(&got), &o.title, &p.found.indexer, reason).await?;
    Ok(Ok(got))
}
fn only(seasons: &[i32]) -> Option<i32> {
    match seasons {
        [s] => Some(*s),
        _ => None,
    }
}

struct Content {
    /// None — раздача нужна целиком
    files: Option<Vec<i32>>,
    eps: BTreeSet<Ep>,
    size: u64,
}

/// Какие файлы раздачи нужны ради этих серий. Ошибка — раздача негодная.
fn inside(
    info: &dalycinema_torrents::engine::Info,
    t: &Title,
    release: &[i32],
    seasons: &[matching::Season],
    want: &BTreeSet<Ep>,
    dict: &StudioDict,
) -> Result<Content, &'static str> {
    let ext = |p: &str| Path::new(p).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if info.files.iter().any(|f| ["exe", "scr", "bat", "cmd", "msi", "lnk", "vbs", "js", "ps1"].contains(&ext(&f.path).as_str())) {
        return Err("внутри программа, а не только видео");
    }
    if !info.files.iter().any(|f| file_kind(&f.path) == FileKind::Video) {
        return Err("внутри нет видео");
    }
    let hint = match (t.movie, t.anime) {
        (true, _) => Hint::Movies,
        (_, true) => Hint::Anime,
        _ => Hint::Series,
    };
    let first = seasons.iter().find(|s| s.0 == 1).map_or(0, |s| s.2);
    let places = |path: &str| -> Vec<Ep> {
        if t.movie {
            return vec![MOVIE];
        }
        let rel = if info.files.len() > 1 { format!("{}/{path}", info.name) } else { path.to_string() };
        let Some(g) = scan::guess(&rel, hint, dict).and_then(|g| serde_json::from_value::<matching::Guess>(g).ok()) else {
            return vec![];
        };
        // Как и в каталоге: сквозной номер за пределами первого сезона — серия следующих
        if let (None, Some(absolute)) = (g.season, g.absolute.filter(|a| first > 0 && *a > first))
            && let Some(ep) = matching::place(seasons, absolute)
        {
            return vec![ep];
        }
        streaming::spot(&g, only(release), seasons).map(|(s, n)| n.into_iter().map(|n| (s, n)).collect()).unwrap_or_default()
    };
    let spots: BTreeMap<usize, Vec<Ep>> =
        (info.files.iter().enumerate()).filter(|(_, f)| file_kind(&f.path) != FileKind::Other).map(|(i, f)| (i, places(&f.path))).collect();
    let video = |i: &usize| file_kind(&info.files[*i].path) == FileKind::Video;
    let useful: Vec<usize> = spots.iter().filter(|(_, eps)| eps.iter().any(|e| want.contains(e))).map(|(i, _)| *i).collect();
    let eps = useful.iter().filter(|i| video(i)).flat_map(|i| spots[i].iter().copied()).filter(|e| want.contains(e)).collect();
    let whole = spots.keys().filter(|i| video(i)).all(|i| useful.contains(i));
    let size = |i: usize| info.files[i].size;
    Ok(Content {
        size: if whole { info.files.iter().map(|f| f.size).sum() } else { useful.iter().map(|i| size(*i)).sum() },
        files: (!whole).then(|| useful.iter().map(|i| *i as i32).collect()),
        eps,
    })
}

/// Хватит ли места и там, куда качается, и там, куда ляжет.
async fn fits(st: &AppState, title: Uuid, size: u64) -> AppResult<bool> {
    let library = streaming::library_for(st, Some(title), &[]).await?;
    let path: String = sqlx::query_scalar("SELECT path FROM libraries WHERE id = $1").bind(library).fetch_one(&st.db).await?;
    let free = free_space(vec![path.into(), st.config.data_dir.clone()]).await?;
    Ok(free.is_none_or(|f| f > size + RESERVE))
}

// ─── Чёрный список ───

async fn ban(st: &AppState, hash: &str, name: &str, size: i64, title: Option<Uuid>, reason: &str) -> sqlx::Result<()> {
    sqlx::query("INSERT INTO blocklist (info_hash, name, size_bytes, title_id, reason) VALUES ($1,$2,$3,$4,$5) ON CONFLICT (info_hash) DO UPDATE SET reason = $5, at = now()")
        .bind(hash).bind(name).bind(size).bind(title).bind(reason).execute(&st.db).await?;
    Ok(())
}

/// Убирает раздачу, больше её не берёт и сразу ищет замену.
pub async fn block(st: &AppState, download: Uuid, reason: &str) -> AppResult<()> {
    let (hash, name, size, title, title_name, indexer): (String, String, i64, Option<Uuid>, Option<String>, Option<String>) =
        sqlx::query_as(
            "SELECT d.info_hash, coalesce(g.release, d.name), coalesce(g.size_bytes, d.size_bytes), d.title_id, t.title, g.indexer
         FROM downloads d LEFT JOIN grabs g ON g.id = d.grab_id LEFT JOIN titles t ON t.id = d.title_id WHERE d.id = $1",
        )
        .bind(download)
        .fetch_one(&st.db)
        .await?;
    ban(st, &hash, &name, size, title, reason).await?;
    note(&st.db, "blocked", title, title_name.as_deref().unwrap_or(&name), &name, indexer.as_deref().unwrap_or_default(), reason).await?;
    sqlx::query("UPDATE grabs SET checked_at = now() WHERE id = (SELECT grab_id FROM downloads WHERE id = $1)")
        .bind(download)
        .execute(&st.db)
        .await?;
    downloads::discard(st, download).await?;
    if let Some(t) = title {
        hurry(&st.db, t).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use dalycinema_torrents::engine::{FileInfo, Info};

    use super::*;

    fn info(files: &[&str]) -> Info {
        let files = files.iter().map(|p| FileInfo { path: p.to_string(), size: 1 << 30 }).collect();
        Info { hash: "0".repeat(40), name: "Тихий маяк WEB-DL 1080p".into(), files }
    }
    fn title(movie: bool) -> Title {
        Title { id: Uuid::nil(), name: "Тихий маяк".into(), movie, anime: false, ended: None, episodes: vec![] }
    }
    fn pick(files: &[&str], release: &[i32], want: &[Ep]) -> Result<(Option<Vec<i32>>, Vec<Ep>), &'static str> {
        let want = want.iter().copied().collect();
        let movie = want == [MOVIE].into();
        inside(&info(files), &title(movie), release, &[(1, 1, 7), (2, 1, 13)], &want, StudioDict::builtin())
            .map(|c| (c.files, c.eps.into_iter().collect()))
    }

    #[test]
    fn only_needed_files() {
        let season = ["Quiet Beacon - S02E01.mkv", "Quiet Beacon - S02E02.mkv", "Rus Sound/Quiet Beacon - S02E02.mka", "info.txt"];
        assert_eq!(pick(&season, &[2], &[(2, 2)]), Ok((Some(vec![1, 2]), vec![(2, 2)])), "серия с её отдельной озвучкой");
        assert_eq!(pick(&season, &[2], &[(2, 1), (2, 2), (2, 3)]), Ok((None, vec![(2, 1), (2, 2)])), "нужно всё — берём целиком");
        assert_eq!(pick(&season, &[2], &[(1, 1)]), Ok((Some(vec![]), vec![])));
        // Сезон назван только в заголовке раздачи
        assert_eq!(pick(&["Quiet Beacon - 03.mkv", "Quiet Beacon - 04.mkv"], &[2], &[(2, 4)]), Ok((Some(vec![1]), vec![(2, 4)])));
        assert_eq!(pick(&["The.Beacon.2019.1080p.mkv"], &[], &[MOVIE]), Ok((None, vec![MOVIE])));
        assert_eq!(pick(&["Quiet Beacon - S02E01.mkv", "codec.exe"], &[2], &[(2, 1)]), Err("внутри программа, а не только видео"));
        assert_eq!(pick(&["Quiet Beacon.rar"], &[2], &[(2, 1)]), Err("внутри нет видео"));
    }

    #[test]
    fn asks_for_new_first() {
        let ask = |eps: &[Ep], turn| {
            let need = Need { missing: eps.iter().copied().collect(), ..Need::default() };
            asks(&need, turn).into_iter().map(|a| (a.0, a.1)).collect::<Vec<_>>()
        };
        assert_eq!(ask(&[MOVIE], 0), [(None, None)]);
        assert_eq!(ask(&[(1, 1), (1, 2), (1, 3), (2, 7), (2, 8)], 0), [(Some(2), Some(8)), (Some(2), Some(7)), (Some(1), None)]);
        let many: Vec<Ep> = (1..=5).flat_map(|s| (1..=4).map(move |e| (s, e))).collect();
        assert_eq!(ask(&many, 0), [(Some(5), None), (Some(4), None), (Some(3), None)]);
        assert_eq!(ask(&many, 2), [(Some(5), None), (Some(2), None), (Some(1), None)], "до старых сезонов очередь тоже доходит");
        assert!(near("тёзка: второе название — «Маяк»") && !near("нет сезона 2: здесь 1"));
    }

    #[test]
    fn scope_of_a_follow() {
        let episode = |at, date: &str, have| Episode {
            id: None,
            at,
            date: date.parse().ok(),
            out: Out::Yes,
            runtime_ms: None,
            have,
            own: have,
            stream: false,
            height: have.then_some(720),
            seen: at == (1, 3),
        };
        let mut t = title(false);
        t.episodes = vec![
            episode((0, 1), "2026-01-01", false),
            episode((1, 1), "2026-01-01", true),
            episode((1, 2), "2026-01-08", false),
            episode((1, 3), "2026-01-15", false),
            episode((2, 1), "2026-06-01", false),
        ];
        let f = |mode: &str, seasons: &[i32]| Follow {
            title_id: Uuid::nil(),
            mode: mode.into(),
            seasons: seasons.to_vec(),
            action: "download".into(),
            profile_id: None,
            user_id: None,
            created_at: "2026-05-01T00:00:00Z".parse().unwrap(),
            checked_at: None,
            next_at: Utc::now(),
            last_result: None,
        };
        let missing = |mode, seasons: &[i32]| t.missing(Some(&f(mode, seasons))).iter().map(|e| e.at).collect::<Vec<_>>();
        assert_eq!(missing("all", &[]), [(1, 2), (2, 1)], "спецвыпуски — только по просьбе, посмотренное не возвращается");
        assert_eq!(missing("future", &[]), [(2, 1)]);
        assert_eq!(missing("future", &[1]), [(1, 2), (2, 1)]);
        assert_eq!(missing("season", &[0]), [(0, 1)]);
        let r = Rules { upgrade_to: Some(1080), ..Rules::default() };
        assert_eq!(t.need(&f("all", &[]), &r, &HashMap::new()).better.len(), 1);
        assert!(t.need(&f("missing", &[]), &r, &HashMap::new()).better.is_empty());
    }
}
