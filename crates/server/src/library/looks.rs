//! Осмотр раздач: берёт раздачу «в гости», читает начало одного файла и запоминает, что внутри на самом деле.
//!
//! В памяти остаются только факты и хеш. Самого файла .torrent и ссылок в ней нет: в них бывает личный ключ того, кто
//! их получил, — поэтому и в журнал попадает только хеш.

use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, atomic::Ordering},
    time::{Duration, Instant},
};

use dalycinema_naming::{Hint, StudioDict};
use sqlx::{PgPool, types::Json};
use tokio::sync::{Semaphore, SemaphorePermit};
use uuid::Uuid;

use super::{
    inside::{self, Inside, Item, Known, Said, State},
    matching::Season,
    releases::{Found, Wanted},
    scan,
};
use crate::{
    AppState,
    error::{AppError, AppResult},
    media::probe,
    routes::{
        downloads::{self, Inspected},
        releases::{self, Release},
    },
    shared::Shared,
    torrents,
};

/// Столько раздач осматривается сразу на всём сервере
const SEATS: u32 = 4;
/// Получить саму раздачу: по magnet-ссылке её состав присылают участники
const FETCH: Duration = Duration::from_secs(30);
/// Прочитать начало файла
const HEAD: Duration = Duration::from_secs(25);
/// Никто не откликнулся за это время — не откликнется и дальше
const QUIET: Duration = Duration::from_secs(15);
/// На страницу раздачи у плагина
const PAGE: Duration = Duration::from_secs(12);
/// Столько раз в сутки за раздачами ходим к одному источнику: у сайтов на это бывает предел
const A_DAY: i64 = 150;
/// Неудача и молчание помнятся недолго
const AGAIN: &str = "6 hours";

/// Осмотры, которые идут сейчас: двое, открывшие один список, смотрят в раздачу один раз.
pub struct Looks {
    seats: Semaphore,
    running: Arc<Shared<Known>>,
}
impl Default for Looks {
    fn default() -> Self {
        Self { seats: Semaphore::new(SEATS as usize), running: Shared::new(Duration::ZERO, Duration::ZERO, Duration::from_secs(1), 500) }
    }
}
impl Looks {
    /// Пока кто-то смотрит недокачанное, осматриваем по одной: скорость нужнее зрителю.
    async fn seat(&self, st: &AppState) -> Option<SemaphorePermit<'_>> {
        let watched = st.sessions.live().iter().any(|s| s.torrent.is_some() && s.partial.load(Ordering::Relaxed));
        self.seats.acquire_many(if watched { SEATS } else { 1 }).await.ok()
    }
}

/// Ради чего осмотр: какой файл читать.
#[derive(Clone, Debug)]
pub struct Goal {
    movie: bool,
    hint: Hint,
    seasons: Vec<Season>,
    /// Серии по порядку желания: в их заголовок и заглядываем
    next: Vec<(i32, i32)>,
}
impl Goal {
    pub fn first(mut self, eps: &[(i32, i32)]) -> Self {
        self.next = [eps, &self.next].concat();
        self
    }
}
pub async fn goal(st: &AppState, w: &Wanted, title: Uuid, user: Option<Uuid>) -> AppResult<Goal> {
    let next: Vec<(i32, i32)> = match (w.season, w.episode) {
        (Some(s), Some(e)) => vec![(s, e)],
        _ if w.movie => vec![],
        _ => {
            sqlx::query_as(
                "SELECT e.season, e.number FROM episodes e LEFT JOIN watch_state w ON w.episode_id = e.id AND w.user_id = $2
                 WHERE e.title_id = $1 AND ($3::int IS NULL OR e.season = $3) ORDER BY e.season = 0, coalesce(w.watched, false), e.season, e.number",
            )
            .bind(title)
            .bind(user)
            .bind(w.season)
            .fetch_all(&st.db)
            .await?
        }
    };
    let hint = match (w.movie, w.anime) {
        (true, _) => Hint::Movies,
        (_, true) => Hint::Anime,
        _ => Hint::Series,
    };
    Ok(Goal { movie: w.movie, hint, seasons: w.seasons.clone(), next })
}

// ─── Память ───

/// Строка выдачи: то же название и тот же размер у того же источника — та же раздача.
fn key(r: &Release) -> String {
    hex::encode(crate::crypto::sha256(format!("{}\n{}\n{}", r.indexer_id, r.title, r.size_bytes)))
}

