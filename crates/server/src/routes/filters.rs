//! Каталог по фильтрам: список, числа для фильтров и «выбрать всё».
//!
//! Внутри одного поля — «или», между полями — «и». Всё, что зависит от файлов, лежит готовым в title_facts.

use std::collections::HashMap;

use axum::{
    Json, Router,
    extract::{Query, State},
    routing::get,
};
use dalycinema_naming::normalize;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sqlx::{PgPool, Postgres, QueryBuilder};
use uuid::Uuid;

use super::{
    Page,
    catalog::{Card, cards},
    like, offset,
};
use crate::{
    AppState,
    auth::{User, Viewer},
    error::{AppResult, bad, field},
};

/// Больше за раз не выбрать: действие над тысячами тайтлов заняло бы минуты
const IDS: i64 = 5000;
/// Длиннее список значений человек не пролистает: редкие теги находит поиск
const VALUES: usize = 400;

pub fn routes() -> Router<AppState> {
    Router::new().route("/api/titles", get(list)).route("/api/titles/facets", get(facets)).route("/api/titles/ids", get(ids))
}

#[derive(Debug, Default, Clone, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ListQuery {
    pub kind: Option<String>,
    pub anime: Option<bool>,
    pub genre: Option<String>,
    pub year: Option<String>,
    pub min_rating: Option<f32>,
    pub in_list: Option<bool>,
    pub watched: Option<bool>,
    pub genres: Option<String>,
    pub studios: Option<String>,
    pub countries: Option<String>,
    pub tags: Option<String>,
    pub age_ratings: Option<String>,
    pub without_genres: Option<String>,
    /// Минуты фильма или серии
    pub minutes_from: Option<i32>,
    pub minutes_to: Option<i32>,
    pub year_from: Option<i32>,
    pub year_to: Option<i32>,
    pub resolution: Option<String>,
    pub hdr: Option<bool>,
    pub audio_lang: Option<String>,
    pub sub_lang: Option<String>,
    pub dub: Option<String>,
    /// Есть озвучка не на языке оригинала
    pub dubbed: Option<bool>,
    pub status: Option<String>,
    pub liked: Option<bool>,
    pub unplayed: Option<bool>,
    pub in_progress: Option<bool>,
    pub library: Option<String>,
    pub letter: Option<String>,
    pub sort: Option<String>,
    pub order: Option<String>,
    pub q: Option<String>,
    pub cursor: Option<String>,
    pub limit: Option<i64>,
}

/// Значения через запятую; запятая в самом значении записана как %2C.
fn many(s: &Option<String>) -> Option<Vec<String>> {
    let all: Vec<String> =
        s.as_deref()?.split(',').map(|v| v.trim().replace("%2C", ",").replace("%2c", ",")).filter(|v| !v.is_empty()).collect();
    (!all.is_empty()).then_some(all)
}
fn uuids(s: &Option<String>, name: &str) -> AppResult<Option<Vec<Uuid>>> {
    many(s).map(|v| v.iter().map(|v| v.parse().map_err(|_| field(name, "неверный id"))).collect()).transpose()
}

/// Поля, у которых есть числа. Порядок — как в `OWN`.
const FACETS: [(&str, &str); 9] = [
    ("genres", "t.genres"),
    ("studios", "t.studios"),
    ("countries", "t.countries"),
    ("tags", "t.keywords"),
    ("ageRatings", "array_remove(ARRAY[t.age_rating], NULL)"),
    ("resolutions", "x.resolutions"),
    ("audioLangs", "x.audio_langs"),
    ("subLangs", "x.sub_langs"),
    ("dubs", "x.dubs::text[]"),
];
const YEARS: usize = FACETS.len();
const LETTER: usize = YEARS + 1;

type Sql = QueryBuilder<Postgres>;

