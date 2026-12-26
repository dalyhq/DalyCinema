//! Как человек пишет названия: опечатки, забытая раскладка, транслит.

use dalycinema_naming::{latin_key, name_key, normalize};

use super::heading::{heading, re};

const EN: &str = "`qwertyuiop[]asdfghjkl;'zxcvbnm,.";
const RU: &str = "ёйцукенгшщзхъфывапролджэячсмитьбю";

/// То же самое, набранное в другой раскладке: `cnfywbz` → `станция`, `ыфшещ` → `saito`.
pub fn other_layout(q: &str) -> String {
    let q = q.to_lowercase();
    let (from, to) = if q.chars().any(|c| RU.contains(c)) { (RU, EN) } else { (EN, RU) };
    q.chars().map(|c| from.chars().position(|x| x == c).and_then(|i| to.chars().nth(i)).unwrap_or(c)).collect()
}

const CYR: &str = "абвгдеёжзийклмнопрстуфхцчшщъыьэюяіїєґ";
const LAT: [&str; 37] = [
    "a", "b", "v", "g", "d", "e", "e", "zh", "z", "i", "y", "k", "l", "m", "n", "o", "p", "r", "s", "t", "u", "f", "kh", "ts", "ch", "sh",
    "shch", "", "y", "", "e", "yu", "ya", "i", "i", "ye", "g",
];

/// Русское название латиницей, как его набирают в заголовках раздач.
pub fn translit(s: &str) -> String {
    let one = |c: char| CYR.chars().position(|x| x == c).map_or_else(|| c.to_string(), |i| LAT[i].to_string());
    s.to_lowercase().chars().map(one).collect()
}

/// Обратно: `zvezda` → `звезда`. Мягкий знак и «э» не вернуть, но поиску хватает и близкого.
fn from_translit(s: &str) -> String {
    const LONG: [(&str, &str); 11] = [
        ("shch", "щ"),
        ("sch", "щ"),
        ("zh", "ж"),
        ("kh", "х"),
        ("ts", "ц"),
        ("ch", "ч"),
        ("sh", "ш"),
        ("yu", "ю"),
        ("ya", "я"),
        ("yo", "е"),
        ("ye", "е"),
    ];
    const ONE: [(&str, &str); 26] = [
        ("a", "а"),
        ("b", "б"),
        ("c", "к"),
        ("d", "д"),
        ("e", "е"),
        ("f", "ф"),
        ("g", "г"),
        ("h", "х"),
        ("i", "и"),
        ("j", "й"),
        ("k", "к"),
        ("l", "л"),
        ("m", "м"),
        ("n", "н"),
        ("o", "о"),
        ("p", "п"),
        ("q", "к"),
        ("r", "р"),
        ("s", "с"),
        ("t", "т"),
        ("u", "у"),
        ("v", "в"),
        ("w", "в"),
        ("x", "кс"),
        ("y", "ы"),
        ("z", "з"),
    ];
    LONG.iter().chain(&ONE).fold(s.to_lowercase(), |s, (lat, cyr)| s.replace(lat, cyr))
}

/// Что человек имел в виду: название отдельно, год и сезон отдельно.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Asked {
    pub text: String,
    pub year: Option<i32>,
    pub season: Option<i32>,
}

/// «сайто 2 сезон», «маяк 2014», забытая раскладка.
pub fn read(q: &str) -> Asked {
    let other = other_layout(q);
    let q = if odd(q) && !odd(&other) { &other } else { q };
    let h = heading(q);
    let year = h.years.map(|y| y.0);
    let season = h.seasons.first().copied();
    match h.names.into_iter().next() {
        Some(text) if year.is_some() || season.is_some() => Asked { text, year, season },
        _ => Asked { text: q.trim().to_string(), ..Asked::default() },
    }
}

/// Что спрашивать по очереди, пока не найдётся: понятое, как набрано, другая раскладка, другой алфавит.
pub fn attempts(q: &str) -> Vec<Asked> {
    let first = read(q);
    let plain = |text: String| Asked { text, ..Asked::default() };
    let moved = |text: String| Asked { text, ..first.clone() };
    let script = if first.text.chars().any(|c| c.is_ascii_alphabetic()) { from_translit(&first.text) } else { translit(&first.text) };
    let mut list = vec![first.clone()];
    for a in [plain(q.trim().to_string()), moved(other_layout(&first.text)), moved(script)] {
        if !a.text.is_empty() && list.iter().all(|x| x.text != a.text) {
            list.push(a);
        }
    }
    list
}

