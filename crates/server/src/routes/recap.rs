//! Итоги года: карточки-истории из журнала просмотров. Слова все здесь, клиентам остаётся вид —
//! новая карточка появляется без обновления приложений.

use std::collections::{HashMap, HashSet};

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    routing::{get, put},
};
use chrono::{Datelike, NaiveDate, NaiveDateTime, Timelike, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{
    catalog::{Card as Title, cards},
    seasons, stats,
};
use crate::{
    AppState,
    auth::{User, Viewer},
    error::{AppError, AppResult},
    say::{Lang, lang},
};

const HOUR: i64 = 3_600_000;
/// Меньше этого рассказывать не о чем
const ENOUGH_MS: i64 = 2 * HOUR;
const ENOUGH_TITLES: usize = 2;
/// Полминуты — это открыли и передумали
const GLIMPSE_MS: i64 = 60_000;
const TOP: usize = 5;

pub fn routes() -> Router<AppState> {
    Router::new().route("/api/recap/years", get(years)).route("/api/recap/{year}", get(recap)).route("/api/recap/{year}/seen", put(seen))
}

// ─── Что посчитать ───

/// Один сеанс.
#[derive(Clone, Debug, sqlx::FromRow)]
struct Row {
    title_id: Uuid,
    kind: String,
    anime: bool,
    genres: Vec<String>,
    episode_id: Option<Uuid>,
    completed: bool,
    ms: i64,
    /// По часам человека
    at: NaiveDateTime,
    studio: Option<String>,
    beside: Vec<Uuid>,
}

/// Время суток, когда смотрели чаще. Порядок — как на часах.
const PARTS: [&str; 4] = ["morning", "day", "evening", "night"];
fn part(hour: u32) -> usize {
    match hour {
        5..=11 => 0,
        12..=16 => 1,
        17..=22 => 2,
        _ => 3,
    }
}

#[derive(Debug, Default, PartialEq)]
struct Tally {
    ms: i64,
    /// Досмотренные
    films: i64,
    episodes: i64,
    /// Тайтлы по времени
    titles: Vec<(Uuid, i64, i64)>,
    anime_ms: i64,
    genres: Vec<(String, i64)>,
    parts: [i64; 4],
    days: usize,
    /// Самый долгий день: когда, сколько и что
    longest: Option<(NaiveDate, i64, Vec<Uuid>)>,
    voice: Option<(String, i64)>,
    /// С кем вместе и сколько дней
    beside: Option<(Uuid, i64)>,
    first: Option<NaiveDate>,
}

/// Большие впереди; поровну — по ключу, чтобы ответ не прыгал от запроса к запросу.
fn ranked<K: Ord + Clone>(all: HashMap<K, i64>) -> Vec<(K, i64)> {
    let mut all: Vec<_> = all.into_iter().collect();
    all.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    all
}

fn tally(rows: &[Row]) -> Tally {
    let mut t = Tally::default();
    let (mut titles, mut genres, mut voices) = (HashMap::new(), HashMap::new(), HashMap::new());
    let mut days: HashMap<NaiveDate, i64> = HashMap::new();
    let (mut films, mut episodes) = (HashSet::new(), HashSet::new());
    let mut together: HashSet<(Uuid, NaiveDate)> = HashSet::new();
    for r in rows {
        let day = r.at.date();
        t.ms += r.ms;
        t.parts[part(r.at.hour())] += r.ms;
        if r.anime {
            t.anime_ms += r.ms;
        }
        *titles.entry(r.title_id).or_default() += r.ms;
        *days.entry(day).or_default() += r.ms;
        // Время фильма с тремя жанрами делится между ними поровну
        for g in &r.genres {
            *genres.entry(g.clone()).or_default() += r.ms / r.genres.len() as i64;
        }
        if let Some(s) = &r.studio {
            *voices.entry(s.clone()).or_default() += r.ms;
        }
        if r.completed {
            match r.episode_id {
                Some(e) => drop(episodes.insert((r.title_id, e))),
                None if r.kind == "movie" => drop(films.insert(r.title_id)),
                None => {}
            }
        }
        together.extend(r.beside.iter().map(|p| (*p, day)));
        t.first = Some(t.first.map_or(day, |f| f.min(day)));
    }
    (t.films, t.episodes, t.days) = (films.len() as i64, episodes.len() as i64, days.len());
    t.titles = ranked(titles).into_iter().map(|(id, ms)| (id, ms, episodes.iter().filter(|e| e.0 == id).count() as i64)).collect();
    t.genres = ranked(genres);
    t.longest = ranked(days).into_iter().next().map(|(day, ms)| {
        let mut here: HashMap<Uuid, i64> = HashMap::new();
        rows.iter().filter(|r| r.at.date() == day).for_each(|r| *here.entry(r.title_id).or_default() += r.ms);
        (day, ms, ranked(here).into_iter().map(|x| x.0).collect())
    });
    t.voice = ranked(voices).into_iter().next();
    let mut with: HashMap<Uuid, i64> = HashMap::new();
    together.iter().for_each(|(p, _)| *with.entry(*p).or_default() += 1);
    t.beside = ranked(with).into_iter().next();
    t
}

async fn rows(st: &AppState, u: &User, year: i32, tz: &str) -> AppResult<Vec<Row>> {
    // Закрытое с тех пор не называем и не считаем: иначе сумма не сойдётся с перечисленным
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT l.title_id, t.kind, t.anime, t.genres, l.episode_id, l.completed, l.watched_ms AS ms, l.started_at AT TIME ZONE $3 AS at,
                s.name AS studio, l.beside
         FROM watch_log l JOIN titles t ON t.id = l.title_id LEFT JOIN tracks tr ON tr.id = l.audio_track_id LEFT JOIN studios s ON s.id = tr.studio_id
         WHERE l.user_id = $1 AND l.watched_ms >= {GLIMPSE_MS} AND {}
           AND l.started_at >= make_date($2, 1, 1)::timestamp AT TIME ZONE $3 AND l.started_at < make_date($2 + 1, 1, 1)::timestamp AT TIME ZONE $3
         ORDER BY l.started_at",
        u.sees()
    )))
    .bind(u.id)
    .bind(year)
    .bind(tz)
    .fetch_all(&st.db)
    .await?)
}

