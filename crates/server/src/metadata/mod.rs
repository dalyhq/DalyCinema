//! Провайдеры метаданных: TMDB (по ключу), AniList и TVmaze (без ключа) и плагины информации.

pub mod anilist;
pub mod feed;
mod gate;
pub mod jikan;
pub mod store;
pub mod tmdb;
pub mod tvmaze;
pub mod way;

use std::{
    collections::{BTreeMap, HashSet},
    sync::LazyLock,
};

use chrono::NaiveDate;
use dalycinema_naming::normalize;
use futures_util::{StreamExt, stream};
use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::{
    AppState,
    library::{cyrillic, matching::Season},
    plugins::info::{self, Score},
};
use way::Way;

#[derive(Clone, Debug, Default)]
pub struct TitleMeta {
    pub title: Option<String>,
    pub original_title: Option<String>,
    pub native_title: Option<String>,
    pub sort_title: Option<String>,
    /// Другие названия: по ним узнаются файлы
    pub aliases: Vec<String>,
    pub overview: Option<String>,
    pub tagline: Option<String>,
    pub year: Option<i32>,
    pub end_year: Option<i32>,
    /// День выхода фильма
    pub release_date: Option<NaiveDate>,
    pub premiere: Option<Premiere>,
    pub rating: Option<f32>,
    pub votes: Option<i32>,
    /// Оценка критиков, 0…100
    pub critic: Option<f32>,
    pub age_rating: Option<String>,
    pub status: Option<String>,
    pub original_lang: Option<String>,
    pub runtime_ms: Option<i64>,
    pub genres: Vec<String>,
    pub keywords: Vec<String>,
    pub countries: Vec<String>,
    pub studios: Vec<String>,
    pub people: Vec<PersonMeta>,
    pub seasons: Vec<SeasonMeta>,
    pub episodes: Vec<EpisodeMeta>,
    /// (ключ, название) — общий у всех частей
    pub franchise: Option<(String, String)>,
    pub poster: Option<String>,
    pub backdrop: Option<String>,
    pub logo: Option<String>,
    pub trailers: Vec<Trailer>,
    pub anime: Option<bool>,
    pub tmdb: Option<i64>,
    pub imdb: Option<String>,
    pub anilist: Option<i64>,
    pub tvmaze: Option<i64>,
    /// Номера у плагинов: `plugin:<ключ>` → номер
    pub ext: BTreeMap<String, String>,
    /// Поле → кто его заполнил
    pub sources: BTreeMap<String, String>,
    /// Оценки с разных мест
    pub scores: Vec<Score>,
}
impl TitleMeta {
    /// Какие номера у серий каждого сезона. Сквозной ли счёт, видно по второму сезону — его серии должны быть получены.
    pub fn numbering(&self) -> Vec<Season> {
        let running = self.episodes.iter().filter(|e| e.season == 2).map(|e| e.number).min().is_some_and(|n| n > 1);
        let mut list: Vec<(i32, i32)> = self.seasons.iter().map(|s| (s.number, s.episode_count)).collect();
        list.sort_unstable();
        let mut before = 0;
        list.into_iter()
            .map(|(season, count)| {
                let shift = if running { before } else { 0 };
                before += if season > 0 { count } else { 0 };
                (season, shift + 1, shift + count)
            })
            .collect()
    }
}
/// Когда фильм вышел в кино и когда — цифрой, на диске или по телевизору; самые ранние дни среди всех стран.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Premiere {
    pub cinema: NaiveDate,
    pub home: Option<NaiveDate>,
}
/// Ролик на YouTube.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Trailer {
    pub name: String,
    pub id: String,
    pub lang: Option<String>,
}
/// Картинка на выбор.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Offer {
    pub url: String,
    /// 0 — неизвестно
    pub width: i64,
    pub height: i64,
    pub lang: Option<String>,
    pub rating: Option<f64>,
    pub source: String,
}
#[derive(Clone, Debug)]
pub struct PersonMeta {
    pub key: String,
    pub name: String,
    pub job: String,
    pub role: Option<String>,
    pub photo: Option<String>,
}
#[derive(Clone, Debug, Default)]
pub struct SeasonMeta {
    pub number: i32,
    pub name: Option<String>,
    pub overview: Option<String>,
    pub year: Option<i32>,
    pub poster: Option<String>,
    pub episode_count: i32,
}
#[derive(Clone, Debug, Default)]
pub struct EpisodeMeta {
    pub season: i32,
    pub number: i32,
    pub title: Option<String>,
    pub overview: Option<String>,
    pub air_date: Option<NaiveDate>,
    pub runtime_ms: Option<i64>,
    pub still: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Hit {
    pub provider: String,
    pub id: i64,
    pub kind: String,
    pub title: String,
    #[serde(default)]
    pub original_title: Option<String>,
    #[serde(default)]
    pub year: Option<i32>,
    #[serde(default)]
    pub overview: Option<String>,
    #[serde(default)]
    pub poster_url: Option<String>,
    #[serde(default)]
    pub backdrop_url: Option<String>,
    /// 0…10
    #[serde(default)]
    pub rating: Option<f32>,
    #[serde(default)]
    pub genres: Vec<String>,
    #[serde(default)]
    pub anime: bool,
    /// Все известные написания: по ним узнаётся тот же тайтл у другого провайдера
    #[serde(skip)]
    pub names: Vec<String>,
    /// Номера в чужих базах, если поставщик их знает
    #[serde(skip)]
    pub ids: BTreeMap<String, String>,
    /// Продолжение: у AniList каждый сезон — отдельная запись
    #[serde(skip)]
    pub sequel: bool,
    /// Список отобран провайдером по возрасту: метка есть и подходит
    #[serde(skip)]
    pub certified: bool,
    #[serde(skip)]
    pub votes: i64,
    /// Последний сезон вышел полностью, а всего их столько. Известно только из карточки одного сериала
    #[serde(skip)]
    pub whole: Option<i32>,
    /// Насколько интересен сейчас. У разных провайдеров не сравнивается
    #[serde(skip)]
    pub popularity: f64,
    #[serde(skip)]
    pub date: Option<NaiveDate>,
}
impl Hit {
    pub fn all_names(&self) -> impl Iterator<Item = &str> {
        std::iter::once(&self.title).chain(&self.original_title).chain(&self.names).map(String::as_str)
    }
}

pub struct Ask<'a> {
    pub q: &'a str,
    pub kind: &'a str,
    pub year: Option<i32>,
    pub anime: bool,
}

