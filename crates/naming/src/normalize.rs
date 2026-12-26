//! Приведение названий к общему виду и мера похожести.

use std::collections::HashSet;

use unicode_normalization::UnicodeNormalization;

/// Название для сравнения: строчные буквы, ё → е, без пунктуации и диакритики, римские цифры → арабские,
/// без начального артикля. Кириллица остаётся кириллицей.
pub fn normalize(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.nfc().flat_map(char::to_lowercase) {
        match c {
            'ё' => out.push('е'),
            '&' => out.push_str(" and "),
            // Апостроф склеивает: «Ocean's» = «Oceans»
            '\'' | '’' | '`' | 'ʼ' => {}
            c if is_cyrillic(c) => out.push(c),
            c if c.is_alphanumeric() => {
                out.extend(std::iter::once(c).nfd().filter(|d| d.is_alphanumeric()));
            }
            _ => out.push(' '),
        }
    }
    let mut words: Vec<&str> = out.split_whitespace().collect();
    if words.len() > 1 && matches!(words[0], "the" | "a" | "an") {
        words.remove(0);
    }
    if words.len() > 1 && words.last() == Some(&"the") {
        words.pop();
    }
    let last = words.len().saturating_sub(1);
    let words: Vec<&str> = words.iter().enumerate().map(|(i, w)| roman(w, i > 0 && i == last).unwrap_or(w)).collect();
    words.join(" ")
}

pub(crate) fn is_cyrillic(c: char) -> bool {
    ('\u{0400}'..='\u{052F}').contains(&c)
}

/// Римская цифра → арабская. Однобуквенные «I», «V», «X» — только последним словом: «Рокки V», но «V значит вендетта».
fn roman(w: &str, last: bool) -> Option<&'static str> {
    Some(match w {
        "ii" => "2",
        "iii" => "3",
        "iv" => "4",
        "vi" => "6",
        "vii" => "7",
        "viii" => "8",
        "ix" => "9",
        "xi" => "11",
        "xii" => "12",
        "xiii" => "13",
        "i" if last => "1",
        "v" if last => "5",
        "x" if last => "10",
        _ => return None,
    })
}

/// Заголовок с чужого сайта в обычном виде: без спецсимволов HTML, полноширинных цифр, невидимых знаков
/// и латинских букв внутри русских слов («Cезон», «1080р»).
pub fn tidy(s: &str) -> String {
    let mut s = s.to_string();
    for (from, to) in
        [("&amp;", "&"), ("&quot;", "\""), ("&#039;", "'"), ("&#39;", "'"), ("&laquo;", "«"), ("&raquo;", "»"), ("&nbsp;", " ")]
    {
        s = s.replace(from, to);
    }
    let mut plain = String::with_capacity(s.len());
    for c in s.nfc() {
        match c {
            '\u{200b}'..='\u{200f}' | '\u{feff}' | '\u{ad}' => {}
            // Полная ширина и римские цифры одним знаком: «１０８０», «Ⅱ»
            '\u{ff01}'..='\u{ff5e}' | 'Ⅰ'..='Ⅿ' | '\u{3000}' | '\u{a0}' => plain.extend(std::iter::once(c).nfkc()),
            c => plain.push(c),
        }
    }
    let mut out = String::with_capacity(plain.len());
    let mut word = String::new();
    for c in plain.chars() {
        if c.is_alphanumeric() {
            word.push(c);
        } else {
            out.push_str(&one_script(&word));
            word.clear();
            out.push(c);
        }
    }
    out + &one_script(&word)
}