/// Год, о котором пора рассказать: с 15 декабря — этот, в январе — прошедший.
fn due(today: NaiveDate) -> Option<i32> {
    match (today.month(), today.day()) {
        (12, 15..) => Some(today.year()),
        (1, _) => Some(today.year() - 1),
        _ => None,
    }
}

async fn full_years(st: &AppState, u: &User) -> AppResult<Vec<i32>> {
    Ok(sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT extract(year FROM l.started_at)::int AS y FROM watch_log l JOIN titles t ON t.id = l.title_id
         WHERE l.user_id = $1 AND l.watched_ms >= {GLIMPSE_MS} AND {}
         GROUP BY y HAVING sum(l.watched_ms) >= {ENOUGH_MS} AND count(DISTINCT l.title_id) >= {ENOUGH_TITLES} ORDER BY y DESC",
        u.sees()
    )))
    .bind(u.id)
    .fetch_all(&st.db)
    .await?)
}

/// Приглашение на главную: одно, пока не посмотрел и не закрыл.
pub(super) async fn invite(st: &AppState, u: &User, lang: Lang) -> AppResult<Option<Value>> {
    let Some(year) = due(Utc::now().date_naive()).filter(|y| u.settings().recap_seen < *y) else { return Ok(None) };
    if !full_years(st, u).await?.contains(&year) {
        return Ok(None);
    }
    let art: Option<Uuid> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT t.backdrop_id FROM watch_log l JOIN titles t ON t.id = l.title_id
         WHERE l.user_id = $1 AND t.backdrop_id IS NOT NULL AND extract(year FROM l.started_at) = $2 AND {}
         GROUP BY t.id ORDER BY sum(l.watched_ms) DESC, t.id LIMIT 1",
        u.sees()
    )))
    .bind(u.id)
    .bind(year)
    .fetch_optional(&st.db)
    .await?;
    Ok(Some(json!({
        "year": year, "title": lang.fill("recap.title", &[("year", &year)]), "text": lang.say("recap.invite"), "art": crate::images::url(art),
    })))
}

// ─── Карточки ───