/// Все поставщики медиатеки, которые знают такой вид, в её порядке. Отказ одного не мешает остальным.
pub async fn search(st: &AppState, way: &Way, ask: &Ask<'_>) -> Vec<Hit> {
    let one = |name: &str| {
        let name = name.to_string();
        async move {
            let found = match name.as_str() {
                "tmdb" => match way.tmdb(st) {
                    Some(t) => t.search(ask).await,
                    None => Ok(vec![]),
                },
                "anilist" if ask.anime => anilist::search(st, ask).await,
                "tvmaze" if ask.kind == "series" && !ask.anime => tvmaze::search(st, ask).await,
                p if p.starts_with(info::PREFIX) => info::search(st, way, p, ask).await,
                _ => Ok(vec![]),
            };
            found.unwrap_or_else(|e| {
                tracing::warn!(provider = name, error = format!("{e:#}"), "metadata search failed");
                vec![]
            })
        }
    };
    futures_util::future::join_all(way.providers.iter().map(|p| one(p))).await.concat()
}

/// `absolute` — самый дальний сквозной номер среди файлов: по нему видно, сколько сезонов нужно узнать.
pub async fn fetch(
    st: &AppState,
    way: &Way,
    provider: &str,
    id: i64,
    kind: &str,
    seasons: &[i32],
    absolute: i32,
) -> anyhow::Result<TitleMeta> {
    let mut m = match provider {
        "tmdb" => way.tmdb(st).ok_or_else(|| anyhow::anyhow!("нет ключа TMDB"))?.fetch(id, kind, seasons).await?,
        "anilist" => anilist::fetch(st, id, seasons, absolute).await?,
        "tvmaze" => tvmaze::fetch(st, id).await?,
        other if other.starts_with(info::PREFIX) => return info::fetch(st, way, other, id).await,
        other => anyhow::bail!("unknown provider {other}"),
    };
    info::mark_built_in(&mut m, provider, id, kind);
    pictures(st, way, provider, kind, &mut m).await;
    Ok(m)
}

