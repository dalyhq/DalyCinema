//! Рекомендации из всего кино: свои тайтлы и кандидаты из `universe` в одной модели.
//!
//! «Мир» — каталог признаков и векторов — собирается в фоне и общий для всех. Человек — оценка каждого тайтла мира по его
//! действиям; она живёт в памяти, пока он ничего нового не сделал, поэтому ответ на карточке виден сразу.
//! Без TMDB в мире только своё и аниме, без модели смысла и без сети вкуса работают одни правила.

pub mod about;
pub mod find;
mod person;
pub mod shelves;

use std::{
    collections::{HashMap, HashSet},
    hash::{DefaultHasher, Hash, Hasher},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use chrono::{DateTime, Utc};
use dalycinema_meaning::Space;
use dalycinema_naming::normalize;
use dalycinema_taste::{Item, Meanings, MediaKind, Model, Role};
use serde::Deserialize;
use sqlx::{PgPool, types::Json};
use uuid::Uuid;

pub use person::{Person, Reason};

use super::{
    network, taste,
    themes::{self, Mood},
};
use crate::{
    AppState,
    auth::User,
    images::url as image,
    metadata::{Hit, readable},
    routes::{catalog::VISIBLE, discover::LIBRARY},
    say::Lang,
};

/// Раздел витрины. У аниме он свой, поэтому в «Фильмах» и «Сериалах» аниме нет.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Scope {
    pub movies: bool,
    pub series: bool,
    pub anime: Option<bool>,
}
impl Scope {
    pub const ALL: Self = Self { movies: true, series: true, anime: None };
    pub fn fits(&self, kind: &str, anime: bool) -> bool {
        (if kind == "movie" { self.movies } else { self.series }) && self.anime.is_none_or(|a| a == anime)
    }
}

/// Тайтл, как о нём говорят `feedback` и `impressions`: поставщик, вид, номер.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Key {
    pub source: String,
    pub kind: String,
    pub id: String,
}
impl Key {
    pub fn new(source: &str, kind: &str, id: impl ToString) -> Self {
        Self { source: source.into(), kind: kind.into(), id: id.to_string() }
    }
    pub fn of(h: &Hit) -> Self {
        match h.ids.get(LIBRARY) {
            Some(id) if h.provider == LIBRARY => Self::new(LIBRARY, &h.kind, id),
            _ => Self::new(&h.provider, &h.kind, h.id),
        }
    }
    /// Свой тайтл называется одинаково, откуда бы о нём ни спросили.
    pub fn own(kind: &str, [tmdb, anilist, tvmaze]: [Option<i64>; 3], id: Uuid) -> Self {
        let numbers = [("tmdb", tmdb), ("anilist", anilist), ("tvmaze", tvmaze)];
        match numbers.into_iter().find_map(|(source, n)| Some((source, n?))) {
            Some((source, n)) => Self::new(source, kind, n),
            None => Self::new(LIBRARY, kind, id),
        }
    }
}