#[derive(Debug, Default, Serialize)]
struct Item {
    #[serde(rename = "titleId")]
    title_id: Uuid,
    title: String,
    poster: Option<String>,
    note: Option<String>,
}
#[derive(Debug, Serialize)]
struct Bar {
    name: String,
    share: f64,
    note: String,
}
#[derive(Debug, Serialize)]
struct Fact {
    name: String,
    value: String,
}
#[derive(Debug, Serialize)]
struct Guess {
    question: String,
    options: Vec<String>,
    answer: usize,
}
#[derive(Debug, Default, Serialize)]
struct Card {
    id: &'static str,
    look: &'static str,
    top: String,
    value: String,
    text: Option<String>,
    art: Option<String>,
    items: Vec<Item>,
    bars: Vec<Bar>,
    facts: Vec<Fact>,
    guess: Option<Guess>,
}

/// «9 ч 12 мин»
fn long(ms: i64, lang: Lang) -> String {
    let minutes = ms / 60_000;
    let (h, m) = (minutes / 60, minutes % 60);
    let hours = || lang.fill("recap.h", &[("n", &h)]);
    let rest = || lang.fill("recap.min", &[("n", &m)]);
    match (h, m) {
        (0, _) => rest(),
        // После ста часов минуты — уже шум
        (_, 0) | (100.., _) => hours(),
        _ => format!("{}\u{a0}{}", hours(), rest()),
    }
}
fn date(d: NaiveDate, lang: Lang) -> String {
    let month = lang.look(&format!("recap.month.{}", d.month())).unwrap_or_default();
    lang.fill("recap.date", &[("day", &d.day()), ("month", &month)])
}
/// Верный ответ не всегда первый, но у одного человека за год — на одном месте.
fn guess(question: &str, mut options: Vec<String>, seed: usize) -> Option<Guess> {
    options.dedup();
    if options.len() < 3 {
        return None;
    }
    options.truncate(3);
    let answer = seed % 3;
    options.swap(0, answer);
    Some(Guess { question: question.into(), options, answer })
}
fn share(part: i64, all: i64) -> i64 {
    (part * 100 + all / 2) / all.max(1)
}

/// Что именно посмотрел до конца: «3 фильма и 18 серий».
fn done(films: i64, episodes: i64, lang: Lang) -> Option<String> {
    match (films, episodes) {
        (0, 0) => None,
        (f, 0) => Some(lang.count("recap.films", f)),
        (0, e) => Some(lang.count("recap.episodes", e)),
        (f, e) => Some(lang.fill("recap.and", &[("a", &lang.count("recap.films", f)), ("b", &lang.count("recap.episodes", e))])),
    }
}

/// Один виток станции вокруг Земли
const ORBIT_MS: i64 = 93 * 60_000;

struct About<'a> {
    year: i32,
    today: NaiveDate,
    seed: usize,
    lang: Lang,
    titles: &'a HashMap<Uuid, Title>,
    friend: Option<String>,
    /// Своя высшая оценка за год
    loved: Option<(Uuid, i16)>,
}

