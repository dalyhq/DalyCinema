//! Раздачи для тайтла: чем искать, какие находки — он, и какая лучше. Ни сети, ни базы.

use std::{
    cmp::Reverse,
    collections::{BTreeSet, HashSet},
    sync::Arc,
};

use dalycinema_naming::{DubType, Hint, StudioDict, latin_key, name_key, name_words, normalize, parse_with, release, similarity, tidy};

pub use super::heading::Span;
use super::{
    cyrillic,
    heading::{Heading, heading, re},
    inside::{Claims, Known},
    matching::{Season, place},
    spelling::{distance, translit},
};

/// Что ищем. Сезон и серия — номера из каталога.
#[derive(Clone, Debug, Default)]
pub struct Wanted {
    pub title: String,
    pub original_title: Option<String>,
    /// Другие названия; годятся и нормализованные `titles.search_names`
    pub aliases: Vec<String>,
    pub year: Option<i32>,
    /// Год окончания, если сериал завершён
    pub end_year: Option<i32>,
    pub movie: bool,
    pub anime: bool,
    pub season: Option<i32>,
    pub episode: Option<i32>,
    /// Все сезоны каталога. По ним сквозной номер аниме становится серией сезона
    pub seasons: Vec<Season>,
    /// Номера в базах: по ним ищут плагины
    pub tmdb: Option<i64>,
    pub imdb: Option<String>,
    pub anilist: Option<i64>,
    /// Студии озвучки, которые любит тот, кто ищет: первая — выбранная для этого тайтла
    pub studios: Vec<String>,
}

/// Своё название сезона: у аниме бывает «Yoake no Tsurugi: Kurenai-hen» вместо «2nd Season».
pub type SeasonName = (i32, String);

/// Находка источника. `extra` — то, что понадобится вызывающему потом: ссылка, дата.
#[derive(Clone, Debug)]
pub struct Found<T> {
    pub title: String,
    pub indexer: String,
    /// 0 — неизвестно
    pub size: i64,
    pub seeders: Option<i32>,
    pub leechers: Option<i32>,
    /// Что внутри, если уже заглядывали
    pub known: Option<Arc<Known>>,
    pub extra: T,
}

#[derive(Clone, Debug)]
pub struct Picked<T> {
    pub found: Found<T>,
    /// Пусто у фильма
    pub seasons: Vec<i32>,
    /// Серии внутри сезона; `None` — сезон целиком или неизвестно
    pub episodes: Span,
    pub height: Option<i32>,
    /// Высота не названа, но по виду записи это обычное, не HD, качество
    pub sd: bool,
    /// «BDRip», «WEB-DL»…
    pub rip: Option<&'static str>,
    pub hdr: Option<&'static str>,
    pub codec: Option<&'static str>,
    pub voice: Option<DubType>,
    /// Есть звук оригинала
    pub original: bool,
    pub langs: Vec<String>,
    /// Языки субтитров, если названы
    pub subs: Vec<String>,
    pub studios: Vec<String>,
    /// Чем больше, тем лучше: по ней сайт расставляет находки, пока источники ещё отвечают
    pub score: f32,
    pub recommended: bool,
}

/// Всё, что нашлось: годное по порядку и отброшенное с причиной.
#[derive(Debug)]
pub struct Review<T> {
    pub picked: Vec<Picked<T>>,
    pub rejected: Vec<(Found<T>, String)>,
}

// ─── Запросы ───

/// Имя для чужого поиска. Кавычки, двоеточия и скобки поиск сайтов принимает за свой язык или не находит вовсе.
fn words(name: &str) -> String {
    let q: String = tidy(name)
        .chars()
        .filter(|c| !matches!(c, '\'' | '’' | '`' | 'ʼ'))
        .map(|c| if c.is_alphanumeric() || c == '-' { c } else { ' ' })
        .collect();
    q.split_whitespace().map(|w| w.trim_matches('-')).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
}
/// Название до двоеточия, точки или тире. «Часть вторая» — не подзаголовок: без неё это другой фильм.
fn base(name: &str) -> Option<&str> {
    let at = re!(r":|\.\s|\s[-–—]\s").find(name).filter(|m| m.start() > 0)?;
    let (head, tail) = (&name[..at.start()], &name[at.end()..]);
    let only_part = name_words(&format!("x {tail}")).get(1..).is_some_and(|w| w.iter().all(|w| w.bytes().all(|b| b.is_ascii_digit())));
    (head.chars().count() > 2 && !only_part).then_some(head)
}
/// Название из стольких слов целиком никто не пишет, и сайты по нему ничего не находят.
const LONG: usize = 8;
/// Запросов в одной ступени
const EACH: usize = 5;
fn long(name: &str) -> bool {
    name_words(name).len() > LONG
}
/// Как длинное название зовут на деле: частью до двоеточия. Одного слова для этого мало.
fn lead(name: &str) -> &str {
    base(name).filter(|b| long(name) && name_words(b).len() > 1).unwrap_or(name)
}
fn latin(s: &str) -> bool {
    !cyrillic(s) && s.chars().any(|c| c.is_ascii_alphabetic())
}

/// Запросы ступенями, от точных к широким. Следующая нужна, только если на прежних нашлось мало ([`enough`]).
pub fn ladder(w: &Wanted, names: &[SeasonName]) -> Vec<Vec<String>> {
    let mut steps = steps(w, names);
    steps.retain(|s| !s.is_empty());
    steps
}
fn steps(w: &Wanted, names: &[SeasonName]) -> Vec<Vec<String>> {
    let known = |f: &[&String], a: &String| f.iter().any(|f| similarity(f, a) >= 0.7);
    let mut foreign: Vec<&String> = w.original_title.iter().chain([&w.title]).filter(|s| latin(s)).collect();
    let mut others: Vec<&String> = Vec::new();
    // Короткие вперёд: по ним находится и то, что нашлось бы по длинным
    let mut aliases: Vec<&String> = w.aliases.iter().filter(|a| a.chars().count() > 3 && (latin(a) || cyrillic(a))).collect();
    aliases.sort_by_key(|a| long(a));
    for a in aliases {
        let native = [&w.title];
        if known(&foreign, a) || known(&others, a) || known(&native, a) {
            continue;
        }
        // Аниме раздают и на ромадзи, и на английском. У остальных псевдонимы — это переводы на чужие языки
        if latin(a) && foreign.len() < 2 && (w.anime || foreign.is_empty()) { foreign.push(a) } else { others.push(a) }
    }
    if let Some(o) = w.original_title.as_ref().filter(|o| cyrillic(o)) {
        others.insert(0, o);
    }
    others.truncate(3);
    foreign.sort_by_key(|n| long(lead(n)));
    let full: Vec<&String> = [&w.title].into_iter().filter(|t| cyrillic(t)).chain(foreign.iter().copied()).collect();
    let native: Vec<&str> = [&w.title].into_iter().filter(|t| cyrillic(t)).map(|n| lead(n)).collect();
    let foreign: Vec<&str> = foreign.into_iter().map(|n| lead(n)).collect();
    let main: Vec<&str> = native.iter().chain(&foreign).copied().collect();

    // Другие написания: числа цифрами и без диакритики, долгое «о» коротко, без обломков вокруг апострофа
    let mut respelled: Vec<String> = main.iter().map(|n| name_words(n).join(" ")).collect();
    if let Some(romaji) = w.original_title.as_ref().filter(|o| w.anime && latin(o)) {
        respelled.push(re!(r"o[ou]").replace_all(&normalize(romaji), "o").into_owned());
    }
    respelled.extend(main.iter().filter(|n| n.contains(['\'', '’'])).map(|n| {
        let parts = n.replace(['\'', '’'], " ");
        parts.split_whitespace().filter(|w| w.chars().count() > 1).collect::<Vec<_>>().join(" ")
    }));
    let short: Vec<&str> = full.iter().filter_map(|n| base(n)).collect();
    let first_words: Vec<String> = main
        .iter()
        .filter(|n| n.split_whitespace().count() > 4)
        .map(|n| n.split_whitespace().take(3).collect::<Vec<_>>().join(" "))
        .collect();
    let russian_latin = if foreign.is_empty() { native.first().map(|n| translit(n)) } else { None };

    let mut steps: Vec<Vec<String>> = Vec::new();
    if w.movie {
        let year = |n: &str| w.year.map_or(n.to_string(), |y| format!("{n} {y}"));
        steps.push(main.iter().map(|n| year(n)).collect());
        // Год у источников расходится, а у части его нет вовсе
        steps.push(
            (main.iter().map(|n| n.to_string()))
                .chain(short.iter().filter(|_| w.year.is_some()).map(|n| year(n)))
                .chain(full.iter().map(|n| n.to_string()))
                .collect(),
        );
        steps.push(respelled.iter().cloned().chain(others.iter().map(|n| n.to_string())).chain(russian_latin).collect());
        steps.push(short.iter().map(|n| n.to_string()).chain(first_words).collect());
    } else {
        let numbered = |n: &str| match (w.season, w.episode) {
            (Some(s), Some(e)) if w.anime => vec![format!("{n} {:02}", absolute(w, s, e)), format!("{n} S{s:02}")],
            (Some(s), Some(e)) => vec![format!("{n} S{s:02}E{e:02}"), format!("{n} S{s:02}")],
            (Some(s), None) if !w.anime || s > 1 => vec![format!("{n} S{s:02}")],
            _ => vec![],
        };
        let own: Vec<String> = names.iter().filter(|n| Some(n.0) == w.season && !generic(&n.1)).map(|n| n.1.clone()).take(2).collect();
        let mut exact = foreign.first().map(|n| numbered(n)).unwrap_or_default();
        let wide = if w.anime && exact.len() > 1 { exact.split_off(1) } else { vec![] };
        let named = !exact.is_empty();
        // Русские названия сезонов пишут десятком способов, поэтому сначала ищется одно название
        let native = native.first().map(|n| n.to_string());
        steps.push(
            native.iter().cloned().chain(exact).chain(own).chain(foreign.first().filter(|_| !named).map(|n| n.to_string())).collect(),
        );
        steps.push(foreign.iter().map(|n| n.to_string()).collect());
        let season = native.iter().zip(w.season.filter(|s| *s > 0)).map(|(n, s)| format!("{n} сезон {s}"));
        steps.push(season.chain(wide).chain(respelled).chain(russian_latin).collect());
        steps.push(
            (others.iter().map(|n| n.to_string()))
                .chain(short.iter().map(|n| n.to_string()))
                .chain(first_words)
                .chain(full.iter().map(|n| n.to_string()))
                .collect(),
        );
    }
    let mut seen = HashSet::new();
    // Не влезло в свою ступень — спросим в следующей
    let mut rest: Vec<String> = Vec::new();
    steps.push(vec![]);
    steps
        .into_iter()
        .map(|step| {
            let mut list: Vec<String> = (std::mem::take(&mut rest).into_iter())
                .chain(step.iter().map(|q| words(q)).filter(|q| !q.is_empty() && seen.insert(q.to_lowercase())))
                .collect();
            rest = list.split_off(list.len().min(EACH));
            // «Ёж» в заголовках чаще «Еж», но часть сайтов буквы различает
            let plain =
                list.iter().map(|q| q.replace('ё', "е").replace('Ё', "Е")).filter(|q| seen.insert(q.to_lowercase())).collect::<Vec<_>>();
            list.into_iter().chain(plain).collect()
        })
        .collect()
}

