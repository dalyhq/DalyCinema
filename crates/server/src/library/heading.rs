//! Заголовок раздачи → названия, годы, сезоны и серии. Каждая площадка пишет их по-своему.

use std::collections::BTreeSet;

use dalycinema_naming::{ordinal, split_scripts, tidy};
use regex::Captures;

macro_rules! re {
    ($s:expr) => {{
        static R: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new($s).expect("regex"));
        &*R
    }};
}
pub(super) use re;

/// Первая и последняя серия.
pub type Span = Option<(i32, i32)>;

/// Граница, после которой названия уже нет: на неё заменяются скобки.
const CUT: char = '\u{1}';

#[derive(Debug, Default, PartialEq)]
pub struct Heading {
    /// Названия по порядку
    pub names: Vec<String>,
    /// То, что бывает названием реже: из скобок, после года, с числом, похожим на год
    pub maybe: Vec<String>,
    pub years: Option<(i32, i32)>,
    /// Названы явно: S02, «Сезон: 1-5», «ТВ-2»
    pub seasons: BTreeSet<i32>,
    /// Весь сериал
    pub whole: bool,
    /// «Финальный сезон»: номер знает только каталог
    pub last: bool,
    /// Сериал, а какой сезон — не сказано
    pub tv: bool,
    /// OVA, спешл или полнометражка
    pub special: bool,
    /// Несколько фильмов в одной раздаче
    pub pack: bool,
    /// Музыка, игра, книга
    pub alien: bool,
    pub episodes: Span,
}

fn num(c: &Captures<'_>, i: usize) -> Option<i32> {
    c.get(i)?.as_str().parse().ok()
}

pub fn heading(title: &str) -> Heading {
    let mut t = tidy(title).replace('_', " ").replace(['【', '「', '『'], "[").replace(['】', '」', '』'], "]");
    // «www.example.org - Маяк», «[example.org] Маяк»
    t = re!(r"(?i)^\s*(\[\s*[\w.-]+\.\w{2,7}\s*\]|www\.[\w-]+\.\w{2,7}\s+[–—-]*|[\w-]+\.\w{2,7}\s+[–—-]\s)[\s.]*")
        .replace(&t, "")
        .into_owned();
    t = re!(r"(?i)\.(mkv|mp4|avi|m2ts|torrent)\s*$").replace(&t, "").into_owned();
    // Точки вместо пробелов — у сцены
    if t.matches('.').count() > t.trim().matches(' ').count() {
        t = t.replace('.', " ");
    }
    let t = re!(r"(?i)[\[(]\s*(US|UK|AU|NZ|(?:часть|part|chapter|глава)\s+\w+)\s*[\])]").replace_all(&t, " $1 ").into_owned();
    let picture = re!(
        r"(?i)\b(\d{3,4}[pi]|2160|1080|720|(web|bd|dvd|hd|tv|sat|cam|vhs|br)[- ]?(dl|rip|remux)|blu-?ray|remux|hevc|x26[45]|hdtv|4k|uhd)"
    );
    // «Хранители реки – 3 (2023)»: номер части, а не серии
    let t = re!(r"\s[-–—]\s+([2-9]\s*[\[(](?:19|20)\d\d)").replace(&t, " $1");
    // Канал, а не вторая серия второго сезона
    let t = re!(r"(?i)\b2[xх]2\b").replace_all(&t, " ").into_owned();
    // «Сезон: 1-7 из 7 / Серии: 1-151 из 151»: сколько всего сезонов — не про серии
    let t = re!(r"(?i)\b((?:сезоны?|seasons?)\s*[:#№]?\s*\d{1,2}(?:\s?[-–]\s?\d{1,2})?)\s*(?:из|із|of)\s*\d{1,2}(\s*(?:[/|,;(\[\])]|$))")
        .replace_all(&t, "$1$2")
        .into_owned();
    // «Dub (ТВ3)», «[…, BDRip] ТВ-3» — телеканал, а не третий сезон
    let t = re!(r"((?:\b(?:Dub|DUB|[MDA]VO|ДБ|[ПЛ][МДО])\b|\p{L}\s*\+)[^\[\]]{0,30}?|\b(?:19|20)\d\d[^\[\]]*\][^\[\]]*)\bТВ-?3\b")
        .replace_all(&t, "$1")
        .into_owned();
    let mut h = Heading {
        years: years(&t),
        special: re!(r"(?i)(^|[^+&,и\s]|[^+&,]\s)\s*\b(ova|oad|ова|sp|specials?|спецвыпуск\w*|спешл\w*|спэшл\w*|movie|фильм|gekijou?ban)\b")
            .is_match(&t),
        pack: re!(r"(?i)\b(дилогия|трилогия|квадрология|пенталогия|антология|коллекция|все части|collection|trilogy|duology|dilogy|quadrilogy|anthology)\b")
            .is_match(&t)
            || re!(r"[\[(]\s*((?:19|20)\d\d)\s*[\])]").captures_iter(&t).map(|c| c[1].to_string()).collect::<BTreeSet<_>>().len() > 1,
        alien: !picture.is_match(&t)
            && re!(r"(?i)\b(ost|soundtrack|саундтрек\w*|flac|mp3|lossless|fb2|epub|pdf|cbr|аудиокнига|манга|manga|ранобэ|комикс\w*|artbook|pc|gog|repack от|ps[2345]|xbox|apk)\b")
                .is_match(&t),
        ..Heading::default()
    };
    seasons(&t, &mut h);
    h.episodes = episodes(&t);
    names(&t, &mut h);
    h
}