/// Похожие буквы другого алфавита внутри слова — под большинство.
fn one_script(word: &str) -> String {
    const LAT: &str = "ABCEHKMOPTXaceopxy";
    const CYR: &str = "АВСЕНКМОРТХасеорху";
    let cyr = word.chars().filter(|c| is_cyrillic(*c)).count();
    let lat = word.chars().filter(char::is_ascii_alphabetic).count();
    let swap = |from: &str, to: &str| -> Option<String> {
        word.chars()
            .map(|c| match from.chars().position(|f| f == c) {
                Some(i) => to.chars().nth(i),
                None => Some(c),
            })
            .collect()
    };
    // «1080р» — русская «р» после цифр
    let height = word.strip_suffix('р').is_some_and(|n| n.len() > 2 && n.bytes().all(|b| b.is_ascii_digit()));
    let fixed = match (cyr, lat) {
        _ if height => swap(CYR, LAT),
        (0, _) | (_, 0) => None,
        _ if cyr >= lat => swap(LAT, CYR).filter(|w| !w.chars().any(|c| c.is_ascii_alphabetic())),
        _ => swap(CYR, LAT).filter(|w| !w.chars().any(is_cyrillic)),
    };
    fixed.unwrap_or_else(|| word.to_string())
}

/// Число словом или римскими цифрами.
fn number(w: &str) -> Option<&str> {
    const WORDS: [&[&str]; 13] = [
        &[],
        &[],
        &["два", "две", "two", "дві"],
        &["три", "three"],
        &["четыре", "four", "чотири"],
        &["пять", "five"],
        &["шесть", "six", "шість"],
        &["семь", "seven", "сім"],
        &["восемь", "eight", "вісім"],
        &["девять", "nine"],
        &["десять", "ten"],
        &["одиннадцать", "eleven"],
        &["двенадцать", "twelve"],
    ];
    const DIGITS: [&str; 13] = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12"];
    if w.bytes().all(|b| b.is_ascii_digit()) {
        return Some(w);
    }
    roman(w, true).or_else(|| WORDS.iter().position(|l| l.contains(&w)).map(|i| DIGITS[i]))
}

/// Порядковое числительное: «второй», «second», «2nd», «2-й» → 2.
pub fn ordinal(w: &str) -> Option<i32> {
    const STEMS: [&[&str]; 10] = [
        &["перв", "перш", "first"],
        &["втор", "second"],
        &["трет", "third"],
        &["четверт", "четвёрт", "fourth"],
        &["пят", "fifth"],
        &["шест", "sixth"],
        &["седьм", "сьом", "seventh"],
        &["восьм", "eighth"],
        &["девят", "ninth"],
        &["десят", "tenth"],
    ];
    let w = w.to_lowercase();
    let digits = w.trim_end_matches(|c: char| !c.is_ascii_digit());
    if let Ok(n) = digits.parse()
        && w[digits.len()..].trim_start_matches('-').chars().count() <= 2
    {
        return Some(n);
    }
    // Русское «другой» — не «второй»
    if ["другий", "друга", "друге"].contains(&w.as_str()) {
        return Some(2);
    }
    // «Пять» и «второстепенный» — не порядковые
    let ending = |rest: &str| ["ый", "ий", "ой", "ая", "ья", "я", "а", "ое", "ье", "ю", "ую", "ого", ""].contains(&rest);
    let i = STEMS.iter().position(|l| l.iter().any(|s| w.strip_prefix(s).is_some_and(|r| ending(r) && (s.is_ascii() == r.is_empty()))))?;
    Some(i as i32 + 1)
}

const PART: &[&str] = &["часть", "частина", "глава", "фильм", "том", "part", "chapter", "volume", "vol", "pt", "cour", "episode", "эпизод"];

