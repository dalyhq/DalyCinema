//! Витрина: всё кино, а не только то, что лежит на сервере. Списки — у провайдеров, личное — по вкусу зрителя.

use std::{
    collections::{HashMap, HashSet},
    time::Duration,
};

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::HeaderMap,
    routing::get,
};
use chrono::{Datelike, NaiveDate, TimeDelta, Utc};
use dalycinema_plugin::ShelfItem;
use futures_util::future::join_all;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{
    anime_season,
    brands::{self, BRANDS, Brand},
    discover::{Owned, owned},
    films, seasons,
    series::{self, WHOLE},
};
use crate::{
    AppState,
    auth::{User, Viewer},
    error::{AppError, AppResult, field},
    images::url as image,
    library::{
        premieres,
        recommend::{
            self, Person, Scope, World,
            shelves::{self, Made},
        },
    },
    metadata::{Hit, anilist, feed::List, readable, tmdb::Tmdb},
    plugins,
    say::{Lang, lang},
    state::ServerSettings,
};

const ON_SHELF: usize = 20;
/// Запас на случай, если что-то закрыли, пока витрина собиралась
const SPARE: usize = 5;
/// Полки, которые считает свой движок
const PERSONAL: [&str; 7] = ["for-you", "because", "mood", "gems", "unusual", "evening", "again"];
const ON_SPOTLIGHT: usize = 6;
/// Полка из пары карточек выглядит ошибкой
const ENOUGH: usize = 4;
/// Новости, реалити, мыльные оперы и ток-шоу: у TMDB они популярнее любого сериала
const NOT_SERIES: [i64; 4] = [10763, 10764, 10766, 10767];

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/explore", get(explore))
        .route("/api/explore/genres", get(genres))
        .route("/api/explore/filters", get(filters))
        .route("/api/explore/{id}", get(shelf))
}

// ─── Что показывать ───