type Row = (String, Option<Json<Said>>, bool, Option<Json<Inside>>);
async fn load(db: &PgPool, keys: &[String], hashes: &[Option<String>]) -> sqlx::Result<HashMap<String, (Known, bool)>> {
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT x.key, k.said, coalesce(k.failed_at > now() - $3::interval, false), l.facts FROM unnest($1::text[], $2::text[]) x(key, hash)
         LEFT JOIN look_links k ON k.key = x.key
         LEFT JOIN looks l ON l.info_hash = coalesce(k.info_hash, x.hash) AND (l.looked_at > now() - $3::interval OR l.facts->>'state' NOT IN ('silent', 'broken'))",
    )
    .bind(keys)
    .bind(hashes)
    .bind(AGAIN)
    .fetch_all(db)
    .await?;
    let known = |(key, said, failed, facts): Row| (key, (Known { inside: facts.map(|f| f.0), said: said.map(|s| s.0) }, failed));
    Ok(rows.into_iter().map(known).collect())
}

/// Дополняет находки тем, что о них уже известно. Спрашивает только базу.
pub async fn recall(st: &AppState, list: &mut [Found<Release>], hint: Hint, dict: &StudioDict) {
    let new: Vec<&mut Found<Release>> = list.iter_mut().filter(|f| f.known.is_none()).collect();
    if new.is_empty() {
        return;
    }
    let keys: Vec<String> = new.iter().map(|f| key(&f.extra)).collect();
    let hashes: Vec<Option<String>> = new.iter().map(|f| f.extra.hash.clone()).collect();
    let mut known = match load(&st.db, &keys, &hashes).await {
        Ok(k) => k,
        Err(error) => {
            tracing::error!(%error, "cannot recall looks");
            HashMap::new()
        }
    };
    let _ = sqlx::query("UPDATE look_links SET seen_at = now() WHERE key = ANY($1) AND seen_at < now() - interval '1 day'")
        .bind(&keys)
        .execute(&st.db)
        .await;
    for (f, key) in new.into_iter().zip(keys) {
        let (mut k, _) = known.remove(&key).unwrap_or_default();
        if k.said.is_none() {
            k.said = f.extra.contents.as_ref().and_then(|c| inside::said(c, hint, dict));
        }
        f.known = Some(Arc::new(k));
    }
}

/// Факты о раздаче, если они ещё годятся.
async fn facts(db: &PgPool, hash: &str) -> sqlx::Result<Option<Inside>> {
    let found: Option<Json<Inside>> = sqlx::query_scalar(
        "SELECT facts FROM looks WHERE info_hash = $1 AND (looked_at > now() - $2::interval OR facts->>'state' NOT IN ('silent', 'broken'))",
    )
    .bind(hash)
    .bind(AGAIN)
    .fetch_optional(db)
    .await?;
    Ok(found.map(|f| f.0))
}
async fn remember(db: &PgPool, hash: &str, i: &Inside) -> sqlx::Result<()> {
    // Замолчавшая раздача не отменяет того, что о ней уже узнали
    sqlx::query(
        "INSERT INTO looks (info_hash, facts) VALUES ($1, $2) ON CONFLICT (info_hash) DO UPDATE SET facts = $2, looked_at = now()
         WHERE looks.facts->>'state' IN ('silent', 'broken') OR $2->>'state' = 'checked'",
    )
    .bind(hash)
    .bind(Json(i))
    .execute(db)
    .await?;
    Ok(())
}
/// Дописывает в строку выдачи то, что узнали: чего нет — остаётся прежним.
async fn link(db: &PgPool, r: &Release, hash: Option<&str>, said: Option<&Said>, asked: bool, failed: bool) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO look_links (key, indexer, info_hash, said, asked_at, failed_at) VALUES ($1, $2, $3, $4, CASE WHEN $5 THEN now() END, CASE WHEN $6 THEN now() END)
         ON CONFLICT (key) DO UPDATE SET info_hash = coalesce($3, look_links.info_hash), said = coalesce($4, look_links.said),
             asked_at = coalesce(excluded.asked_at, look_links.asked_at), failed_at = excluded.failed_at, seen_at = now()",
    )
    .bind(key(r))
    .bind(r.indexer_id)
    .bind(hash)
    .bind(said.map(Json))
    .bind(asked)
    .bind(failed)
    .execute(db)
    .await?;
    Ok(())
}
/// Забывает то, что давно никто не находил.
pub async fn sweep(db: &PgPool) -> sqlx::Result<()> {
    sqlx::query("DELETE FROM look_links WHERE seen_at < now() - interval '180 days'").execute(db).await?;
    sqlx::query("DELETE FROM looks l WHERE looked_at < now() - interval '180 days' AND NOT EXISTS (SELECT 1 FROM look_links k WHERE k.info_hash = l.info_hash)")
        .execute(db)
        .await?;
    Ok(())
}

