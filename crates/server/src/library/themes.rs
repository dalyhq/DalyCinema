//! Слова о кино: темы поставщиков приходят по-английски, а настроений у них нет вовсе. Здесь — темы на языке человека
//! и правила, по которым из жанров и тем складывается настроение.

use crate::say::Lang;

/// Тема на языке человека. Чужое слово посреди русской фразы хуже, чем ничего.
///
/// Переводы — в разделе `theme` словарей; ключ там — тема поставщика.
pub fn theme(name: &str, lang: Lang) -> Option<String> {
    let key = name.to_lowercase();
    if let Some(own) = lang.own(&format!("theme.{key}")) {
        return Some(own.into());
    }
    // Без перевода годится лишь слово тех же букв, какими пишет сам язык
    let same = if super::cyrillic(lang.say("theme.space")) { super::cyrillic(&key) } else { key.is_ascii() };
    same.then_some(key)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mood {
    Light,
    Tense,
    Sad,
    Smart,
    Cozy,
}
impl Mood {
    pub const ALL: [Self; 5] = [Self::Light, Self::Tense, Self::Sad, Self::Smart, Self::Cozy];
    pub fn key(self) -> &'static str {
        ["light", "tense", "sad", "smart", "cozy"][self as usize]
    }
    pub fn parse(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.key() == key)
    }
    pub fn name(self, lang: Lang) -> &'static str {
        match self {
            Self::Light => lang.say("mood.light"),
            Self::Tense => lang.say("mood.tense"),
            Self::Sad => lang.say("mood.sad"),
            Self::Smart => lang.say("mood.smart"),
            Self::Cozy => lang.say("mood.cozy"),
        }
    }
    /// Жанры, по которым настроение вероятно, и темы, по которым оно почти наверняка такое.
    fn signs(self) -> (&'static [&'static str], &'static [&'static str]) {
        match self {
            Self::Light => (
                &["комедия", "comedy", "комедія", "мюзикл", "музыка", "music", "музика", "семейный", "family", "сімейний"],
                &["feel-good", "parody", "slapstick", "road trip", "romcom", "romantic comedy", "band", "concert", "holiday"],
            ),
            Self::Tense => (
                &["триллер", "thriller", "трилер", "ужасы", "horror", "жахи", "криминал", "crime", "кримінал"],
                &[
                    "survival",
                    "suspense",
                    "serial killer",
                    "hostage",
                    "kidnapping",
                    "haunted house",
                    "psychological thriller",
                    "heist",
                    "chase",
                ],
            ),
            Self::Sad => (
                &["драма", "drama", "военный", "war", "військовий"],
                &["grief", "tragedy", "sacrifice", "loneliness", "death", "loss", "terminal illness", "mental illness", "war", "holocaust"],
            ),
            Self::Smart => (
                &["документальный", "documentary", "документальний", "история", "history", "історія", "детектив", "mystery", "психология"],
                &[
                    "philosophical",
                    "philosophy",
                    "artificial intelligence",
                    "dystopia",
                    "politics",
                    "satire",
                    "time travel",
                    "time loop",
                    "biography",
                    "courtroom",
                    "investigation",
                    "mindfuck",
                ],
            ),
            Self::Cozy => (
                &["семейный", "family", "сімейний", "повседневность", "мультфильм", "animation", "мультфільм"],
                &[
                    "cooking",
                    "restaurant",
                    "small town",
                    "christmas",
                    "fairy tale",
                    "friendship",
                    "slice of life",
                    "seaside",
                    "iyashikei",
                    "found family",
                ],
            ),
        }
    }
}

/// Насколько тайтл такого настроения: от единицы — уже можно так назвать. Одного жанра мало: драма бывает и смешной.
pub fn mood(m: Mood, genres: &[String], keywords: &[String]) -> f32 {
    let (by_genre, by_theme) = m.signs();
    let count = |have: &[String], signs: &[&str]| have.iter().filter(|x| signs.contains(&x.to_lowercase().as_str())).count() as f32;
    let score = 0.6 * count(genres, by_genre).min(2.0) + 0.7 * count(keywords, by_theme).min(3.0);
    // Ужасы и война уютными не бывают
    let dark = count(genres, Mood::Tense.signs().0) + count(genres, &["военный", "war", "військовий"]);
    if matches!(m, Mood::Cozy | Mood::Light) { score - 0.6 * dark } else { score }
}

pub fn moods(genres: &[String], keywords: &[String]) -> Vec<Mood> {
    Mood::ALL.into_iter().filter(|m| mood(*m, genres, keywords) >= 1.0).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(list: &[&str]) -> Vec<String> {
        list.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn themes_speak_the_language() {
        assert_eq!(theme("Space", Lang::RU).as_deref(), Some("космос"));
        assert_eq!(theme("space", Lang::EN).as_deref(), Some("space"));
        assert_eq!(theme("месть", Lang::find("uk").unwrap()).as_deref(), Some("месть"));
        assert_eq!(theme("woman director", Lang::RU), None, "без перевода не показываем");
        assert_eq!(theme("woman director", Lang::EN).as_deref(), Some("woman director"));
    }

    #[test]
    fn mood_needs_more_than_a_genre() {
        assert!(moods(&all(&["драма"]), &[]).is_empty());
        assert_eq!(moods(&all(&["Драма", "военный"]), &all(&["war"])), [Mood::Sad]);
        assert_eq!(moods(&all(&["ужасы", "триллер"]), &all(&["haunted house"])), [Mood::Tense]);
        let cafe = moods(&all(&["комедия", "семейный"]), &all(&["cooking", "feel-good"]));
        assert!(cafe.contains(&Mood::Light) && cafe.contains(&Mood::Cozy) && !cafe.contains(&Mood::Sad), "{cafe:?}");
        assert!(!moods(&all(&["комедия", "ужасы"]), &all(&["friendship"])).contains(&Mood::Cozy));
    }
}