/// Слова названия без того, в чём расходятся площадки: союзов, артиклей, «часть» и «part», записи чисел.
pub fn name_words(s: &str) -> Vec<String> {
    let n = normalize(s);
    let words: Vec<&str> = n.split(' ').filter(|w| !w.is_empty()).collect();
    let digits = |w: &str| !w.is_empty() && w.bytes().all(|b| b.is_ascii_digit());
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let (w, next, first, last) = (words[i], words.get(i + 1).copied(), i == 0, i + 1 == words.len());
        i += 1;
        // «Часть вторая», «Part II», «вторая часть». «Часть чего-то» — обычное слово
        let numbered = |w: &str| number(w).or(if w == "1" || w == "one" || w == "одна" { Some("1") } else { None }).map(str::to_string);
        let part = if PART.contains(&w) && !first {
            next.and_then(|n| numbered(n).or_else(|| ordinal(n).map(|n| n.to_string())))
        } else if next.is_some_and(|n| PART.contains(&n)) && !first {
            ordinal(w).map(|n| n.to_string())
        } else {
            None
        };
        if let Some(n) = part {
            i += 1;
            if n != "1" {
                out.push(n);
            }
            continue;
        }
        let after_number = out.last().is_some_and(|l| digits(l));
        if !last && !first && matches!(w, "and" | "n" | "и" | "й" | "і" | "та" | "the" | "a" | "an" | "et" | "und")
            || after_number && matches!(w, "й" | "я" | "ый" | "ой" | "ий" | "ая")
            || matches!(w, "no" | "номер") && next.is_some_and(digits)
        {
            continue;
        }
        // «Участок No5»
        if let Some(n) = w.strip_prefix("no").filter(|n| digits(n)) {
            out.push(n.to_string());
            continue;
        }
        out.push(number(w).unwrap_or(w).to_string());
    }
    // «Рокки 1» — это «Рокки»
    if out.len() > 1 && out.last().is_some_and(|l| l == "1") {
        out.pop();
    }
    out
}

/// Ключ, по которому сравниваются названия раздачи и тайтла: одинаковый у «Кот & Пёс» и «Кот и пес»,
/// «Рокки II», «Рокки 2» и «Рокки. Часть вторая».
pub fn name_key(s: &str) -> String {
    plain_letters(&name_words(s).concat()).replace('й', "и").replace('ъ', "")
}
/// Буквы, которые нормализация не раскладывает на основу и значок.
fn plain_letters(s: &str) -> String {
    [('ı', "i"), ('ł', "l"), ('ø', "o"), ('đ', "d"), ('ß', "ss"), ('æ', "ae"), ('œ', "oe")]
        .iter()
        .fold(s.to_string(), |s, (a, b)| s.replace(*a, b))
}

/// Ключ для транслита и ромадзи: «Дачники возвращаются» и «Dachniki vozvrashchayutsya», «Ōkami», «Ookami» и «Okami».
pub fn latin_key(s: &str) -> String {
    let words: Vec<String> = plain_letters(&normalize(s))
        .split(' ')
        .enumerate()
        .filter(|(i, w)| *i == 0 || !matches!(*w, "and" | "и" | "i"))
        .map(|(_, w)| w)
        .map(|w| w.strip_prefix("no").filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())).unwrap_or(w).to_string())
        .collect();
    let t = skeleton(&words.concat()).replace("io", "e");
    let c: Vec<char> = t.chars().collect();
    let mut out = String::with_capacity(t.len());
    for (i, ch) in c.iter().enumerate() {
        let vowel = |c: Option<&char>| c.is_some_and(|c| "aeiou".contains(*c));
        // Долгая «о»: ou, oo, oh
        if out.ends_with('o') && (matches!(ch, 'o' | 'u') || *ch == 'h' && !vowel(c.get(i + 1))) {
            continue;
        }
        out.push(*ch);
    }
    out
}

/// Похожесть названий от 0 до 1. Понимает транслит («Tenet» и «Тенет»), порядок слов и опечатки;
/// разные номера частей («Рокки 2» и «Рокки 3») сильно снижают оценку.
pub fn similarity(a: &str, b: &str) -> f32 {
    let (na, nb) = (normalize(a), normalize(b));
    if na.is_empty() || nb.is_empty() {
        return 0.0;
    }
    if na == nb {
        return 1.0;
    }
    let mut score = compare(&na, &nb);
    let mixed = na.chars().any(is_cyrillic) != nb.chars().any(is_cyrillic);
    if mixed {
        // Транслит неоднозначен, поэтому полного совпадения не бывает
        score = score.max(compare(&skeleton(&na), &skeleton(&nb)) * 0.96);
    }
    let numbers = |s: &str| -> Vec<String> {
        let mut v: Vec<String> = s
            .split(' ')
            .filter(|w| w.chars().all(|c| c.is_ascii_digit()))
            .map(|w| w.trim_start_matches('0').to_string())
            // «Рокки» и «Рокки 1» — одно и то же
            .filter(|w| w != "1")
            .collect();
        v.sort();
        v
    };
    if numbers(&na) != numbers(&nb) {
        score *= 0.65;
    }
    score.clamp(0.0, 0.99)
}