/// Последняя ступень: озвучки так и не нашлось. На популярное сайты отдают только первую страницу, и раздача с нужным
/// голосом оказывается за ней — а с названием студии или словом о переводе она среди первых.
pub fn voiced_queries(w: &Wanted) -> Vec<String> {
    let names: Vec<&str> =
        [Some(&w.title), w.original_title.as_ref()].into_iter().flatten().filter(|n| cyrillic(n) || latin(n)).map(|n| lead(n)).collect();
    let Some(first) = names.first() else { return vec![] };
    let list: Vec<String> = if w.studios.is_empty() {
        names.iter().map(|n| format!("{n} {}", if cyrillic(n) { "дубляж" } else { "RUS" })).collect()
    } else {
        w.studios.iter().take(2).flat_map(|s| names.iter().map(move |n| format!("{n} {s}"))).chain([format!("{first} дубляж")]).collect()
    };
    let mut seen = HashSet::new();
    list.iter().map(|q| words(q)).filter(|q| seen.insert(q.to_lowercase())).take(EACH).collect()
}

/// До четырёх поисковых запросов, самые точные — первыми.
pub fn queries(w: &Wanted) -> Vec<String> {
    steps(w, &[]).into_iter().take(2).flatten().take(4).collect()
}

/// Дальше искать незачем: есть что посоветовать, из чего выбрать и кого слушать.
pub fn enough<T>(w: &Wanted, picked: &[Picked<T>]) -> bool {
    picked.iter().any(|p| p.recommended) && picked.iter().filter(|p| p.alive()).count() >= 5 && heard(w, picked)
}
/// Нашлась ли озвучка, а у того, кто любит определённые студии, — одна из них.
pub fn heard<T>(w: &Wanted, picked: &[Picked<T>]) -> bool {
    // Снятое по-русски и так на русском
    let native = cyrillic(w.original_title.as_ref().unwrap_or(&w.title));
    let mut live = picked.iter().filter(|p| p.alive());
    if w.studios.is_empty() { native || live.any(|p| p.langs.iter().any(|l| l == "ru")) } else { live.any(|p| p.loved(w).is_some()) }
}
impl<T> Picked<T> {
    /// Есть у кого скачать.
    pub fn alive(&self) -> bool {
        self.found.seeders != Some(0) && !self.found.known.as_ref().is_some_and(|k| k.silent())
    }
    /// Которая из любимых студий здесь звучит.
    fn loved(&self, w: &Wanted) -> Option<usize> {
        w.studios.iter().position(|s| self.studios.iter().any(|x| x.eq_ignore_ascii_case(s)))
    }
}

/// «Сезон 2», «Season 2»: о тайтле такое название ничего не говорит.
fn generic(name: &str) -> bool {
    heading(name).names.iter().all(|n| name_key(n).is_empty()) || re!(r"(?i)^\s*(сезон|season|спец\w*|specials?)\b[\s\d]*$").is_match(name)
}

fn count(s: &Season) -> i32 {
    s.2 - s.1 + 1
}
/// Сквозной номер серии. Спешлы в счёт не идут.
fn absolute(w: &Wanted, season: i32, episode: i32) -> i32 {
    let running = w.seasons.iter().any(|s| s.0 == season && s.1 > 1);
    if running { episode } else { w.seasons.iter().filter(|s| s.0 > 0 && s.0 < season).map(count).sum::<i32>() + episode }
}

// ─── Отбор ───

/// Насколько название из заголовка — то самое.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Fit {
    Same,
    /// Название сезона
    Season(i32),
    /// «Название 2», «Название 05»: номер и то, что это скорее серия
    Numbered(i32, bool),
    /// Почти: опечатка или другой подзаголовок. Верим, только если совпал год
    Near,
}

struct Names {
    same: HashSet<String>,
    latin: HashSet<String>,
    seasons: Vec<(String, i32)>,
    /// Слова по алфавиту: «Сайто, станция»
    shuffled: HashSet<String>,
    /// Название фильма без подзаголовка или без номера
    near: HashSet<String>,
    all: Vec<String>,
    movie: bool,
}
/// Без слов «фильм» и «movie»: в заголовках они то есть, то нет.
fn unmovie(name: &str) -> String {
    name_key(&re!(r"(?i)\b(the movie|movie|фильм|gekijou?ban)\b").replace_all(name, " "))
}
fn shuffled(name: &str) -> Option<String> {
    let mut words = name_words(name);
    words.sort_unstable();
    (words.len() > 1).then(|| words.join(" "))
}
impl Names {
    fn new(w: &Wanted, seasons: &[SeasonName]) -> Self {
        let main: Vec<&String> = std::iter::once(&w.title).chain(&w.original_title).collect();
        let mut same: HashSet<String> = main.iter().map(|m| name_key(m)).collect();
        let mut near = HashSet::new();
        let mut all: Vec<String> = main.iter().map(|m| m.to_string()).collect();
        for a in &w.aliases {
            let words = name_words(a);
            // «… 2» и «… 2nd season» среди псевдонимов — название сезона, а не тайтла
            let numbered =
                words.split_last().is_some_and(|(l, head)| l.parse::<i32>().is_ok() && same.contains(&name_key(&head.join(" "))));
            // Псевдоним из двух букв совпал бы с чем угодно
            if words.concat().chars().count() > 2 && (w.movie || !numbered && heading(a).seasons.is_empty()) {
                same.insert(name_key(a));
                all.push(a.clone());
            }
        }
        // Длинное название и в раздачах пишут до двоеточия
        for m in &main {
            let short = lead(m);
            if short != m.as_str() && name_words(short).len() > 2 && same.insert(name_key(short)) {
                all.push(short.to_string());
            }
        }
        let latin = all.iter().map(|m| latin_key(m)).filter(|k| k.len() > 3).collect();
        if w.movie {
            same.extend(all.iter().map(|m| unmovie(m)));
            for m in &main {
                near.extend(base(m).map(name_key));
                // «Маяк 2: Возвращение» пишут и без номера
                let words = name_words(m);
                if words.len() > 2 && words.last().is_some_and(|l| l.parse::<i32>().is_err()) {
                    near.insert(name_key(&words.iter().filter(|w| w.parse::<i32>().is_err()).cloned().collect::<Vec<_>>().join(" ")));
                }
            }
        }
        same.remove("");
        near.remove("");
        let shuffled = all.iter().filter_map(|m| shuffled(m)).collect();
        let seasons = seasons.iter().filter(|s| !generic(&s.1)).map(|s| (name_key(&s.1), s.0)).filter(|s| !same.contains(&s.0)).collect();
        Self { same, latin, seasons, shuffled, near, all, movie: w.movie }
    }

