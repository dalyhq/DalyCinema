//! Фразы сервера на языке человека. Лежат в `locales/<код>/server.json`; новый язык — новая папка, код не меняется.
//!
//! Чего в языке нет, то говорим по-английски, а чего нет и там — по-русски.

use std::{collections::HashMap, fmt::Display, sync::LazyLock};

use axum::http::{HeaderMap, header::ACCEPT_LANGUAGE};
use serde_json::Value;

// FILES — код языка и его server.json
include!(concat!(env!("OUT_DIR"), "/locales.rs"));

/// Фразы под полными ключами: `home.continue`.
type Phrases = HashMap<String, String>;
static ALL: LazyLock<HashMap<&str, Phrases>> = LazyLock::new(|| FILES.iter().map(|(code, text)| (*code, phrases(code, text))).collect());

fn phrases(code: &str, text: &str) -> Phrases {
    fn walk(at: &str, v: Value, all: &mut Phrases) {
        match v {
            Value::Object(o) => o.into_iter().for_each(|(k, v)| walk(&if at.is_empty() { k } else { format!("{at}.{k}") }, v, all)),
            Value::String(s) => drop(all.insert(at.into(), s)),
            _ => {}
        }
    }
    let mut all = Phrases::new();
    match serde_json::from_str(text) {
        Ok(v) => walk("", v, &mut all),
        Err(e) => tracing::error!(language = code, error = %e, "cannot read the phrases"),
    }
    all
}

/// Язык, на котором сервер умеет говорить.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lang(&'static str);
impl Lang {
    pub const RU: Self = Self("ru");
    pub const EN: Self = Self("en");

    /// Язык по коду: сперва точно такой, потом без уточнений — `pt-BR`, затем `pt`.
    pub fn find(code: &str) -> Option<Self> {
        let mut code = code.trim().replace('_', "-");
        loop {
            if let Some(f) = FILES.iter().find(|f| f.0.eq_ignore_ascii_case(&code)) {
                return Some(Self(f.0));
            }
            code.truncate(code.rfind('-')?);
        }
    }
    pub fn code(self) -> &'static str {
        self.0
    }

    /// Фраза без подстановок. Ключ пишется прямо в вызове: так тест найдёт его в словаре.
    pub fn say(self, key: &'static str) -> &'static str {
        self.look(key).unwrap_or(key)
    }
    /// Фраза с подстановками: `lang.fill("guest.name", &[("n", &7)])`.
    pub fn fill(self, key: &'static str, with: &[(&str, &dyn Display)]) -> String {
        fill(self.say(key), with)
    }
    /// Число со словом: формы записаны через черту — `{n} фильм | {n} фильма | {n} фильмов`.
    pub fn count(self, key: &'static str, n: i64) -> String {
        let forms: Vec<&str> = self.say(key).split('|').map(str::trim).collect();
        fill(forms[form(self.0, forms.len(), n)], &[("n", &n)])
    }
    /// То же для ключа, который складывается на ходу: такой фразы может и не быть.
    pub fn look(self, key: &str) -> Option<&'static str> {
        [self, Self::EN, Self::RU].into_iter().find_map(|l| l.own(key))
    }
    /// Только на этом языке, без замены другим.
    pub fn own(self, key: &str) -> Option<&'static str> {
        ALL.get(self.0)?.get(key).map(String::as_str)
    }
}

/// Какая из форм слова идёт к числу: две — «один и остальные», три — как в славянских языках.
fn form(code: &str, forms: usize, n: i64) -> usize {
    let (one, ten, hundred) = (n == 1, n % 10, n % 100);
    let few = (2..=4).contains(&ten) && !(12..=14).contains(&hundred);
    match forms {
        0 | 1 => 0,
        2 => usize::from(!one),
        _ if matches!(code, "pl" | "cs" | "sk") => {
            if one {
                0
            } else if few {
                1
            } else {
                2
            }
        }
        _ if ten == 1 && hundred != 11 => 0,
        _ => {
            if few {
                1
            } else {
                2
            }
        }
    }
}

/// Фразы раздела на всех языках: код внутри раздела и сама фраза.
pub fn every(of: &str) -> impl Iterator<Item = (&'static str, &'static str)> {
    let start = format!("{of}.");
    ALL.values().flat_map(|p| p.iter()).filter_map(move |(k, v)| Some((k.strip_prefix(start.as_str())?, v.as_str())))
}

/// Язык сайта или приложения: первый знакомый из списка, который прислал браузер или устройство.
/// Знакомых в списке нет — английский; языка не назвали вовсе — русский.
pub fn lang(h: &HeaderMap) -> Lang {
    let list = h.get(ACCEPT_LANGUAGE).and_then(|v| v.to_str().ok()).unwrap_or_default().trim();
    let known = list.split(',').find_map(|l| Lang::find(l.split(';').next()?));
    known.unwrap_or(if matches!(list, "" | "*") { Lang::RU } else { Lang::EN })
}