/// Условия полей с числами: каждое отдельно, потому что своё число поле считает без себя.
fn own(q: &ListQuery, i: usize, b: &mut Sql) -> AppResult<bool> {
    let list = |v: &Option<String>| many(v);
    let texts = match i {
        0 => match (list(&q.genres), &q.genre) {
            (None, Some(g)) => Some(vec![g.clone()]),
            (v, _) => v,
        }
        // Ссылка могла прийти с сайта на другом языке
        .map(crate::tell::genres),
        1 => list(&q.studios),
        2 => list(&q.countries).map(crate::tell::countries),
        3 => list(&q.tags),
        4 => list(&q.age_ratings),
        5 => list(&q.resolution),
        6 => list(&q.audio_lang),
        7 => list(&q.sub_lang),
        8 => uuids(&q.dub, "dub")?.map(|v| v.iter().map(Uuid::to_string).collect()),
        YEARS => {
            let (mut from, mut to) = (q.year_from, q.year_to);
            if let Some(y) = &q.year {
                let (a, z) = y.split_once('-').unwrap_or((y, y));
                let parse = |s: &str| s.trim().parse::<i32>().map_err(|_| bad("год — число или диапазон 2020-2025"));
                (from, to) = (Some(parse(a)?), Some(parse(z)?));
            }
            if from.is_none() && to.is_none() {
                return Ok(false);
            }
            b.push("coalesce(t.year BETWEEN ").push_bind(from.unwrap_or(i32::MIN)).push(" AND ").push_bind(to.unwrap_or(i32::MAX));
            b.push(", false)");
            return Ok(true);
        }
        _ => {
            let Some(l) = q.letter.as_deref().map(str::trim).filter(|l| !l.is_empty()) else { return Ok(false) };
            b.push("t.letter = ").push_bind(l.to_uppercase());
            return Ok(true);
        }
    };
    let Some(texts) = texts else { return Ok(false) };
    match i {
        4 => b.push("coalesce(t.age_rating = ANY(").push_bind(texts).push("), false)"),
        8 => b.push("x.dubs && ").push_bind(texts).push("::uuid[]"),
        _ => b.push(FACETS[i].1).push(" && ").push_bind(texts),
    };
    Ok(true)
}

/// Просмотренное человеком, сложенное по тайтлам. Серии, чьих файлов больше нет, не в счёт: их нет и в `must`.
fn mine(u: &User) -> String {
    format!(
        " LEFT JOIN (SELECT w.title_id, max(w.updated_at) AS at, sum(w.plays) AS plays, bool_or(w.position_ms > 0) AS going, bool_or(w.watched) AS seen,
            count(*) FILTER (WHERE w.watched AND e.season > 0 AND h.here) AS main, count(*) FILTER (WHERE w.watched AND h.here) AS whole
         FROM watch_state w LEFT JOIN episodes e ON e.id = w.episode_id
         LEFT JOIN LATERAL (SELECT EXISTS (SELECT 1 FROM file_episodes fe JOIN files f ON f.id = fe.file_id AND f.kind = 'video' AND NOT f.missing WHERE fe.episode_id = w.episode_id) AS here) h ON w.watched AND w.episode_id IS NOT NULL
         WHERE w.user_id = '{}' GROUP BY w.title_id) m ON m.title_id = t.id",
        u.id
    )
}
/// Условие «просмотрено целиком» для `t`: сводка должна быть свежей.
pub fn watched_by(u: &User) -> String {
    format!("t.id IN (SELECT t.id FROM titles t JOIN title_facts x ON x.title_id = t.id{} WHERE {DONE})", mine(u))
}
/// Озвучка: со студией или на другом языке, чем оригинал. Язык оригинала неизвестен — по языку не судим.
const DUBBED: &str =
    "(x.dubs <> '{}' OR ((t.original_lang IS NOT NULL OR t.anime) AND NOT x.audio_langs <@ ARRAY[coalesce(t.original_lang, 'ja')]))";