    fn fit(&self, name: &str) -> Option<Fit> {
        self.exact(name).or_else(|| {
            // Издание и вид — не часть названия, если с ними оно не совпало
            let short = re!(
                r"(?i)^\s*(аниме|сериал|фильм|мультфильм|мультсериал|[тхмд]/[сф])\s+|[\s.,:-]*\b(режисс[её]рская версия|расширенная версия|полная версия|театральная версия|без цензуры|director'?s'? cut|extended( cut| edition| version)?|final cut|theatrical( cut)?|remastered|unrated|uncut|uncensored|imax|open matte|dc|спецвыпуск\w*|спешл\w*|specials?|sp|dub|rus|german|french|spanish|multi)\s*$"
            )
            .replace_all(name, "");
            (short.len() < name.len()).then(|| self.exact(&short)).flatten()
        })
        .or_else(|| self.near(name).then_some(Fit::Near))
    }
    fn exact(&self, name: &str) -> Option<Fit> {
        let key = name_key(name);
        if key.is_empty() {
            return None;
        }
        let long = latin_key(name);
        let same = |key: &str, long: &str| self.same.contains(key) || long.len() >= 8 && self.latin.contains(long);
        let moved = shuffled(name).is_some_and(|s| self.shuffled.contains(&s));
        if same(&key, &long) || moved || self.movie && self.same.contains(&unmovie(name)) {
            return Some(Fit::Same);
        }
        if let Some(s) = self.seasons.iter().find(|s| s.0 == key) {
            return Some(Fit::Season(s.1));
        }
        let words = name_words(name);
        let (number, head) = words.split_last()?;
        let head = head.join(" ");
        let value = number.parse().ok().filter(|_| same(&name_key(&head), &latin_key(&head)))?;
        Some(Fit::Numbered(value, number.starts_with('0') || value > 20))
    }
    fn near(&self, name: &str) -> bool {
        let key = name_key(name);
        if self.near.contains(&key) || self.latin.contains(&latin_key(name)) {
            return true;
        }
        // У раздачи есть подзаголовок, а у нас его нет
        if self.movie && base(name).is_some_and(|b| b.contains(' ') && self.same.contains(&name_key(b))) {
            return true;
        }
        let typos = |a: &str, b: &str| {
            let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
            let digits = |s: &[char]| s.iter().filter(|c| c.is_ascii_digit()).collect::<String>();
            let allowed = if a.len().min(b.len()) < 8 { 0 } else { 1 + usize::from(a.len() > 15) };
            // Лишняя буква на конце — множественное число, а не опечатка
            a.len().abs_diff(b.len()) <= allowed
                && digits(&a) == digits(&b)
                && !a.starts_with(&b)
                && !b.starts_with(&a)
                && distance(&a, &b) <= allowed
        };
        self.same.iter().any(|s| typos(s, &key)) || self.latin.iter().any(|s| typos(s, &latin_key(name)))
    }

    /// Рядом с совпавшим названием стоит второе, на другом алфавите, и оно чужое: «Завод / The Factory» — не «The Plant».
    fn stranger<'a>(&self, h: &'a Heading) -> Option<&'a String> {
        [latin, cyrillic].into_iter().find_map(|script| {
            let ours: Vec<&String> = self.all.iter().filter(|n| script(n)).collect();
            let theirs: Vec<&String> = h.names.iter().filter(|n| script(n) && n.chars().count() > 1).collect();
            let akin = |n: &&String| self.fit(n).is_some() || ours.iter().any(|o| similarity(o, n) >= 0.6);
            if ours.is_empty() || theirs.is_empty() || theirs.iter().any(akin) || h.maybe.iter().filter(|n| script(n)).any(|n| akin(&n)) {
                return None;
            }
            theirs.first().copied()
        })
    }
}

fn list(seasons: impl IntoIterator<Item = i32>) -> String {
    seasons.into_iter().map(|s| s.to_string()).collect::<Vec<_>>().join(", ")
}

/// Сезоны и серии раздачи, если она про этот тайтл и про нужный сезон с серией. Иначе — почему нет.
fn belongs(h: &Heading, w: &Wanted, names: &Names) -> Result<(Vec<i32>, Span), String> {
    // Год раздачи, если он ровно тот же
    let same_year = h.years.is_some_and(|(a, b)| a == b && Some(a) == w.year);
    let serial = !h.seasons.is_empty() || h.whole || h.last || h.tv || h.episodes.is_some();
    let best = |list: &[String]| {
        let all: Vec<Fit> = list.iter().filter_map(|n| names.fit(n)).collect();
        [|f: &Fit| *f == Fit::Same, |f: &Fit| matches!(f, Fit::Season(_)), |f: &Fit| matches!(f, Fit::Numbered(..)), |_: &Fit| true]
            .into_iter()
            .find_map(|is| all.iter().copied().find(is))
    };
    let shown = h.names.first().map_or("", String::as_str);
    let fit = match best(&h.names) {
        Some(f) if f != Fit::Near => f,
        near => match best(&h.maybe).filter(|f| *f != Fit::Near) {
            // Название в скобках или с числом, похожим на год: одного слова мало
            Some(f) if same_year || h.names.iter().chain(&h.maybe).any(|n| names.fit(n) == Some(f) && name_key(n).chars().count() > 7) => f,
            _ if near.is_some() && same_year => Fit::Same,
            _ if near.is_some() => return Err(format!("название похоже, но год не совпал: «{shown}»")),
            _ => return Err(format!("другое название: «{shown}»")),
        },
    };
    if h.alien {
        return Err("это не видео".into());
    }
    if let Some(other) = names.stranger(h) {
        let matched = h.names.iter().find(|n| names.fit(n).is_some());
        // Русских переводов у одного тайтла бывает несколько, а оригинал один
        let translated = matched.is_some_and(|m| latin(m));
        let short = matched.is_none_or(|m| name_words(m).len() < 2);
        let trusted = if translated { same_year || !short } else { !short && (same_year || h.years.is_none()) };
        if !trusted {
            return Err(format!("тёзка: второе название — «{other}»"));
        }
    }
    if w.movie {
        return match (fit, h.years) {
            (Fit::Numbered(n, _), _) => Err(format!("другая часть: {n}")),
            // «1-2 серии из 2» — двухсерийный фильм
            _ if serial && !(h.seasons.is_empty() && !h.tv && !h.whole && h.episodes == Some((1, 2))) => Err("это сериал".into()),
            _ if h.pack => Err("сборник фильмов".into()),
            (_, Some((a, b))) if a != b => Err("сборник фильмов".into()),
            (_, Some((a, _))) if w.year.is_some_and(|y| (y - a).abs() > 1) => Err(format!("другой год: {a}")),
            _ => Ok((vec![], None)),
        };
    }
    // Одноимённый сериал другого времени. Год сезона бывает позже года сериала, но не раньше
    if let Some((from, to)) = h.years
        && (w.year.is_some_and(|y| to < y - 1) || w.end_year.is_some_and(|y| from > y + 1))
    {
        return Err(format!("другой год: {from}"));
    }

    let mut known: Vec<Season> = w.seasons.iter().copied().filter(|s| s.0 > 0).collect();
    known.sort_unstable();
    let total: i32 = known.iter().map(count).sum();
    let mut seasons = h.seasons.clone();
    let mut episodes = h.episodes;
    match fit {
        Fit::Numbered(n, true) if episodes.is_none() => episodes = Some((n, n)),
        // У обычных сериалов «Название 2» без серий — это фильм
        Fit::Numbered(n, _) if seasons.is_empty() && (w.anime || serial) => {
            seasons.insert(n);
        }
        // Номер в названии спорит с явным сезоном
        Fit::Numbered(n, _) if !seasons.contains(&n) => return Err(format!("другая часть: {n}")),
        // У сезона со своим названием счёт сезонов часто с единицы
        Fit::Season(n) if seasons.is_empty() || seasons == BTreeSet::from([1]) => seasons = BTreeSet::from([n]),
        _ => {}
    }
    if seasons.is_empty() && h.last {
        seasons.extend(known.last().map(|s| s.0));
    }
    let span = h.years.is_some_and(|(a, b)| a < b);
    if h.whole || seasons.is_empty() && episodes.is_none() && !w.anime && span {
        seasons.extend(known.iter().map(|s| s.0));
    }
    // «S2 OVA» — не второй сезон
    if h.special && !h.tv && episodes.is_some() && seasons.len() == 1 && !h.last && !matches!(fit, Fit::Season(_)) {
        seasons.clear();
    }
    if let (Some(last), Some(_), Some(first)) = (known.last(), w.end_year, seasons.first())
        && *first > last.0
    {
        return Err(format!("сезона {first} нет: всего их {}", last.0));
    }
    if seasons.is_empty() {
        if h.special && !h.tv && (w.anime || episodes.is_some()) {
            seasons.insert(0);
        } else if let Some((from, to)) = episodes {
            // Каталог отстаёт на серию-другую, но не на десяток
            if w.end_year.is_some() && total > 0 && to > total + 3 && known.iter().all(|s| to > s.2) {
                return Err(format!("серии {to} нет: всего их {total}"));
            }
            // Сквозные номера. Серия новее каталога — это последний сезон
            let put = |n| {
                place(&known, n).or_else(|| {
                    let last = known.last()?;
                    Some((last.0, n - absolute(w, last.0, 0)))
                })
            };
            let ((a, first), (b, last)) = (put(from).unwrap_or((1, from)), put(to).unwrap_or((1, to)));
            seasons.extend(a..=b);
            if a == b {
                episodes = Some((first, last));
            }
        } else if w.anime || h.tv {
            seasons.insert(1);
        } else {
            return Err("похоже на одноимённый фильм: нет ни сезона, ни серий".into());
        }
    } else if let (Some(season), Some((from, to)), 1) = (seasons.first().copied(), episodes, seasons.len())
        && let Some(s) = known.iter().find(|s| s.0 == season)
    {
        if s.1 > 1 && to < s.1 {
            // В каталоге счёт серий сквозной, а в раздаче — с начала сезона
            episodes = Some((from + s.1 - 1, to + s.1 - 1));
        } else if s.1 == 1 && from > s.2 {
            // «S2 - 30»: сезон назван, а номер сквозной
            if let (Some((a, first)), Some((b, last))) = (place(&known, from), place(&known, to))
                && (a, b) == (season, season)
            {
                episodes = Some((first, last));
            }
        }
    }
    if let Some(s) = w.season.filter(|s| !seasons.contains(s)) {
        return Err(format!("нет сезона {s}: здесь {}", list(seasons)));
    }
    if let (Some(_), Some(e), Some((from, to)), 1) = (w.season, w.episode, episodes, seasons.len())
        && !(from..=to).contains(&e)
    {
        return Err(if from == to {
            format!("другая серия: {from}")
        } else {
            format!("нет серии {e}: здесь {from}–{to}")
        });
    }
    Ok((seasons.into_iter().collect(), episodes))
}

