//! Кино под время года: какой сейчас сезон, по каким темам его узнаёт TMDB и на какие настроения делится полка.

use chrono::{Datelike, NaiveDate};

use crate::say::Lang;

/// Одна полка на все сезоны: кто её спрятал, тот не увидит и следующую.
pub const SHELF: &str = "season";

pub struct Season {
    pub id: &'static str,
    /// Месяц и день: с какого и по какой включительно
    from: (u32, u32),
    to: (u32, u32),
    /// Подходит любая из этих тем TMDB
    themes: &'static str,
    without: &'static str,
    /// Жанры TMDB, на которые полка делится
    pub tabs: &'static [i64],
}

/// Рождество, сочельник, канун и день Нового года, Санта-Клаус
const HOLIDAYS: &str = "207317|260365|613|5632|252123|1991";
const FAMILY: i64 = 10751;
const COMEDY: i64 = 35;
const ROMANCE: i64 = 10749;
const CARTOON: i64 = 16;
const HORROR: i64 = 27;
const ADVENTURE: i64 = 12;
const DRAMA: i64 = 18;

/// Раньше в списке — важнее: четырнадцатое февраля внутри зимы.
const SEASONS: [Season; 5] = [
    Season { id: "newyear", from: (12, 1), to: (1, 14), themes: HOLIDAYS, without: "", tabs: &[FAMILY, COMEDY, ROMANCE, CARTOON, HORROR] },
    Season { id: "valentine", from: (2, 7), to: (2, 15), themes: "160404|376604|9840", without: "", tabs: &[COMEDY, DRAMA, CARTOON] },
    // Зима, снег, снежный день и буря; праздники уже прошли
    Season {
        id: "winter",
        from: (1, 15),
        to: (2, 29),
        themes: "1442|10794|263994|232555",
        without: "207317,1991,613",
        tabs: &[FAMILY, COMEDY, ROMANCE, ADVENTURE],
    },
    Season {
        id: "summer",
        from: (6, 1),
        to: (8, 31),
        themes: "13088|14714|281794|200129",
        without: "",
        tabs: &[FAMILY, COMEDY, ROMANCE, ADVENTURE],
    },
    Season {
        id: "halloween",
        from: (10, 17),
        to: (11, 1),
        themes: "3335|232795|9694",
        without: "",
        tabs: &[FAMILY, COMEDY, CARTOON, HORROR],
    },
];

impl Season {
    fn has(&self, day: (u32, u32)) -> bool {
        if self.from <= self.to { (self.from..=self.to).contains(&day) } else { day >= self.from || day <= self.to }
    }
    /// Без порога голосов впереди были бы телефильмы, которых никто не видел.
    fn rule(&self, votes: u32) -> Vec<(&'static str, String)> {
        let mut q = vec![("with_keywords", self.themes.to_string()), ("vote_count.gte", votes.to_string())];
        if !self.without.is_empty() {
            q.push(("without_keywords", self.without.into()));
        }
        q
    }
    pub fn films(&self) -> Vec<(&'static str, String)> {
        self.rule(200)
    }
    pub fn shows(&self) -> Vec<(&'static str, String)> {
        self.rule(20)
    }
}

pub fn now(today: NaiveDate) -> Option<&'static Season> {
    SEASONS.iter().find(|s| s.has((today.month(), today.day())))
}

/// Подпись полки: перед Новым годом — сколько до него осталось.
pub fn reason(today: NaiveDate, lang: Lang) -> Option<String> {
    let season = now(today)?;
    if season.id == "newyear" && today.month() == 12 {
        let next = NaiveDate::from_ymd_opt(today.year() + 1, 1, 1)?;
        return Some(lang.count("season.left", (next - today).num_days()));
    }
    lang.look(&format!("season.reason.{}", season.id)).map(String::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on(m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2028, m, d).unwrap()
    }

    #[test]
    fn every_day_has_its_season() {
        let of = |m, d| now(on(m, d)).map(|s| s.id);
        assert_eq!(
            [of(11, 30), of(12, 1), of(12, 31), of(1, 1), of(1, 14)],
            [None, Some("newyear"), Some("newyear"), Some("newyear"), Some("newyear")]
        );
        assert_eq!(
            [of(1, 15), of(2, 6), of(2, 7), of(2, 15), of(2, 16), of(2, 29), of(3, 1)],
            [Some("winter"), Some("winter"), Some("valentine"), Some("valentine"), Some("winter"), Some("winter"), None]
        );
        assert_eq!(
            [of(5, 31), of(6, 1), of(8, 31), of(9, 1), of(10, 31), of(11, 2)],
            [None, Some("summer"), Some("summer"), None, Some("halloween"), None]
        );
    }

    #[test]
    fn everything_has_a_name() {
        for lang in [Lang::RU, Lang::EN] {
            for s in &SEASONS {
                assert!(lang.own(&format!("season.title.{}", s.id)).is_some(), "{}", s.id);
                assert!(lang.own(&format!("season.reason.{}", s.id)).is_some(), "{}", s.id);
                assert!(s.tabs.iter().all(|g| lang.own(&format!("season.tab.{g}")).is_some()), "{}", s.id);
            }
        }
    }

    #[test]
    fn counts_the_days_left() {
        assert_eq!(reason(on(12, 24), Lang::RU).unwrap().replace('\u{a0}', " "), "До Нового года 8 дней");
        assert_eq!(reason(on(12, 31), Lang::RU).unwrap().replace('\u{a0}', " "), "До Нового года 1 день");
        assert_eq!(reason(on(3, 5), Lang::RU), None);
    }
}