fn story(t: &Tally, a: &About) -> Vec<Card> {
    let lang = a.lang;
    let find = |id: &Uuid| a.titles.get(id);
    let art = |id: &Uuid| find(id).and_then(|c| c.backdrop.clone().or_else(|| c.poster.clone()));
    // Кадры не повторяются, пока их хватает
    let mut frames = t.titles.iter().filter_map(|x| art(&x.0)).cycle().skip(1);
    let title = lang.fill("recap.title", &[("year", &a.year)]);
    let item =
        |id: &Uuid, note: Option<String>| find(id).map(|c| Item { title_id: c.id, title: c.title.clone(), poster: c.poster.clone(), note });
    let mut out = Vec::new();

    let started = t.first.filter(|f| (f.month(), f.day()) > (1, 31)).map(|f| {
        let last = if a.today.year() == a.year {
            lang.say("recap.today").to_string()
        } else {
            date(NaiveDate::from_ymd_opt(a.year, 12, 31).unwrap_or(f), lang)
        };
        lang.fill("recap.since", &[("from", &date(f, lang)), ("to", &last)])
    });
    let hero = t.titles.first();
    out.push(Card {
        id: "cover",
        look: "cover",
        top: lang.say("recap.top.cover").into(),
        value: title.clone(),
        text: started.or_else(|| Some(lang.say("recap.cover").into())),
        art: hero.and_then(|x| art(&x.0)),
        ..Card::default()
    });

    let orbits = t.ms / ORBIT_MS;
    out.push(Card {
        id: "time",
        look: "fact",
        top: lang.say("recap.top.time").into(),
        value: long(t.ms, lang),
        text: (orbits > 0).then(|| lang.count("recap.orbits", orbits)),
        art: frames.next(),
        facts: [("recap.fact.films", t.films), ("recap.fact.episodes", t.episodes), ("recap.fact.days", t.days as i64)]
            .into_iter()
            .filter(|f| f.1 > 0)
            .map(|(name, n)| Fact { name: lang.say(name).into(), value: n.to_string() })
            .collect(),
        ..Card::default()
    });

    let names: Vec<String> = t.titles.iter().filter_map(|x| Some(find(&x.0)?.title.clone())).take(3).collect();
    if let Some((id, ms, episodes)) = hero
        && let Some(c) = find(id)
    {
        let part = lang.fill("recap.part", &[("n", &share(*ms, t.ms))]);
        let length = if *episodes > 1 {
            lang.fill("recap.and", &[("a", &long(*ms, lang)), ("b", &lang.count("recap.episodes", *episodes))])
        } else {
            long(*ms, lang)
        };
        out.push(Card {
            id: "top",
            look: "fact",
            top: lang.say("recap.top.top").into(),
            value: c.title.clone(),
            text: Some(format!("{length}. {part}")),
            art: art(id),
            guess: guess(lang.say("recap.guess.top"), names, a.seed),
            ..Card::default()
        });
    }

    if t.titles.len() > 2 {
        out.push(Card {
            id: "five",
            look: "list",
            top: lang.say("recap.top.five").into(),
            value: lang.say("recap.five").into(),
            items: t.titles.iter().take(TOP).filter_map(|(id, ms, _)| item(id, Some(long(*ms, lang)))).collect(),
            ..Card::default()
        });
    }

    if t.genres.len() > 1 {
        let name = |g: &str| crate::tell::genre(g, lang);
        let (first, most) = (&t.genres[0], t.genres[0].1);
        let all: i64 = t.genres.iter().map(|g| g.1).sum();
        out.push(Card {
            id: "genre",
            look: "bars",
            top: lang.say("recap.top.genre").into(),
            value: name(&first.0),
            bars: t
                .genres
                .iter()
                .take(TOP)
                .map(|(g, ms)| Bar { name: name(g), share: *ms as f64 / most.max(1) as f64, note: format!("{}\u{a0}%", share(*ms, all)) })
                .collect(),
            art: frames.next(),
            guess: guess(lang.say("recap.guess.genre"), t.genres.iter().take(3).map(|g| name(&g.0)).collect(), a.seed / 3),
            ..Card::default()
        });
    }

    let most = t.parts.iter().copied().max().unwrap_or(0).max(1);
    let when = PARTS[t.parts.iter().position(|p| *p == most).unwrap_or(2)];
    let of = |kind: &str, p: &str| lang.look(&format!("recap.{kind}.{p}")).unwrap_or_default().to_string();
    out.push(Card {
        id: "hours",
        look: "bars",
        top: lang.say("recap.top.hours").into(),
        value: of("who", when),
        text: Some(of("when", when)),
        bars: PARTS
            .iter()
            .zip(t.parts)
            .map(|(p, ms)| Bar { name: of("clock", p), share: ms as f64 / most as f64, note: format!("{}\u{a0}%", share(ms, t.ms)) })
            .collect(),
        art: frames.next(),
        ..Card::default()
    });

    if let Some((day, ms, ids)) = t.longest.as_ref().filter(|_| t.days > 2) {
        out.push(Card {
            id: "day",
            look: "list",
            top: lang.say("recap.top.day").into(),
            value: date(*day, lang),
            text: Some(long(*ms, lang)),
            items: ids.iter().take(TOP).filter_map(|id| item(id, None)).collect(),
            ..Card::default()
        });
    }

    if let Some((name, ms)) = t.voice.as_ref().filter(|v| v.1 >= HOUR) {
        out.push(Card {
            id: "voice",
            look: "fact",
            top: lang.say("recap.top.voice").into(),
            value: name.clone(),
            text: Some(lang.fill("recap.voice", &[("time", &long(*ms, lang))])),
            art: frames.next(),
            ..Card::default()
        });
    }

    if let (Some(name), Some((_, days))) = (&a.friend, t.beside) {
        out.push(Card {
            id: "together",
            look: "fact",
            top: lang.say("recap.top.together").into(),
            value: name.clone(),
            text: Some(lang.count("recap.together", days)),
            art: frames.next(),
            ..Card::default()
        });
    }

    if let Some((id, score)) = a.loved
        && let Some(c) = find(&id)
    {
        out.push(Card {
            id: "loved",
            look: "fact",
            top: lang.say("recap.top.loved").into(),
            value: c.title.clone(),
            text: Some(lang.fill("recap.score", &[("n", &score)])),
            art: art(&id),
            ..Card::default()
        });
    }

    let mut facts = vec![Fact { name: lang.say("recap.fact.time").into(), value: long(t.ms, lang) }];
    facts.extend(done(t.films, t.episodes, lang).map(|value| Fact { name: lang.say("recap.fact.done").into(), value }));
    facts.extend(t.genres.first().map(|g| Fact { name: lang.say("recap.top.genre").into(), value: crate::tell::genre(&g.0, lang) }));
    facts.push(Fact { name: lang.say("recap.fact.who").into(), value: of("who", when) });
    out.push(Card {
        id: "finale",
        look: "finale",
        top: lang.say("recap.top.cover").into(),
        value: title,
        items: t.titles.iter().take(TOP).filter_map(|x| item(&x.0, None)).collect(),
        facts,
        ..Card::default()
    });
    out
}