/// Озвучка по-русски, а не только субтитры.
fn dubbed(t: &str, langs: &[String], studios: &[String]) -> bool {
    let ukrainian = langs.iter().any(|l| l == "uk") && !langs.iter().any(|l| l == "ru");
    langs.iter().any(|l| l == "ru")
        || !ukrainian
            && (studios.iter().any(|s| !["Crunchyroll", "Wakanim", "Так Треба Продакшн", "Цікава Ідея", "1+1"].contains(&s.as_str()))
                || re!(r"\b([MDA]VO|ДБ|[ПЛ][МДО]|АП|МВО|ДВО)\d*\b|\|\s*[DPLA]\d?\b|(?i:\bдубл\w*|\b(много|двух|одно)голос\w*|\bозвуч\w*)")
                    .is_match(t))
}

/// Какую часть нужного сезона раздача закрывает с его первой серии: 0 — начинается с середины, 1 — сезон целиком.
/// Без сезона речь о первом сезоне сериала.
fn reach(w: &Wanted, seasons: &[i32], span: Span) -> f32 {
    let Some(season) = w.season.or_else(|| w.seasons.iter().map(|s| s.0).filter(|s| *s > 0).min()).or(seasons.first().copied()) else {
        return 1.0;
    };
    if !seasons.contains(&season) {
        return 0.0;
    }
    let Some((from, to)) = span else { return 1.0 };
    let (_, first, last) = w.seasons.iter().copied().find(|s| s.0 == season).unwrap_or((season, 1, to.max(1)));
    // У раздачи из нескольких сезонов номера сквозные, и прежние сезоны закрывают начало нужного
    let (first, last) = if seasons.len() > 1 { (absolute(w, season, first), absolute(w, season, last)) } else { (first, last) };
    if from > first && seasons.first().is_none_or(|s| *s >= season) {
        return 0.0;
    }
    if seasons.last().is_some_and(|s| *s > season) {
        return 1.0;
    }
    ((to - first + 1) as f32 / (last - first + 1).max(1) as f32).clamp(0.0, 1.0)
}

/// То же, что [`belongs`], но если состав раздачи известен, о сериях судим по нему: в названии они бывают устаревшими.
fn settle(h: &Heading, w: &Wanted, names: &Names, known: Option<&Known>) -> Result<Place, String> {
    let told = || {
        let (seasons, episodes) = belongs(h, w, names)?;
        let reach = reach(w, &seasons, episodes);
        Ok(Place { seasons, episodes, reach })
    };
    let Some(known) = known else { return told() };
    if let Some(why) = known.refusal() {
        belongs(h, w, names)?;
        return Err(why.into());
    }
    if w.movie {
        return told();
    }
    let (seasons, _) = belongs(h, &Wanted { season: None, episode: None, ..w.clone() }, names)?;
    let real = known.episodes(&seasons, &w.seasons);
    // По именам файлов номеров не понять
    if real.is_empty() {
        return told();
    }
    let of = |season: i32| real.iter().filter(move |e| e.0 == season).map(|e| e.1);
    if let Some(s) = w.season {
        if of(s).next().is_none() {
            return Err(format!("внутри нет сезона {s}"));
        }
        if let Some(e) = w.episode.filter(|e| !of(s).any(|x| x == *e)) {
            return Err(format!("внутри нет серии {e}"));
        }
    }
    let mut seasons: Vec<i32> = real.iter().map(|e| e.0).collect();
    seasons.dedup();
    // Спецвыпуски рядом с сезоном — приложение к нему
    if seasons.len() > 1 && w.season != Some(0) {
        seasons.retain(|s| *s > 0);
    }
    let span = match seasons[..] {
        [s] => of(s).min().zip(of(s).max()),
        _ => None,
    };
    // Состав известен: смотрим только на нужный сезон, соседние ни при чём
    let season = w.season.or(w.seasons.iter().map(|s| s.0).filter(|s| *s > 0).min()).or(seasons.first().copied());
    let reach = season.map_or(1.0, |s| if seasons.contains(&s) { reach(w, &[s], of(s).min().zip(of(s).max())) } else { 0.0 });
    Ok(Place { seasons, episodes: span, reach })
}

/// Что закрывает раздача.
struct Place {
    seasons: Vec<i32>,
    episodes: Span,
    /// См. [`reach`]
    reach: f32,
}

struct Rated<T> {
    picked: Picked<T>,
    score: f32,
    /// Можно советовать
    fit: bool,
}

/// Отбирает свои раздачи, убирает повторы, ставит лучшие вперёд и отмечает одну рекомендованную.
pub fn select<T>(w: &Wanted, found: Vec<Found<T>>, dict: &StudioDict) -> Vec<Picked<T>> {
    review(w, &[], found, dict).picked
}

/// То же, что [`select`], но знает названия сезонов и объясняет, почему остальное не подошло.
pub fn review<T>(w: &Wanted, seasons: &[SeasonName], found: Vec<Found<T>>, dict: &StudioDict) -> Review<T> {
    let names = Names::new(w, seasons);
    let mut rejected = Vec::new();
    let mut list: Vec<Rated<T>> = Vec::new();
    for f in found {
        let h = heading(&f.title);
        match settle(&h, w, &names, f.known.as_deref()) {
            Ok(place) => list.push(rate(w, &h, place, f, dict)),
            Err(why) => rejected.push((f, why)),
        }
    }
    list.sort_by(|a, b| {
        let dead = |r: &Rated<T>| !r.picked.alive();
        dead(a).cmp(&dead(b)).then(b.score.total_cmp(&a.score)).then(Reverse(a.picked.found.seeders).cmp(&Reverse(b.picked.found.seeders)))
    });
    let mut kept: Vec<Rated<T>> = Vec::new();
    for r in list {
        if !kept.iter().any(|k| same_release(&k.picked, &r.picked)) {
            kept.push(r);
        }
    }
    if let Some(best) = kept.iter_mut().find(|r| r.fit) {
        best.picked.recommended = true;
    }
    Review { picked: kept.into_iter().map(|r| r.picked).collect(), rejected }
}

fn glued(s: &str) -> String {
    normalize(s).replace(' ', "")
}
/// Одна раздача на двух источниках. Размер у части источников округлён.
fn same_release<T>(a: &Picked<T>, b: &Picked<T>) -> bool {
    let (x, y) = (a.found.size, b.found.size);
    let unknown = x == 0 || y == 0;
    let close = unknown || (x - y).abs() <= x.max(y) / 50;
    (close && glued(&a.found.title) == glued(&b.found.title))
        || (!unknown && x == y && a.seasons == b.seasons && a.episodes == b.episodes && a.height == b.height)
}