/// Тайтл мира.
pub struct Entry {
    pub id: Uuid,
    /// Заведён на сервере; `here` — и видео есть
    pub own: bool,
    pub here: bool,
    pub hit: Hit,
    pub age: Option<i32>,
    pub runtime_ms: Option<i64>,
    pub keywords: Vec<String>,
    pub studios: Vec<String>,
    pub countries: Vec<String>,
    pub people: Vec<(String, Role)>,
    /// По чему узнаётся одна серия фильмов: номер подборки и общее начало названия
    franchise: Option<String>,
    base: String,
    /// Основы слов названия, тем и описания — для поиска
    words: Vec<u32>,
    pub moods: Vec<Mood>,
}
impl Entry {
    pub fn minutes(&self) -> Option<i64> {
        self.runtime_ms.map(|ms| ms / 60_000).filter(|m| *m > 0)
    }
    pub fn fits(&self, scope: Scope) -> bool {
        scope.fits(&self.hit.kind, self.hit.anime)
    }
    /// Грани, из которых складывается «Мой вкус».
    pub fn facets(&self) -> Vec<(Facet, &str)> {
        let mut out = Vec::with_capacity(24);
        out.extend(self.hit.genres.iter().map(|n| (Facet::Genre, n.as_str())));
        out.extend(self.keywords.iter().map(|n| (Facet::Theme, n.as_str())));
        out.extend(self.moods.iter().map(|m| (Facet::Mood, m.key())));
        out.extend(self.countries.iter().map(|n| (Facet::Country, n.as_str())));
        out.extend(self.studios.iter().map(|n| (Facet::Studio, n.as_str())));
        out
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Facet {
    Genre,
    Theme,
    Mood,
    Country,
    Studio,
}
impl Facet {
    pub const ALL: [Self; 5] = [Self::Genre, Self::Theme, Self::Mood, Self::Country, Self::Studio];
    pub fn name(self) -> &'static str {
        ["genre", "theme", "mood", "country", "studio"][self as usize]
    }
    pub fn key(self, name: &str) -> String {
        format!("{}:{}", self.name(), name.to_lowercase())
    }
}

pub struct World {
    version: u64,
    pub entries: Vec<Entry>,
    pub model: Arc<Model>,
    pub space: Space,
    /// То же для сети вкуса: она считает своими признаками
    meanings: Arc<Meanings>,
    keys: HashMap<Key, usize>,
    ids: HashMap<Uuid, usize>,
    /// Во скольких тайтлах есть грань и слово
    facets: HashMap<String, u32>,
    words: HashMap<u32, u32>,
}
impl World {
    pub fn at(&self, key: &Key) -> Option<usize> {
        self.keys.get(key).copied()
    }
    pub fn by_id(&self, id: Uuid) -> Option<usize> {
        self.ids.get(&id).copied()
    }
    pub fn find(&self, h: &Hit) -> Option<usize> {
        h.ids.get(LIBRARY).and_then(|id| self.by_id(id.parse().ok()?)).or_else(|| self.at(&Key::of(h)))
    }
    /// Редкое значит больше частого.
    fn rare(&self, df: u32) -> f32 {
        (1.0 + self.entries.len() as f32 / df.max(1) as f32).ln()
    }
    /// Насколько два тайтла похожи: и по признакам, и по смыслу описаний.
    fn alike(&self, a: usize, b: usize) -> f32 {
        0.6 * self.model.closeness(self.entries[a].id, self.entries[b].id) + 0.4 * self.space.pair(a, b).max(0.0)
    }
}

/// Столько людей помним сразу
const PEOPLE: usize = 64;
/// Чаще мир не пересобирается: разбор медиатеки меняет его на каждом тайтле
const MIN_AGE: Duration = Duration::from_secs(10);

#[derive(Default)]
pub struct Cache {
    world: Mutex<Option<(Instant, Arc<World>)>>,
    /// Новые кандидаты или векторы
    changes: AtomicU64,
    building: AtomicBool,
    one: tokio::sync::Mutex<()>,
    people: Mutex<HashMap<Uuid, Known>>,
}
struct Known {
    used: Instant,
    key: u64,
    person: Arc<Person>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Cache {
    pub fn reset(&self) {
        self.changes.fetch_add(1, Ordering::Relaxed);
    }
}

fn version(st: &AppState) -> u64 {
    st.recommend.changes.load(Ordering::Relaxed) + st.taste.changes()
}

/// Мир. Устаревший отдаётся сразу, свежий собирается в фоне.
pub async fn world(st: &AppState) -> anyhow::Result<Arc<World>> {
    let c = &st.recommend;
    let kept = lock(&c.world).clone();
    if let Some((at, w)) = kept {
        if w.version != version(st) && at.elapsed() > MIN_AGE && !c.building.swap(true, Ordering::AcqRel) {
            let st = st.clone();
            tokio::spawn(async move {
                match build(&st.db, version(&st)).await {
                    Ok(w) => *lock(&st.recommend.world) = Some((Instant::now(), Arc::new(w))),
                    Err(e) => tracing::error!(error = format!("{e:#}"), "cannot rebuild recommendations"),
                }
                st.recommend.building.store(false, Ordering::Release);
            });
        }
        return Ok(w);
    }
    let _one = c.one.lock().await;
    if let Some((_, w)) = lock(&c.world).clone() {
        return Ok(w);
    }
    let w = Arc::new(build(&st.db, version(st)).await?);
    *lock(&c.world) = Some((Instant::now(), w.clone()));
    Ok(w)
}

#[derive(sqlx::FromRow)]
struct OwnRow {
    id: Uuid,
    title: String,
    original_title: Option<String>,
    overview: Option<String>,
    poster_id: Option<Uuid>,
    backdrop_id: Option<Uuid>,
    tmdb_id: Option<i64>,
    anilist_id: Option<i64>,
    tvmaze_id: Option<i64>,
    age: Option<i32>,
    franchise: Option<String>,
    here: bool,
}
#[derive(sqlx::FromRow)]
struct FarRow {
    id: Uuid,
    source: String,
    external_id: i64,
    kind: String,
    anime: bool,
    title: String,
    original_title: Option<String>,
    year: Option<i32>,
    overview: Option<String>,
    runtime_ms: Option<i64>,
    rating: Option<f32>,
    votes: Option<i32>,
    popularity: Option<f32>,
    age: Option<i32>,
    genres: Vec<String>,
    keywords: Vec<String>,
    studios: Vec<String>,
    countries: Vec<String>,
    franchise: Option<String>,
    people: Json<Vec<Credit>>,
    poster: Option<String>,
    backdrop: Option<String>,
}
#[derive(Deserialize)]
struct Credit {
    name: String,
    #[serde(default)]
    job: String,
}

async fn build(db: &PgPool, version: u64) -> anyhow::Result<World> {
    let started = Instant::now();
    let items = taste::load(db, false).await?;
    let own: HashMap<Uuid, OwnRow> = sqlx::query_as::<_, OwnRow>(sqlx::AssertSqlSafe(format!(
        "SELECT t.id, t.title, t.original_title, t.overview, t.poster_id, t.backdrop_id, t.tmdb_id, t.anilist_id, t.tvmaze_id, t.age, f.key AS franchise, {VISIBLE} AS here
         FROM titles t LEFT JOIN franchises f ON f.id = t.franchise_id"
    )))
    .fetch_all(db)
    .await?
    .into_iter()
    .map(|r| (r.id, r))
    .collect();
    // TMDB раньше AniList: из двух записей об одном аниме остаётся та, что на языке сервера
    let far: Vec<FarRow> = sqlx::query_as("SELECT * FROM universe WHERE poster IS NOT NULL ORDER BY source DESC, id").fetch_all(db).await?;
    let vectors: Vec<(Uuid, Vec<f32>)> =
        sqlx::query_as("SELECT coalesce(title_id, universe_id), vector::real[] FROM meanings").fetch_all(db).await?;
    let w = tokio::task::spawn_blocking(move || assemble(version, items, own, far, vectors.into_iter().collect())).await?;
    tracing::debug!(
        titles = w.entries.len(),
        measured = w.space.known(),
        took_ms = started.elapsed().as_millis() as u64,
        "recommendations rebuilt"
    );
    Ok(w)
}

/// Как называется тайтл → год и место: по этому узнаётся тот же тайтл у другого поставщика.
type Names = HashMap<(String, String), Vec<(Option<i32>, usize)>>;

#[derive(Default)]
struct Pile {
    entries: Vec<Entry>,
    items: Vec<Item>,
    keys: HashMap<Key, usize>,
    names: Names,
    /// У кого есть номер TMDB
    numbered: HashSet<usize>,
}
impl Pile {
    fn add(&mut self, e: Entry, item: Item) {
        for n in [Some(&e.hit.title), e.hit.original_title.as_ref()].into_iter().flatten() {
            self.names.entry((e.hit.kind.clone(), normalize(n))).or_default().push((e.hit.year, self.entries.len()));
        }
        self.entries.push(e);
        self.items.push(item);
    }
    fn twin(&self, r: &FarRow) -> Option<usize> {
        [Some(&r.title), r.original_title.as_ref()].into_iter().flatten().find_map(|n| {
            let same = self.names.get(&(r.kind.clone(), normalize(n)))?;
            same.iter().find(|(y, _)| y.zip(r.year).is_some_and(|(a, b)| (a - b).abs() <= 1)).map(|s| s.1)
        })
    }
}

fn assemble(version: u64, mine: Vec<Item>, mut own: HashMap<Uuid, OwnRow>, far: Vec<FarRow>, vectors: HashMap<Uuid, Vec<f32>>) -> World {
    let mut all = Pile::default();
    for i in mine {
        let Some(r) = own.remove(&i.id) else { continue };
        let at = all.entries.len();
        let kind = if i.kind == MediaKind::Movie { "movie" } else { "series" };
        let numbers = [r.tmdb_id, r.anilist_id, r.tvmaze_id];
        for (source, n) in ["tmdb", "anilist", "tvmaze"].into_iter().zip(numbers) {
            all.keys.extend(n.map(|n| (Key::new(source, kind, n), at)));
        }
        all.keys.insert(Key::new(LIBRARY, kind, r.id), at);
        all.numbered.extend(r.tmdb_id.map(|_| at));
        let key = Key::own(kind, numbers, r.id);
        let hit = Hit {
            id: key.id.parse().unwrap_or(0),
            provider: key.source,
            kind: kind.into(),
            title: r.title,
            original_title: r.original_title,
            year: i.year,
            overview: r.overview,
            poster_url: image(r.poster_id),
            backdrop_url: image(r.backdrop_id),
            rating: i.rating,
            genres: i.genres.clone(),
            anime: i.anime,
            votes: i.votes.into(),
            ids: [(LIBRARY.to_string(), r.id.to_string())].into(),
            ..Hit::default()
        };
        all.add(Entry { own: true, here: r.here, ..entry(hit, &i, r.franchise, r.age) }, i);
    }
    for r in far {
        let key = Key::new(&r.source, &r.kind, r.external_id);
        if all.keys.contains_key(&key) || !readable(&r.title) {
            continue;
        }
        // Два номера TMDB — два разных тайтла, даже если зовут их одинаково
        if let Some(at) = all.twin(&r).filter(|at| r.source != "tmdb" || !all.numbered.contains(at)) {
            all.keys.insert(key, at);
            continue;
        }
        let at = all.entries.len();
        all.numbered.extend((r.source == "tmdb").then_some(at));
        all.keys.insert(key, at);
        let item = Item {
            id: r.id,
            kind: if r.kind == "movie" { MediaKind::Movie } else { MediaKind::Series },
            anime: r.anime,
            year: r.year,
            genres: r.genres.clone(),
            keywords: r.keywords,
            people: r.people.0.into_iter().map(|c| (c.name, taste::role(&c.job))).collect(),
            studios: r.studios,
            countries: r.countries,
            runtime_ms: r.runtime_ms,
            rating: r.rating,
            votes: r.votes.unwrap_or(0).max(0) as u32,
            added_at_unix: 0,
        };
        let hit = Hit {
            provider: r.source,
            id: r.external_id,
            kind: r.kind,
            title: r.title,
            original_title: r.original_title,
            year: r.year,
            overview: r.overview,
            poster_url: r.poster,
            backdrop_url: r.backdrop,
            rating: r.rating,
            genres: r.genres,
            anime: r.anime,
            votes: item.votes.into(),
            popularity: r.popularity.unwrap_or(0.0).into(),
            ..Hit::default()
        };
        all.add(entry(hit, &item, r.franchise, r.age), item);
    }
    let rows: Vec<Option<Vec<f32>>> = all.entries.iter().map(|e| vectors.get(&e.id).cloned()).collect();
    let (mut facets, mut words) = (HashMap::<String, u32>::new(), HashMap::<u32, u32>::new());
    for e in &all.entries {
        let own: HashSet<String> = e.facets().into_iter().map(|(f, n)| f.key(n)).collect();
        own.into_iter().for_each(|k| *facets.entry(k).or_default() += 1);
        e.words.iter().for_each(|w| *words.entry(*w).or_default() += 1);
    }
    World {
        version,
        model: Arc::new(Model::build(all.items)),
        meanings: Arc::new(Meanings::new(vectors)),
        space: Space::new(&rows),
        ids: all.entries.iter().enumerate().map(|(i, e)| (e.id, i)).collect(),
        entries: all.entries,
        keys: all.keys,
        facets,
        words,
    }
}

fn entry(hit: Hit, item: &Item, franchise: Option<String>, age: Option<i32>) -> Entry {
    let translated = item.keywords.iter().filter_map(|k| themes::theme(k, Lang::RU));
    let tags = item.keywords.iter().cloned().chain(translated).chain(item.genres.iter().cloned());
    let text = [Some(hit.title.clone()), hit.original_title.clone(), hit.overview.clone()];
    let mut words: Vec<u32> = text.into_iter().flatten().chain(tags).flat_map(|t| stems(&t)).map(|s| s.1).collect();
    words.sort_unstable();
    words.dedup();
    Entry {
        id: item.id,
        own: false,
        here: false,
        age,
        runtime_ms: item.runtime_ms,
        base: base(&hit.title),
        franchise,
        words,
        moods: themes::moods(&item.genres, &item.keywords),
        keywords: item.keywords.clone(),
        studios: item.studios.clone(),
        countries: item.countries.clone(),
        people: item.people.clone(),
        hit,
    }
}

/// Общее начало у частей одной серии: «Матрица: Перезагрузка» и «Матрица 3» — «матрица».
fn base(title: &str) -> String {
    let head = title.split([':', '—', '–']).next().unwrap_or(title);
    let name = normalize(head);
    let bare = name.trim_end_matches(|c: char| c.is_ascii_digit()).trim_end();
    if bare.chars().count() >= 3 { bare.into() } else { normalize(title) }
}

/// Слова и их основы. Окончания отрезаются грубо: «на Марсе» должно найти «Марс», а «картошку» — «картошка».
fn stems(text: &str) -> Vec<(String, u32)> {
    const EMPTY: &str = " без был была были быть вам вас все для его если есть еще или как когда который которая кто между над ней них она они оно под при про свой себя так там тем того только тот фильм кино сериал что это этот який яка яке які щоб від його вона вони the and for with who his her that this from into film movie about where when has was are ";
    normalize(text)
        .split(' ')
        .filter(|w| w.chars().count() >= 3 && !EMPTY.contains(&format!(" {w} ")))
        .map(|w| {
            let keep = match w.chars().count() {
                n @ ..=4 => n,
                5 | 6 => 4,
                _ => 5,
            };
            let mut h = DefaultHasher::new();
            w.chars().take(keep).for_each(|c| c.hash(&mut h));
            (w.to_string(), h.finish() as u32)
        })
        .collect()
}

/// Ответы человека и его выключенные грани.
#[derive(Default)]
struct Said {
    answers: Vec<(Key, String, DateTime<Utc>)>,
    muted: Vec<String>,
}
async fn said(db: &PgPool, user: Uuid) -> sqlx::Result<Said> {
    let rows: Vec<(String, String, String, String, DateTime<Utc>)> =
        sqlx::query_as("SELECT source, kind, external_id, value, at FROM feedback WHERE user_id = $1 ORDER BY source, kind, external_id")
            .bind(user)
            .fetch_all(db)
            .await?;
    let muted = sqlx::query_scalar("SELECT muted FROM taste_state WHERE user_id = $1").bind(user).fetch_optional(db).await?;
    let answers = rows.into_iter().map(|(source, kind, id, value, at)| (Key { source, kind, id }, value, at)).collect();
    Ok(Said { answers, muted: muted.unwrap_or_default() })
}

/// Мир и человек в нём. Действия читаются каждый раз, а считается всё заново, только если они изменились.
pub async fn person(st: &AppState, u: &User) -> anyhow::Result<(Arc<World>, Arc<Person>)> {
    let w = world(st).await?;
    let ((mut signals, seen), said) = tokio::try_join!(taste::signals(&st.db, u.id), said(&st.db, u.id))?;
    // База порядка не обещает, а от него зависит, узнаем ли мы человека
    signals.sort_unstable_by_key(|s| (s.item, s.at_unix));
    let net = network::current(st).await;
    let now = Utc::now().timestamp();
    let key = {
        let mut h = DefaultHasher::new();
        // Со временем старое весит меньше, а сеть вкуса смотрит и на час
        (w.version, now / (3 * 3600), u.age_limit(), u.shelves(), net.as_ref().map(|n| Arc::as_ptr(n) as usize)).hash(&mut h);
        signals.iter().for_each(|s| (s.item, format!("{:?}", s.kind), s.at_unix).hash(&mut h));
        said.answers.iter().for_each(|a| (&a.0, &a.1, a.2).hash(&mut h));
        said.muted.hash(&mut h);
        h.finish()
    };
    if let Some(e) = lock(&st.recommend.people).get_mut(&u.id).filter(|e| e.key == key) {
        e.used = Instant::now();
        return Ok((w, e.person.clone()));
    }
    let open: HashSet<Uuid> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT t.id FROM titles t WHERE {}", u.sees())))
        .fetch_all(&st.db)
        .await?
        .into_iter()
        .collect();
    let net = match net {
        Some(n) => Some((n, network::past(&st.db, u.id).await?)),
        None => None,
    };
    let facts = person::Facts { signals, seen, said, open, age: u.age_limit(), now, net };
    let world = w.clone();
    let person = Arc::new(tokio::task::spawn_blocking(move || Person::new(&world, facts)).await?);
    let mut people = lock(&st.recommend.people);
    if people.len() >= PEOPLE && !people.contains_key(&u.id) {
        let oldest = people.iter().min_by_key(|e| e.1.used).map(|e| *e.0);
        oldest.and_then(|id| people.remove(&id));
    }
    people.insert(u.id, Known { used: Instant::now(), key, person: person.clone() });
    Ok((w, person))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_of_a_series_share_a_base() {
        assert_eq!(base("Матрица: Перезагрузка"), base("Матрица 3"));
        assert_eq!(base("Матрица"), "матрица");
        assert_ne!(base("1917"), "", "название из одних цифр остаётся собой");
        assert_ne!(base("Дом у моря"), base("Дом у дороги"));
    }

    #[test]
    fn stems_forgive_endings() {
        let of = |t: &str| stems(t).into_iter().map(|s| s.1).collect::<Vec<_>>();
        assert_eq!(of("картошку"), of("картошка"));
        assert_eq!(of("на Марсе"), of("Марс"));
        assert_eq!(of("фильм про планету"), of("планета"));
        assert_ne!(of("повар"), of("повесть"));
    }

    #[test]
    fn own_title_has_one_name() {
        let id = Uuid::nil();
        assert_eq!(Key::own("movie", [Some(7), Some(8), None], id), Key::new("tmdb", "movie", 7));
        assert_eq!(Key::own("series", [None, None, None], id), Key::new("library", "series", id));
    }
}