// ─── Осмотр ───

/// Текст ошибки для журнала — без адресов: в них бывают ключи.
fn quiet(e: &dyn std::fmt::Display) -> String {
    let safe = |w: &str| !w.contains("://") && !w.contains("magnet:");
    format!("{e:#}").split_whitespace().map(|w| if safe(w) { w } else { "…" }).collect::<Vec<_>>().join(" ")
}

/// За раздачей к источнику осмотр ходит только отсюда.
async fn fetch(st: &AppState, r: &Release) -> AppResult<Inspected> {
    downloads::inspect_source(st, &r.source, false).await
}

/// Сколько раз за сутки за раздачами уже ходили к этому источнику.
async fn used(db: &PgPool, indexer: Uuid) -> sqlx::Result<i64> {
    sqlx::query_scalar("SELECT count(*) FROM look_links WHERE indexer = $1 AND asked_at > now() - interval '1 day'")
        .bind(indexer)
        .fetch_one(db)
        .await
}
/// Получает раздачу заранее, не заглядывая внутрь. Не вышло — её получат, когда выберут.
pub async fn prepare(st: &AppState, r: &Release) {
    // Кто запретил заглядывать в раздачи, тот не хочет и лишних запросов
    if !st.settings().await.is_ok_and(|s| s.look_inside) {
        return;
    }
    let ask = r.hash.is_none();
    if ask && used(&st.db, r.indexer_id).await.is_ok_and(|n| n >= A_DAY) {
        return;
    }
    if let Ok(Ok(i)) = tokio::time::timeout(FETCH, fetch(st, r)).await {
        let _ = link(&st.db, r, Some(&i.info.hash), None, ask, false).await;
    }
}

/// Осматривает найденную раздачу. `seasons` — её сезоны по названию. Ошибка — не вышло сейчас.
pub async fn look(st: &AppState, r: &Release, seasons: &[i32], goal: &Arc<Goal>) -> Result<Arc<Known>, String> {
    let (st2, r2, seasons, goal) = (st.clone(), r.clone(), seasons.to_vec(), goal.clone());
    let mut ticket = st.looks.running.ask(key(r), move || Box::pin(async move { inner(&st2, &r2, &seasons, &goal).await }));
    ticket.get().await
}
async fn inner(st: &AppState, r: &Release, seasons: &[i32], goal: &Goal) -> Result<Known, String> {
    let wrong = |e: sqlx::Error| e.to_string();
    let dict = scan::studio_dict(&st.db).await.map_err(wrong)?;
    let (mut known, failed) =
        load(&st.db, &[key(r)], std::slice::from_ref(&r.hash)).await.map_err(wrong)?.remove(&key(r)).unwrap_or_default();
    if known.inside.is_some() || failed {
        return Ok(known);
    }
    let _seat = st.looks.seat(st).await;
    let page = async {
        if known.said.is_some() {
            return None;
        }
        // Страница — подспорье: не открылась, и ладно
        let c = tokio::time::timeout(PAGE, releases::page(st, r.id)).await.ok()??;
        inside::said(&c, goal.hint, &dict)
    };
    // Ссылка magnet уже в выдаче: источник ради неё не беспокоим
    let ask = r.hash.is_none();
    let within = !ask || used(&st.db, r.indexer_id).await.map_err(wrong)? < A_DAY;
    let own = async {
        if !within {
            return Ok(None);
        }
        let Ok(i) = tokio::time::timeout(FETCH, fetch(st, r)).await else {
            let silent = Inside { state: State::Silent, ..Inside::default() };
            if let Some(h) = &r.hash {
                remember(&st.db, h, &silent).await?;
            }
            return Ok(Some(silent));
        };
        let i = i?;
        link(&st.db, r, Some(&i.info.hash), None, ask, false).await?;
        Ok::<_, AppError>(Some(examine(st, &i, seasons, goal, &dict).await?))
    };
    let (said, own) = tokio::join!(page, own);
    known.said = known.said.or(said);
    let mut failed = false;
    match own {
        Ok(facts) => known.inside = facts,
        // Дело не в раздаче: домашний агент или торрент-сервис вернётся
        Err(AppError::Conflict { message, .. }) => return Err(message.to_string()),
        Err(e) => {
            failed = true;
            tracing::info!(indexer = r.indexer, error = quiet(&e), "cannot look into a release");
        }
    }
    link(&st.db, r, None, known.said.as_ref(), false, failed).await.map_err(wrong)?;
    Ok(known)
}