/// Раздел из адреса и вид, выбранный человеком.
impl Scope {
    fn new(section: &str, kind: Option<&str>) -> Self {
        let mut s = match section {
            "movies" => Self { movies: true, series: false, anime: Some(false) },
            "series" => Self { movies: false, series: true, anime: Some(false) },
            "anime" => Self { movies: true, series: true, anime: Some(true) },
            _ => Self { movies: true, series: true, anime: None },
        };
        match kind {
            Some("movie") => s.series = false,
            Some("series") => s.movies = false,
            Some("anime") => s.anime = Some(true),
            _ => {}
        }
        s
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Sort {
    #[default]
    Popular,
    Rating,
    New,
}

type Params = Vec<(&'static str, String)>;
/// Полка как правила поиска TMDB: по ним же работают её страница и фильтры.
#[derive(Default)]
struct Rule {
    /// `None` — фильмов на полке нет
    movies: Option<Params>,
    series: Option<Params>,
    sort: Sort,
    genre: Option<i64>,
}

fn rule(id: &str, today: NaiveDate) -> Option<Rule> {
    let day = |n: i64| (today + TimeDelta::days(n)).to_string();
    let votes = |n: i32| ("vote_count.gte", n.to_string());
    // Без порога впереди были бы детские сериалы, которые идут полвека
    let known = || Rule { movies: Some(vec![]), series: Some(vec![votes(500)]), ..Rule::default() };
    let both = Rule { movies: Some(vec![]), series: Some(vec![]), ..Rule::default() };
    let movies = |p: Params, sort| Rule { movies: Some(p), sort, ..Rule::default() };
    let series = |p: Params, sort| Rule { series: Some(p), sort, ..Rule::default() };
    if let Some(tab) = id.strip_prefix(seasons::SHELF) {
        let s = seasons::now(today)?;
        let genre = match tab.strip_prefix('-') {
            Some(g) => Some(g.parse().ok().filter(|g| s.tabs.contains(g))?),
            None if tab.is_empty() => None,
            None => return None,
        };
        return Some(Rule { movies: Some(s.films()), series: Some(s.shows()), genre, ..Rule::default() });
    }
    let cinema = |from, to| {
        // 2 и 3 — ограниченный и широкий прокат
        vec![("with_release_type", "2|3".to_string()), ("primary_release_date.gte", day(from)), ("primary_release_date.lte", day(to))]
    };
    Some(match id {
        "all" | "trending" => both,
        "anime-popular" => known(),
        "movies-now" => movies(cinema(-75, 0), Sort::Popular),
        "upcoming" => movies(cinema(1, 180), Sort::Popular),
        "movies-top" => movies(vec![votes(3000)], Sort::Rating),
        // Короче сорока пяти минут — уже не фильм на вечер, а короткометражка
        "movies-short" => movies(vec![votes(300), ("with_runtime.gte", "45".into()), ("with_runtime.lte", "90".into())], Sort::Popular),
        "movies-long" => movies(vec![votes(300), ("with_runtime.gte", "150".into())], Sort::Popular),
        "series-popular" => series(vec![votes(200), ("first_air_date.gte", day(-6 * 365))], Sort::Popular),
        "series-new" => series(vec![votes(10), ("first_air_date.gte", day(-120)), ("first_air_date.lte", day(0))], Sort::Popular),
        "series-top" => series(vec![votes(1000)], Sort::Rating),
        "anime-season" => series(vec![("air_date.gte", day(-90)), ("air_date.lte", day(0))], Sort::Popular),
        "anime-movies" => movies(vec![votes(100)], Sort::Popular),
        "anime-top" => series(vec![votes(200)], Sort::Rating),
        _ => match id.strip_prefix("genre-") {
            Some(g) => Rule { genre: Some(g.parse().ok()?), ..known() },
            None => {
                let b = brands::find(id)?;
                let some = |k: &'static str, v: &str| (!v.is_empty()).then(|| vec![(k, v.to_string()), votes(5)]);
                Rule {
                    movies: some("with_companies", b.companies),
                    series: some("with_networks", b.networks).or_else(|| some("with_companies", b.series)),
                    ..Rule::default()
                }
            }
        },
    })
}

/// Что выбрал человек поверх полки.
#[derive(Clone, Default)]
struct Filter {
    /// Подходит любой из этих жанров
    genres: Vec<String>,
    without: Vec<String>,
    years: (Option<i32>, Option<i32>),
    /// Оценка не ниже
    rating: Option<f32>,
    country: Option<String>,
    /// Минуты фильма или серии: от и до
    minutes: (Option<i32>, Option<i32>),
    /// Сериал завершён или ещё выходит
    ended: Option<bool>,
    sort: Option<Sort>,
    /// Возраст, до которого можно: выбирает не человек, а админ
    age: Option<i32>,
}
impl Filter {
    fn empty(&self) -> bool {
        let ranges = [self.years, self.minutes].iter().all(|r| *r == (None, None));
        let lists = self.genres.is_empty() && self.without.is_empty();
        ranges && lists && self.rating.is_none() && self.country.is_none() && self.ended.is_none() && self.sort.is_none()
    }
}

/// Тема «аниме» у TMDB: нужна, когда жанры заняты выбором «любой из»
const ANIME: i64 = 210_024;

/// Сужает отрезок: у полки бывают свои даты, и отбор человека их не отменяет.
fn tighten(q: &mut Params, key: &'static str, value: String, latest: bool) {
    match q.iter_mut().find(|p| p.0 == key) {
        Some(p) if (p.1 < value) == latest => p.1 = value,
        Some(_) => {}
        None => q.push((key, value)),
    }
}

/// Жанры фильмов и сериалов у TMDB частью разные: «Боевик» у сериалов — «Боевик и приключения».
fn genre_of(movie: bool, id: i64) -> i64 {
    match (movie, id) {
        (true, 10759) => 28,
        (true, 10765) => 878,
        (true, 10768) => 10752,
        (true, 10762) => 10751,
        (false, 28 | 12) => 10759,
        (false, 878 | 14) => 10765,
        (false, 10752) => 10768,
        (_, id) => id,
    }
}

/// Запрос к TMDB за фильмами или сериалами полки.
fn search(movie: bool, base: Params, r: &Rule, f: &Filter, anime: bool, page: i64, today: NaiveDate) -> List {
    let sort = f.sort.unwrap_or(r.sort);
    let released = if movie { "primary_release_date" } else { "first_air_date" };
    let (since, until) =
        if movie { ("primary_release_date.gte", "primary_release_date.lte") } else { ("first_air_date.gte", "first_air_date.lte") };
    let by = match sort {
        Sort::Popular => "popularity.desc".into(),
        Sort::Rating => "vote_average.desc".into(),
        Sort::New => format!("{released}.desc"),
    };
    let own = |ids: &[String]| -> Vec<i64> {
        let mut ids: Vec<i64> = ids.iter().filter_map(|g| g.parse().ok()).map(|g| genre_of(movie, g)).collect();
        ids.sort_unstable();
        ids.dedup();
        ids
    };
    let join = |ids: &[i64], by: &str| ids.iter().map(i64::to_string).collect::<Vec<_>>().join(by);
    let any = own(&f.genres);
    let mut must: Vec<i64> = r.genre.map(|g| genre_of(movie, g)).into_iter().chain(anime.then_some(16)).collect();
    let mut q = base;
    let dated = q.iter().any(|p| p.0 == until);
    let mut without = own(&f.without);
    if !movie && !must.iter().chain(&any).any(|g| NOT_SERIES.contains(g)) {
        without.extend(NOT_SERIES);
    }
    without.retain(|g| !must.contains(g));
    if !without.is_empty() {
        q.push(("without_genres", join(&without, ",")));
    }
    // «И» и «или» в одном поле TMDB не смешивает
    if any.len() > 1 {
        q.push(("with_genres", join(&any, "|")));
        if anime {
            q.push(("with_keywords", ANIME.to_string()));
        }
    } else {
        must.extend(&any);
        must.sort_unstable();
        must.dedup();
        if !must.is_empty() {
            q.push(("with_genres", join(&must, ",")));
        }
    }
    if anime {
        q.push(("with_original_language", "ja".into()));
    }
    if let Some(y) = f.years.0 {
        tighten(&mut q, since, format!("{y}-01-01"), true);
    }
    if let Some(y) = f.years.1 {
        tighten(&mut q, until, format!("{y}-12-31"), false);
    }
    if let Some(c) = &f.country {
        q.push(("with_origin_country", c.clone()));
    }
    // Ноль минут у TMDB — «неизвестно»: в «не длиннее» ему не место
    if f.minutes != (None, None) {
        q.push(("with_runtime.gte", f.minutes.0.unwrap_or(1).max(1).to_string()));
        q.extend(f.minutes.1.map(|m| ("with_runtime.lte", m.to_string())));
    }
    if let Some(ended) = f.ended {
        // 0 и 2 — выходит и снимается, 3 и 4 — завершён и закрыт
        q.push(("with_status", if ended { "3|4" } else { "0|2" }.into()));
    }
    // Оценка по трём голосам ничего не значит, а без голосов вовсе — случайные записи. Порог полки рассчитан на весь
    // каталог: с фильтрами он опустошил бы её
    let few = match (sort, movie) {
        (Sort::Rating, true) => 300,
        (Sort::Rating, false) => 100,
        (_, true) if f.rating.is_some() => 100,
        (Sort::New, _) => 5,
        (Sort::Popular, true) => 0,
        (Sort::Popular, false) => 50,
    };
    q.extend(f.rating.map(|r| ("vote_average.gte", r.to_string())));
    let own = q.iter().position(|p| p.0 == "vote_count.gte");
    let bound = match own.map(|i| q.remove(i).1) {
        Some(own) if f.empty() => own,
        Some(own) => own.parse().unwrap_or(few).min(few).to_string(),
        None => few.to_string(),
    };
    q.push(("vote_count.gte", bound));
    if sort == Sort::New && !dated {
        tighten(&mut q, until, today.to_string(), false);
    }
    // Немецкие метки — те же 0, 6, 12, 16 и 18. Для сериалов такого отбора у TMDB нет
    if let Some(age) = f.age.filter(|_| movie) {
        q.extend([("certification_country", "DE".into()), ("certification.lte", age.to_string())]);
    }
    q.extend([("include_adult", "false".into()), ("sort_by", by), ("page", page.to_string())]);
    let (path, kind) = if movie { ("/discover/movie", "movie") } else { ("/discover/tv", "series") };
    List::Tmdb { path: path.into(), kind, query: q }
}

/// Сезон аниме: у японского телевидения они идут по кварталам.
pub(super) fn season(today: NaiveDate) -> (&'static str, i32) {
    (["WINTER", "SPRING", "SUMMER", "FALL"][today.month0() as usize / 3], today.year())
}

/// Из чего складывается страница полки. `None` — такой полки нет.
fn lists(id: &str, scope: Scope, f: &Filter, page: i64, tmdb: bool, today: NaiveDate) -> Option<Vec<List>> {
    let anime = scope.anime == Some(true);
    let movies = match (scope.movies, scope.series) {
        (true, true) => None,
        (movies, _) => Some(movies),
    };
    // Статус бывает только у сериалов
    let movies = if f.ended.is_some() && !tmdb { Some(false) } else { movies };
    let choice = anilist::Choice {
        without: f.without.clone(),
        years: f.years,
        score: f.rating.map(|r| (r * 10.0) as i64),
        country: f.country.clone(),
        minutes: f.minutes,
        ended: f.ended,
        movies,
        page,
        ..Default::default()
    };
    // «Любой из» AniList не умеет: на каждый жанр — свой запрос
    let each = |c: anilist::Choice| -> Vec<List> {
        match &f.genres[..] {
            [] => vec![List::Anime(c)],
            all => all.iter().map(|g| List::Anime(anilist::Choice { genre: Some(g.clone()), ..c.clone() })).collect(),
        }
    };
    if id == "anime-season" && (f.empty() && f.age.is_none() || !tmdb) {
        return Some(each(anilist::Choice { season: Some(season(today)), ..choice }));
    }
    // «Сейчас смотрят» по возрасту не отобрать: вместо него — популярное, для которого отбор есть
    let plain = id == "trending" && f.empty() && !(tmdb && f.age.is_some());
    if anime && plain {
        return Some(vec![List::Anime(anilist::Choice { sort: "TRENDING_DESC", movies, page, ..Default::default() })]);
    }
    if !tmdb {
        // Без ключа есть только аниме, и его знает AniList
        let studio = brands::find(id).map(|b| b.anilist);
        let sort = match f.sort {
            Some(Sort::Rating) => "SCORE_DESC",
            Some(Sort::New) => "START_DATE_DESC",
            None if id == "anime-top" => "SCORE_DESC",
            None if id == "trending" => "TRENDING_DESC",
            _ => "POPULARITY_DESC",
        };
        let movies = if id == "anime-movies" { Some(true) } else { movies };
        let known = id == "all" || id == "trending" || id.starts_with("anime-");
        return match studio {
            None if rule(id, today).is_none() => None,
            Some(None) => Some(vec![]),
            None if scope.anime == Some(false) || !known => Some(vec![]),
            studio => Some(each(anilist::Choice { sort, studio: studio.flatten(), movies, ..choice })),
        };
    }
    if plain {
        let (path, kind) = match movies {
            None => ("/trending/all/week", ""),
            Some(true) => ("/trending/movie/week", "movie"),
            Some(false) => ("/trending/tv/week", "series"),
        };
        return Some(vec![List::Tmdb { path: path.into(), kind, query: vec![("page", page.to_string())] }]);
    }
    let mut r = rule(id, today)?;
    let anime = anime || id.starts_with("anime-");
    let (m, s) = (r.movies.take().filter(|_| scope.movies && f.ended.is_none()), r.series.take().filter(|_| scope.series));
    // На полке жанра «этот и любой из выбранных» — по запросу на каждый
    let each: Vec<Filter> = if r.genre.is_some() && f.genres.len() > 1 {
        f.genres.iter().map(|g| Filter { genres: vec![g.clone()], ..f.clone() }).collect()
    } else {
        vec![f.clone()]
    };
    let kinds = [(true, m), (false, s)].into_iter().filter_map(|(movie, base)| Some((movie, base?)));
    Some(
        kinds
            .flat_map(|(movie, base)| each.iter().map(|f| search(movie, base.clone(), &r, f, anime, page, today)).collect::<Vec<_>>())
            .collect(),
    )
}

/// Ответы провайдеров вместе, без лишнего и повторов.
#[derive(Default)]
struct Loaded {
    hits: Vec<Hit>,
    pages: i64,
    /// Сколько нашёл провайдер. Мы часть потом убираем, поэтому это «около»
    total: Option<i64>,
}
async fn load(st: &AppState, s: &ServerSettings, id: &str, scope: Scope, f: &Filter, page: i64) -> Option<Loaded> {
    if let Some(films) = premieres::shelf(&st.db, id, f.age).await {
        let films = films.inspect_err(|e| tracing::error!(error = %e, id, "cannot read premieres")).ok()?;
        return Some(Loaded { hits: tidy(films, scope), pages: 1, total: None });
    }
    let today = Utc::now().date_naive();
    // Студия аниме открывается из любого раздела: весь «Гибли» — это аниме
    let scope = if brands::find(id).is_some_and(|b| b.anilist.is_some()) { Scope { anime: None, ..scope } } else { scope };
    // Под сезон снимают кино; среди сериалов это редкость, и вперемежку они фильмы заслонили бы
    let films = id.starts_with(seasons::SHELF) && scope.movies && scope.anime != Some(true);
    let scope = if films { Scope { series: false, ..scope } } else { scope };
    let lists = lists(id, scope, f, page, s.tmdb().is_some(), today)?;
    let mixed = lists.len() > 1;
    let sort = f.sort.or(rule(id, today).map(|r| r.sort)).unwrap_or_default();
    let found = join_all(lists.into_iter().map(|l| st.feeds.get(st, s, l))).await;
    let pages = found.iter().map(|p| p.pages).max().unwrap_or(0);
    let mut hits: Vec<Hit> = found.iter().flat_map(|p| p.hits.iter().cloned()).collect();
    if mixed {
        match sort {
            Sort::Popular => hits.sort_by(|a, b| b.popularity.total_cmp(&a.popularity)),
            Sort::Rating => hits.sort_by(|a, b| b.rating.unwrap_or(0.0).total_cmp(&a.rating.unwrap_or(0.0))),
            Sort::New => hits.sort_by_key(|h| std::cmp::Reverse(h.date)),
        }
    }
    // Ответы на соседние жанры пересекаются: складывать их нельзя
    let total = found.iter().map(|p| p.total).sum::<Option<i64>>().filter(|_| !id.starts_with("genre-") || f.genres.len() < 2);
    Some(Loaded { hits: tidy(hits, scope), pages, total })
}
/// Новинки сезона аниме целиком: выбирает из них вкус человека. С возрастным пределом их знает только TMDB, и там довольно первой страницы.
async fn this_season(st: &AppState, s: &ServerSettings, scope: Scope, f: &Filter) -> Vec<Hit> {
    if f.age.is_some() && s.tmdb().is_some() {
        return load(st, s, "anime-season", scope, f, 1).await.map(|x| x.hits).unwrap_or_default();
    }
    let choice = anilist::Choice { season: Some(season(Utc::now().date_naive())), ..Default::default() };
    tidy(anime_season::whole(st, s, choice).await, scope)
}
/// Без постера, без перевода (название иероглифами) и чужого раздела на полке быть не должно.
fn tidy(hits: Vec<Hit>, scope: Scope) -> Vec<Hit> {
    let mut seen = HashSet::new();
    hits.into_iter()
        .filter(|h| {
            h.poster_url.is_some()
                && readable(&h.title)
                && scope.fits(&h.kind, h.anime)
                && seen.insert((h.provider.clone(), h.kind.clone(), h.id))
        })
        .collect()
}

// ─── Личное ───

/// Карточка полки: причина и насколько тайтл подходит.
pub(super) type Reasoned = (Hit, Option<String>, Option<u8>);

pub(super) fn plain(hits: Vec<Hit>) -> Vec<Reasoned> {
    hits.into_iter().map(|h| (h, None, None)).collect()
}

/// Личная полка: всё уже посчитано, осталось сказать словами.
fn told(w: &World, p: &Person, m: &Made, lang: Lang, n: usize) -> Shelf {
    let items: Vec<Reasoned> = m
        .items
        .iter()
        .take(n)
        .map(|(i, why)| (p.hit(w, *i), why.as_ref().and_then(|r| shelves::text(w, r, lang)), p.matches(*i).filter(|_| m.id != "again")))
        .collect();
    let about = m.about.map(|i| w.entries[i].hit.title.as_str()).unwrap_or_default();
    let (title, reason) = match m.id {
        "because" => (lang.fill("explore.like", &[("name", &about)]), Some(lang.say("explore.because"))),
        "mood" => (lang.fill("why.mood", &[("name", &about)]), None),
        id => (title(id, lang).unwrap_or_default().into(), reason(id, lang)),
    };
    Shelf { id: m.id.into(), title, reason: reason.map(Into::into), more: m.items.len() > ON_SHELF, items, icon: None }
}
fn reason(id: &str, lang: Lang) -> Option<&'static str> {
    lang.look(&format!("explore.reason.{id}"))
}

/// Как часто с этой полки что-нибудь открывают: доля сглажена, чтобы пара показов ничего не решала.
async fn opened(st: &AppState, u: &User) -> AppResult<HashMap<String, f32>> {
    let rows: Vec<(String, i64, i64)> = sqlx::query_as(
        "SELECT shelf, count(*), count(opened_at) FROM impressions WHERE user_id = $1 AND shown_at > now() - interval '60 days' GROUP BY shelf",
    )
    .bind(u.id)
    .fetch_all(&st.db)
    .await?;
    let (all, hits) = rows.iter().fold((0, 0), |a, r| (a.0 + r.1, a.1 + r.2));
    let mean = (hits as f32 + 1.0) / (all as f32 + 20.0);
    Ok(rows.into_iter().map(|(id, n, open)| (id, (open as f32 + 60.0 * mean) / (n as f32 + 60.0) / mean - 1.0)).collect())
}

/// Порядок полок у каждого свой: сперва задуманный, поверх — любимые жанры и то, что человек и правда открывает.
fn arrange(shelves: &mut [Shelf], p: &Person, opened: &HashMap<String, f32>) {
    let mut turn: HashMap<String, f32> = HashMap::new();
    for (i, s) in shelves.iter().enumerate() {
        let taste = if s.id.starts_with("genre-") { 1.5 * shelves::affinity(p, &s.title) } else { 0.0 };
        let habit = opened.get(&s.id).copied().unwrap_or(0.0).clamp(-1.0, 2.0);
        turn.insert(s.id.clone(), 1.0 - 0.08 * i as f32 + taste + 0.3 * habit);
    }
    shelves.sort_by(|a, b| turn[&b.id].total_cmp(&turn[&a.id]));
}

// ─── Названия ───

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// Полки называет раздел `explore.title` словарей, студии зовутся одинаково на всех языках.
fn title(id: &str, lang: Lang) -> Option<&'static str> {
    if id.starts_with(seasons::SHELF) {
        return lang.look(&format!("season.title.{}", seasons::now(Utc::now().date_naive())?.id));
    }
    lang.look(&format!("explore.title.{id}")).or_else(|| brands::find(id).map(|b| b.name))
}

async fn genre_title(st: &AppState, s: &ServerSettings, id: &str, lang: Lang) -> Option<String> {
    let id: i64 = id.strip_prefix("genre-")?.parse().ok()?;
    let g = Tmdb::new(st, s.tmdb()?, lang.code()).genres().await;
    g.movies.iter().chain(&g.series).find(|g| g.0 == id).map(|g| capital(&g.1))
}

/// Полка с переключателем: остальные — такие же полки, их берут по нажатию.
fn choices(id: &str, lang: Lang) -> Option<Vec<Value>> {
    let all = ["movies-short", "movies-long"];
    all.contains(&id).then(|| all.iter().map(|id| json!({"id": id, "title": title(id, lang)})).collect())
}

/// Полка сезона по настроению: сначала всё, потом жанры.
fn tabs(id: &str, today: NaiveDate, lang: Lang) -> Option<Vec<Value>> {
    let season = seasons::now(today).filter(|_| id == seasons::SHELF)?;
    let all = json!({"id": id, "title": lang.say("season.all")});
    let genre = |g: &i64| Some(json!({"id": format!("{id}-{g}"), "title": lang.look(&format!("season.tab.{g}"))?}));
    Some(std::iter::once(all).chain(season.tabs.iter().filter_map(genre)).collect())
}

// ─── Ответы ───

#[derive(Default)]
struct Shelf {
    id: String,
    title: String,
    /// Значок плагина, если полка от него
    icon: Option<String>,
    reason: Option<String>,
    items: Vec<Reasoned>,
    more: bool,
}

#[derive(Deserialize)]
struct Section {
    section: Option<String>,
}

async fn explore(State(st): State<AppState>, Viewer(u): Viewer, Query(q): Query<Section>, headers: HeaderMap) -> AppResult<Json<Value>> {
    let lang = lang(&headers);
    let section = q.section.as_deref().unwrap_or("all");
    let scope = Scope::new(section, None);
    let s = st.settings().await?;
    let tmdb = s.tmdb().is_some();
    let ids: &[&str] = match (section, tmdb) {
        _ if !st.config.catalogs => &[],
        ("movies", true) => &[
            "trending",
            "movies-out",
            "movies-cinema",
            "movies-short",
            "upcoming",
            "movies-top",
            "genre-28",
            "genre-35",
            "genre-878",
            "genre-27",
            "genre-53",
        ],
        ("series", true) => &["trending", "series-popular", "series-new", "series-top", "genre-80", "genre-10765", "genre-35", "genre-18"],
        ("anime", true) => &[
            "trending",
            "anime-season",
            "anime-popular",
            "anime-movies",
            "anime-top",
            "genre-10759",
            "genre-10765",
            "genre-35",
            "genre-18",
        ],
        ("movies" | "series", false) => &[],
        (_, false) => &["trending", "anime-season", "anime-popular", "anime-movies", "anime-top"],
        _ => &[
            "trending",
            "movies-now",
            "series-popular",
            "anime-season",
            "movies-top",
            "upcoming",
            "genre-35",
            "genre-878",
            "genre-53",
            "genre-16",
        ],
    };
    let today = Utc::now().date_naive();
    let season = seasons::now(today).filter(|_| tmdb && !ids.is_empty());
    let ids: Vec<&str> = ids.iter().copied().chain(season.map(|_| seasons::SHELF)).collect();
    let none = Filter { age: u.age_limit(), ..Filter::default() };
    let shelves = join_all(ids.iter().map(|id| {
        let (st, s, none) = (&st, &s, &none);
        async move {
            let (title, found) = tokio::join!(
                async {
                    match title(id, lang) {
                        Some(t) => Some(t.to_string()),
                        None => genre_title(st, s, id, lang).await,
                    }
                },
                load(st, s, id, scope, none, 1)
            );
            let Loaded { hits: items, pages, .. } = found?;
            let more = pages > 1 || items.len() > ON_SHELF;
            Some(Shelf { id: id.to_string(), title: title?, items: plain(items), more, ..Shelf::default() })
        }
    }));
    let mine = async {
        let (w, p) = recommend::person(&st, &u).await?;
        let (world, me) = (w.clone(), p.clone());
        // Первый раз после нового действия полки считаются заново: это работа процессора
        let made = tokio::task::spawn_blocking(move || shelves::personal(&world, &me, scope)).await;
        made.map(|m| (w, p, m)).map_err(|e| AppError::Internal(e.into()))
    };
    let news = async { if ids.contains(&"anime-season") { this_season(&st, &s, scope, &none).await } else { vec![] } };
    let (shelves, news, mine, brands, own, opened) =
        tokio::join!(shelves, news, mine, brand_list(&st, &s, section), from_plugins(&st, &s, u.id, section, scope), opened(&st, &u));
    let (w, p, made) = mine?;
    // У фильмов длину выбирают на своей полке: вторая о том же не нужна
    let ours = made.iter().filter(|m| !(section == "movies" && tmdb && m.id == "evening"));
    let mut mine: Vec<Shelf> = ours.map(|m| told(&w, &p, m, lang, ON_SHELF + SPARE)).collect();
    let mut shelves: Vec<Shelf> = shelves.into_iter().flatten().collect();
    if let Some(shelf) = shelves.iter_mut().find(|s| s.id == "anime-season")
        && let Some(items) = anime_season::fitting(&st, &u, &w, &p, news, lang).await?
    {
        (shelf.title, shelf.more, shelf.items) = (lang.say("explore.season").into(), items.len() > ON_SHELF, items);
    }
    // Наверху — что смотрят сейчас, «Для вас» и то, что поставил администратор; остальное — по человеку
    let mut first: Vec<Shelf> = shelves.first().is_some_and(|f| f.id == "trending").then(|| shelves.remove(0)).into_iter().collect();
    first.extend(mine.first().is_some_and(|f| f.id == "for-you").then(|| mine.remove(0)));
    if let Some(i) = shelves.iter().position(|s| s.id == seasons::SHELF) {
        first.push(Shelf { reason: seasons::reason(today, lang), ..shelves.remove(i) });
    }
    if section == "series" {
        // Сразу под «Для вас» и без повторов оттуда
        let above = made.iter().filter(|m| m.id == "for-you").flat_map(|m| m.items.iter().take(ON_SHELF)).map(|i| i.0).collect();
        let items = series::whole(&st, &s, &w, &p, &above, lang).await?;
        let title = title(WHOLE, lang).unwrap_or_default().into();
        let reason = reason(WHOLE, lang).map(Into::into);
        first.push(Shelf { id: WHOLE.into(), title, reason, more: items.len() > ON_SHELF, items, icon: None });
    }
    first.extend(own?);
    // Личные и общие — через одну
    let mut rest = Vec::with_capacity(mine.len() + shelves.len());
    let (mut mine, mut common) = (mine.into_iter(), shelves.into_iter());
    loop {
        let two = [mine.next(), common.next()];
        if two.iter().all(Option::is_none) {
            break;
        }
        rest.extend(two.into_iter().flatten());
    }
    arrange(&mut rest, &p, &opened?);
    let mut shelves: Vec<Shelf> = first.into_iter().chain(rest).collect();

    let all: Vec<&Hit> = shelves.iter().flat_map(|s| &s.items).map(|i| &i.0).collect();
    let owned = owned(&st.db, &u, &all).await?;
    if let Some(s) = shelves.iter_mut().find(|s| s.id == seasons::SHELF) {
        s.items.sort_by_key(|(h, ..)| !owned.here(h));
    }
    let slides: Vec<&Hit> = shelves
        .iter()
        .filter(|s| s.id == "trending")
        .flat_map(|s| &s.items)
        .filter(|(h, ..)| h.backdrop_url.is_some() && h.overview.is_some() && owned.shows(&u, h) && !p.refuses(&w, h))
        .take(ON_SPOTLIGHT)
        .map(|(h, ..)| h)
        .collect();
    let logos = join_all(slides.iter().map(|h| logo(&st, h))).await;
    let mut spotlight: Vec<Value> = slides
        .iter()
        .zip(logos)
        .map(|(h, logo)| {
            let mut v = owned.card(h, None);
            v["logo"] = json!(logo);
            v
        })
        .collect();
    let mut shelves: Vec<Value> = shelves
        .into_iter()
        .filter_map(|s| {
            let items: Vec<Value> = s
                .items
                .iter()
                .filter(|(h, ..)| owned.shows(&u, h) && !p.refuses(&w, h))
                .take(ON_SHELF)
                .map(|(h, why, part)| scored(&owned, h, why.as_deref(), part.or_else(|| p.matches(w.find(h)?))))
                .collect();
            // Полку плагина администратор поставил сам: сколько на ней, столько и покажем
            let enough = if s.id.starts_with(PLUGIN) { 1 } else { ENOUGH };
            (items.len() >= enough)
                .then(|| json!({"id": s.id, "title": s.title, "icon": s.icon, "reason": s.reason, "items": items, "more": s.more, "choices": choices(&s.id, lang), "tabs": tabs(&s.id, today, lang)}))
        })
        .collect();
    let mut cards: Vec<&mut Value> = spotlight.iter_mut().collect();
    for s in &mut shelves {
        cards.extend(s["items"].as_array_mut().into_iter().flatten());
    }
    films::mark(&st.db, &u, cards).await?;
    let sagas = if section == "movies" { films::shelf(&st, &s, &u, |h| !p.refuses(&w, h)).await? } else { vec![] };
    Ok(Json(json!({"enabled": tmdb, "spotlight": spotlight, "shelves": shelves, "brands": brands, "sagas": sagas})))
}

/// Название картинкой. Провайдер медлит — баннер показывает текст, а картинка дождётся следующего раза.
async fn logo(st: &AppState, h: &Hit) -> Option<String> {
    if h.provider != "tmdb" {
        return None;
    }
    let (st, kind, id) = (st.clone(), h.kind.clone(), h.id);
    let asked = tokio::spawn(async move {
        let s = st.settings().await.ok()?;
        st.feeds.get(&st, &s, List::TitleLogo { kind, id }).await.logo.clone()
    });
    tokio::time::timeout(Duration::from_millis(1500), asked).await.ok()?.ok()?
}

/// Карточка с причиной и процентом.
pub(super) fn scored(owned: &Owned, h: &Hit, why: Option<&str>, part: Option<u8>) -> Value {
    let mut v = owned.card(h, why);
    v["match"] = json!(part);
    v
}

const PLUGIN: &str = "plugin-";

/// Полки плагинов. Заведённые тайтлы берутся из базы: им не нужны ни сеть, ни ключ TMDB.
async fn from_plugins(st: &AppState, s: &ServerSettings, person: Uuid, section: &str, scope: Scope) -> AppResult<Vec<Shelf>> {
    let shelves = plugins::shelves(st, person, section).await?;
    if shelves.is_empty() {
        return Ok(vec![]);
    }
    #[derive(sqlx::FromRow)]
    struct Row {
        kind: String,
        anime: bool,
        title: String,
        original_title: Option<String>,
        year: Option<i32>,
        overview: Option<String>,
        rating: Option<f32>,
        genres: Vec<String>,
        tmdb_id: Option<i64>,
        anilist_id: Option<i64>,
        poster_id: Option<Uuid>,
        backdrop_id: Option<Uuid>,
    }
    let items = || shelves.iter().flat_map(|s| &s.1.items);
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT kind, anime, title, original_title, year, overview, rating, genres, tmdb_id, anilist_id, poster_id, backdrop_id
         FROM titles WHERE tmdb_id = ANY($1) OR anilist_id = ANY($2)",
    )
    .bind(items().filter_map(|i| i.tmdb).collect::<Vec<_>>())
    .bind(items().filter_map(|i| i.anilist).collect::<Vec<_>>())
    .fetch_all(&st.db)
    .await?;
    let card = |i: ShelfItem| {
        let own = |r: &&Row| {
            i.tmdb.is_some_and(|id| r.tmdb_id == Some(id) && r.kind == i.kind) || i.anilist.is_some_and(|id| r.anilist_id == Some(id))
        };
        let known = rows.iter().find(own).map(|r| Hit {
            provider: if i.tmdb.is_some() { "tmdb" } else { "anilist" }.into(),
            id: i.tmdb.or(i.anilist).unwrap_or_default(),
            kind: r.kind.clone(),
            title: r.title.clone(),
            original_title: r.original_title.clone(),
            year: r.year,
            overview: r.overview.clone(),
            poster_url: image(r.poster_id),
            backdrop_url: image(r.backdrop_id),
            rating: r.rating,
            genres: r.genres.clone(),
            anime: r.anime,
            ..Hit::default()
        });
        async move {
            if known.is_some() {
                return known;
            }
            // Без ключа TMDB остаётся AniList
            let list = match (i.tmdb.filter(|_| s.tmdb().is_some()), i.anilist) {
                (Some(id), _) => List::Title { anime: false, kind: i.kind, id },
                (None, Some(id)) => List::Title { anime: true, kind: String::new(), id },
                (None, None) => return None,
            };
            st.feeds.get(st, s, list).await.hits.first().cloned()
        }
    };
    let all = join_all(shelves.iter().map(|(id, shelf, icon)| async {
        let hits = join_all(shelf.items.iter().cloned().map(card)).await;
        // Подпись — от самого плагина: почему это здесь
        let hits = hits.into_iter().zip(&shelf.items).filter_map(|(h, i)| Some((h?, i.note.clone(), None)));
        let items = hits.filter(|(h, ..)| scope.fits(&h.kind, h.anime)).collect();
        Shelf { id: id.clone(), title: shelf.title.clone(), icon: icon.clone(), items, ..Shelf::default() }
    }));
    Ok(all.await)
}

