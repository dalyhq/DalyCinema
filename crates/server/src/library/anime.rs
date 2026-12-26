//! Аниме: что о тайтле знают AniList и Jikan сверх обычного описания — сезоны, следующая серия, персонажи, филлеры.
//!
//! Чужие ответы лежат в `anime_cache`: устаревший отдаётся сразу и обновляется в фоне, поэтому страница никогда не ждёт
//! того, что уже видели, а без сети показывает прошлое.

pub mod dubs;

use std::{
    collections::{HashMap, HashSet},
    sync::Mutex,
    time::{Duration, Instant},
};

use chrono::{DateTime, NaiveDate, Utc};
use futures_util::future::join_all;
use serde_json::{Map, Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    AppState,
    metadata::{Hit, anilist, jikan, tmdb::Tmdb, translated},
    routes::catalog::VISIBLE,
    state::ServerSettings,
};

/// Дело в расписании
pub const TASK: &str = "anime";
const HOUR: Duration = Duration::from_secs(3600);
const DAY: Duration = Duration::from_secs(24 * 3600);
/// Служба не ответила: столько не спрашиваем снова
const RETRY: Duration = Duration::from_secs(60);
/// Столько ждём того, чего ещё не видели
pub const WAIT: Duration = Duration::from_secs(8);
/// Длиннее цепочки сезонов не идём
const CHAIN: usize = 16;
/// Сколько тайтлов обновить за один обход и пауза между ними: лимит AniList общий с витриной
const ROUND: usize = 300;
const BETWEEN: Duration = Duration::from_secs(3);

// ─── Память о чужих ответах ───

/// Ключ → когда можно спросить снова. Пока запрос идёт, второй такой же не начинается.
static ASKED: Mutex<Option<HashMap<String, Instant>>> = Mutex::new(None);
/// Запрос дольше этого считаем потерянным
const LOST: Duration = Duration::from_secs(300);

fn claim(key: &str) -> bool {
    let mut all = ASKED.lock().unwrap_or_else(|e| e.into_inner());
    let all = all.get_or_insert_default();
    let now = Instant::now();
    all.retain(|_, until| *until > now);
    if all.contains_key(key) {
        return false;
    }
    all.insert(key.into(), now + LOST);
    true
}
fn release(key: &str, pause: Duration) {
    let mut all = ASKED.lock().unwrap_or_else(|e| e.into_inner());
    all.get_or_insert_default().insert(key.into(), Instant::now() + pause);
}

async fn kept(db: &PgPool, key: &str) -> sqlx::Result<Option<(Value, DateTime<Utc>)>> {
    sqlx::query_as("SELECT data, at FROM anime_cache WHERE key = $1").bind(key).fetch_optional(db).await
}
async fn keep(db: &PgPool, key: &str, data: &Value) -> sqlx::Result<()> {
    sqlx::query("INSERT INTO anime_cache (key, data) VALUES ($1, $2) ON CONFLICT (key) DO UPDATE SET data = $2, at = now()")
        .bind(key)
        .bind(data)
        .execute(db)
        .await?;
    Ok(())
}
fn older(at: DateTime<Utc>, than: Duration) -> bool {
    (Utc::now() - at).to_std().is_ok_and(|age| age > than)
}