/// То же для уже открытой раздачи: слежение заглядывает в неё прежде, чем качать.
pub(crate) async fn check(st: &AppState, r: &Release, i: &Inspected, seasons: &[i32], goal: &Goal) -> AppResult<Known> {
    let dict = scan::studio_dict(&st.db).await?;
    link(&st.db, r, Some(&i.info.hash), None, false, false).await?;
    let _seat = st.looks.seat(st).await;
    let inside = Some(examine(st, i, seasons, goal, &dict).await?);
    Ok(Known { inside, said: r.contents.as_ref().and_then(|c| inside::said(c, goal.hint, &dict)) })
}

/// Что внутри открытой раздачи. Осмотренную раньше заново не читает.
pub(crate) async fn examine(st: &AppState, i: &Inspected, seasons: &[i32], goal: &Goal, dict: &StudioDict) -> AppResult<Inside> {
    if let Some(known) = facts(&st.db, &i.info.hash).await? {
        return Ok(known);
    }
    let files: Vec<Item> = i.info.files.iter().map(|f| Item { path: &f.path, size: f.size }).collect();
    let (state, parts) = inside::shape(&i.info.name, &files, goal.hint, dict);
    let (audio, subs) = inside::beside(&i.info.name, &files, goal.hint, dict);
    let file = inside::pick(&parts, seasons, &goal.seasons, goal.movie, &goal.next);
    let mut found = Inside { state: state.unwrap_or_default(), parts, audio, subs, ..Inside::default() };
    match file.filter(|_| state.is_none()) {
        Some(file) => found = head(st, i, file, found, dict).await?,
        None if state.is_none() => found.state = State::Empty,
        None => {}
    }
    remember(&st.db, &i.info.hash, &found).await?;
    Ok(found)
}

/// Читает начало файла у раздающих.
async fn head(st: &AppState, i: &Inspected, file: usize, known: Inside, dict: &StudioDict) -> AppResult<Inside> {
    st.torrents.peek(&i.torrent).await?;
    let f = &i.info.files[file];
    let path = torrents::path(&i.info.hash, &f.path);
    let path = Path::new(&path);
    let started = Instant::now();
    let ms = || started.elapsed().as_millis() as u32;
    let mut answered = None;
    let nobody = async {
        loop {
            if let Ok(s) = st.torrents.status(&i.info.hash).await {
                if answered.is_none() && (s.peers > 0 || s.files.get(file).is_some_and(|f| f.done > 0)) {
                    answered = Some(ms());
                }
                if s.error.is_some() {
                    return;
                }
            }
            if answered.is_none() && started.elapsed() > QUIET {
                return;
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    };
    let read = tokio::select! {
        r = probe::glance(path) => Some(r),
        () = nobody => None,
        () = tokio::time::sleep(HEAD) => None,
    };
    let known = Inside { answered_ms: answered, ..known };
    Ok(match read {
        Some(Ok(p)) => Inside { read_ms: Some(ms()), answered_ms: answered.or(Some(ms())), ..inside::read(&p, known, dict) },
        Some(Err(error)) => {
            tracing::info!(hash = i.info.hash, error = quiet(&error), "a release is not readable");
            Inside { state: State::Broken, ..known }
        }
        // Участник мог поздороваться и ничего не прислать
        None => Inside { answered_ms: None, ..known },
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn no_addresses_in_the_log() {
        assert_eq!(super::quiet(&"exit 1: http://127.0.0.1:1/key/a.mkv: Invalid data (magnet:?tr=x)"), "exit 1: … Invalid data …");
    }
}
