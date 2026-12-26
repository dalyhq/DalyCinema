//! Справочник студий озвучки с псевдонимами.

use std::{collections::HashMap, sync::LazyLock};

use crate::normalize::normalize;

/// Стартовый список. Это не белый список: сервер дополняет его студиями из базы.
const BUILTIN: &[(&str, &[&str])] = &[
    ("AniLibria", &["AniLibria.TV", "Анилибрия", "AniLiberty"]),
    ("AniDUB", &["Ani DUB", "Анидаб"]),
    ("AniStar", &["Ani Star"]),
    ("AniMedia", &["AniMedia.TV"]),
    ("AniFilm", &[]),
    ("AniMaunt", &["Animaunt"]),
    ("AniRise", &[]),
    ("Persona99", &["Persona 99"]),
    ("SHIZA Project", &["SHIZA", "ShizaProject"]),
    ("StudioBand", &["Studio Band", "Студийная Банда"]),
    ("JAM", &["JAM Club", "JAMCLUB"]),
    ("Dream Cast", &["DreamCast"]),
    ("Reanimedia", &["Реанимедиа"]),
    ("Wakanim", &[]),
    ("Crunchyroll", &[]),
    ("Jaskier", &["Жаскир"]),
    ("LostFilm", &["LostFilm.TV", "Лостфильм", "Lost Film"]),
    ("NewStudio", &["NewStudio.TV", "New Studio"]),
    ("Кубик в Кубе", &["Kubik v Kube", "Кубик³", "KvK"]),
    ("HDrezka", &["HDrezka Studio", "Rezka", "HD Rezka"]),
    ("Кураж-Бамбей", &["Kuraj-Bambey", "Kurazh Bambey", "Кураж Бомбей"]),
    ("AlexFilm", &["Alex Film"]),
    ("Amedia", &["Амедиа"]),
    ("Red Head Sound", &["RHS"]),
    ("Пифагор", &["Pifagor", "Pythagor"]),
    ("Невафильм", &["Nevafilm", "Neva Film"]),
    ("Мосфильм-Мастер", &["Мосфильм Мастер", "Mosfilm Master"]),
    ("Bubble Dubbing Company", &["Bubble Dubbing", "Bubble"]),
    ("TVShows", &["TV Shows"]),
    ("BaibaKo", &["BaibaKo.TV", "Байбако"]),
    ("ColdFilm", &["Cold Film"]),
    ("IdeaFilm", &["Idea Film"]),
    ("NewComers", &[]),
    ("Good People", &["GoodPeople"]),
    ("Viruse Project", &["ViruseProject"]),
    ("Кинопоиск", &["Кинопоиск HD", "Kinopoisk", "Kinopoisk HD"]),
    ("Pazl Voice", &["PazlVoice", "Пазл Войс"]),
    ("Postmodern", &["Postmodern Production", "Постмодерн"]),
    ("Яроцкий", &["Yarotsky", "Yarotskiy"]),
    ("Гоблин", &["Goblin", "Пучков", "Полный Пэ"]),
    ("Сербин", &["Serbin"]),
    ("Гаврилов", &["Gavrilov"]),
    ("Володарский", &["Volodarsky"]),
    ("Михалёв", &["Mihalev", "Mikhalev"]),
    ("Живов", &["Zhivov"]),
    ("Визгунов", &["Vizgunov"]),
    ("НТВ+", &["НТВ Плюс", "NTV Plus"]),
    ("Первый канал", &["ОРТ"]),
    ("СТС", &[]),
    ("ТНТ", &[]),
    ("2x2", &["2х2"]),
    ("Кравец", &["Kravec-Records", "Кравец Records"]),
    ("Видеосервис", &["Videoservice"]),
    ("Нева-1", &["Neva 1"]),
    ("SDI Media", &["SDI"]),
    ("Iyuno", &["Iyuno-SDI"]),
    ("Movie Dubbing", &["MovieDubbing"]),
    ("Так Треба Продакшн", &["Tak Treba Production"]),
    ("Цікава Ідея", &["Cikava Ideya"]),
    ("1+1", &[]),
];