/// Прежний ответ — сразу, свежий — в фоне. Не видели ни разу — ждём не дольше `wait`; `None` — ответа пока нет.
async fn cached<L, F>(st: &AppState, key: String, ttl: Duration, wait: Duration, load: L) -> sqlx::Result<Option<Value>>
where
    L: FnOnce(AppState) -> F + Send + 'static,
    F: Future<Output = anyhow::Result<Value>> + Send + 'static,
{
    let have = kept(&st.db, &key).await?;
    if have.as_ref().is_some_and(|(_, at)| !older(*at, ttl)) {
        return Ok(have.map(|h| h.0));
    }
    if claim(&key) {
        let (st, key) = (st.clone(), key.clone());
        // Отдельной задачей: человек мог уйти со страницы, а ответ пригодится следующему
        let task = tokio::spawn(async move {
            let done = match load(st.clone()).await {
                Ok(data) => keep(&st.db, &key, &data).await.map_err(Into::into),
                Err(e) => Err(e),
            };
            let pause = if done.is_ok() { Duration::ZERO } else { RETRY };
            if let Err(e) = done {
                tracing::warn!(key, error = format!("{e:#}"), "cannot ask about anime");
            }
            release(&key, pause);
        });
        if have.is_none() && !wait.is_zero() {
            let _ = tokio::time::timeout(wait, task).await;
        }
    } else if have.is_none() && !wait.is_zero() {
        // Спрашивает уже кто-то другой: ждём его ответ
        let until = Instant::now() + wait;
        while Instant::now() < until && busy(&key) {
            tokio::time::sleep(Duration::from_millis(200)).await;
            if let Some(found) = kept(&st.db, &key).await? {
                return Ok(Some(found.0));
            }
        }
    }
    if have.is_some() {
        return Ok(have.map(|h| h.0));
    }
    Ok(kept(&st.db, &key).await?.map(|h| h.0))
}
/// Запрос ещё идёт, а не отдыхает после неудачи.
fn busy(key: &str) -> bool {
    let all = ASKED.lock().unwrap_or_else(|e| e.into_inner());
    all.as_ref().and_then(|a| a.get(key)).is_some_and(|until| until.saturating_duration_since(Instant::now()) > RETRY)
}

// ─── Расписание ───

/// Серия из расписания AniList.
pub struct Airing {
    pub at: DateTime<Utc>,
    pub episode: i32,
    pub anilist: i64,
    pub format: Option<String>,
    pub hit: Hit,
    /// То же по-русски и с номером TMDB, если его уже нашли
    pub local: Option<Hit>,
}

/// Что выходит в эти дни по UTC. Второе — ответил ли AniList хоть раз на каждый из дней.
pub async fn airing(st: &AppState, s: &ServerSettings, days: Vec<NaiveDate>) -> sqlx::Result<(Vec<Airing>, bool)> {
    let today = Utc::now().date_naive();
    let raw = join_all(days.iter().map(|day| {
        let day = *day;
        // Прошлое уже не изменится, а ближайшие серии иногда переносят
        let ttl = if (today - day).num_days() > 1 { DAY * 7 } else { HOUR * 3 };
        cached(st, format!("airing:{day}"), ttl, WAIT, move |st| async move {
            let from = day.and_time(chrono::NaiveTime::MIN).and_utc().timestamp();
            anilist::airing(&st, from, from + 86_400).await
        })
    }))
    .await;
    let raw: Vec<Option<Value>> = raw.into_iter().collect::<sqlx::Result<_>>()?;
    let whole = raw.iter().all(Option::is_some);
    let names = join_all(days.iter().zip(&raw).map(|(day, list)| {
        let media: Vec<Value> = list.iter().flat_map(|l| l.as_array().into_iter().flatten().map(|a| a["media"].clone())).collect();
        names(st, s, *day, media)
    }))
    .await;
    let mut out = Vec::new();
    for (list, names) in raw.into_iter().zip(names) {
        let names = names?;
        for a in list.iter().flat_map(|l| l.as_array().into_iter().flatten()) {
            let m = &a["media"];
            let (Some(hit), Some(at)) =
                (anilist::hit(m, anilist::kind_of(m)), a["at"].as_i64().and_then(|t| DateTime::from_timestamp(t, 0)))
            else {
                continue;
            };
            let local = names.get(&hit.id.to_string()).and_then(|v| serde_json::from_value(v.clone()).ok());
            out.push(Airing {
                at,
                episode: a["episode"].as_i64().unwrap_or(0) as i32,
                anilist: hit.id,
                format: m["format"].as_str().map(str::to_string),
                hit,
                local,
            });
        }
    }
    out.sort_by(|a, b| (a.at, &a.hit.title).cmp(&(b.at, &b.hit.title)));
    Ok((out, whole))
}