fn names(t: &str, h: &mut Heading) {
    let mut bare = String::new();
    let mut inside = Vec::new();
    let mut depth = 0;
    for c in t.chars() {
        match c {
            '[' | '(' | '{' => {
                depth += 1;
                if depth == 1 {
                    bare.push(CUT);
                    inside.push(String::new());
                }
            }
            ']' | ')' | '}' => depth = (depth - 1).max(0),
            c if depth == 0 => bare.push(c),
            c => inside.last_mut().into_iter().for_each(|s| s.push(c)),
        }
    }
    // За годом и качеством — студии и языки, а не названия
    let mut closed = false;
    for raw in re!(r"\s/|/\s|\||\s\\\s").split(&bare) {
        let (name, with_word) = name(raw);
        let list = if closed { &mut h.maybe } else { &mut h.names };
        if name.chars().any(char::is_alphanumeric) && !re!(r"^(19|20)\d\d$").is_match(raw.trim_matches([CUT, ' '])) || list.is_empty() {
            list.push(name.clone());
        }
        h.maybe.extend(with_word);
        if let (first, Some(second)) = split_scripts(&name) {
            h.maybe.extend([first, second]);
        }
        closed |= year_or_quality(raw);
    }
    h.names.retain(|n| n.chars().any(char::is_alphanumeric));
    let words = |s: &&String| s.chars().any(char::is_alphabetic) && !year_or_quality(s);
    if h.names.is_empty() {
        // «[Группа][Название][05][1080P]»
        h.names = inside.iter().filter(words).map(|s| name(s).0).filter(|n| !n.is_empty()).collect();
        if h.names.len() > 1 {
            h.names.remove(0);
        }
    } else {
        // «Маяк (The Beacon) 2019»
        h.maybe.extend(inside.iter().filter(words).flat_map(|s| s.split(" / ")).map(|s| name(s).0).filter(|n| !n.is_empty()));
    }
}

fn year_or_quality(s: &str) -> bool {
    re!(r"(?i)\b(19\d\d|20[0-3]\d|\d{3,4}[pi]|(web|bd|dvd|hd|hdtv|tv|sat|cam)-?(dl|rip|remux)|blu-?ray|remux)").is_match(s)
}