/// Чем спросить каталог, который опечаток не прощает, но понимает начала слов: другая раскладка и алфавит, слова
/// короче, без одного из слов. Ответ нужно проверить через [`far`]: он шире вопроса.
pub fn guesses(q: &str) -> Vec<String> {
    let all = attempts(q);
    let mut list: Vec<String> = all.iter().skip(1).map(|a| a.text.clone()).collect();
    let text = all.first().map_or("", |a| &a.text);
    let words: Vec<&str> = text.split_whitespace().collect();
    let cut = |keep: fn(usize) -> usize| {
        let short = |w: &&str| w.chars().take(keep(w.chars().count())).collect::<String>();
        words.iter().map(short).collect::<Vec<_>>().join(" ")
    };
    list.extend([cut(|n| n.min(3)), cut(|n| if n > 3 { n / 2 } else { n })]);
    if words.len() > 1 {
        list.push(words.concat());
        // Ошибка скорее в длинном слове
        let mut long: Vec<usize> = (0..words.len()).filter(|i| words[*i].chars().count() > 3).collect();
        long.sort_by_key(|i| std::cmp::Reverse(words[*i].chars().count()));
        list.extend(long.iter().take(3).map(|skip| {
            let rest = words.iter().enumerate().filter(|(i, _)| i != skip).map(|(_, w)| *w);
            rest.collect::<Vec<_>>().join(" ")
        }));
    }
    let mut seen = std::collections::HashSet::from([text.to_string()]);
    list.retain(|q| q.chars().count() > 1 && seen.insert(q.clone()));
    list
}

/// Таких слов не бывает: похоже, раскладка не та.
fn odd(s: &str) -> bool {
    let s = s.to_lowercase();
    let letters = s.chars().filter(|c| c.is_alphabetic()).count();
    let vowel = |c: char| "aeiouyаеёиоуыэюяіїє".contains(c);
    let vowels = s.chars().filter(|c| vowel(*c)).count();
    let crowd = s.split(|c: char| !c.is_alphabetic() || vowel(c)).any(|run| run.chars().count() > 4);
    // «Кы», «шы», «ь» в начале слова и знаки препинания внутри
    let wrong = re!(r"[гкхжшчщ]ы|\b[ьъы]|[a-z][;,\[\]][a-z]").is_match(&s);
    letters > 2 && (vowels * 5 < letters || crowd || wrong)
}

/// Расстояние с перестановкой соседних букв: самая частая опечатка считается за одну.
pub fn distance(a: &[char], b: &[char]) -> usize {
    let mut rows = vec![(0..=b.len()).collect::<Vec<_>>()];
    for i in 1..=a.len() {
        let mut row = vec![i];
        for j in 1..=b.len() {
            let same = usize::from(a[i - 1] != b[j - 1]);
            let mut d = (rows[i - 1][j] + 1).min(row[j - 1] + 1).min(rows[i - 1][j - 1] + same);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                d = d.min(rows[i - 2][j - 2] + 1);
            }
            row.push(d);
        }
        rows.push(row);
    }
    rows[a.len()][b.len()]
}

/// Сколько опечаток между запросом и названием; `None` — это не оно. Слово может быть не дописано.
pub fn typos(query: &str, name: &str) -> Option<usize> {
    let names: Vec<Vec<char>> = name.split_whitespace().map(|w| w.chars().collect()).collect();
    let mut total = 0;
    let mut words = 0;
    for w in query.split_whitespace() {
        let w: Vec<char> = w.chars().collect();
        let allowed = match w.len() {
            0..=3 => 0,
            4..=7 => 1,
            _ => 2,
        };
        let best = names.iter().map(|n| distance(&w, n).min(distance(&w, &n[..n.len().min(w.len())]))).min()?;
        if best > allowed {
            return None;
        }
        total += best;
        words += 1;
    }
    (words > 0).then_some(total)
}