/// Переводы TMDB для серий одного дня. Их не ждём: в первый раз названия будут как у AniList.
async fn names(st: &AppState, s: &ServerSettings, day: NaiveDate, media: Vec<Value>) -> sqlx::Result<Map<String, Value>> {
    let Some(tmdb) = s.tmdb().filter(|_| !media.is_empty()).map(str::to_string) else { return Ok(Map::new()) };
    let lang = s.metadata_lang.clone();
    let found = cached(st, format!("airing-names:{lang}:{day}"), DAY, Duration::ZERO, move |st| async move {
        let hits: Vec<Hit> = media.iter().filter_map(|m| anilist::hit(m, anilist::kind_of(m))).collect();
        let ids: Vec<i64> = hits.iter().map(|h| h.id).collect();
        let found = translated(&Tmdb::new(&st, &tmdb, &lang), hits).await;
        let known = ids.iter().zip(&found).filter(|(_, h)| h.provider == "tmdb");
        Ok(Value::Object(known.map(|(id, h)| (id.to_string(), json!(h))).collect()))
    })
    .await?;
    Ok(match found {
        Some(Value::Object(m)) => m,
        _ => Map::new(),
    })
}

// ─── Сведения о тайтле ───

fn key_of(anilist: i64) -> String {
    format!("about:{anilist}")
}

/// Вся цепочка сезонов: `{ seasons: […], next? }`.
async fn load(st: &AppState, anilist: i64) -> anyhow::Result<Value> {
    let (mut seasons, mut seen, mut at) = (Vec::new(), HashSet::new(), Some(anilist));
    while let Some(id) = at.filter(|id| seasons.len() < CHAIN && seen.insert(*id)) {
        match anilist::about(st, id).await {
            Ok((about, next)) => {
                seasons.push(about);
                // У фильма продолжение — другой тайтл
                at = next.filter(|_| seasons[0]["format"] != "MOVIE");
            }
            // Без самого тайтла сказать нечего, а без продолжения — есть что
            Err(e) if seasons.is_empty() => return Err(e),
            Err(e) => {
                tracing::warn!(anilist = id, error = format!("{e:#}"), "cannot ask about a season");
                break;
            }
        }
    }
    Ok(json!({"seasons": seasons}))
}

/// Как долго верить: выходящее меняется каждую неделю, законченное — почти никогда.
fn ttl(about: &Value) -> Duration {
    let all = || about["seasons"].as_array().into_iter().flatten();
    let going = all().any(|s| matches!(s["status"].as_str(), Some("RELEASING" | "NOT_YET_RELEASED" | "HIATUS")));
    let passed = all().filter_map(|s| s["next"]["at"].as_i64()).any(|at| at < Utc::now().timestamp());
    match (passed, going) {
        (true, _) => Duration::from_secs(900),
        (_, true) => HOUR * 6,
        _ => DAY * 14,
    }
}

/// Что известно сейчас и пора ли спросить снова.
pub async fn known(db: &PgPool, anilist: i64) -> sqlx::Result<(Option<Value>, bool)> {
    Ok(match kept(db, &key_of(anilist)).await? {
        Some((v, at)) => {
            let stale = older(at, ttl(&v));
            (Some(v), stale)
        }
        None => (None, true),
    })
}