fn compare(a: &str, b: &str) -> f32 {
    if a == b {
        return 1.0;
    }
    let chars = dice(a, b);
    // Слова без учёта порядка: «Матрица Перезагрузка» и «Перезагрузка Матрица»
    let (wa, wb): (HashSet<&str>, HashSet<&str>) = (a.split(' ').collect(), b.split(' ').collect());
    let common = wa.intersection(&wb).map(|w| w.chars().count()).sum::<usize>() as f32;
    let total = |s: &HashSet<&str>| s.iter().map(|w| w.chars().count()).sum::<usize>() as f32;
    let (ta, tb) = (total(&wa), total(&wb));
    let words = 2.0 * common / (ta + tb).max(1.0);
    // Одно название — начало другого («Дюна» и «Дюна Часть вторая»): похоже, но не то же самое
    let inside = common / ta.min(tb).max(1.0);
    chars.max(words).max(inside * 0.7)
}

/// Коэффициент Дайса по парам букв (без пробелов, чтобы «Spider Man» = «Spiderman»).
fn dice(a: &str, b: &str) -> f32 {
    let pairs = |s: &str| -> Vec<(char, char)> {
        let c: Vec<char> = s.chars().filter(|c| *c != ' ').collect();
        let mut v: Vec<(char, char)> = c.windows(2).map(|w| (w[0], w[1])).collect();
        v.sort_unstable();
        v
    };
    let (pa, pb) = (pairs(a), pairs(b));
    if pa.is_empty() || pb.is_empty() {
        return 0.0;
    }
    let (mut i, mut j, mut same) = (0, 0, 0usize);
    while i < pa.len() && j < pb.len() {
        match pa[i].cmp(&pb[j]) {
            std::cmp::Ordering::Equal => {
                same += 1;
                i += 1;
                j += 1;
            }
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
        }
    }
    2.0 * same as f32 / (pa.len() + pb.len()) as f32
}