/// Тайтл TMDB по номеру IMDb: в `.nfo` часто есть только он.
pub async fn by_imdb(st: &AppState, way: &Way, imdb: Option<&str>, kind: &str) -> Option<i64> {
    let tmdb = way.tmdb(st).filter(|_| way.asks("tmdb"))?;
    tmdb.by_imdb(imdb?, kind).await.inspect_err(|e| tracing::warn!(error = format!("{e:#}"), "cannot find by IMDb id")).ok()?
}

/// Картинки одного вида у одного поставщика.
async fn offers(st: &AppState, way: &Way, provider: &str, ids: &TitleMeta, title: &str, kind: &str) -> anyhow::Result<Vec<Offer>> {
    Ok(match provider {
        "tmdb" => match (way.tmdb(st), ids.tmdb) {
            (Some(t), Some(id)) => t.offers(id, title, kind).await?,
            _ => vec![],
        },
        "anilist" => match ids.anilist {
            Some(id) if kind != "logo" => anilist::offers(st, id, kind).await?,
            _ => vec![],
        },
        "tvmaze" => match ids.tvmaze {
            Some(id) if kind != "logo" => tvmaze::offers(st, id, kind).await?,
            _ => vec![],
        },
        p if p.starts_with(info::PREFIX) => info::offers(st, way, p, &ids.ext, kind).await,
        _ => vec![],
    })
}
/// Всё, что есть на выбор у поставщиков картинок. `title` — вид тайтла, `kind` — картинки.
pub async fn all_offers(st: &AppState, way: &Way, ids: &TitleMeta, title: &str, kind: &str) -> Vec<Offer> {
    let one = async |p: &String| {
        offers(st, way, p, ids, title, kind).await.unwrap_or_else(|e| {
            tracing::warn!(provider = p, error = format!("{e:#}"), "cannot list images");
            vec![]
        })
    };
    let mut all: Vec<Offer> = futures_util::future::join_all(way.pictures.iter().map(one)).await.concat();
    let langs = way.picture_langs(kind);
    // Сортировка устойчивая: внутри языка остаётся порядок поставщика
    all.sort_by_key(|o| langs.iter().position(|l| *l == o.lang.as_deref()).unwrap_or(langs.len()));
    all
}
pub const KINDS: [&str; 3] = ["poster", "backdrop", "logo"];
/// Картинки берутся у первого по списку, у кого они есть. Что прислал сам описавший, второй раз не спрашиваем.
async fn pictures(st: &AppState, way: &Way, from: &str, title: &str, m: &mut TitleMeta) {
    let own = [m.poster.take(), m.backdrop.take(), m.logo.take()];
    let mut best: [Option<String>; 3] = Default::default();
    // Плагины приносят свои картинки сами, и порядок учтёт `info::merge`
    for p in way.pictures.iter().filter(|p| !p.starts_with(info::PREFIX)) {
        for (i, kind) in KINDS.into_iter().enumerate().filter(|(i, _)| best[*i].is_none()).collect::<Vec<_>>() {
            best[i] = if p == from {
                own[i].clone()
            } else {
                let found = offers(st, way, p, m, title, kind).await.unwrap_or_default();
                let langs = way.picture_langs(kind);
                langs.iter().find_map(|l| found.iter().find(|o| o.lang.as_deref() == *l)).or(found.first()).map(|o| o.url.clone())
            };
            if best[i].is_some() {
                m.sources.insert(format!("images.{kind}"), p.clone());
            }
        }
    }
    let [poster, backdrop, logo] = best;
    let [a, b, c] = own;
    (m.poster, m.backdrop, m.logo) = (poster.or(a), backdrop.or(b), logo.or(c));
}

/// Буквально одно и то же название: пробелы и знаки у провайдеров расходятся, слова — нет.
pub fn same_name(a: &str, b: &str) -> bool {
    let key = |s: &str| normalize(s).replace(' ', "");
    let a = key(a);
    !a.is_empty() && a == key(b)
}
pub fn near_year(a: Option<i32>, b: Option<i32>) -> bool {
    a.zip(b).is_none_or(|(a, b)| (a - b).abs() <= 1)
}
/// Запись, которую прочтёт человек и найдёт трекер, — не иероглифы.
pub fn readable(s: &str) -> bool {
    cyrillic(s) || s.chars().any(|c| c.is_ascii_alphabetic())
}