/// Условие «начал, посмотрел или отметил» для `t.id`.
pub fn begun_by(u: &User) -> String {
    format!(
        "(EXISTS (SELECT 1 FROM watch_state w WHERE w.user_id = '{0}' AND w.title_id = t.id AND (w.watched OR w.position_ms > 0 OR w.plays > 0))
          OR EXISTS (SELECT 1 FROM user_titles l WHERE l.user_id = '{0}' AND l.title_id = t.id AND l.status IN ('watching', 'completed', 'paused', 'dropped')))",
        u.id
    )
}
const DONE: &str = "coalesce(CASE WHEN t.kind = 'movie' THEN m.seen ELSE x.must > 0 AND CASE WHEN x.specials THEN m.whole ELSE m.main END >= x.must END, false)";

/// Откуда берём и условия, у которых своих чисел нет.
fn source(b: &mut Sql, q: &ListQuery, u: &User) -> AppResult<()> {
    b.push(" FROM titles t JOIN title_facts x ON x.title_id = t.id");
    if q.watched.is_some() || q.in_progress.is_some() || matches!(q.sort.as_deref(), Some("played" | "plays")) {
        b.push(mine(u));
    }
    b.push(format!(" WHERE x.shown AND {}", u.sees_facts()));
    if let Some(k) = &q.kind {
        b.push(" AND t.kind = ").push_bind(k.clone());
    }
    if let Some(a) = q.anime {
        b.push(" AND t.anime = ").push_bind(a);
    }
    if let Some(r) = q.min_rating {
        b.push(" AND t.rating >= ").push_bind(r);
    }
    if let Some(w) = many(&q.without_genres).map(crate::tell::genres) {
        b.push(" AND NOT t.genres && ").push_bind(w);
    }
    for (limit, sign) in [(q.minutes_from, " >= "), (q.minutes_to, " <= ")] {
        if let Some(m) = limit {
            b.push(" AND coalesce(t.runtime_ms, x.duration_ms)").push(sign).push_bind(i64::from(m) * 60_000);
        }
    }
    if let Some(h) = q.hdr {
        b.push(" AND x.hdr = ").push_bind(h);
    }
    if let Some(l) = uuids(&q.library, "library")? {
        b.push(" AND x.stored_in && ").push_bind(l);
    }
    for (on, column) in [(q.in_list, "l.in_list"), (q.liked, "thumb(l.liked, l.score) = 1")] {
        if let Some(on) = on {
            b.push(if on { " AND " } else { " AND NOT " });
            b.push("EXISTS (SELECT 1 FROM user_titles l WHERE l.title_id = t.id AND l.user_id = ")
                .push_bind(u.id)
                .push(" AND ")
                .push(column)
                .push(")");
        }
    }
    if let Some(s) = many(&q.status) {
        // Закончен или выходит — вопрос только к сериалам. Слова — как в `follow::choice::ended`
        let ended = "lower(t.status) IN ('ended', 'canceled', 'cancelled', 'finished', 'released', 'completed')";
        let (over, going) = (s.iter().any(|s| s == "ended"), s.iter().any(|s| s == "continuing"));
        b.push(" AND t.kind = 'series' AND ").push(match (over, going) {
            (true, true) => "t.status IS NOT NULL".into(),
            (true, false) => format!("coalesce({ended}, false)"),
            (false, true) => format!("coalesce(NOT {ended}, false)"),
            _ => return Err(field("status", "статус — ended или continuing")),
        });
    }
    for (on, cond) in [
        (q.watched, DONE.to_string()),
        (q.unplayed, format!("NOT {}", begun_by(u))),
        (q.dubbed, DUBBED.into()),
        (q.in_progress, format!("(coalesce(m.seen OR m.going, false) AND NOT {DONE})")),
    ] {
        if let Some(on) = on {
            b.push(if on { " AND " } else { " AND NOT " }).push(cond);
        }
    }
    if let Some(s) = q.q.as_deref().filter(|s| !s.trim().is_empty()) {
        b.push(" AND (t.title ILIKE ")
            .push_bind(like(s))
            .push(" OR t.original_title ILIKE ")
            .push_bind(like(s))
            .push(" OR ")
            .push_bind(normalize(s))
            .push(" = ANY(t.search_names))");
    }
    Ok(())
}