/// Спрашивает AniList и Jikan о тайтле и раскладывает ответ. `asked` — человек ждёт, иначе есть время обойти всё.
pub async fn refresh(st: &AppState, title: Uuid, wait: Duration) -> sqlx::Result<()> {
    let row: Option<(i64, String)> =
        sqlx::query_as("SELECT anilist_id, kind FROM titles WHERE id = $1 AND anime AND anilist_id IS NOT NULL")
            .bind(title)
            .fetch_optional(&st.db)
            .await?;
    let Some((anilist, kind)) = row else { return Ok(()) };
    let until = Instant::now() + wait;
    let old = known(&st.db, anilist).await?.0;
    let good = old.as_ref().map_or(HOUR, ttl);
    let about = cached(st, key_of(anilist), good, wait, move |st| async move { load(&st, anilist).await }).await?;
    let Some(about) = about else { return Ok(()) };
    let seasons = about["seasons"].as_array().map(Vec::as_slice).unwrap_or_default();
    store_seasons(&st.db, title, seasons).await?;
    if kind != "series" {
        return Ok(());
    }
    // Филлеры придут и позже: их ждём, только пока есть время
    let mut answers = Vec::new();
    for s in seasons {
        let going = s["status"] == "RELEASING";
        answers.push(match s["mal"].as_i64() {
            Some(mal) if s["status"] != "NOT_YET_RELEASED" => {
                let left = until.saturating_duration_since(Instant::now());
                let fresh = if going { DAY } else { DAY * 30 };
                cached(st, format!("fillers:{mal}"), fresh, left, move |st| async move { jikan::fillers(&st, mal).await }).await?
            }
            _ => None,
        });
    }
    mark(&st.db, title, &answers).await
}

async fn store_seasons(db: &PgPool, title: Uuid, seasons: &[Value]) -> sqlx::Result<()> {
    let number = |f: &str| seasons.iter().map(|s| s[f].as_i64()).collect::<Vec<Option<i64>>>();
    let episodes: Vec<Option<i32>> = seasons.iter().map(|s| s["episodes"].as_i64().map(|n| n as i32)).collect();
    let going: Vec<bool> = seasons.iter().map(|s| matches!(s["status"].as_str(), Some("RELEASING" | "HIATUS"))).collect();
    let mut tx = db.begin().await?;
    // Страницу открыли двое разом: пишет один за другим
    sqlx::query("SELECT 1 FROM titles WHERE id = $1 FOR UPDATE").bind(title).fetch_optional(&mut *tx).await?;
    sqlx::query("DELETE FROM anime_seasons WHERE title_id = $1 AND ord >= $2")
        .bind(title)
        .bind(seasons.len() as i32)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT INTO anime_seasons (title_id, ord, anilist_id, mal_id, episodes, going)
         SELECT $1, (n - 1)::int, a, m, e, g FROM unnest($2::bigint[], $3::bigint[], $4::int[], $5::bool[]) WITH ORDINALITY x(a, m, e, g, n) WHERE a IS NOT NULL
         ON CONFLICT (title_id, ord) DO UPDATE SET anilist_id = excluded.anilist_id, mal_id = excluded.mal_id, episodes = excluded.episodes, going = excluded.going
         WHERE (anime_seasons.anilist_id, anime_seasons.mal_id, anime_seasons.episodes, anime_seasons.going) IS DISTINCT FROM (excluded.anilist_id, excluded.mal_id, excluded.episodes, excluded.going)",
    )
    .bind(title)
    .bind(number("anilist"))
    .bind(number("mal"))
    .bind(episodes)
    .bind(going)
    .execute(&mut *tx)
    .await?;
    tx.commit().await
}