async fn brand_list(st: &AppState, s: &ServerSettings, section: &str) -> Vec<Value> {
    let tmdb = s.tmdb().is_some();
    // За студией ходят во внешний каталог: без него её страница пуста
    let anilist = st.may_ask_catalogs().is_ok();
    let fits = |b: &&Brand| {
        (tmdb || anilist && b.anilist.is_some())
            && match section {
                "movies" => !b.studio && !b.companies.is_empty(),
                "series" => !b.studio && !(b.networks.is_empty() && b.series.is_empty()),
                "anime" => b.anilist.is_some(),
                // Без ключа студии аниме — единственное, что можно открыть
                _ => !b.studio || !tmdb,
            }
    };
    join_all(BRANDS.iter().filter(fits).map(|b| async move {
        let logo = if tmdb { st.feeds.get(st, s, List::Logo { path: b.logo.into() }).await.logo.clone() } else { None };
        json!({"id": b.id, "name": b.name, "logoUrl": logo})
    }))
    .await
}

/// Что попросили адресом. `genre` и `year` шлют приложения, которые уже стоят на устройствах.
#[derive(Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct Page {
    pub section: Option<String>,
    pub page: Option<i64>,
    genre: Option<String>,
    year: Option<i32>,
    genres: Option<String>,
    without_genres: Option<String>,
    year_from: Option<i32>,
    year_to: Option<i32>,
    min_rating: Option<f32>,
    country: Option<String>,
    minutes_from: Option<i32>,
    minutes_to: Option<i32>,
    status: Option<String>,
    unseen: Option<bool>,
    /// Студия вместо полки: так её помнит своя полка человека
    studio: Option<String>,
    sort: Option<Sort>,
    kind: Option<String>,
}
impl Page {
    fn filter(&self) -> AppResult<Filter> {
        let list = |v: &Option<String>| -> Vec<String> {
            v.iter().flat_map(|v| v.split(',')).map(str::trim).filter(|v| !v.is_empty()).map(String::from).collect()
        };
        let genres = list(if self.genres.is_some() { &self.genres } else { &self.genre });
        let without = list(&self.without_genres);
        if genres.len() > 10 || without.len() > 20 {
            return Err(field("genres", "слишком много жанров"));
        }
        let year = |y: Option<i32>| y.or(self.year).filter(|y| (1870..2100).contains(y));
        let minutes = |m: Option<i32>| m.filter(|m| (1..=1000).contains(m));
        let country = self.country.clone().filter(|c| !c.is_empty());
        if country.as_ref().is_some_and(|c| c.len() != 2 || !c.bytes().all(|b| b.is_ascii_uppercase())) {
            return Err(field("country", "страна — две заглавные латинские буквы"));
        }
        Ok(Filter {
            genres,
            without,
            years: (year(self.year_from), year(self.year_to)),
            rating: self.min_rating.filter(|r| *r > 0.0 && *r <= 10.0),
            country,
            minutes: (minutes(self.minutes_from), minutes(self.minutes_to)),
            ended: match self.status.as_deref().filter(|s| !s.is_empty()) {
                None => None,
                Some("ended") => Some(true),
                Some("continuing") => Some(false),
                Some(_) => return Err(field("status", "статус — ended или continuing")),
            },
            sort: self.sort,
            age: None,
        })
    }
    pub fn check(&self) -> AppResult<()> {
        if self.studio.as_deref().is_some_and(|s| !s.is_empty() && brands::find(s).is_none()) {
            return Err(field("studio", "такой студии нет"));
        }
        self.filter().map(drop)
    }
}