/// Студии и их псевдонимы. Поиск не зависит от регистра, пунктуации и пробелов.
#[derive(Debug, Clone, Default)]
pub struct StudioDict {
    /// Ключ — нормализованный псевдоним без пробелов
    names: HashMap<String, String>,
    /// Сколько слов в самом длинном псевдониме
    longest: usize,
}

fn key(s: &str) -> String {
    // «+» различает «НТВ» и «НТВ+», «1+1» и «11»
    normalize(&s.replace('+', " plus ")).chars().filter(|c| *c != ' ').collect()
}

impl StudioDict {
    pub fn new() -> Self {
        Self::default()
    }

    /// Встроенный список.
    pub fn builtin() -> &'static Self {
        static DICT: LazyLock<StudioDict> = LazyLock::new(|| {
            let mut d = StudioDict::new();
            for (name, aliases) in BUILTIN {
                d.insert(name, aliases);
            }
            d
        });
        &DICT
    }

    /// Добавляет студию; уже известный псевдоним переходит к новому имени — так работают
    /// переименование и слияние.
    pub fn insert<S: AsRef<str>>(&mut self, name: &str, aliases: &[S]) {
        for alias in std::iter::once(name).chain(aliases.iter().map(AsRef::as_ref)) {
            let k = key(alias);
            if k.is_empty() {
                continue;
            }
            self.longest = self.longest.max(words(alias).len());
            self.names.insert(k, name.to_string());
        }
    }

    /// Студия, если весь текст — её имя или псевдоним.
    pub fn exact(&self, text: &str) -> Option<&str> {
        self.names.get(&key(text)).map(String::as_str)
    }

    /// Все студии, упомянутые в тексте, без повторов.
    pub fn find_all(&self, text: &str) -> Vec<String> {
        self.find_spans(text).into_iter().fold(Vec::new(), |mut v, (_, _, name)| {
            if !v.iter().any(|n| n == name) {
                v.push(name.to_string());
            }
            v
        })
    }

    /// Упоминания с границами в байтах: длинное имя важнее короткого.
    pub(crate) fn find_spans<'a>(&'a self, text: &str) -> Vec<(usize, usize, &'a str)> {
        let w = words(text);
        let mut out = Vec::new();
        let mut i = 0;
        while i < w.len() {
            let max = self.longest.max(1).min(w.len() - i);
            let hit = (1..=max).rev().find_map(|n| {
                let (from, to) = (w[i].0, w[i + n - 1].1);
                self.exact(&text[from..to]).map(|name| (n, from, to, name))
            });
            match hit {
                Some((n, from, to, name)) => {
                    out.push((from, to, name));
                    i += n;
                }
                None => i += 1,
            }
        }
        out
    }
}

/// Слова с границами в байтах. «+» и «³» — часть слова.
fn words(s: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start = None;
    for (i, c) in s.char_indices() {
        if c.is_alphanumeric() || c == '+' {
            start.get_or_insert(i);
        } else if let Some(from) = start.take() {
            out.push((from, i));
        }
    }
    if let Some(from) = start {
        out.push((from, s.len()));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_by_alias() {
        let d = StudioDict::builtin();
        assert_eq!(d.exact("lostfilm.tv"), Some("LostFilm"));
        assert_eq!(d.exact("кубик в кубе"), Some("Кубик в Кубе"));
        assert_eq!(d.exact("НТВ"), None);
        assert_eq!(d.find_all("MVO, Red Head Sound / HDRezka Studio, rhs"), ["Red Head Sound", "HDrezka"]);
        assert!(d.find_all("Jamaica 1080p").is_empty());
    }

    #[test]
    fn extends_and_renames() {
        let mut d = StudioDict::builtin().clone();
        d.insert("Мой Голос", &["MyVoice"]);
        d.insert("JAM", &["Jaskier"]);
        assert_eq!(d.exact("my voice"), Some("Мой Голос"));
        assert_eq!(d.exact("jaskier"), Some("JAM"));
    }
}