/// Отмечает серии тайтла: `answers` — по записям AniList. О чём не ответили, остаётся как было.
async fn mark(db: &PgPool, title: Uuid, answers: &[Option<Value>]) -> sqlx::Result<()> {
    if answers.iter().all(Option::is_none) {
        return Ok(());
    }
    let (chain, eps) = numbers(db, title).await?;
    let has = |v: &Value, n: i32| v.as_array().is_some_and(|l| l.iter().any(|x| x.as_i64() == Some(i64::from(n))));
    let (mut told, mut filler, mut recap) = (vec![], vec![], vec![]);
    for (id, place) in eps.iter().zip(places(&chain, &eps.iter().map(|e| (e.1, e.2)).collect::<Vec<_>>())) {
        let Some((ord, n)) = place else { continue };
        let Some(Some(a)) = answers.get(ord) else { continue };
        told.push(id.0);
        filler.push(has(&a["filler"], n));
        recap.push(has(&a["recap"], n));
    }
    sqlx::query(
        "UPDATE episodes e SET filler = x.f, recap = x.r FROM unnest($1::uuid[], $2::bool[], $3::bool[]) x(id, f, r)
         WHERE e.id = x.id AND (e.filler, e.recap) IS DISTINCT FROM (x.f, x.r)",
    )
    .bind(told)
    .bind(filler)
    .bind(recap)
    .execute(db)
    .await?;
    Ok(())
}

// ─── Два счёта серий ───

type Numbers = (Vec<Option<i32>>, Vec<(Uuid, i32, i32)>);
/// Длины записей AniList и обычные серии тайтла по порядку.
async fn numbers(db: &PgPool, title: Uuid) -> sqlx::Result<Numbers> {
    let chain = sqlx::query_scalar("SELECT episodes FROM anime_seasons WHERE title_id = $1 ORDER BY ord").bind(title).fetch_all(db).await?;
    let eps = sqlx::query_as("SELECT id, season, number FROM episodes WHERE title_id = $1 AND season > 0 ORDER BY season, number")
        .bind(title)
        .fetch_all(db)
        .await?;
    Ok((chain, eps))
}
/// Наша серия, которую AniList называет `n`-й в своей записи `anilist`: `(id, сезон, номер)`.
pub async fn locate(db: &PgPool, title: Uuid, anilist: i64, n: i32) -> sqlx::Result<Option<(Uuid, i32, i32)>> {
    let ord: Option<i32> = sqlx::query_scalar("SELECT ord FROM anime_seasons WHERE title_id = $1 AND anilist_id = $2 ORDER BY ord LIMIT 1")
        .bind(title)
        .bind(anilist)
        .fetch_optional(db)
        .await?;
    // О сезонах ещё не спрашивали: запись тайтла — его первый сезон
    let ord = ord.unwrap_or(0) as usize;
    let (mut chain, eps) = numbers(db, title).await?;
    if chain.is_empty() {
        chain.push(None);
    }
    let all = places(&chain, &eps.iter().map(|e| (e.1, e.2)).collect::<Vec<_>>());
    Ok(eps.into_iter().zip(all).find(|(_, p)| *p == Some((ord, n))).map(|(e, _)| e))
}

/// Место каждой нашей серии (сезон, номер) в записях AniList: (которая запись, номер в ней).
///
/// Сезоны совпадают не всегда: у TMDB иной сериал сложен в один сезон или разрезан по годам. Тогда серии
/// считаются подряд — но только если начало сериала у нас есть, иначе «подряд» ни о чём не говорит.
pub(super) fn places(chain: &[Option<i32>], eps: &[(i32, i32)]) -> Vec<Option<(usize, i32)>> {
    // Сезон → (сколько номеров пропустить, последняя серия). Сквозной счёт начинает второй сезон не с единицы
    let mut seasons: Vec<(i32, i32, i32)> = Vec::new();
    for (season, number) in eps {
        match seasons.last_mut().filter(|s| s.0 == *season) {
            Some(s) => s.2 = s.2.max(number - s.1),
            None => {
                let shift = if *season > 1 { number - 1 } else { 0 };
                seasons.push((*season, shift, number - shift));
            }
        }
    }
    let same = seasons.iter().all(|(n, _, count)| chain.get(*n as usize - 1).is_some_and(|c| c.is_none_or(|c| *count <= c)));
    let whole = seasons.iter().enumerate().all(|(i, s)| s.0 == i as i32 + 1);
    let before = |season: i32| seasons.iter().take_while(|s| s.0 < season).map(|s| s.2).sum::<i32>();
    let place = |(season, number): &(i32, i32)| {
        let own = number - seasons.iter().find(|s| s.0 == *season)?.1;
        if same {
            return Some((*season as usize - 1, own));
        }
        let mut n = before(*season) + own;
        for (i, count) in chain.iter().enumerate().take_while(|_| whole) {
            match count {
                Some(c) if n > *c => n -= c,
                _ => return Some((i, n)),
            }
        }
        None
    };
    eps.iter().map(place).collect()
}