async fn shelf(
    State(st): State<AppState>,
    Viewer(u): Viewer,
    Path(id): Path<String>,
    Query(q): Query<Page>,
    headers: HeaderMap,
) -> AppResult<Json<Value>> {
    let p = open(&st, &u, &id, &q, lang(&headers)).await?;
    Ok(Json(json!({"title": p.title, "items": p.items, "page": p.page, "pages": p.pages, "total": p.total})))
}

pub(super) struct Opened {
    title: String,
    pub items: Vec<Value>,
    page: i64,
    pub pages: i64,
    total: Option<i64>,
}
/// Страница полки, студии или всего каталога — уже для этого человека.
pub(super) async fn open(st: &AppState, u: &User, id: &str, q: &Page, lang: Lang) -> AppResult<Opened> {
    let id = q.studio.as_deref().filter(|s| id == "all" && !s.is_empty()).unwrap_or(id);
    let section = q.section.as_deref().unwrap_or("all");
    let scope = Scope::new(section, q.kind.as_deref().filter(|k| !k.is_empty()));
    let page = q.page.unwrap_or(1).clamp(1, 500);
    let f = Filter { age: u.age_limit(), ..q.filter()? };
    let s = st.settings().await?;
    let named = match id {
        "all" => Some(match section {
            "movies" => lang.say("explore.section.movies").to_string(),
            "series" => lang.say("explore.section.series").to_string(),
            "anime" => lang.say("explore.section.anime").to_string(),
            _ => lang.say("explore.section.all").to_string(),
        }),
        id => title(id, lang).map(str::to_string),
    };
    let (w, p) = recommend::person(st, u).await?;
    let news = match id == "anime-season" && f.empty() {
        true => anime_season::fitting(st, u, &w, &p, this_season(st, &s, scope, &f).await, lang).await?,
        false => None,
    };
    let (name, mut items, pages, total) = if let Some(items) = news {
        (lang.say("explore.season").to_string(), items, 1, None)
    } else if PERSONAL.contains(&id) {
        let (world, me) = (w.clone(), p.clone());
        let made =
            tokio::task::spawn_blocking(move || shelves::personal(&world, &me, scope)).await.map_err(|e| AppError::Internal(e.into()))?;
        // Полка бывает и пустой: видел уже всё. А «похоже на…» без того, на что похоже, не бывает
        let shelf = made.iter().find(|m| m.id == id).map(|m| told(&w, &p, m, lang, usize::MAX));
        match (shelf, named) {
            (Some(s), _) => (s.title, s.items, 1, None),
            (None, Some(name)) => (name, vec![], 1, None),
            _ => return Err(AppError::NotFound),
        }
    } else if id == WHOLE {
        (named.unwrap_or_default(), series::whole(st, &s, &w, &p, &HashSet::new(), lang).await?, 1, None)
    } else {
        let found = load(st, &s, id, scope, &f, page).await.ok_or(AppError::NotFound)?;
        let name = match named {
            Some(n) => n,
            None => genre_title(st, &s, id, lang).await.ok_or(AppError::NotFound)?,
        };
        (name, plain(found.hits), found.pages, found.total)
    };
    let owned = owned(&st.db, u, &items.iter().map(|i| &i.0).collect::<Vec<_>>()).await?;
    if page == 1 && id.starts_with(seasons::SHELF) && q.sort.is_none() {
        items.sort_by_key(|(h, ..)| !owned.here(h));
    }
    // Что человек видел, провайдер не знает: это отбираем сами
    let begun = if q.unseen == Some(true) { owned.begun(&st.db, u).await? } else { HashSet::new() };
    let mut items: Vec<Value> = items
        .iter()
        .filter(|(h, ..)| owned.shows(u, h) && !p.refuses(&w, h) && !owned.find(h).is_some_and(|t| begun.contains(&t.id)))
        .map(|(h, why, part)| scored(&owned, h, why.as_deref(), part.or_else(|| p.matches(w.find(h)?))))
        .collect();
    films::mark(&st.db, u, items.iter_mut().collect()).await?;
    Ok(Opened { title: name, items, page, pages, total })
}