/// Грубая латинская запись, в которой сходятся разные системы транслита.
fn skeleton(s: &str) -> String {
    let mut t = String::with_capacity(s.len());
    for c in s.chars() {
        let part: &str = match c {
            'а' => "a",
            'б' => "b",
            'в' => "v",
            'г' | 'ґ' => "g",
            'д' => "d",
            'е' | 'э' | 'є' => "e",
            'ж' => "zh",
            'з' => "z",
            'и' | 'й' | 'ы' | 'і' | 'ї' => "i",
            'к' => "k",
            'л' => "l",
            'м' => "m",
            'н' => "n",
            'о' => "o",
            'п' => "p",
            'р' => "r",
            'с' => "s",
            'т' => "t",
            'у' => "u",
            'ф' => "f",
            'х' => "h",
            'ц' => "c",
            'ч' => "ch",
            'ш' => "sh",
            'щ' => "sh",
            'ъ' | 'ь' => "",
            'ю' => "iu",
            'я' => "ia",
            _ => {
                t.push(c);
                continue;
            }
        };
        t.push_str(part);
    }
    for (from, to) in [
        ("shch", "sh"),
        ("sch", "sh"),
        ("kh", "h"),
        ("ts", "c"),
        ("ck", "k"),
        ("ph", "f"),
        ("x", "ks"),
        ("y", "i"),
        ("j", "i"),
        ("w", "v"),
        ("q", "k"),
        ("ii", "i"),
    ] {
        t = t.replace(from, to);
    }
    let mut out = String::with_capacity(t.len());
    for c in t.chars() {
        if c.is_ascii_digit() || !out.ends_with(c) {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes() {
        for (a, b) in [
            ("Ёлки", "елки"),
            ("The Matrix", "matrix"),
            ("Matrix, The", "matrix"),
            ("Rocky IV", "rocky 4"),
            ("Рокки V", "рокки 5"),
            ("V for Vendetta", "v for vendetta"),
            ("Ocean's Eleven", "oceans eleven"),
            ("Amélie", "amelie"),
            ("Йога", "йога"),
            ("Tom & Jerry", "tom and jerry"),
            ("S.W.A.T.", "s w a t"),
            ("", ""),
        ] {
            assert_eq!(normalize(a), b, "{a}");
        }
    }

    #[test]
    fn keys() {
        for (a, b) in [
            ("Кот & Пёс", "Кот и Пес"),
            ("Cat & Dog", "Cat and Dog"),
            ("Рокки II", "Рокки. Часть вторая"),
            ("Rocky: Part Two", "Rocky 2"),
            ("Рокки, часть 1", "Рокки"),
            ("Семь ветров", "7 ветров"),
            ("Участок №5", "Участок No5"),
            ("99-й город", "99 город"),
            ("Маяк: Вторая часть", "маяк 2"),
            ("O’Malley's Garage", "OMalleys Garage"),
        ] {
            assert_eq!(name_key(a), name_key(b), "{a} = {b}");
            assert_eq!(name_key(&normalize(a)), name_key(a), "{a}");
        }
        for (a, b) in [("Рокки", "Рокки 2"), ("План А", "План"), ("Часть тебя", "Тебя"), ("Пятый", "Пять"), ("Дважды два", "Дважды три")]
        {
            assert_ne!(name_key(a), name_key(b), "{a} ≠ {b}");
        }
        for (a, b) in [
            ("Дачники возвращаются", "Dachniki vozvrashchayutsya"),
            ("Тихий маяк", "Tikhij mayak"),
            ("Кот & Пёс", "Kot i pyos"),
            ("Sarı Liman", "Sari Liman"),
            ("Ōkami Shōnen Rō", "Ookami Shounen Rou"),
            ("Ōkami Shōnen Rō", "Ohkami Shohnen Roh"),
            ("Сайто но эки", "Saitou no Eki"),
        ] {
            assert_eq!(latin_key(a), latin_key(b), "{a} = {b}");
        }
    }

    #[test]
    fn tidies() {
        for (a, b) in [
            ("Cезон 1080р", "Сезон 1080p"),
            ("ВDRip", "BDRip"),
            ("Кот &amp; Пёс", "Кот & Пёс"),
            ("１０８０ｐ Ⅱ", "1080p II"),
            ("и\u{306}ога\u{200b}", "йога"),
            ("Участок №5", "Участок №5"),
            ("RUSлан", "RUSлан"),
        ] {
            assert_eq!(tidy(a), b, "{a}");
        }
        assert_eq!(
            ["Второй", "second", "2nd", "2-й", "третья", "другий", "пять", "другой"].map(ordinal),
            [Some(2), Some(2), Some(2), Some(2), Some(3), Some(2), None, None]
        );
    }

    #[test]
    fn similar_and_not() {
        for (a, b) in [
            ("Наруто", "Naruto"),
            ("Тенет", "Tenet"),
            ("Стражи Галактики", "Стражи галактики."),
            ("Человек-паук", "Человек паук"),
            ("Spider-Man", "Spiderman"),
            ("Rocky II", "Rocky 2"),
            ("Щелкунчик", "Shchelkunchik"),
            ("Приключения Шурика", "Priklyucheniya Shurika"),
        ] {
            let s = similarity(a, b);
            assert!(s > 0.8, "{a} ~ {b}: {s}");
        }
        for (a, b) in [
            ("Рокки 2", "Рокки 3"),
            ("Дюна", "Дюна: Часть вторая"),
            ("Матрица", "Начало"),
            ("Alien", "Aliens vs Predator"),
            ("", "Матрица"),
        ] {
            let s = similarity(a, b);
            assert!(s < 0.75, "{a} !~ {b}: {s}");
        }
    }
}