fn filter(b: &mut Sql, q: &ListQuery, u: &User) -> AppResult<()> {
    source(b, q, u)?;
    for i in 0..=LETTER {
        let mut part = QueryBuilder::new("");
        if own(q, i, &mut part)? {
            b.push(" AND ");
            own(q, i, b)?;
        }
    }
    Ok(())
}

fn sorted(b: &mut Sql, q: &ListQuery) -> AppResult<()> {
    let sort = q.sort.as_deref().unwrap_or("added");
    let column = match sort {
        "title" => "t.sort_key",
        "year" => "t.year",
        "rating" => "t.rating",
        "random" => "md5(t.id::text || current_date::text)",
        "added" => "t.added_at",
        "released" => "coalesce(t.release_date, make_date(greatest(t.year, 1), 1, 1))",
        "played" => "m.at",
        "plays" => "m.plays",
        "runtime" => "coalesce(t.runtime_ms, x.duration_ms)",
        "size" => "x.size_bytes",
        // Оценки критиков есть не у всего: иначе — обычная в той же шкале
        "critic" => "coalesce(t.critic, t.rating * 10)",
        other => return Err(field("sort", format!("неизвестная сортировка {other}"))),
    };
    let asc = q.order.as_deref().map_or(sort == "title", |o| o == "asc");
    b.push(format!(" ORDER BY {column} {} NULLS LAST, t.id", if asc { "ASC" } else { "DESC" }));
    Ok(())
}

/// Годится ли запрос: его запоминают, и ответить на него надо будет потом.
pub fn check(q: &ListQuery, u: &User) -> AppResult<()> {
    let mut b = QueryBuilder::new("");
    filter(&mut b, q, u)?;
    sorted(&mut b, q)
}

/// Досчитывает сводку по тайтлам, чьи файлы изменились с прошлого раза.
pub async fn fresh(db: &PgPool) -> sqlx::Result<()> {
    if sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM title_facts_dirty)").fetch_one(db).await? {
        sqlx::query("SELECT title_facts_refresh()").execute(db).await?;
    }
    Ok(())
}

/// Id по фильтрам в нужном порядке.
pub async fn found(db: &PgPool, u: &User, q: &ListQuery, from: i64, limit: i64) -> AppResult<Vec<Uuid>> {
    fresh(db).await?;
    let mut b = QueryBuilder::new("SELECT t.id");
    filter(&mut b, q, u)?;
    sorted(&mut b, q)?;
    b.push(" LIMIT ").push_bind(limit).push(" OFFSET ").push_bind(from);
    Ok(b.build_query_scalar().fetch_all(db).await?)
}

async fn list(State(st): State<AppState>, Viewer(u): Viewer, Query(q): Query<ListQuery>) -> AppResult<Json<Page<Card>>> {
    let (from, limit) = (offset(q.cursor.as_deref()), q.limit.unwrap_or(60).clamp(1, 200));
    fresh(&st.db).await?;
    // Страница и общее число — одним запросом: просмотренное человеком складывать дважды дорого
    let mut b = QueryBuilder::new("SELECT t.id, count(*) OVER ()");
    filter(&mut b, &q, &u)?;
    sorted(&mut b, &q)?;
    b.push(" LIMIT ").push_bind(limit).push(" OFFSET ").push_bind(from);
    let rows: Vec<(Uuid, i64)> = b.build_query_as().fetch_all(&st.db).await?;
    let total = match rows.first() {
        Some(r) => r.1,
        None if from == 0 => 0,
        None => {
            let mut count = QueryBuilder::new("SELECT count(*)");
            filter(&mut count, &q, &u)?;
            count.build_query_scalar().fetch_one(&st.db).await?
        }
    };
    let ids: Vec<Uuid> = rows.into_iter().map(|r| r.0).collect();
    let next = from + ids.len() as i64;
    Ok(Json(Page {
        items: cards(&st.db, &u, &ids).await?,
        next_cursor: (next < total && !ids.is_empty()).then(|| next.to_string()),
        total: Some(total),
    }))
}