/// Ставит значения на места `{имя}`. За один проход: скобки внутри самих значений ничего не значат.
pub fn fill(text: &str, with: &[(&str, &dyn Display)]) -> String {
    let mut out = String::new();
    let mut parts = text.split('{');
    out += parts.next().unwrap_or_default();
    for part in parts {
        match part.split_once('}').and_then(|(name, rest)| Some((with.iter().find(|w| w.0 == name)?.1, rest))) {
            Some((value, rest)) => out += &format!("{value}{rest}"),
            None => {
                out.push('{');
                out += part;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use std::{collections::BTreeSet, fs, path::Path};

    use regex::Regex;

    use super::*;

    /// Подстановки фразы.
    fn places(text: &str) -> BTreeSet<&str> {
        text.split('{').skip(1).filter_map(|p| p.split_once('}')).map(|p| p.0).collect()
    }

    /// Чем файл языка не годится. `whole` — должно быть переведено всё.
    fn faults(text: &str, whole: bool) -> Vec<String> {
        if let Err(e) = serde_json::from_str::<Value>(text) {
            return vec![format!("not a JSON file: {e}")];
        }
        let (main, own) = (&ALL["ru"], phrases("test", text));
        let mut faults: Vec<String> = Vec::new();
        for (key, text) in &own {
            match main.get(key) {
                None => faults.push(format!("{key}: there is no such phrase in ru")),
                Some(m) if !places(text).is_subset(&places(m)) => faults.push(format!("{key}: only {:?} can be used here", places(m))),
                Some(m) if whole && places(text) != places(m) => faults.push(format!("{key}: must use {:?}", places(m))),
                Some(_) => {}
            }
        }
        if whole {
            faults.extend(main.keys().filter(|k| !own.contains_key(*k)).map(|k| format!("{k}: not translated")));
        }
        faults.sort();
        faults
    }

    #[test]
    fn every_language_fits() {
        for (code, text) in FILES {
            let faults = faults(text, ["ru", "en", "uk"].contains(code));
            assert!(faults.is_empty(), "locales/{code}/server.json:\n{}", faults.join("\n"));
        }
        assert!(["ru", "en", "uk"].iter().all(|l| ALL.contains_key(l)));
        // Новый язык может быть переведён не весь, но чужого в нём быть не должно
        assert!(faults(r#"{"home": {"continue": "Dalej", "liked": "Podobało ci się"}}"#, false).is_empty());
        assert_eq!(faults(r#"{"home": {"kontynuuj": "Dalej", "liked": "{nazwa}"}}"#, false).len(), 2);
        assert_eq!(faults("{", false).len(), 1);
    }

    /// Каждая фраза, которую спрашивает код, есть, и подстановки ей дают те, что нужны.
    #[test]
    fn code_asks_for_known_phrases() {
        fn read(dir: &Path, all: &mut Vec<String>) {
            for e in fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()) {
                if e.is_dir() {
                    read(&e, all);
                } else if e.extension().is_some_and(|x| x == "rs") && !e.ends_with("say.rs") {
                    all.push(fs::read_to_string(e).unwrap());
                }
            }
        }
        let mut files = Vec::new();
        read(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut files);
        let ask = Regex::new(r#"(?s)\.(?:say\(\s*"([a-z]+\.[^"]+)"|fill\(\s*"([a-z]+\.[^"]+)",\s*&\[(.*?)\]\s*,?\s*\))"#).unwrap();
        let name = Regex::new(r#"\(\s*"(\w+)","#).unwrap();
        let mut n = 0;
        for c in files.iter().flat_map(|f| ask.captures_iter(f)) {
            let key = c.get(1).or(c.get(2)).unwrap().as_str();
            let given = c.get(3).map_or("", |m| m.as_str());
            let given: BTreeSet<&str> = name.captures_iter(given).map(|c| c.get(1).unwrap().as_str()).collect();
            let text = Lang::RU.own(key).unwrap_or_else(|| panic!("no phrase {key} in locales/ru/server.json"));
            assert_eq!(given, places(text), "{key}");
            n += 1;
        }
        assert!(n > 100, "нашлось всего {n}: вызовы пишутся иначе?");
    }

    #[test]
    fn speaks_the_first_known_language() {
        let of = |v: &str| lang(&HeaderMap::from_iter([(ACCEPT_LANGUAGE, v.parse().unwrap())])).code();
        assert_eq!((lang(&HeaderMap::new()).code(), of("*")), ("ru", "ru"));
        assert_eq!(
            ["ru-RU,ru;q=0.9", "en-GB", "uk", "xx-XX,xx;q=0.9,uk;q=0.8,en;q=0.7", "xx", "xx, ru;q=0.5", "eng", "UK_ua"].map(of),
            ["ru", "en", "uk", "uk", "en", "ru", "en", "uk"]
        );
    }

    #[test]
    fn counts_with_the_right_word() {
        let of = |code: &str, forms| [1, 2, 5, 11, 12, 21, 22, 101, 112].map(|n| form(code, forms, n));
        assert_eq!(of("ru", 3), [0, 1, 2, 2, 2, 0, 1, 0, 2]);
        assert_eq!(of("pl", 3), [0, 1, 2, 2, 2, 2, 1, 2, 2]);
        assert_eq!(of("en", 2), [0, 1, 1, 1, 1, 1, 1, 1, 1]);
        assert_eq!(form("xx", 1, 5), 0);
    }

    #[test]
    fn missing_phrases_fall_back() {
        let none = Lang("xx");
        assert_eq!((none.say("home.continue"), none.own("home.continue")), ("Continue watching", None));
        assert_eq!(none.look("home.nothing"), None);
        assert_eq!(fill("{a} и {b}, {c}", &[("a", &"{b}"), ("b", &2)]), "{b} и 2, {c}");
    }
}