/// Название из куска заголовка и ещё варианты, если граница спорная.
fn name(raw: &str) -> (String, Vec<String>) {
    let p = raw.trim_start_matches([CUT, ' ']);
    // Слова «сезон», «web», «complete» бывают и в названиях, поэтому сами по себе они не метки
    let marks = re!(r"(?ix)\x01 | \b(2160|1440|1080|720|576|540|480)[pi]\b
        | \b(4k|uhd|web-?(dl|rip)(rip)?|bd-?(rip|remux)|blu-?ray|hd-?tv(rip)?|hd-?rip|dvd-?(rip|scr|\d)|vhs-?rip|sat-?rip|tv-?rip|cam-?rip|telesync|remux|x26[45]|h\.?\ ?26[45]|hevc)\b
        | \b(?-i:WEB|BD|DVD|TS|CAM|MULTI|COMPLETE|REPACK|PROPER)\b
        | \bs\d{1,2}(\b|e\d|\s?-\s?s?\d) | \b\d{1,2}[xх]\d | \b(e|ep[\ .]?)\d{1,4}\b | \b(sp|specials?|спецвыпуск\w*)\s*\d{1,2}\b | \#\d | 第\s*\d | 全\s*\d
        | \b(сезоны?|сери[ияїй]|серії|seasons?|series|sezon|staffel|temporada|saison|stagione|episodes?|эпизоды?|выпуски?)\s*[:\#№]?\s*(\d|(перв|втор|трет|четв[её]рт|пят)\w+|one\b|two\b|three\b|four\b|five\b|[ivx]+\b)
        | \b\d{1,2}(\s*(,|-|–|и|&|and)\s*\d{1,2})*\s*(-?(й|я|ый|ой|ий)|st|nd|rd|th|ª|\.)?\s+(сезон|season|sezon|staffel|temporada|saison|stagione|сери|эпизод)
        | \b(первый|второй|третий|четв[её]ртый|пятый|шестой|финальный|последний|все)\s+(сезон|сери) | \b(first|second|third|fourth|fifth|sixth|final|last)\s+season\b
        | \b(the\s+)?complete\s+(series|season)\b | \bполный\s+(сериал|сезон)
        | \b(TV|ТВ)-?\d?\b | \s[-–—]\s+e?p?\d{1,4}(v\d)?(\s|\x01|~|-|$) | \s\d{1,4}[~–-]\d{1,4}\s*(\x01|$) | \s\d{2,4}\s*~\s*\d | \b(ova|oad|ова)\b");
    let trim = |n: &str| {
        let n = n.split_whitespace().collect::<Vec<_>>().join(" ");
        n.trim_matches([' ', '-', '–', '—', ',', '.', ':', '~', '+', '«', '»']).to_string()
    };
    let mark = marks.find(p);
    let mut end = mark.map_or(p.len(), |m| m.start());
    let mut more = Vec::new();
    // «Rainy Season 2 [1080p]»: слово из названия, а не метка
    if let Some(word) = mark.and_then(|m| re!(r"(?i)^(сезон|season|серия|серии|episode)\b").find(m.as_str())) {
        more.push(trim(&p[..end + word.end()]));
    }
    // Год последний: «Маяк 2049 2017»
    if let Some(y) = re!(r"\b(19|20)\d\d\b").find_iter(&p[..end]).filter(|m| m.start() > 0 && plausible(m.as_str())).last() {
        more.push(trim(&p[..y.end()]));
        end = y.start();
    }
    (trim(&p[..end]), more)
}

fn plausible(y: &str) -> bool {
    y.parse().is_ok_and(|y: i32| (1900..=2035).contains(&y))
}

/// Год или годы.
fn years(t: &str) -> Option<(i32, i32)> {
    // Год в скобках надёжнее: рядом с ним названия нет. «(1984, 2019, 2022)» — сборник
    let list = re!(r"[\[(]\s*((?:19|20)\d\d)(?:\s*[-–—,]\s*((?:19|20)\d\d))*\s*(?:г\.?)?\s*[,)\]]");
    if let Some(c) = list.captures(t).filter(|c| plausible(&c[1])) {
        let from = num(&c, 1)?;
        return Some((from, num(&c, 2).filter(|to| *to >= from).unwrap_or(from)));
    }
    // Иначе последний в заголовке: раньше может стоять число из названия
    let c = re!(r"\b((?:19|20)\d\d)(?:\s*[-–—]\s*((?:19|20)\d\d))?\b")
        .captures_iter(t)
        .filter(|c| c.get(0).is_some_and(|m| m.start() > 0) && plausible(&c[1]))
        // «2023-10-05» — дата раздачи, «1920x1080» — размер кадра
        .filter(|c| !c.get(0).is_some_and(|m| re!(r"^([-.]\d\d|[xх]\d)").is_match(&t[m.end()..])))
        .last()?;
    let from = num(&c, 1)?;
    Some((from, num(&c, 2).filter(|to| *to >= from).unwrap_or(from)))
}

/// «1-3», «1,2,3», «1 и 2», «1 to 3».
fn numbers(list: &str) -> BTreeSet<i32> {
    let all: Vec<i32> = re!(r"\d+").find_iter(list).filter_map(|m| m.as_str().parse().ok()).collect();
    match all[..] {
        [a, b] if a < b && b - a < 60 && re!(r"[-–~]|to|по").is_match(list) => (a..=b).collect(),
        _ => all.into_iter().collect(),
    }
}

fn seasons(t: &str, h: &mut Heading) {
    // S02, S01-03, S01-S03, S01+S02, S1-3E1-33
    for c in re!(r"(?i)\bS(\d{1,2}(?:(?:\s*[-–+,&]\s*S|-)\d{1,2}(?:\b|E))*)").captures_iter(t) {
        h.seasons.extend(numbers(&re!(r"(?i)\s*[-–]\s*S?").replace_all(&c[1], "-")));
    }
    for c in re!(r"(?i)\b(\d{1,2})[xх]\d{1,3}\b").captures_iter(t) {
        h.seasons.extend(num(&c, 1));
    }
    for c in
        re!(r"(?i)\b(?:сезоны?|seasons?|series|sezon|staffel|temporada|saison|stagione)\s*[:#№]?\s*(\d{1,2}\b(?:\s*(?:[-–,&+]|и|and|to|по)\s*\d{1,2}\b)*)").captures_iter(t)
    {
        let (Some(whole), Some(list)) = (c.get(0), c.get(1)) else { continue };
        // «2 сезон: 1-8 серии»: число после слова — не сезон
        if re!(r"\d(-?(й|ый|ой|ий|st|nd|rd|th))?\s*$").is_match(&t[..whole.start()]) {
            continue;
        }
        // «Сезон 1, 8 серий» и «Season 2 - 05»: последнее число уже про серии
        let mut list = list.as_str().to_string();
        let episode = re!(r"(?i)^\s*(сери|из|эпиз|of|ep)").is_match(&t[whole.end()..]) || re!(r"\s[-–]\s+0\d$").is_match(&list);
        if episode && let Some(m) = re!(r"^\d+(?:.*\d)?(\s*\D+\s*\d+)$").captures(&list).and_then(|c| c.get(1)) {
            list.truncate(m.start());
        }
        h.seasons.extend(numbers(&list));
    }
    for c in re!(r"(?i)\b(\d{1,2}(?:\s*(?:[-–,&+]|и|and)\s*\d{1,2})*)(?:-?(?:й|ый|ой|ий|st|nd|rd|th|ª|\.))?\s+(сезон\w*|seasons?|sezon|staffel|temporada|saison|stagione)\b")
        .captures_iter(t)
    {
        let list = numbers(&c[1]);
        // «3 сезона» — сколько их, а не какой
        let all = matches!(c[2].to_lowercase().as_str(), "сезона" | "сезонов") && list.len() == 1;
        match list.last() {
            Some(last) if all => h.seasons.extend(1..=*last),
            _ => h.seasons.extend(list),
        }
    }
    for c in re!(r"(?i)\b(\w+)\s+(?:сезон|season)\b|\b(?:сезон|season)\s*:?\s+(\p{L}+)").captures_iter(t) {
        let w = c.get(1).or(c.get(2)).map_or("", |m| m.as_str()).to_lowercase();
        let cardinal = ["", "one", "two", "three", "four", "five", "six"].iter().position(|x| *x == w).filter(|_| c.get(2).is_some());
        let roman = ["", "i", "ii", "iii", "iv", "v", "vi"].iter().position(|x| *x == w).filter(|_| c.get(2).is_some());
        let named = if w.starts_with(|c: char| c.is_ascii_digit()) { None } else { ordinal(&w) };
        h.seasons.extend(named.or(cardinal.or(roman).filter(|n| *n > 0).map(|n| n as i32)));
        h.last |= c.get(1).is_some() && matches!(w.as_str(), "final" | "last" | "финальный" | "последний");
    }
    for c in re!(r"\b(?:TV|ТВ|Тв|tv|тв)[- ]?(\d(?:\s*[-–,+&]\s*(?:(?:TV|ТВ)[- ]?)?\d\b)*)\b").captures_iter(t) {
        h.seasons.extend(numbers(&c[1].replace("TV-", "").replace("ТВ-", "")));
    }
    for c in re!(r"第\s*(\d|[一二三四五])\s*[期季]").captures_iter(t) {
        h.seasons.extend(num(&c, 1).or_else(|| "一二三四五".chars().position(|x| c[1].starts_with(x)).map(|i| i as i32 + 1)));
    }
    h.tv = re!(r"[\[(,+ ](TV|ТВ)[\]), +]|(?i:\b(все серии|сериал|мини-?сериал|мини-сериал|mini-?series|tv series)\b)").is_match(t);
    h.whole = h.seasons.is_empty() && re!(r"(?i)\b(complete series|все сезоны|полный сериал|the complete)\b").is_match(t);
}

fn episodes(t: &str) -> Span {
    let span = |c: Captures<'_>| {
        let a = num(&c, 1)?;
        let b = num(&c, 2).unwrap_or(a);
        (b >= a && !(1900..=2035).contains(&a)).then_some((a, b))
    };
    // S01E01-S02E05: серии двух сезонов одним промежутком не назвать
    if let Some(c) = re!(r"(?i)\bS(\d{1,2})E\d{1,4}\s*-\s*S(\d{1,2})E\d").captures(t)
        && c[1] != c[2]
    {
        return None;
    }
    // S01E05, S01E01-E08, S1-3E1-33, E05-E08
    let coded = re!(
        r"(?i)(?:\bS\d{1,2}(?:-S?\d{1,2})?[ ._-]*|\b)(?:E|EP)[ .]?(\d{1,4})(?:v\d)?(?:(?:\s*-\s*(?:S\d{1,2})?(?:E|EP)?|\+?E)(\d{1,4})\b)?"
    )
    .captures(t)
    .and_then(span);
    let crossed = || re!(r"(?i)\b\d{1,2}[xх](\d{1,3})(?:\s*-\s*(?:\d{1,2}[xх])?(\d{1,3}))?\b").captures(t).and_then(span);
    // «1-28 из 28», «Серии: 1-8», «1-8 серии», «[01-28]», «01 ~ 28»
    let ranged = || {
        [
            re!(r"(?i)\b(\d{1,4})\s*[-–~]\s*(\d{1,4})\s*(?:\(\d+\)\s*)?(?:из|із|з|of|/)\s*(?:\d|\?|[xхXХ])"),
            re!(r"(?i)\b(?:сери[ияїй]|серії|эпизоды?|выпуски?|episodes?|eps?)\s*[:#№]?\s*(\d{1,4})(?:\s*[-–~]\s*(\d{1,4}))?\b"),
            re!(r"(?i)\bс\s+(\d{1,4})\s+по\s+(\d{1,4})\b"),
            re!(r"(?i)\b(\d{1,4})\s*[-–~]\s*(\d{1,4})(?:-?[юя])?\s*(?:сері|сери|эпизод|выпуск|episodes)"),
            re!(r"[\[(]\s*(\d{1,4})\s*[-–~]\s*(\d{1,4})(?:v\d)?\s*(?:\+[^\])]*)?[\])]"),
            re!(r"\s[-–]\s+(\d{2,4})\s*[-–~]\s*(\d{2,4})(?:\s|$)"),
            re!(r"\s(\d{1,4})\s*~\s*(\d{1,4})(?:\s|$)"),
            re!(r"\p{L}\s(\d{1,4})[-–](\d{1,4})\s*(?:[\[(]|$)"),
        ]
        .into_iter()
        .find_map(|r| r.captures_iter(t).find_map(span))
    };
    // «28 из 28», «[5 из 12]» — вышло столько серий с первой
    let first_n = |list: [&regex::Regex; 3]| {
        let n = list.into_iter().find_map(|r| r.captures(t).and_then(|c| num(&c, 1)).filter(|n| *n > 0))?;
        Some((1, n))
    };
    let out_of = || {
        first_n([
            re!(r"(?i)\b(\d{1,4})\+\d+\s*(?:из|із|з|of)\s*\d"),
            re!(r"(?i)\b(\d{1,4})\s*(?:из|із|of)\s*(?:\d{1,4}\b|\?|[xхXХ])"),
            re!(r"[\[(]\s*(\d{1,3})\s*/\s*\d{1,3}\s*[\])]"),
        ])
    };
    let total = || {
        first_n([
            re!(r"(?i)\b(\d{1,4})\s+(?:серий|серії|серій|эпизод(?:а|ов)|выпуск(?:а|ов)|episodes|eps)\b"),
            re!(r"\b([234])\s+серии\b"),
            re!(r"全\s*(\d{1,4})\s*[話话集]"),
        ])
    };
    let single = || {
        [
            re!(r"(?i)\b(\d{1,4})(?:-?[юя])?\s+(?:серия|серія|эпизод|выпуск)\b"),
            re!(r"(?i)(?:#\s?|\b(?:sp|specials?|спецвыпуск\w*)\s*)(\d{1,4})\b"),
            re!(r"第\s*(\d{1,4})\s*[話话集回]"),
            re!(r"\s[-–—]\s+(\d{1,4})(?:v\d)?(?:\s*[\[(]|\s*$|\s+(?:END|FINAL|\d{3,4}p|WEB|BD|HD|DVD|[-–—]\s|[\[(]))"),
            re!(r"\[(\d{2,3})(?:v\d)?(?:\s?END)?\]"),
        ]
        .into_iter()
        .find_map(|r| r.captures_iter(t).find_map(span))
    };
    coded.or_else(crossed).or_else(ranged).or_else(out_of).or_else(single).or_else(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn head(t: &str) -> String {
        let h = heading(t);
        let span = |v: Span| v.map(|(a, b)| if a == b { a.to_string() } else { format!("{a}-{b}") }).unwrap_or_default();
        let seasons: Vec<String> = h.seasons.iter().map(i32::to_string).collect();
        format!("{}|{}|{}|{}", h.names.join(" + "), span(h.years), seasons.join(","), span(h.episodes))
    }

    #[test]
    fn headings() {
        let rows = [
            (
                "Станция Сайто / Saitou no Eki / Saito Station [TV-1] [28 из 28] [RUS(int), JAP+Sub] [2023, WEB-DL 1080p]",
                "Станция Сайто + Saitou no Eki + Saito Station|2023|1|1-28",
            ),
            (
                "Станция Сайто / Saitou no Eki [TV] [1-12 из 24] [2023, драма / комедия, WEB-DL] [720p]",
                "Станция Сайто + Saitou no Eki|2023||1-12",
            ),
            (
                "Тихий маяк / Quiet Beacon / Сезон: 1-5 / Серии: 1-62 из 62 (Иван Петров) [2008-2013, США, драма, BDRip 1080p] MVO (LostFilm)",
                "Тихий маяк + Quiet Beacon|2008-2013|1,2,3,4,5|1-62",
            ),
            (
                "Тихий маяк / Quiet Beacon / Сезон: 1-5 из 5 / Серии: 1-62 из 62 (Иван Петров) [2008-2013, США, драма, WEB-DLRip] Dub (ТВ-3)",
                "Тихий маяк + Quiet Beacon|2008-2013|1,2,3,4,5|1-62",
            ),
            (
                "Тихий маяк / Quiet Beacon / 1 сезон / 1-13 серии (13) / (Иван Петров) [2008, США, драма, BDRip 720p] ТВ3",
                "Тихий маяк + Quiet Beacon|2008|1|1-13",
            ),
            (
                "Тихий маяк / Quiet Beacon / Сезон: 1 / Серии: 1-13 (13) (Иван Петров) [2008, США, драма, BDRip 900p] (Голоса + ТВ3)",
                "Тихий маяк + Quiet Beacon|2008|1|1-13",
            ),
            ("Станция Сайто / Saitou no Eki [ТВ-3] [1-12 из 12] [2023, WEB-DL]", "Станция Сайто + Saitou no Eki|2023|3|1-12"),
            ("Тихий маяк / Quiet Beacon / Сезон 2, 8 серий [2010, WEBRip]", "Тихий маяк + Quiet Beacon|2010|2|1-8"),
            ("Тихий маяк / Quiet Beacon [S02] (2010) WEB-DL 1080p | Jaskier", "Тихий маяк + Quiet Beacon|2010|2|"),
            ("Тихий маяк / Quiet Beacon [01x01-08 из 08] (2010) WEB-DLRip", "Тихий маяк + Quiet Beacon|2010|1|1-8"),
            (
                "Тихий маяк (2 сезон: 1-8 серии из 10) / Quiet Beacon / 2010 / ЛМ (LostFilm) / WEBRip (1080p)",
                "Тихий маяк + Quiet Beacon|2010|2|1-8",
            ),
            ("Quiet.Beacon.S01E05.1080p.WEB-DL.H.264-GROUP", "Quiet Beacon||1|5"),
            ("Quiet.Beacon.S01E05E06.1080p.WEB-DL.H.264-GROUP", "Quiet Beacon||1|5-6"),
            ("Quiet.Beacon.S01-S05.COMPLETE.1080p.BluRay.x265", "Quiet Beacon||1,2,3,4,5|"),
            ("Quiet Beacon S03 2160p WEB-DL", "Quiet Beacon||3|"),
            ("[Group] Saitou no Eki - 05 (1080p) [ABCD1234].mkv", "Saitou no Eki|||5"),
            ("[Group] Saitou no Eki S2 - 05v2 [1080p][HEVC]", "Saitou no Eki||2|5"),
            ("[Group] Saitou no Eki (01-28) [BD 1080p][Batch]", "Saitou no Eki|||1-28"),
            ("[Group] Saitou no Eki 2nd Season [WEB 1080p]", "Saitou no Eki||2|"),
            ("[Group] Saitou no Eki - 01 ~ 28 [1080p]", "Saitou no Eki|||1-28"),
            ("[Группа][Saitou no Eki][05][1080P]", "Saitou no Eki|||5"),
            ("Маяк / The Beacon (2019) BDRip 1080p", "Маяк + The Beacon|2019||"),
            ("The.Beacon.2049.2017.2160p.UHD.BluRay.x265", "The Beacon 2049|2017||"),
            ("Сезон маяков / Beacon Season (2006) WEB-DL 1080p", "Сезон маяков + Beacon Season|2006||"),
            ("A Complete Web 2024 1080p WEB-DL", "A Complete Web|2024||"),
        ];
        let bad: Vec<String> =
            rows.iter().filter(|(t, want)| head(t) != *want).map(|(t, want)| format!("{t}\n  ждали {want}\n  вышло {}", head(t))).collect();
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }
}