async fn ids(State(st): State<AppState>, Viewer(u): Viewer, Query(q): Query<ListQuery>) -> AppResult<Json<Vec<Uuid>>> {
    Ok(Json(found(&st.db, &u, &q, 0, IDS).await?))
}

#[derive(Serialize)]
struct Choice {
    value: String,
    name: String,
    count: i64,
}

/// Запрос с числами для этих полей. Ничего — ни одного поля с числами среди них нет.
fn counts(q: &ListQuery, u: &User, which: &[usize]) -> AppResult<Sql> {
    let active: Vec<usize> = (0..=LETTER)
        .map(|i| Ok(own(q, i, &mut QueryBuilder::new(""))?.then_some(i)))
        .collect::<AppResult<Vec<_>>>()?
        .into_iter()
        .flatten()
        .collect();
    // Для полей без своего условия «без себя» — это просто все условия: они отсеивают ещё в основе, если таких полей здесь нет
    let (inside, outside): (Vec<usize>, Vec<usize>) = active.iter().copied().partition(|i| which.contains(i));
    let mut b = QueryBuilder::new("WITH base AS MATERIALIZED (SELECT t.year, t.letter");
    for i in which.iter().filter(|i| **i < YEARS) {
        b.push(format!(", {} AS v{i}", FACETS[*i].1));
    }
    for i in &inside {
        b.push(", ");
        own(q, *i, &mut b)?;
        b.push(format!(" AS ok{i}"));
    }
    source(&mut b, &ListQuery { sort: None, ..q.clone() }, u)?;
    for i in &outside {
        b.push(" AND ");
        own(q, *i, &mut b)?;
    }
    b.push(")");
    for (n, i) in which.iter().enumerate() {
        b.push(if n > 0 { " UNION ALL " } else { " " });
        let cond: Vec<String> = inside.iter().filter(|o| *o != i).map(|o| format!("ok{o}")).collect();
        let cond = if cond.is_empty() { "true".into() } else { cond.join(" AND ") };
        b.push(match *i {
            YEARS => {
                format!("SELECT {i}, concat(min(year), ' ', max(year)), 0::bigint FROM base WHERE {cond} HAVING min(year) IS NOT NULL")
            }
            LETTER => format!("SELECT {i}, letter, count(*) FROM base WHERE {cond} GROUP BY letter"),
            _ => format!("SELECT {i}, v, count(*) FROM base, unnest(v{i}) v WHERE {cond} GROUP BY v"),
        });
    }
    Ok(b)
}

