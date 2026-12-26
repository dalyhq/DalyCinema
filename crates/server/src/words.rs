//! Грубые слова в чате: до рассылки они заменяются звёздочками. Список правит администратор, здесь — начальный.

use std::collections::HashSet;

/// По слову в строке: русский, английский, украинский.
pub const DEFAULT: &str = include_str!("words.txt");
/// Весь список — столько знаков
pub const MAX: usize = 20_000;

/// Апостроф — часть украинских слов, а не их граница.
const QUOTES: [char; 3] = ['\'', '’', 'ʼ'];

/// Регистр, «ё» и вид апострофа ничего не меняют.
fn plain(word: &str) -> String {
    word.to_lowercase().replace('ё', "е").replace(QUOTES, "'")
}
fn part(c: char) -> bool {
    c.is_alphanumeric() || QUOTES.contains(&c)
}

/// Закрывает слова из списка целиком: «застраховать» не страдает из-за части внутри него.
pub fn clean(text: &str, list: &str) -> String {
    let bad: HashSet<String> = list.split(|c: char| c.is_whitespace() || c == ',').filter(|w| !w.is_empty()).map(plain).collect();
    if bad.is_empty() {
        return text.into();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find(part) {
        let (before, from) = rest.split_at(start);
        let (word, after) = from.split_at(from.find(|c| !part(c)).unwrap_or(from.len()));
        out.push_str(before);
        // Кавычка на краю к слову не относится
        let core = word.trim_matches(QUOTES);
        if !core.is_empty() && bad.contains(&plain(core)) {
            out.push_str(&word.replace(core, &"*".repeat(core.chars().count())));
        } else {
            out.push_str(word);
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hides_whole_words_only() {
        let list = "черт\nлыко, Heck\nмʼята";
        assert_eq!(clean("Чёрт, это же ЛЫКО!", list), "****, это же ****!");
        assert_eq!(clean("чертёж и лыковый", list), "чертёж и лыковый");
        assert_eq!(clean("what the 'heck'?\nheckler", list), "what the '****'?\nheckler");
        assert_eq!(clean("мʼята м'ята", list), "***** *****");
        assert_eq!(clean("😀 черт😀", list), "😀 ****😀");
    }

    #[test]
    fn empty_list_changes_nothing() {
        assert_eq!(clean("черт", " \n , "), "черт");
        assert_eq!(clean("", DEFAULT), "");
    }

    #[test]
    fn default_list_is_tidy() {
        let words: Vec<&str> = DEFAULT.lines().collect();
        assert!(words.len() > 60 && DEFAULT.chars().count() < MAX);
        let mut seen = HashSet::new();
        for w in words {
            assert!(w == plain(w) && w.chars().all(part) && !w.is_empty() && seen.insert(w), "{w}");
        }
    }
}