/// Страны, из которых есть что выбирать; называет их клиент. SU — СССР.
const COUNTRIES: [&str; 32] = [
    "US", "GB", "RU", "SU", "FR", "DE", "IT", "ES", "JP", "KR", "CN", "HK", "TW", "IN", "UA", "PL", "CZ", "SE", "DK", "NO", "FI", "IE",
    "BE", "NL", "CA", "AU", "NZ", "TR", "IR", "MX", "BR", "AR",
];
/// Чем можно отобрать каталог раздела. Годы, оценку, длину и «не смотрел» умеют оба провайдера; чего здесь нет — того не предлагаем.
async fn filters(State(st): State<AppState>, viewer: Viewer, Query(q): Query<Section>, headers: HeaderMap) -> AppResult<Json<Value>> {
    let section = q.section.clone().unwrap_or_else(|| "all".into());
    let tmdb = st.settings().await?.tmdb().is_some();
    let countries: &[&str] = match (section.as_str(), tmdb) {
        // Аниме у TMDB узнаём по японскому языку: страна у него одна
        ("anime", true) => &[],
        (_, true) => &COUNTRIES,
        (_, false) => &["JP", "CN", "KR"],
    };
    let Json(genres) = genres(State(st), viewer, Query(q), headers).await?;
    Ok(Json(json!({"genres": genres, "countries": countries, "status": section != "movies"})))
}