/// К описанию TMDB добавляется то, что знает только AniList: свой номер и запись латиницей, которой называют раздачи.
fn join(m: &mut TitleMeta, anilist: i64, romaji: Option<String>, names: Vec<String>) {
    m.anilist = Some(anilist);
    if romaji.is_some() && !m.original_title.as_deref().is_some_and(readable) {
        m.native_title = m.original_title.take().or(m.native_title.take());
        m.original_title = romaji;
    }
    m.aliases.splice(0..0, names);
}

/// То же аниме в TMDB: там есть русские описания. По ромадзи его не узнать, зато японская запись совпадает.
/// `None` — нет уверенности, ключа или перевода.
///
/// Кто поставил AniList выше TMDB, тот хочет описания AniList: ему двойник не нужен.
pub async fn twin(st: &AppState, way: &Way, m: &TitleMeta, kind: &str, seasons: &[i32]) -> Option<TitleMeta> {
    if !way.asks("tmdb") || way.before("anilist", "tmdb") {
        return None;
    }
    let tmdb = way.tmdb(st)?;
    let names: Vec<&str> = m.title.iter().chain(&m.original_title).chain(&m.native_title).chain(&m.aliases).map(String::as_str).collect();
    for q in m.title.iter().chain(&m.native_title) {
        let hits = tmdb.search(&Ask { q, kind, year: m.year, anime: true }).await.ok()?;
        let same = |h: &Hit| h.anime && near_year(h.year, m.year) && h.all_names().any(|a| names.iter().any(|b| same_name(a, b)));
        let Some(hit) = hits.into_iter().find(same) else { continue };
        let mut found = fetch(st, way, "tmdb", hit.id, kind, seasons, 0).await.ok()?;
        found.overview.as_ref()?;
        join(&mut found, m.anilist?, m.original_title.clone(), names.into_iter().map(str::to_string).collect());
        return Some(found);
    }
    None
}

/// Подборка AniList с русскими описаниями TMDB: сезоны складываются в один сериал, а чего там нет, остаётся как есть.
pub async fn in_tmdb(tmdb: &tmdb::Tmdb<'_>, hits: Vec<Hit>) -> Vec<Hit> {
    let mut seen = HashSet::new();
    translated(tmdb, hits).await.into_iter().filter(|h| seen.insert((h.provider.clone(), h.kind.clone(), h.id))).collect()
}
/// То же один к одному: каждой записи — её перевод или она сама.
pub async fn translated(tmdb: &tmdb::Tmdb<'_>, hits: Vec<Hit>) -> Vec<Hit> {
    let find = |h: Hit| async move {
        let Some(name) = h.names.first().or(h.original_title.as_ref()).map(|n| first_season(n)) else { return h };
        let found = tmdb.search(&Ask { q: &name, kind: &h.kind, year: None, anime: true }).await.unwrap_or_default();
        // Оригинал в TMDB бывает и латиницей: «Cyberpunk: Edgerunners»
        let names: Vec<String> = h.all_names().map(first_season).collect();
        found.into_iter().find(|f| f.anime && f.all_names().any(|a| names.iter().any(|b| akin(a, b)))).unwrap_or(h)
    };
    // `buffered` не заводит лишних запросов и сохраняет порядок подборки
    stream::iter(hits.into_iter().map(find)).buffered(10).collect().await
}
/// «葬送のフリーレン 第2期» → «葬送のフリーレン»: у AniList каждый сезон отдельно, у TMDB сериал один.
fn first_season(name: &str) -> String {
    static SEASON: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\s*(第\s*[\d一二三四五六七八九]+\s*(期|クール|シーズン|シリーズ)|season\s*\d|\d+(st|nd|rd|th) season|シーズン\s*\d|(the )?final season|part\s*\d|\(\d{4}\)|[ⅡⅢⅣⅤ]).*$").expect("regex")
    });
    let base = SEASON.replace(name, "");
    // «…ランナーズ2», но не «86»
    let bare = base.strip_suffix(|c: char| c.is_numeric()).filter(|b| !b.ends_with(char::is_numeric));
    let base = bare.unwrap_or(&base).trim();
    if base.is_empty() { name.into() } else { base.into() }
}
/// Одно название — начало другого: у TMDB бывает длиннее на подзаголовок, у AniList — на название арки.
fn akin(a: &str, b: &str) -> bool {
    let key = |s: &str| normalize(s).replace(' ', "");
    let (a, b) = (key(a), key(b));
    let short = a.chars().count().min(b.chars().count());
    short > 0 && (a == b || short > 3 && (a.starts_with(&b) || b.starts_with(&a)))
}