// ─── Ответы ───

#[derive(Deserialize)]
struct Zone {
    tz: Option<String>,
}

async fn years(State(st): State<AppState>, Viewer(u): Viewer) -> AppResult<Json<Vec<i32>>> {
    Ok(Json(full_years(&st, &u).await?))
}

async fn recap(
    State(st): State<AppState>,
    Viewer(u): Viewer,
    Path(year): Path<i32>,
    Query(q): Query<Zone>,
    headers: HeaderMap,
) -> AppResult<Json<Value>> {
    let lang = lang(&headers);
    let tz = stats::zone(&st.db, q.tz).await?;
    if !(2000..2200).contains(&year) {
        return Err(AppError::NotFound);
    }
    let t = tally(&rows(&st, &u, year, &tz).await?);
    if t.ms < ENOUGH_MS || t.titles.len() < ENOUGH_TITLES {
        return Err(AppError::NotFound);
    }
    let loved: Option<(Uuid, i16)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT t.id, x.score FROM user_titles x JOIN titles t ON t.id = x.title_id
         WHERE x.user_id = $1 AND x.score >= 8 AND x.score_by = 'hand' AND extract(year FROM x.score_at AT TIME ZONE $3) = $2 AND {}
         ORDER BY x.score DESC, x.score_at DESC LIMIT 1",
        u.sees()
    )))
    .bind(u.id)
    .bind(year)
    .bind(&tz)
    .fetch_optional(&st.db)
    .await?;
    let friend: Option<String> = match t.beside {
        Some((id, _)) => sqlx::query_scalar("SELECT name FROM users WHERE id = $1").bind(id).fetch_optional(&st.db).await?,
        None => None,
    };
    let mut ids: Vec<Uuid> = t.titles.iter().take(40).map(|x| x.0).collect();
    ids.extend(t.longest.iter().flat_map(|l| l.2.iter().take(TOP)));
    ids.extend(loved.map(|l| l.0));
    ids.sort_unstable();
    ids.dedup();
    let titles: HashMap<Uuid, Title> = cards(&st.db, &u, &ids).await?.into_iter().map(|c| (c.id, c)).collect();
    let today = Utc::now().date_naive();
    let about = About { year, today, seed: u.id.as_bytes()[15] as usize + year as usize, lang, titles: &titles, friend, loved };
    let season = seasons::now(today).filter(|_| st.config.catalogs).and_then(|s| lang.look(&format!("season.title.{}", s.id)));
    let season = if st.settings().await?.tmdb().is_some() { season } else { None };
    Ok(Json(json!({"year": year, "title": lang.fill("recap.title", &[("year", &year)]), "cards": story(&t, &about), "season": season})))
}