async fn genres(
    State(st): State<AppState>,
    Viewer(_): Viewer,
    Query(q): Query<Section>,
    headers: HeaderMap,
) -> AppResult<Json<Vec<Value>>> {
    let lang = lang(&headers);
    let s = st.settings().await?;
    let section = q.section.as_deref().unwrap_or("all");
    let Some(key) = s.tmdb() else {
        let known = if matches!(section, "movies" | "series") { &[][..] } else { &anilist::GENRES[..] };
        return Ok(Json(known.iter().map(|g| json!({"id": g, "name": crate::tell::genre(g, lang)})).collect()));
    };
    let all = Tmdb::new(&st, key, lang.code()).genres().await;
    let list = if matches!(section, "series" | "anime") { &all.series } else { &all.movies };
    let hide = |id: i64| NOT_SERIES.contains(&id) || section == "anime" && id == 16;
    let mut list: Vec<(i64, String)> = list.iter().filter(|g| !hide(g.0)).map(|g| (g.0, capital(&g.1))).collect();
    list.sort_by(|a, b| a.1.cmp(&b.1));
    Ok(Json(list.into_iter().map(|(id, name)| json!({"id": id.to_string(), "name": name})).collect()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn some(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|s| s.to_string()).collect()
    }
    const DAY: NaiveDate = NaiveDate::from_ymd_opt(2026, 12, 22).expect("date");
    fn ask(id: &str, section: &str, kind: Option<&str>, f: &Filter) -> Vec<String> {
        let all = lists(id, Scope::new(section, kind), f, 1, true, DAY).expect("shelf");
        all.into_iter()
            .map(|l| match l {
                List::Tmdb { path, query, .. } => {
                    format!("{path}?{}", query.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("&"))
                }
                l => format!("{l:?}"),
            })
            .collect()
    }

    #[test]
    fn brand_shows_only_itself() {
        let none = Filter::default();
        let marvel = ask("marvel", "all", None, &none);
        assert_eq!(marvel.len(), 2);
        assert!(marvel.iter().all(|q| q.contains("with_companies=420|")), "{marvel:?}");
        assert!(marvel.iter().all(|q| q.contains("include_adult=false")));
        assert_eq!(ask("marvel", "movies", None, &none).len(), 1);
        // У киностудии нет сериалов
        assert!(ask("universal", "series", None, &none).is_empty());
        assert!(lists("нет такой", Scope::new("all", None), &none, 1, true, DAY).is_none());
    }

    #[test]
    fn filters_reach_the_provider() {
        let f = Filter { genres: some(&["878"]), years: (Some(2019), Some(2019)), sort: Some(Sort::New), ..Filter::default() };
        let [movies, series] = ask("all", "all", None, &f).try_into().expect("two lists");
        assert!(
            movies.contains("with_genres=878&")
                && movies.contains("primary_release_date.gte=2019-01-01&primary_release_date.lte=2019-12-31"),
            "{movies}"
        );
        assert!(movies.contains("sort_by=primary_release_date.desc"), "{movies}");
        // У сериалов фантастика под другим номером
        assert!(series.contains("with_genres=10765&") && series.contains("first_air_date.lte=2019-12-31"), "{series}");
        let anime = ask("all", "anime", Some("series"), &Filter { genres: some(&["35"]), ..Filter::default() });
        assert!(anime.len() == 1 && anime[0].contains("with_genres=16,35&") && anime[0].contains("with_original_language=ja"), "{anime:?}");
        // Порог в три тысячи голосов придуман для всего каталога, а не для одного года
        let top = ask("movies-top", "movies", None, &Filter { years: (Some(1955), Some(1955)), ..Filter::default() });
        assert!(top[0].contains("vote_count.gte=300&"), "{top:?}");
        // «Сейчас смотрят» фильтровать нечем — остаётся самое популярное
        assert_eq!(ask("trending", "all", None, &Filter::default()), ["/trending/all/week?page=1"]);
        assert_eq!(ask("trending", "all", None, &f).len(), 2);
    }

    #[test]
    fn exact_filter() {
        let f = Filter {
            genres: some(&["28", "35"]),
            without: some(&["27", "18"]),
            years: (Some(2020), None),
            rating: Some(7.5),
            country: Some("KR".into()),
            minutes: (None, Some(90)),
            ..Filter::default()
        };
        let [movies, series] = ask("all", "all", None, &f).try_into().expect("two lists");
        for part in ["with_genres=28|35&", "without_genres=18,27&", "primary_release_date.gte=2020-01-01&", "with_origin_country=KR&"] {
            assert!(movies.contains(part), "{part}: {movies}");
        }
        assert!(movies.contains("with_runtime.gte=1&with_runtime.lte=90&vote_average.gte=7.5&") && movies.contains("vote_count.gte=100&"));
        // Новости и ток-шоу остаются за бортом вместе с исключённым
        assert!(series.contains("with_genres=35|10759&") && series.contains("without_genres=18,27,10763,"), "{series}");
        // Свои даты полки отбор сужает, а не заменяет
        let now = |from, to| ask("movies-now", "movies", None, &Filter { years: (from, to), ..Filter::default() }).remove(0);
        assert!(now(Some(1990), None).contains("primary_release_date.gte=2026-10-08&"), "{}", now(Some(1990), None));
        assert!(now(None, Some(2025)).contains("primary_release_date.lte=2025-12-31&"));
        // Новое — уже вышедшее, даже если год ещё не кончился
        let new = ask("all", "movies", None, &Filter { years: (None, Some(2026)), sort: Some(Sort::New), ..Filter::default() });
        assert!(new[0].contains("primary_release_date.lte=2026-12-22&"), "{new:?}");
    }

    #[test]
    fn genres_of_anime_and_of_a_shelf() {
        let two = Filter { genres: some(&["35", "18"]), ended: Some(false), ..Filter::default() };
        let anime = ask("all", "anime", None, &two);
        assert!(
            anime.len() == 1 && anime[0].contains("with_genres=18|35&with_keywords=210024&with_original_language=ja&with_status=0|2&"),
            "{anime:?}"
        );
        let shelf = ask("genre-27", "movies", None, &Filter { genres: some(&["35", "18"]), ..Filter::default() });
        assert!(shelf.len() == 2 && shelf[0].contains("with_genres=27,35&") && shelf[1].contains("with_genres=18,27&"), "{shelf:?}");
        // Без ключа то же самое спрашивается у AniList
        let f = Filter { genres: some(&["Comedy", "Drama"]), rating: Some(8.0), ..two };
        let all = lists("all", Scope::new("anime", None), &f, 1, false, DAY).expect("lists");
        assert!(matches!(&all[..], [List::Anime(a), List::Anime(b)]
            if a.genre.as_deref() == Some("Comedy") && b.genre.as_deref() == Some("Drama") && a.score == Some(80) && a.ended == Some(false) && a.movies == Some(false)));
    }

    #[test]
    fn address_becomes_a_filter() {
        let ask = |p: Page| p.filter();
        // Так спрашивают приложения, которые уже стоят на устройствах
        let old = ask(Page { genre: Some("35".into()), year: Some(2020), ..Page::default() }).expect("filter");
        assert_eq!((old.genres, old.years), (vec!["35".to_string()], (Some(2020), Some(2020))));
        assert!(
            ask(Page { genres: Some(String::new()), min_rating: Some(0.0), minutes_to: Some(-5), ..Page::default() })
                .expect("filter")
                .empty()
        );
        assert!(ask(Page { country: Some("Франция".into()), ..Page::default() }).is_err());
        assert!(ask(Page { status: Some("мусор".into()), ..Page::default() }).is_err());
        assert!(Page { studio: Some("нет такой".into()), ..Page::default() }.check().is_err());
    }

    #[test]
    fn age_limit_reaches_the_provider() {
        let f = Filter { age: Some(12), ..Filter::default() };
        let [movies, series] = ask("trending", "all", None, &f).try_into().expect("two lists");
        assert!(movies.starts_with("/discover/movie?") && movies.contains("certification_country=DE&certification.lte=12&"), "{movies}");
        assert!(!series.contains("certification"), "{series}");
        assert!(ask("movies-now", "movies", None, &Filter::default()).iter().all(|q| !q.contains("certification")));
    }

    #[test]
    fn anime_lives_in_its_own_section() {
        let s = Scope::new("movies", None);
        assert!(s.fits("movie", false) && !s.fits("movie", true) && !s.fits("series", false));
        assert!(Scope::new("all", None).fits("series", true));
        assert_eq!(Scope::new("all", Some("anime")), Scope::new("anime", None));
        assert!(Scope::new("anime", Some("movie")).fits("movie", true) && !Scope::new("anime", Some("movie")).fits("series", true));
        assert_eq!(season(DAY), ("FALL", 2026));
        assert!(ask("anime-season", "all", None, &Filter::default())[0].contains("FALL"));
        let comedy = ask("anime-season", "all", None, &Filter { genres: some(&["35"]), ..Filter::default() });
        assert!(comedy[0].contains("with_genres=16,35&") && comedy[0].contains("air_date.gte="), "{comedy:?}");
    }

    #[test]
    fn without_a_key_there_is_only_anime() {
        let ask = |id, section| lists(id, Scope::new(section, None), &Filter::default(), 1, false, DAY);
        assert_eq!(ask("movies-now", "movies").map(|l| l.len()), Some(0));
        assert_eq!(ask("movies-now", "all").map(|l| l.len()), Some(0));
        assert_eq!(ask("marvel", "all").map(|l| l.len()), Some(0));
        assert!(matches!(&ask("mappa", "anime").expect("list")[..], [List::Anime(c)] if c.studio == Some(569)));
        assert!(matches!(&ask("anime-top", "all").expect("list")[..], [List::Anime(c)] if c.sort == "SCORE_DESC"));
        assert!(ask("нет такой", "anime").is_none());
    }
}