fn rate<T>(w: &Wanted, h: &Heading, Place { seasons, episodes, reach }: Place, found: Found<T>, dict: &StudioDict) -> Rated<T> {
    let gb = found.size as f32 / 1e9;
    let episode_count: i32 = match episodes {
        Some((a, b)) => b - a + 1,
        None => w.seasons.iter().filter(|s| seasons.contains(&s.0)).map(count).sum(),
    };
    let each = (found.size > 0 && (w.movie || episode_count > 0)).then(|| gb / episode_count.max(1) as f32);
    let r = release(&found.title, each, dict);
    // «RUS Sub» — не озвучка
    let text = re!(r"(?i)\brus(sian)?[ .+(]*subs?\b\)?|\bрус\w*\.? (суб|саб)\w*|\bsubs?[ :(]*rus\b\)?")
        .replace_all(&tidy(&found.title), " ")
        .replace(['/', '|'], " ");
    let hint = if w.movie { Hint::Movies } else { Hint::Series };
    let p = parse_with(&format!("{text}.mkv"), hint, dict);
    let height = r.height.or(p.height);
    let mut studios = r.studios;
    studios.extend(p.studios.into_iter().filter(|s| !studios.contains(s)).collect::<Vec<_>>());
    let mut langs = r.langs;
    // Один только язык субтитров — ещё не звук
    langs.extend(p.langs.into_iter().filter(|l| !langs.contains(l) && !r.subs.contains(l)).collect::<Vec<_>>());
    if dubbed(&found.title, &langs, &studios) && !langs.iter().any(|l| l == "ru") {
        langs.insert(0, "ru".into());
    }
    let mut c = Claims {
        height,
        sd: r.sd && height.is_none(),
        hdr: p.hdr,
        codec: p.codec,
        voice: r.voice,
        original: r.original,
        langs,
        subs: r.subs,
        studios,
    };
    let known = found.known.clone().unwrap_or_default();
    if let Some(s) = &known.said {
        c.hear(s);
        if s.langs.is_empty() && !c.langs.iter().any(|l| l == "ru") && dubbed("", &c.langs, &c.studios) {
            c.langs.insert(0, "ru".into());
        }
    }
    if let Some(i) = known.checked() {
        c.check(i);
    }
    let voice = c.langs.iter().any(|l| l == "ru");

    let sized = if found.size == 0 {
        true
    } else if w.movie {
        (0.5..=35.0).contains(&gb)
    } else {
        // Без числа серий судить можно только о совсем маленьких
        gb >= 0.05 * episode_count.max(1) as f32 && (episode_count == 0 || gb <= 6.0 * episode_count as f32)
    };
    let poor = p.source == Some("CAM")
        || r.rip == Some("CAM")
        || re!(r"(?i)\b(3D|half-?(ou|sbs)|telesync|camrip|ts-?rip|звук с ts|экранка|sample|trailer|трейлер)\b").is_match(&found.title);
    let seeders = found.seeders.unwrap_or(0).max(0);
    // Качество важнее числа раздающих: 1080p с пятью раздающими смотреть приятнее, чем 360p с сотней
    let mut score = if voice { 50.0 } else { 0.0 };
    // Спецвыпуски смотрят и по одному
    let starts = w.movie || w.episode.is_some() || w.season == Some(0) || reach > 0.0;
    score += match c.height {
        Some(1000..=1200) => 45.0,
        Some(1201..) => 36.0,
        Some(801..=999) => 32.0,
        Some(700..=800) => 26.0,
        Some(470..=699) => 2.0,
        Some(_) => -30.0,
        None if c.sd => 0.0,
        None => 10.0,
    };
    score += ((seeders as f32).ln_1p() * 6.0).min(30.0);
    score += if c.studios.is_empty() { 0.0 } else { 3.0 };
    // Доказанное лучше обещанного, а быстрый отклик — быстрого начала
    score += match known.checked() {
        Some(i) => 5.0 + i.read_ms.map_or(0.0, |ms| if ms < 5000 { 3.0 } else { 0.0 }),
        None => 0.0,
    };
    score -= if sized { 0.0 } else { 20.0 };
    score -= if poor { 80.0 } else { 0.0 };
    if w.movie {
        score += if h.years.is_some_and(|y| Some(y.0) == w.year) { 6.0 } else { 0.0 };
    } else if w.episode.is_none() {
        // Сезон одной раздачей удобнее россыпи серий, а «168–300» без начала смотреть не с чего: такое — после всего,
        // что идёт с первой серии
        score += match episodes {
            _ if !starts => -150.0,
            Some((a, b)) if a == b => 0.0,
            _ => 4.0 + 16.0 * reach,
        };
    }
    score -= match found.seeders {
        Some(0) => 200.0,
        // Раздающие есть только на бумаге
        _ if known.silent() => 100.0,
        _ => 0.0,
    };
    let mut picked = Picked {
        found,
        seasons,
        episodes,
        height: c.height,
        sd: c.sd,
        rip: r.rip,
        hdr: c.hdr,
        codec: c.codec,
        voice: c.voice,
        original: c.original,
        langs: c.langs,
        subs: c.subs,
        studios: c.studios,
        score,
        recommended: false,
    };
    // Любимый голос в 720p лучше чужого в 1080p, но не в 480p
    if let Some(n) = picked.loved(w) {
        picked.score += if n == 0 { 36.0 } else { 32.0 };
    }
    let (score, fit) = (picked.score, sized && !poor && starts && picked.alive());
    Rated { picked, score, fit }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use serde::Deserialize;

    use super::{
        super::inside::{Inside, Part, State},
        *,
    };

    fn anime(season: Option<i32>, episode: Option<i32>) -> Wanted {
        Wanted {
            title: "Станция Сайто".into(),
            original_title: Some("Saitou no Eki".into()),
            aliases: vec!["станция сайто".into(), "斉藤の駅".into(), "gare de saito".into()],
            year: Some(2023),
            anime: true,
            season,
            episode,
            seasons: vec![(0, 1, 2), (1, 1, 28), (2, 1, 10)],
            ..Wanted::default()
        }
    }
    fn series(season: Option<i32>, episode: Option<i32>) -> Wanted {
        Wanted {
            title: "Тихий маяк".into(),
            original_title: Some("Quiet Beacon".into()),
            aliases: vec!["phare tranquille".into()],
            year: Some(2008),
            end_year: Some(2013),
            season,
            episode,
            seasons: vec![(1, 1, 7), (2, 1, 13), (3, 1, 13)],
            ..Wanted::default()
        }
    }
    fn movie() -> Wanted {
        Wanted { title: "Маяк".into(), original_title: Some("The Beacon".into()), year: Some(2019), movie: true, ..Wanted::default() }
    }
    fn found(title: &str, gb: f32, seeders: i32) -> Found<()> {
        Found {
            title: title.into(),
            indexer: "тест".into(),
            size: (gb * 1e9) as i64,
            seeders: Some(seeders),
            leechers: None,
            known: None,
            extra: (),
        }
    }
    /// Что вышло: «сезоны|серии» или «мимо».
    fn fate(w: &Wanted, title: &str) -> String {
        match select(w, vec![found(title, 5.0, 10)], StudioDict::builtin()).pop() {
            None => "мимо".into(),
            Some(p) => {
                let seasons: Vec<String> = p.seasons.iter().map(i32::to_string).collect();
                format!("{}|{}", seasons.join(","), p.episodes.map(|(a, b)| format!("{a}-{b}")).unwrap_or_default())
            }
        }
    }
    fn fates(w: &Wanted, rows: &[(&str, &str)]) {
        let bad: Vec<String> = rows
            .iter()
            .filter(|(t, want)| fate(w, t) != *want)
            .map(|(t, want)| format!("{t}\n  ждали {want}\n  вышло {}", fate(w, t)))
            .collect();
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    #[test]
    fn what_to_ask() {
        assert_eq!(queries(&anime(Some(1), None)), ["Станция Сайто", "Saitou no Eki", "gare de saito"]);
        assert_eq!(queries(&anime(Some(2), Some(3))), ["Станция Сайто", "Saitou no Eki 31", "Saitou no Eki", "gare de saito"]);
        assert_eq!(queries(&series(Some(2), Some(3))), ["Тихий маяк", "Quiet Beacon S02E03", "Quiet Beacon S02", "Quiet Beacon"]);
        assert_eq!(queries(&series(None, None)), ["Тихий маяк", "Quiet Beacon"]);
        assert_eq!(queries(&movie()), ["Маяк 2019", "The Beacon 2019", "Маяк", "The Beacon"]);
        let w = Wanted {
            title: "Маяк: Конец, часть 2".into(), original_title: Some("灯台".into()), movie: true, ..Wanted::default()
        };
        assert_eq!(queries(&w), ["Маяк Конец часть 2"]);
        assert!(queries(&Wanted::default()).is_empty());
    }

    #[test]
    fn long_names_are_asked_short() {
        let w = |episode| Wanted {
            title: "Тихая хозяйка маяка: Удивительная история смотрительницы, которая однажды проснулась рыбой в чужом море".into(),
            original_title: Some("灯台の静かな女主人 魚に転生した灯台守の物語".into()),
            aliases: vec![
                "toudai no shizuka na onna shujin sakana ni tensei shita toudaimori no monogatari".into(),
                "toudai no onna shujin".into(),
                "the lighthouse lady".into(),
            ],
            year: Some(2024),
            anime: true,
            season: Some(1),
            episode: Some(episode),
            seasons: vec![(1, 1, 25)],
            ..Wanted::default()
        };
        assert_eq!(
            ladder(&w(12), &[])[..2],
            [vec!["Тихая хозяйка маяка", "toudai no onna shujin 12"], vec!["toudai no onna shujin", "the lighthouse lady"]]
        );
        for title in [
            "Тихая хозяйка маяка / Toudai no Onna Shujin [TV] [1-12 из 25] [2024, WEB-DL] [1080p]",
            "Тихая хозяйка маяка [01-12] (2024) WEB-DL 1080p",
        ] {
            assert_eq!([fate(&w(11), title), fate(&w(12), title), fate(&w(13), title)], ["1|1-12", "1|1-12", "мимо"], "{title}");
        }
    }

    #[test]
    fn from_exact_to_wide() {
        let ask = |title: &str, original: &str, aliases: &[&str]| Wanted {
            title: title.into(),
            original_title: Some(original.into()),
            aliases: aliases.iter().map(|a| a.to_string()).collect(),
            year: Some(2011),
            movie: true,
            ..Wanted::default()
        };
        assert_eq!(
            ladder(&ask("Гараж О'Мэлли: Ёжик, часть вторая", "O'Malley's Garage", &["гараж о меллі", "werkstatt"]), &[]),
            [
                vec!["Гараж ОМэлли Ёжик часть вторая 2011", "OMalleys Garage 2011", "Гараж ОМэлли Ежик часть вторая 2011"],
                vec!["Гараж ОМэлли Ёжик часть вторая", "OMalleys Garage", "Гараж ОМэлли 2011", "Гараж ОМэлли Ежик часть вторая"],
                vec![
                    "гараж омэлли ежик 2",
                    "Гараж Мэлли Ёжик часть вторая",
                    "Malley Garage",
                    "гараж о меллі",
                    "werkstatt",
                    "Гараж Мэлли Ежик часть вторая"
                ],
                vec!["Гараж ОМэлли", "Гараж ОМэлли Ёжик", "Гараж ОМэлли Ежик"],
            ]
        );
        let w = Wanted { original_title: Some("Ōkami Shōnen Rō".into()), aliases: vec!["wolf boy".into()], ..anime(Some(2), None) };
        let names = [(1, "Сезон 1".to_string()), (2, "Season 2".into()), (2, "Ōkami Shōnen: Yoru-hen".into())];
        assert_eq!(
            ladder(&w, &names),
            [
                vec!["Станция Сайто", "Ōkami Shōnen Rō S02", "Ōkami Shōnen Yoru-hen"],
                vec!["Ōkami Shōnen Rō", "wolf boy"],
                vec!["Станция Сайто сезон 2", "okami shonen ro"],
            ]
        );
    }

    /// Хорошее качество важнее числа раздающих, а озвучка — вида записи.
    #[test]
    fn quality_first() {
        let head = "Тихий маяк / Quiet Beacon / Сезон: 2 / Серии: 1-13 (13) (Иван Петров) [2009, США, драма, ";
        let rows = [
            ("TVRip 360p] MVO (Северные голоса)", 3.0, 400),
            ("DVDRip] MVO (Северные голоса)", 5.0, 109),
            ("BDRip 720p] Dub (ТВ3)", 34.0, 12),
            ("BDRip 1080p] Original + Rus Sub", 60.0, 30),
            ("WEB-DL 1080p] MVO (Северные голоса) + Original + Sub (Rus, Eng)", 50.0, 6),
            ("WEB-DL 1080p] MVO (Другие голоса)", 51.0, 0),
        ];
        let list = rows.iter().map(|(t, gb, seeders)| found(&format!("{head}{t}"), *gb, *seeders)).collect();
        let picked = select(&series(Some(2), None), list, StudioDict::builtin());
        let order: Vec<String> =
            picked.iter().map(|p| p.height.map_or(if p.sd { "SD".into() } else { "?".into() }, |h| h.to_string())).collect();
        assert_eq!(order, ["1080", "720", "SD", "1080", "360", "1080"], "{picked:#?}");
        let best = &picked[0];
        assert!(best.recommended && best.original && best.voice == Some(DubType::Multi));
        assert_eq!((best.subs.join("+"), best.studios.join("+"), best.rip), ("ru+en".into(), "Северные голоса".into(), Some("WEB-DL")));
        assert_eq!((picked[3].langs.as_slice(), picked[3].subs.join("+")), (&[] as &[String], "ru".into()));
        assert!(picked.windows(2).all(|p| p[0].score >= p[1].score), "сайт расставляет по той же оценке");
    }

    #[test]
    fn why_not() {
        let why = |w: &Wanted, title: &str| review(w, &[], vec![found(title, 5.0, 10)], StudioDict::builtin()).rejected.pop().map(|r| r.1);
        for (w, title, want) in [
            (movie(), "Маяк / The Beacon (1984) DVDRip", "другой год: 1984"),
            (movie(), "Маяк 2 / The Beacon 2 (2019) WEB-DL", "другая часть: 2"),
            (movie(), "Маяк / The Beacon [S01] (2019) WEB-DL", "это сериал"),
            (movie(), "Маяк / The Beacon: OST (2019) FLAC", "это не видео"),
            (movie(), "Маяк / The Lantern (2019) BDRip", "тёзка: второе название — «The Lantern»"),
            (movie(), "Последний маяк (2019) BDRip", "другое название: «Последний маяк»"),
            (movie(), "Маяк. Антология (2019) BDRip", "другое название: «Маяк. Антология»"),
            (series(Some(2), None), "Quiet.Beacon.S01.1080p", "нет сезона 2: здесь 1"),
            (series(Some(2), Some(5)), "Quiet.Beacon.S02E01-E04.1080p", "нет серии 5: здесь 1–4"),
            (series(None, None), "Quiet.Beacon.2009.1080p", "похоже на одноимённый фильм: нет ни сезона, ни серий"),
            (series(None, None), "Quiet.Beacon.S07.1080p", "сезона 7 нет: всего их 3"),
        ] {
            assert_eq!(why(&w, title).as_deref(), Some(want), "{title}");
        }
    }

    #[test]
    fn movies_by_name_and_year() {
        fates(
            &movie(),
            &[
                ("Маяк / The Beacon (2019) BDRip 1080p | D", "|"),
                ("Маяк / The Beacon / 2019 / ДБ, СТ / WEB-DL (1080p)", "|"),
                ("The.Beacon.2019.1080p.BluRay.x264-GROUP", "|"),
                ("The Beacon (Роберт Иванов / Robert Ivanov) [2019, США, драма, BDRemux 1080p] Dub + Original", "|"),
                ("The Beacon 1080p WEB-DL", "|"),
                ("Маяк / The Beacon (1984) DVDRip", "мимо"),
                ("Маяк 2 / The Beacon 2 (2019) WEB-DL", "мимо"),
                ("Последний маяк / The Last Beacon (2019) WEB-DL", "мимо"),
                ("The.Beacon.Falls.2019.1080p.WEB-DL", "мимо"),
                ("Маяк / The Beacon [S01] (2019) WEB-DL", "мимо"),
                ("Маяк / The Beacon [TV] [12 из 12] [2019, WEB-DL]", "мимо"),
                ("The Beacon Collection (2015-2019) BDRip", "мимо"),
            ],
        );
    }

    #[test]
    fn series_by_season_and_episode() {
        fates(
            &series(Some(2), None),
            &[
                (
                    "Тихий маяк / Quiet Beacon / Сезон: 1-3 / Серии: 1-33 из 33 (Иван Петров) [2008-2013, США, драма, BDRip 1080p] MVO",
                    "1,2,3|1-33",
                ),
                ("Тихий маяк / Quiet Beacon / Сезон: 2 / Серии: 1-13 из 13 [2009, WEBRip]", "2|1-13"),
                ("Тихий маяк (2 сезон: 1-8 серии из 13) / Quiet Beacon / 2009 / ЛМ (LostFilm) / WEBRip (1080p)", "2|1-8"),
                ("Quiet.Beacon.S02.1080p.BluRay.x265", "2|"),
                ("Quiet.Beacon.S02E05.1080p.WEB-DL", "2|5-5"),
                ("Quiet Beacon The Complete Series 1080p", "1,2,3|"),
                ("Quiet.Beacon.S01.1080p.BluRay", "мимо"),
                ("Quiet.Beacon.S03E02.1080p", "мимо"),
                ("Тихий маяк / Quiet Beacon (2009) BDRip 1080p", "мимо"),
                ("Тихий маяк / Quiet Beacon [S02] (1987) TVRip", "мимо"),
                ("Тихий маяк / Quiet Beacon [S02] (2022) WEB-DL", "мимо"),
                ("Quiet.Beacon.Hill.S02.1080p.WEB-DL", "мимо"),
                ("Beacon.S02.1080p.WEB-DL", "мимо"),
            ],
        );
        fates(
            &series(Some(2), Some(5)),
            &[
                ("Quiet.Beacon.S02E05.1080p.WEB-DL", "2|5-5"),
                ("Quiet.Beacon.S02E06.1080p.WEB-DL", "мимо"),
                ("Quiet.Beacon.S02.1080p.WEB-DL", "2|"),
                ("Тихий маяк / Quiet Beacon [02x01-04 из 13] (2009) WEB-DL", "мимо"),
                ("Quiet.Beacon.S01-S03.1080p.WEB-DL", "1,2,3|"),
            ],
        );
    }

    #[test]
    fn anime_numbers() {
        fates(
            &anime(Some(1), None),
            &[
                ("Станция Сайто / Saitou no Eki / Saito Station [TV-1] [28 из 28] [RUS(int), JAP+Sub] [2023, WEB-DL 1080p]", "1|1-28"),
                ("Сайто, станция / Saito Station [TV] [28 из 28] [2023, WEB-DL 1080p]", "1|1-28"),
                ("[Group] Saitou no Eki - 05 (1080p) [ABCD1234]", "1|5-5"),
                ("[Group] Saitou no Eki - 01 ~ 28 [1080p]", "1|1-28"),
                ("[Group] Saitou no Eki [BD 1080p]", "1|"),
                ("[Group] Saitou no Eki - 30 (1080p)", "мимо"),
                ("Станция Сайто 2 / Saitou no Eki 2nd Season [TV-2] [10 из 10] [2026, WEB-DL]", "мимо"),
                ("Станция Сайто / Saitou no Eki [OVA] [2 из 2] [2024, BDRip]", "мимо"),
                ("Станция Сайто: Фильм / Saitou no Eki Movie [2024, BDRip]", "мимо"),
                ("Ночь на станции Сайто / Saitou no Eki no Yoru [TV] [12 из 12] [2023]", "мимо"),
                ("Станция Сайто / Saitou no Eki [TV] [24 из 24] [1998, DVDRip]", "мимо"),
            ],
        );
        fates(
            &anime(Some(2), Some(2)),
            &[
                ("[Group] Saitou no Eki - 30 (1080p)", "2|2-2"),
                ("[Group] Saitou no Eki S2 - 02 (1080p)", "2|2-2"),
                ("[Group] Saitou no Eki II - 02 (1080p)", "2|2-2"),
                ("Saitou.no.Eki.S02E02.1080p.WEB-DL", "2|2-2"),
                ("[Group] Saitou no Eki (01-38) [1080p]", "1,2|1-38"),
                ("Станция Сайто / Saitou no Eki [TV-2] [1 из 10] [2026, WEB-DL]", "мимо"),
                ("[Group] Saitou no Eki - 02 (1080p)", "мимо"),
            ],
        );
        fates(&anime(Some(0), None), &[("Станция Сайто / Saitou no Eki [OVA] [2 из 2] [2024, BDRip]", "0|1-2")]);
        // Счёт серий не начинается заново
        let running = Wanted { seasons: vec![(1, 1, 61), (2, 62, 77)], ..anime(Some(2), Some(70)) };
        fates(
            &running,
            &[
                ("[Group] Saitou no Eki - 70 (1080p)", "2|70-70"),
                ("[Group] Saitou no Eki - 09 (1080p)", "мимо"),
                ("Станция Сайто / Saitou no Eki [TV] [1-77 из 77] [2023]", "1,2|1-77"),
            ],
        );
        assert_eq!(queries(&running)[1], "Saitou no Eki 70");
        // Каталог ещё не знает про новую серию
        fates(&anime(None, None), &[("[Group] Saitou no Eki - 39 (1080p)", "2|11-11")]);
    }

    fn order(w: &Wanted, list: Vec<Found<()>>) -> Vec<(String, bool)> {
        select(w, list, StudioDict::builtin()).into_iter().map(|p| (p.found.title, p.recommended)).collect()
    }

    #[test]
    fn best_first() {
        let dub = "Маяк / The Beacon (2019) BDRip 1080p MVO (LostFilm)";
        let list = vec![
            found("Маяк / The Beacon (2019) CAMRip 1080p | Dub", 2.0, 900),
            found("Маяк / The Beacon (2019) BDRemux 2160p | Дублированный", 70.0, 60),
            found("The.Beacon.2019.1080p.BluRay.x264-GROUP", 10.0, 80),
            found("Маяк / The Beacon (2019) WEB-DL 1080p | Дублированный", 9.0, 0),
            found(dub, 12.0, 40),
            found("Маяк / The Beacon (2019) WEB-DL 720p | Дублированный", 4.0, 20),
        ];
        let got = order(&movie(), list);
        assert_eq!(got[0], (dub.to_string(), true));
        assert_eq!(got.iter().filter(|g| g.1).count(), 1);
        assert!(got.last().unwrap().0.contains("WEB-DL 1080p"), "без раздающих — в конце");
    }

    #[test]
    fn nothing_to_recommend() {
        for f in [
            found("The.Beacon.2019.1080p.WEB-DL", 5.0, 0),
            found("The.Beacon.2019.1080p.WEB-DL", 0.05, 50),
            found("The.Beacon.2019.TeleSync.1080p", 3.0, 500),
        ] {
            assert_eq!(order(&movie(), vec![f]).iter().filter(|g| g.1).count(), 0);
        }
    }

    #[test]
    fn season_pack_is_better_than_one_episode() {
        let (one, pack) = ("Quiet.Beacon.S02E05.1080p.WEB-DL.Rus", "Quiet.Beacon.S02.1080p.WEB-DL.Rus");
        assert_eq!(order(&series(Some(2), None), vec![found(one, 2.0, 30), found(pack, 26.0, 20)])[0], (pack.to_string(), true));
    }

    #[test]
    fn from_the_first_episode() {
        let long = |season| Wanted { seasons: vec![(1, 1, 500)], ..anime(season, None) };
        let title = |n: &str, q: &str| format!("Станция Сайто / Saitou no Eki [TV] [{n} из 500] [2023, WEB-DL {q}] | Дублированный");
        let (whole, start, tail) = (title("1-500", "720p"), title("1-167", "720p"), title("168-300", "1080p"));
        for season in [Some(1), None] {
            let got = order(&long(season), vec![found(&tail, 80.0, 900), found(&start, 60.0, 3), found(&whole, 150.0, 3)]);
            assert_eq!(got, [(whole.clone(), true), (start.clone(), false), (tail.clone(), false)]);
        }
        // Начала нет ни у кого: показываем, но не советуем и ищем дальше
        assert_eq!(order(&long(Some(1)), vec![found(&tail, 80.0, 900)]), [(tail.clone(), false)]);
        // Нужна серия из середины — кусок годится
        let one = Wanted { episode: Some(200), ..long(Some(1)) };
        assert_eq!(order(&one, vec![found(&whole, 150.0, 3), found(&tail, 80.0, 900)])[0], (tail.clone(), true));
        // «Серии 168–300» — это сезон целиком, если он с них и начинается
        let running = |season| Wanted { seasons: vec![(1, 1, 167), (2, 168, 300), (3, 301, 500)], ..anime(Some(season), None) };
        assert_eq!(order(&running(2), vec![found(&tail, 80.0, 900)]), [(tail.clone(), true)]);
        let middle = title("180-400", "1080p");
        assert_eq!(order(&running(2), vec![found(&middle, 80.0, 900)]), [(middle.clone(), false)]);
        assert_eq!(order(&running(3), vec![found(&middle, 80.0, 900)]), [(middle, true)]);
    }

    #[test]
    fn contents_tell_where_it_starts() {
        let w = Wanted { seasons: vec![(1, 1, 500)], ..anime(Some(1), None) };
        let title = "Станция Сайто / Saitou no Eki [TV] [2023, WEB-DL 1080p]";
        let row =
            |r| Found { size: 80_000_000_000, ..seen(title, Inside { state: State::Checked, parts: holds(1, r), ..Inside::default() }) };
        assert_eq!(order(&w, vec![row(168..=300)]), [(title.to_string(), false)]);
        assert_eq!(order(&w, vec![row(1..=300)]), [(title.to_string(), true)]);
    }

    #[test]
    fn same_release_is_shown_once() {
        let title = "Маяк / The Beacon (2019) BDRip 1080p";
        let mut near = found(title, 12.05, 5);
        near.indexer = "другой".into();
        let list = vec![near, found(title, 12.0, 40), found("The Beacon 2019 BDRip 1080p", 12.0, 3), found(title, 20.0, 7)];
        let got = select(&movie(), list, StudioDict::builtin());
        assert_eq!(got.iter().map(|p| p.found.seeders).collect::<Vec<_>>(), [Some(40), Some(7)]);
    }

    #[test]
    fn voices_and_quality() {
        type Row = (&'static str, &'static [&'static str], &'static [&'static str], Option<i32>);
        let rows: [Row; 6] = [
            ("Станция Сайто / Saitou no Eki [TV-1] [28 из 28] [RUS(int), JAP+Sub] [2023, WEB-DL 1080p]", &["ru", "ja"], &[], Some(1080)),
            ("Станция Сайто / Saitou no Eki [TV-1] [28 из 28] [JAP+Sub] [2023, WEB-DL 720p]", &["ja"], &[], Some(720)),
            ("Saitou no Eki S01 1080p JAP Rus Sub", &["ja"], &[], Some(1080)),
            ("Станция Сайто [TV-1] (2023) WEB-DL 1080p | AniLibria", &["ru"], &["AniLibria"], Some(1080)),
            ("Станция Сайто [TV-1] (2023) WEB-DL 1080p Ukr DUB", &["uk"], &[], Some(1080)),
            ("[Group] Saitou no Eki (01-28) [BD 1080p HEVC]", &[], &[], Some(1080)),
        ];
        for (title, langs, studios, height) in rows {
            let p = select(&anime(Some(1), None), vec![found(title, 20.0, 5)], StudioDict::builtin()).pop().expect(title);
            assert_eq!(
                (p.langs.iter().map(String::as_str).collect::<Vec<_>>(), p.studios, p.height),
                (langs.to_vec(), studios.iter().map(|s| s.to_string()).collect(), height),
                "{title}"
            );
        }
    }

    fn seen(title: &str, inside: Inside) -> Found<()> {
        Found { known: Some(Arc::new(Known { inside: Some(inside), said: None })), ..found(title, 20.0, 20) }
    }
    fn holds(season: i32, episodes: std::ops::RangeInclusive<i32>) -> Vec<Part> {
        episodes.map(|e| Part { season: Some(season), episodes: vec![e], size: 1 << 30, ..Part::default() }).collect()
    }

    /// Что внутри, важнее названия: серии, состояние, качество.
    #[test]
    fn facts_beat_the_title() {
        let named = "Тихий маяк / Quiet Beacon [S02] [1-4 из 13] (2009) WEB-DL 1080p MVO";
        let fate = |w: &Wanted, i: Inside| {
            let got = review(w, &[], vec![seen(named, i)], StudioDict::builtin());
            got.picked.first().map(|p| (p.episodes, p.height)).ok_or_else(|| got.rejected[0].1.clone())
        };
        let checked = |parts| Inside { state: State::Checked, height: Some(480), parts, ..Inside::default() };
        assert_eq!(fate(&series(Some(2), Some(6)), checked(holds(2, 1..=6))), Ok((Some((1, 6)), Some(480))), "название отстало от раздачи");
        assert_eq!(fate(&series(Some(2), Some(6)), checked(holds(2, 1..=4))), Err("внутри нет серии 6".into()));
        assert_eq!(fate(&series(Some(2), None), checked(holds(1, 1..=4))), Err("внутри нет сезона 2".into()));
        assert!(fate(&series(Some(2), None), Inside { state: State::Disc, ..Inside::default() }).is_err());
        assert!(fate(&series(Some(2), None), Inside { state: State::Program, ..Inside::default() }).is_err());
        // Чужое остаётся чужим, что бы ни было внутри
        let alien =
            review(&series(Some(2), None), &[], vec![seen("Quiet.Beacon.Hill.S02.1080p", checked(holds(2, 1..=4)))], StudioDict::builtin());
        assert!(alien.picked.is_empty());
    }

    #[test]
    fn silent_goes_last() {
        let (good, plain) = ("Маяк / The Beacon (2019) BDRip 1080p | Дублированный", "Маяк / The Beacon (2019) DVDRip | Дублированный");
        let list = vec![seen(good, Inside { state: State::Silent, ..Inside::default() }), found(plain, 1.5, 3)];
        assert_eq!(order(&movie(), list), [(plain.into(), true), (good.into(), false)]);
    }

    #[test]
    fn loved_studio_first() {
        let (best, own) = ("Маяк / The Beacon (2019) BDRip 1080p | LostFilm", "Маяк / The Beacon (2019) WEB-DL 720p | Jaskier");
        let list = || vec![found(best, 12.0, 60), found(own, 4.0, 9)];
        assert_eq!(order(&movie(), list())[0].0, best);
        let mine = Wanted { studios: vec!["Jaskier".into()], ..movie() };
        assert_eq!(order(&mine, list())[0], (own.to_string(), true));
        let picked = |w: &Wanted, l| select(w, l, StudioDict::builtin());
        assert!(heard(&mine, &picked(&mine, list())) && !heard(&mine, &picked(&mine, vec![found(best, 12.0, 60)])));
        let silent = vec![found("The.Beacon.2019.1080p.WEB-DL.ENG", 9.0, 60)];
        assert!(!heard(&movie(), &picked(&movie(), silent)), "без перевода ищем дальше");
        assert_eq!(voiced_queries(&mine)[0], "Маяк Jaskier");
        assert_eq!(voiced_queries(&movie()), ["Маяк дубляж", "The Beacon RUS"]);
    }

    /// Заголовки приходят с чужих сайтов: любой мусор — не повод упасть.
    #[test]
    fn never_panics() {
        let bits = [
            "S01E",
            "-",
            "99999",
            "[",
            ")",
            "(",
            "]",
            " / ",
            "из",
            "сезон",
            "2019",
            "x",
            "ТВ-",
            "е\u{301}",
            "漢字",
            "~",
            "\u{1}",
            " ",
            ".",
            "S9-S1",
            "Маяк",
            "0",
            "🎬",
            "|",
        ];
        let mut x: u64 = 0x9E37_79B9_7F4A_7C15;
        let mut next = move || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x as usize
        };
        for _ in 0..1000 {
            let t: String = (0..next() % 12).map(|_| bits[next() % bits.len()]).collect();
            for w in [movie(), series(Some(1), Some(1)), anime(None, None)] {
                select(
                    &w,
                    vec![found(&t, 1.0, 1), found(&format!("Маяк {t}"), 1.0, 1), found(&format!("Станция Сайто {t}"), 1.0, 1)],
                    StudioDict::builtin(),
                );
            }
        }
    }

    /// Заголовки в настоящих форматах, но с вымышленными тайтлами. `of` — чей это релиз; каждый сверяется со всеми тайтлами.
    /// `at` — «сезоны|серии» по каталогу, если они не те, что в заголовке.
    #[derive(Deserialize)]
    struct Fixture {
        wanted: BTreeMap<String, Title>,
        releases: Vec<Release>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase", default)]
    #[derive(Default)]
    struct Title {
        title: String,
        original_title: Option<String>,
        aliases: Vec<String>,
        year: Option<i32>,
        end_year: Option<i32>,
        movie: bool,
        anime: bool,
        seasons: Vec<Season>,
        season_names: Vec<SeasonName>,
    }
    #[derive(Default, Deserialize)]
    #[serde(default)]
    struct Release {
        title: String,
        names: Vec<String>,
        years: Span,
        seasons: BTreeSet<i32>,
        episodes: Span,
        of: Vec<String>,
        at: Option<String>,
    }

    #[test]
    fn precision_and_recall() {
        let all: Fixture = serde_json::from_str(include_str!("../../tests/fixtures/releases.json")).unwrap();
        assert!(all.releases.len() >= 400);
        let wanted: Vec<(&String, Wanted, &Vec<SeasonName>)> = all
            .wanted
            .iter()
            .map(|(key, t)| {
                let w = Wanted {
                    title: t.title.clone(),
                    original_title: t.original_title.clone(),
                    aliases: t.aliases.clone(),
                    year: t.year,
                    end_year: t.end_year,
                    movie: t.movie,
                    anime: t.anime,
                    season: None,
                    episode: None,
                    seasons: t.seasons.clone(),
                    ..Wanted::default()
                };
                (key, w, &t.season_names)
            })
            .collect();
        let place = |seasons: Vec<i32>, e: Span| {
            format!("{}|{}", list(seasons).replace(", ", ","), e.map(|(a, b)| format!("{a}-{b}")).unwrap_or_default())
        };
        let (mut right, mut extra, mut lost, mut placed, mut misplaced, mut misread) = (0, 0, 0, 0, 0, 0);
        for r in &all.releases {
            let h = heading(&r.title);
            let named = r.names.iter().all(|n| h.names.iter().any(|x| normalize(x) == normalize(n)));
            if !named || h.years != r.years || h.seasons != r.seasons || h.episodes != r.episodes {
                misread += 1;
                println!("РАЗБОР {}\n       {:?} {:?} {:?} {:?}", r.title, h.names, h.years, h.seasons, h.episodes);
            }
            for (key, w, names) in &wanted {
                let got = review(w, names, vec![found(&r.title, 0.0, 5)], StudioDict::builtin());
                match (r.of.contains(key), got.picked.first()) {
                    (true, Some(p)) => {
                        right += 1;
                        if r.of.len() == 1 && !w.movie {
                            placed += 1;
                            let want = r.at.clone().unwrap_or_else(|| place(r.seasons.iter().copied().collect(), r.episodes));
                            let is = place(p.seasons.clone(), p.episodes);
                            if want != is {
                                misplaced += 1;
                                println!("МЕСТО {}\n      ждали {want}, вышло {is}", r.title);
                            }
                        }
                    }
                    (true, None) => {
                        lost += 1;
                        println!("ПРОПУСК {key}: {} — {}", r.title, got.rejected[0].1);
                    }
                    (false, Some(_)) => {
                        extra += 1;
                        println!("ЛИШНЕЕ {key}: {}", r.title);
                    }
                    (false, None) => {}
                }
            }
        }
        let share = |part: usize, whole: usize| part as f32 / whole as f32;
        let (precision, recall) = (share(right, right + extra), share(right, right + lost));
        let (places, reading) = (share(placed - misplaced, placed), share(all.releases.len() - misread, all.releases.len()));
        println!(
            "точность {precision:.3}, полнота {recall:.3}, сезоны и серии {places:.3}, разбор {reading:.3}, заголовков {}",
            all.releases.len()
        );
        assert!(precision >= 0.99 && recall >= 0.97 && places >= 0.97 && reading >= 0.97);
    }
}