async fn facets(State(st): State<AppState>, Viewer(u): Viewer, Query(q): Query<ListQuery>) -> AppResult<Json<Value>> {
    fresh(&st.db).await?;
    type Rows = Vec<(i32, String, i64)>;
    let ask = async |which: &[usize]| -> AppResult<Rows> { Ok(counts(&q, &u, which)?.build_query_as().fetch_all(&st.db).await?) };
    // Теги и студии тяжелее остального вместе: считаются рядом
    let (a, b, c) = tokio::try_join!(ask(&[3]), ask(&[0, 1, 2, 4]), ask(&[5, 6, 7, 8, YEARS, LETTER]))?;
    let mut found: HashMap<usize, Vec<(String, i64)>> = HashMap::new();
    for (i, v, n) in a.into_iter().chain(b).chain(c) {
        found.entry(i as usize).or_default().push((v, n));
    }
    let studios: HashMap<String, String> =
        sqlx::query_as("SELECT id::text, name FROM studios").fetch_all(&st.db).await?.into_iter().collect();
    let mut chosen: Vec<String> = [&q.studios, &q.tags].into_iter().flat_map(|v| many(v).unwrap_or_default()).collect();
    let genres =
        crate::tell::genres([&q.genres, &q.genre, &q.without_genres].into_iter().flat_map(|v| many(v).unwrap_or_default()).collect());
    let countries = crate::tell::countries(many(&q.countries).unwrap_or_default());
    // Выбранное есть в списке и тогда, когда под отбор не попало ничего: иначе его не на чем назвать и снять
    for (name, picked) in [("genres", &genres), ("countries", &countries)] {
        let i = FACETS.iter().position(|f| f.0 == name).unwrap_or_default();
        let there = found.entry(i).or_default();
        for p in picked {
            if !there.iter().any(|(v, _)| v == p) {
                there.push((p.clone(), 0));
            }
        }
    }
    chosen.extend(genres);
    chosen.extend(countries);
    let mut out = Map::new();
    for (i, (name, _)) in FACETS.iter().enumerate() {
        let mut all = found.remove(&i).unwrap_or_default();
        all.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        match *name {
            "resolutions" => all.sort_by_key(|v| ["4k", "1080", "720", "sd"].iter().position(|r| *r == v.0)),
            "ageRatings" => all
                .sort_by_key(|v| (v.0.chars().filter(char::is_ascii_digit).collect::<String>().parse::<u32>().unwrap_or(99), v.0.clone())),
            _ => {}
        }
        let mut n = 0;
        all.retain(|v| {
            n += 1;
            n <= VALUES || chosen.contains(&v.0)
        });
        let list: Vec<Choice> = all
            .into_iter()
            .filter_map(|(v, count)| {
                let name = if *name == "dubs" { studios.get(&v)?.clone() } else { v.clone() };
                Some(Choice { value: v.replace(',', "%2C"), name, count })
            })
            .collect();
        out.insert((*name).into(), json!(list));
    }
    let years = found.remove(&YEARS).and_then(|v| {
        let (min, max) = v.first()?.0.split_once(' ')?;
        Some(json!({"min": min.parse::<i32>().ok()?, "max": max.parse::<i32>().ok()?}))
    });
    out.insert("years".into(), years.unwrap_or_default());
    let mut letters: Vec<String> = found.remove(&LETTER).unwrap_or_default().into_iter().map(|v| v.0).collect();
    letters.sort_by_key(|l| (l != "#", letter_order(l)));
    out.insert("letters".into(), json!(letters));
    Ok(Json(Value::Object(out)))
}

/// Ё стоит после Е, а не в конце алфавита; украинские буквы — рядом со своими соседями.
fn letter_order(l: &str) -> (u32, u32) {
    let c = l.chars().next().map_or(0, |c| c as u32);
    match l {
        "Ґ" => ('Г' as u32, 1),
        "Ё" => ('Е' as u32, 1),
        "Є" => ('Е' as u32, 2),
        "І" => ('И' as u32, 1),
        "Ї" => ('И' as u32, 2),
        _ => (c, 0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commas_split_and_survive() {
        assert_eq!(many(&Some("Драма, Ужасы,,".into())), Some(vec!["Драма".to_string(), "Ужасы".into()]));
        assert_eq!(many(&Some("Рога%2C копыта и Ко".into())), Some(vec!["Рога, копыта и Ко".to_string()]));
        assert_eq!(many(&Some(" , ".into())), None);
    }

    #[test]
    fn letters_follow_the_alphabet() {
        let mut l = ["Я", "Ж", "Ё", "А", "Е", "Z", "Д"];
        l.sort_by_key(|l| letter_order(l));
        assert_eq!(l, ["Z", "А", "Д", "Е", "Ё", "Ж", "Я"]);
    }
}