/// Весь сериал одним сезоном — так TMDB складывает иные аниме. Раздачи и AniList делят его на сезоны,
/// и «S02E03» оказалась бы лишней. Возвращает описание с сезонами AniList; `None` — делить нечего.
pub async fn divide(st: &AppState, m: &TitleMeta, anilist: i64) -> anyhow::Result<Option<TitleMeta>> {
    if m.seasons.iter().filter(|s| s.number > 0).count() != 1 {
        return Ok(None);
    }
    Ok(split(m, &anilist::fetch(st, anilist, &[i32::MAX], 0).await?.seasons))
}
fn split(m: &TitleMeta, chain: &[SeasonMeta]) -> Option<TitleMeta> {
    static COUR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b(part|cour) ?([2-9]|ii+)\b|\b(2nd|3rd|4th) cour\b").expect("regex"));
    let total = m.seasons.iter().find(|s| s.number == 1)?.episode_count;
    // (первая серия, сезон). Вторая половина сезона у AniList — отдельная запись, но не новый сезон
    let mut parts: Vec<(i32, &SeasonMeta)> = Vec::new();
    let mut next = 1;
    for s in chain {
        if parts.is_empty() || !s.name.as_deref().is_some_and(|n| COUR.is_match(n)) {
            parts.push((next, s));
        }
        next += s.episode_count;
        if s.episode_count == 0 || next > total {
            break;
        }
    }
    let aired = |n: i32| m.episodes.iter().find(|e| (e.season, e.number) == (1, n))?.air_date;
    // Между сезонами проходят месяцы. Нет перерыва — счёт серий у провайдеров разный, и граница не здесь
    let real = |n: i32| aired(n).zip(aired(n - 1)).is_none_or(|(a, b)| (a - b).num_days() > 27);
    if parts.len() < 2 || !parts[1..].iter().all(|p| real(p.0)) {
        return None;
    }
    let mut out = m.clone();
    for e in out.episodes.iter_mut().filter(|e| e.season == 1) {
        let at = parts.iter().rposition(|p| p.0 <= e.number).unwrap_or(0);
        (e.season, e.number) = (at as i32 + 1, e.number - parts[at].0 + 1);
    }
    for (i, (from, s)) in parts.iter().enumerate() {
        let count = parts.get(i + 1).map_or(total + 1, |p| p.0) - from;
        if i == 0 {
            out.seasons.iter_mut().filter(|s| s.number == 1).for_each(|s| s.episode_count = count);
        } else {
            out.seasons.push(SeasonMeta {
                number: i as i32 + 1,
                // «Название Season 2» — номер, а не своё название
                name: s
                    .name
                    .clone()
                    .filter(|n| parts[0].1.name.as_deref().is_none_or(|first| normalize(&first_season(n)) != normalize(first))),
                year: s.year,
                poster: s.poster.clone(),
                episode_count: count,
                ..SeasonMeta::default()
            });
        }
    }
    Some(out)
}

/// Номер AniList и запись латиницей для аниме, найденного в TMDB.
pub async fn with_anilist(st: &AppState, m: &mut TitleMeta, kind: &str) {
    let Some(q) = m.original_title.clone().filter(|_| m.anime == Some(true) && m.anilist.is_none()) else { return };
    match anilist::search(st, &Ask { q: &q, kind, year: m.year, anime: true }).await {
        Ok(hits) => {
            if let Some(h) = hits.into_iter().find(|h| near_year(h.year, m.year) && h.all_names().any(|n| same_name(n, &q))) {
                join(m, h.id, h.original_title, h.names);
            }
        }
        Err(e) => tracing::warn!(error = format!("{e:#}"), "AniList did not answer"),
    }
}