/// Насколько названия далеки от запроса; `None` — это не оно. Прощает опечатки, пробелы не на месте и чужой алфавит.
pub fn far(query: &str) -> impl Fn(&str) -> Option<usize> {
    let (plain, key, latin) = (normalize(query), name_key(query), latin_key(query));
    move |name| {
        [typos(&plain, &normalize(name)), close(&key, &name_key(name)).map(|d| d + 1), close(&latin, &latin_key(name)).map(|d| d + 2)]
            .into_iter()
            .flatten()
            .min()
    }
}
/// Название целиком или его начало.
fn close(a: &str, b: &str) -> Option<usize> {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let d = distance(&a, &b[..b.len().min(a.len())]).min(distance(&a, &b));
    (a.len() > 3 && d <= a.len() / 6).then_some(d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layouts() {
        assert_eq!(other_layout("Cnfywbz"), "станция");
        assert_eq!(other_layout("ыфшещ"), "saito");
    }

    #[test]
    fn what_was_meant() {
        let asked = |q: &str| {
            let a = read(q);
            (a.text, a.year, a.season)
        };
        for (q, text, year, season) in [
            ("станция сайто 2 сезон", "станция сайто", None, Some(2)),
            ("сезон 2 станция сайто", "сезон 2 станция сайто", None, None),
            ("Saito Station s02", "Saito Station", None, Some(2)),
            ("маяк 2014", "маяк", Some(2014), None),
            ("маяк (2014)", "маяк", Some(2014), None),
            ("порт 2049", "порт 2049", None, None),
            ("1931", "1931", None, None),
            ("cnfywbz cfqnj 2 ctpjy", "станция сайто", None, Some(2)),
            ("bynthcntkkfh", "интерстеллар", None, None),
            ("vfzr", "маяк", None, None),
            ("ыфшещ ыефешщт", "saito station", None, None),
            ("ьфкмуд", "marvel", None, None),
            ("O'Malley", "O'Malley", None, None),
            ("сезон дождей", "сезон дождей", None, None),
            ("взгляд", "взгляд", None, None),
            ("xxx", "xxx", None, None),
        ] {
            assert_eq!(asked(q), (text.to_string(), year, season), "{q}");
        }
        let all = |q: &str| attempts(q).into_iter().map(|a| a.text).collect::<Vec<_>>();
        assert_eq!(all("zvezda 2014"), ["zvezda", "zvezda 2014", "ямуявф", "звезда"]);
        assert_eq!(all("маяк"), ["маяк", "vfzr", "mayak"]);
        assert!(all("  ").is_empty() || all("  ") == [""]);
    }

    #[test]
    fn wider_questions() {
        assert_eq!(guesses("станцыя сайто"), ["cnfywsz cfqnj", "stantsyya sayto", "ста сай", "ста са", "станцыясайто", "сайто", "станцыя"]);
        assert_eq!(guesses("кот"), ["rjn", "kot"]);
    }

    #[test]
    fn closeness() {
        for (q, name) in [
            ("станциясайто", "Станция Сайто"),
            ("стан ция сайто", "Станция Сайто"),
            ("stantsiya saito", "Станция Сайто"),
            ("сайто но эки", "Saitou no Eki"),
            ("еж", "Ёж"),
            ("ночнойэкспрес", "Ночной экспресс"),
            ("маяк 2 возвращение", "Маяк II: Возвращение"),
        ] {
            assert!(far(q)(name).is_some(), "{q}");
        }
        for (q, name) in [("ночной поезд", "Ночной экспресс"), ("маяк", "Барак"), ("кот", "Скот"), ("станок", "Станция Сайто")]
        {
            assert_eq!(far(q)(name), None, "{q}");
        }
    }

    #[test]
    fn misprints() {
        let name = "станция сайто";
        assert_eq!(typos("стнация", name), Some(1));
        assert_eq!(typos("станцыя сайт", name), Some(1));
        assert_eq!(typos("сатнци", name), Some(1));
        assert_eq!(typos("кот", name), None);
        assert_eq!(typos("станок", name), None);
        assert_eq!(typos("", name), None);
    }
}