// ─── Обход ───

/// Обновляет сведения об аниме, которое здесь смотрят или ждут: от них зависят «Моё» в расписании и филлеры.
pub async fn round(st: &AppState) -> anyhow::Result<()> {
    let all: Vec<(Uuid, i64)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT t.id, t.anilist_id FROM titles t WHERE t.anime AND t.anilist_id IS NOT NULL
         AND ({VISIBLE} OR EXISTS (SELECT 1 FROM follows f WHERE f.title_id = t.id)
            OR EXISTS (SELECT 1 FROM user_titles u WHERE u.title_id = t.id AND (u.in_list OR u.status IN ('watching', 'planned'))))
         ORDER BY t.opened_at DESC NULLS LAST, t.id"
    )))
    .fetch_all(&st.db)
    .await?;
    let mut asked = 0;
    for (title, anilist) in all {
        if asked == ROUND {
            break;
        }
        if !known(&st.db, anilist).await?.1 {
            continue;
        }
        asked += 1;
        refresh(st, title, Duration::from_secs(60)).await?;
        tokio::time::sleep(BETWEEN).await;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(season: i32, from: i32, to: i32) -> Vec<(i32, i32)> {
        (from..=to).map(|n| (season, n)).collect()
    }

    #[test]
    fn seasons_that_match_are_taken_as_they_are() {
        let eps = [run(1, 1, 12), run(2, 1, 5)].concat();
        let p = places(&[Some(12), Some(13)], &eps);
        assert_eq!((p[0], p[11], p[12], p[16]), (Some((0, 1)), Some((0, 12)), Some((1, 1)), Some((1, 5))));
        // Сквозной счёт: второй сезон начинается с тринадцатой
        let p = places(&[Some(12), None], &[run(1, 1, 12), run(2, 13, 14)].concat());
        assert_eq!(p[12..], [Some((1, 1)), Some((1, 2))]);
        // Есть только второй сезон, и начинается он с первой серии
        assert_eq!(places(&[Some(12), Some(12)], &run(2, 1, 2)), [Some((1, 1)), Some((1, 2))]);
    }

    #[test]
    fn other_seasons_are_counted_in_a_row() {
        // Один сезон TMDB — это два сезона AniList
        let p = places(&[Some(12), Some(12)], &run(1, 1, 24));
        assert_eq!((p[11], p[12], p[23]), (Some((0, 12)), Some((1, 1)), Some((1, 12))));
        // Одна запись AniList разрезана на сезоны
        let p = places(&[Some(30)], &[run(1, 1, 20), run(2, 1, 10)].concat());
        assert_eq!((p[19], p[20], p[29]), (Some((0, 20)), Some((0, 21)), Some((0, 30))));
        // Начала нет — и места не угадать; лишняя серия — тоже ничья
        assert!(places(&[Some(30)], &run(2, 1, 10)).iter().all(Option::is_none));
        assert_eq!(places(&[Some(3)], &run(1, 1, 4)), [Some((0, 1)), Some((0, 2)), Some((0, 3)), None]);
    }

    #[test]
    fn airing_titles_are_asked_more_often() {
        let of = |status: &str, at: i64| ttl(&json!({"seasons": [{"status": "FINISHED"}, {"status": status, "next": {"at": at}}]}));
        let soon = Utc::now().timestamp() + 3600;
        assert!(of("RELEASING", soon) < of("FINISHED", soon));
        assert!(of("RELEASING", soon - 7200) < of("RELEASING", soon));
    }
}