/// `<br>` и `<i>` из описаний AniList и TVmaze.
pub fn strip_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut tag = false;
    for c in s.chars() {
        match c {
            '<' => tag = true,
            '>' if tag => tag = false,
            c if !tag => out.push(c),
            _ => {}
        }
    }
    out.replace("&quot;", "\"").replace("&#039;", "'").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&").trim().to_string()
}

#[cfg(test)]
mod tests {
    #[test]
    fn seasons_lead_to_one_series() {
        for name in ["斉藤の駅 第2期", "斉藤の駅 Season２", "斉藤の駅 2nd Season", "斉藤の駅Ⅱ", "斉藤の駅2", "斉藤の駅 (2011)", "斉藤の駅"]
        {
            assert_eq!(super::first_season(name), "斉藤の駅", "{name}");
        }
        assert_eq!(super::first_season("86"), "86");
        assert!(super::akin("斉藤の駅 夜明け編", "斉藤の駅") && !super::akin("夜の斉藤", "斉藤の駅") && !super::akin("駅", "駅前食堂"));
    }

    #[test]
    fn html_is_stripped() {
        assert_eq!(super::strip_html("<p>Tom &amp; <i>Jerry</i></p>"), "Tom & Jerry");
    }

    #[test]
    fn one_tmdb_season_is_split_like_anilist() {
        use super::{EpisodeMeta, SeasonMeta, TitleMeta, split};
        let season = |name: &str, episode_count| SeasonMeta { name: Some(name.into()), episode_count, ..Default::default() };
        let tmdb = |gap: i64| TitleMeta {
            seasons: vec![
                SeasonMeta { number: 0, episode_count: 3, ..Default::default() },
                SeasonMeta { number: 1, episode_count: 34, ..Default::default() },
            ],
            episodes: (1..=34)
                .map(|n| {
                    let days = i64::from(n) * 7 + if n > 24 { gap } else { 0 };
                    let air_date = chrono::NaiveDate::from_ymd_opt(2023, 1, 1).map(|d| d + chrono::TimeDelta::days(days));
                    EpisodeMeta { season: 1, number: n, air_date, ..Default::default() }
                })
                .collect(),
            ..Default::default()
        };
        let chain = [season("Saito Station", 12), season("Saito Station Part 2", 12), season("Saito Station Season 2", 0)];
        let m = split(&tmdb(300), &chain).unwrap();
        assert_eq!(m.numbering(), [(0, 1, 3), (1, 1, 24), (2, 1, 10)]);
        let named = [season("Saito Station", 24), season("Saito Station: Kurenai-hen", 0)];
        assert_eq!(split(&tmdb(300), &named).unwrap().seasons[2].name.as_deref(), Some("Saito Station: Kurenai-hen"));
        assert!(m.seasons[2].name.is_none(), "номер — не название");
        let mut running = m.clone();
        running.episodes[24].number = 25;
        running.episodes.truncate(25);
        assert_eq!(running.numbering(), [(0, 1, 3), (1, 1, 24), (2, 25, 34)]);
        assert_eq!((m.episodes[23].season, m.episodes[23].number), (1, 24));
        assert_eq!((m.episodes[24].season, m.episodes[24].number, m.episodes[33].number), (2, 1, 10));
        assert!(split(&tmdb(0), &chain).is_none(), "серии шли без перерыва");
        assert!(split(&tmdb(300), &chain[..2]).is_none(), "половины одного сезона");
        assert!(split(&tmdb(300), &[season("Saito Station", 40), season("Saito Station Season 2", 10)]).is_none());
    }

    #[test]
    fn anilist_gives_latin_name() {
        let ani = || (7, Some("Saitou no Eki".to_string()), vec!["Saito Station".to_string()]);
        let mut m = super::TitleMeta { original_title: Some("斉藤の駅".into()), aliases: vec!["Gare".into()], ..Default::default() };
        let (id, romaji, names) = ani();
        super::join(&mut m, id, romaji, names);
        assert_eq!((m.original_title.as_deref(), m.native_title.as_deref()), (Some("Saitou no Eki"), Some("斉藤の駅")));
        assert_eq!((m.anilist, m.aliases), (Some(7), vec!["Saito Station".to_string(), "Gare".into()]));
        assert!(super::same_name("Re:Сайто II", "Re Сайто 2") && !super::same_name("Сайто 2", "Сайто"));
    }
}