async fn seen(State(st): State<AppState>, Viewer(u): Viewer, Path(year): Path<i32>) -> AppResult<StatusCode> {
    // Будущий год отметить нельзя: иначе его итоги не позвали бы никогда
    if year > Utc::now().year() {
        return Err(AppError::NotFound);
    }
    sqlx::query(
        "UPDATE users SET settings = settings || jsonb_build_object('recapSeen', greatest(coalesce((settings->>'recapSeen')::int, 0), $2)) WHERE id = $1",
    )
    .bind(u.id)
    .bind(year)
    .execute(&st.db)
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILM: Uuid = Uuid::from_u128(1);
    const SHOW: Uuid = Uuid::from_u128(2);
    const OTHER: Uuid = Uuid::from_u128(3);
    const FRIEND: Uuid = Uuid::from_u128(9);

    fn row(title: Uuid, day: u32, hour: u32, minutes: i64) -> Row {
        Row {
            title_id: title,
            kind: if title == SHOW { "series" } else { "movie" }.into(),
            anime: false,
            genres: if title == SHOW { vec!["Драма".into(), "Комедия".into()] } else { vec!["Драма".into()] },
            episode_id: (title == SHOW).then(|| Uuid::from_u128(100 + day as u128)),
            completed: true,
            ms: minutes * 60_000,
            at: NaiveDate::from_ymd_opt(2026, 12, day).unwrap().and_hms_opt(hour, 0, 0).unwrap(),
            studio: (title == SHOW).then(|| "Маяк".into()),
            beside: vec![],
        }
    }

    #[test]
    fn counts_a_year() {
        let mut all = vec![
            row(FILM, 3, 21, 120),
            row(FILM, 4, 21, 30),
            row(SHOW, 4, 23, 45),
            row(SHOW, 5, 1, 45),
            row(SHOW, 5, 2, 45),
            row(OTHER, 9, 9, 60),
        ];
        for i in [2, 3, 4] {
            all[i].beside = vec![FRIEND];
        }
        let t = tally(&all);
        assert_eq!((t.ms, t.films, t.episodes, t.days), (345 * 60_000, 2, 2, 4));
        assert_eq!(t.titles, [(FILM, 150 * 60_000, 0), (SHOW, 135 * 60_000, 2), (OTHER, 60 * 60_000, 0)]);
        assert_eq!(t.genres[0].0, "Драма");
        assert_eq!(t.parts.map(|p| p / 60_000), [60, 0, 150, 135]);
        // Две серии за одну ночь — один вечер вместе
        assert_eq!(t.beside, Some((FRIEND, 2)));
        assert_eq!(t.longest.as_ref().map(|l| (l.0.day(), l.1 / 60_000)), Some((3, 120)));
        assert_eq!(t.voice, Some(("Маяк".into(), 135 * 60_000)));
        assert_eq!(tally(&[]), Tally::default());
    }

    #[test]
    fn calls_at_the_right_time() {
        let on = |y, m, d| due(NaiveDate::from_ymd_opt(y, m, d).unwrap());
        assert_eq!([on(2026, 12, 14), on(2026, 12, 15), on(2027, 1, 31), on(2027, 2, 1)], [None, Some(2026), Some(2026), None]);
    }

    #[test]
    fn answer_is_among_the_options() {
        let of = |n: usize, seed| guess("?", ["а", "б", "в", "г"][..n].iter().map(|s| s.to_string()).collect(), seed);
        for seed in 0..6 {
            let g = of(4, seed).unwrap();
            assert_eq!((g.options.len(), g.options[g.answer].as_str()), (3, "а"));
        }
        assert!(of(2, 0).is_none());
    }

    #[test]
    fn story_holds_without_titles_and_friends() {
        let t = tally(&[row(FILM, 3, 21, 120), row(SHOW, 4, 23, 45)]);
        let titles = HashMap::new();
        let today = NaiveDate::from_ymd_opt(2026, 12, 24).unwrap();
        let about = About { year: 2026, today, seed: 1, lang: Lang::RU, titles: &titles, friend: None, loved: None };
        let ids: Vec<_> = story(&t, &about).iter().map(|c| c.id).collect();
        assert_eq!(ids, ["cover", "time", "genre", "hours", "finale"]);
        assert_eq!(long(150 * 60_000, Lang::RU).replace('\u{a0}', " "), "2 ч 30 мин");
        assert_eq!(long(101 * HOUR + 60_000, Lang::RU).replace('\u{a0}', " "), "101 ч");
    }
}
