//! Letterboxd и IMDb: их файлы — CSV, а вся выгрузка Letterboxd — ZIP из них.
//!
//! Оценённый фильм считается просмотренным: на этих сайтах иначе не бывает.

use std::collections::HashMap;

use chrono::{DateTime, NaiveDate, NaiveTime, Utc};

use super::{
    Entry, Ids, MAX_PLAIN, Mark, Marks, Seen, imdb,
    table::{Line, Table},
    zip,
};
use crate::error::{AppResult, bad};

/// Полдень: в любом часовом поясе это тот же день.
fn day(s: &str) -> Option<DateTime<Utc>> {
    Some(s.get(..10)?.parse::<NaiveDate>().ok()?.and_time(NaiveTime::from_hms_opt(12, 0, 0)?).and_utc())
}
/// Просмотр в известный день; без дня — статус: придумывать дату незачем.
fn watched(m: &mut Marks, at: Option<DateTime<Utc>>, plays: i32) {
    match at {
        Some(at) => m.seen = vec![Seen::film(at, plays)],
        None => m.mark = Some(Mark::Completed),
    }
}

/// `None` — такого файла мы не знаем.
pub fn csv(text: &str, name: &str) -> Option<(&'static str, Vec<Entry>)> {
    let t = Table::read(text);
    if t.has("const") {
        return Some(("imdb", t.lines().filter_map(|l| title(&l)).collect()));
    }
    let named = t.has("name") && t.has("letterboxduri");
    let ours =
        ["title", "tmdbid", "imdbid", "letterboxduri"].iter().any(|c| t.has(c)) && ["year", "tmdbid", "imdbid"].iter().any(|c| t.has(c));
    // «Просмотрено» и «Хочу посмотреть» у Letterboxd отличаются только именем файла
    let part = if name.to_lowercase().contains("watchlist") { "watchlist.csv" } else { "watched.csv" };
    (named || ours).then(|| ("letterboxd", films(&[(part.to_string(), t)])))
}

// ─── Letterboxd ───

const PARTS: [&str; 4] = ["diary.csv", "ratings.csv", "watched.csv", "watchlist.csv"];

pub fn archive(raw: &[u8]) -> AppResult<Vec<Entry>> {
    let files = zip::read(raw, MAX_PLAIN, |path| {
        // Пересобранный на Mac архив кладёт всё в папку. Удалённое и осиротевшее человеку уже не нужно
        let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
        let own = !dir.contains('/') && !["deleted", "orphaned", "likes", "lists", "__MACOSX"].contains(&dir);
        PARTS.iter().find(|p| own && **p == name).map(|p| p.to_string())
    })?;
    if files.is_empty() {
        return Err(bad("в архиве нет списков Letterboxd: watched.csv, ratings.csv, watchlist.csv или diary.csv"));
    }
    let mut tables: Vec<(String, Table)> = files.into_iter().map(|(n, raw)| (n, Table::read(&String::from_utf8_lossy(&raw)))).collect();
    if tables.iter().map(|t| t.1.len()).sum::<usize>() > super::MAX_SEEN {
        return Err(bad("в архиве слишком много записей"));
    }
    tables.sort_by_key(|(n, _)| PARTS.iter().position(|p| p == n));
    Ok(films(&tables))
}

/// Один фильм встречается в нескольких файлах: они складываются.
fn films(files: &[(String, Table)]) -> Vec<Entry> {
    #[derive(Default)]
    struct Film {
        entry: Entry,
        at: Option<DateTime<Utc>>,
        plays: i32,
        seen: bool,
    }
    let (mut all, mut at): (Vec<Film>, HashMap<String, usize>) = (vec![], HashMap::new());
    for (part, table) in files {
        for l in table.lines() {
            let title = l.get("name").or_else(|| l.get("title")).unwrap_or_default();
            let year = l.get("year").and_then(|y| y.parse().ok());
            let ids =
                Ids { tmdb: l.get("tmdbid").and_then(|i| i.parse().ok()), imdb: l.get("imdbid").filter(|i| imdb(i)), ..Ids::default() };
            if title.is_empty() && ids == Ids::default() {
                continue;
            }
            let key = match (&ids.tmdb, &ids.imdb) {
                (Some(id), _) => format!("tmdb {id}"),
                (_, Some(id)) => id.clone(),
                _ => format!("{} {year:?}", title.to_lowercase()),
            };
            let i = *at.entry(key).or_insert_with(|| {
                let title =
                    if title.is_empty() { ids.imdb.clone().unwrap_or_else(|| format!("№ {}", ids.tmdb.unwrap_or(0))) } else { title };
                all.push(Film { entry: Entry { ids, title, year, kind: Some("movie".into()), ..Entry::default() }, ..Film::default() });
                all.len() - 1
            });
            let f = &mut all[i];
            let date = l.get("date").and_then(|d| day(&d));
            if part == "watchlist.csv" {
                (f.entry.marks.listed, f.entry.marks.listed_at) = (true, date);
                continue;
            }
            f.seen = true;
            let score = l.get("rating10").and_then(|r| r.parse::<f32>().ok()).or_else(|| Some(l.get("rating")?.parse::<f32>().ok()? * 2.0));
            if let Some(score) = score.map(|s| s.round() as i16).filter(|s| (1..=10).contains(s)) {
                (f.entry.marks.score, f.entry.marks.score_at) = (Some(score), date);
            }
            // Дневник знает день просмотра, остальные — только день отметки
            let watched = l.get("watcheddate").and_then(|d| day(&d));
            f.plays += i32::from(watched.is_some());
            f.at = match (watched, f.plays) {
                (Some(w), _) => f.at.max(Some(w)),
                (None, 0) => date.or(f.at),
                _ => f.at,
            };
        }
    }
    all.into_iter()
        .map(|mut f| {
            if f.seen {
                f.entry.marks.listed = false;
                watched(&mut f.entry.marks, f.at, f.plays.max(1));
            }
            f.entry
        })
        .collect()
}

// ─── IMDb ───

fn title(l: &Line) -> Option<Entry> {
    let id = l.get("const").filter(|i| imdb(i))?;
    let kind: String =
        l.get("titletype").unwrap_or_default().chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect();
    let kind = match kind.as_str() {
        "" => None,
        "movie" | "tvmovie" | "video" | "short" | "tvshort" | "tvspecial" | "featurefilm" | "documentary" | "shortfilm" => Some("movie"),
        "tvseries" | "tvminiseries" | "miniseries" => Some("series"),
        _ => Some("other"),
    };
    let rated = l.get("daterated").and_then(|d| day(&d));
    let score = l.get("yourrating").or_else(|| l.get("yourated")).and_then(|r| r.parse().ok()).filter(|s| (1..=10).contains(s));
    let mut marks = Marks { score, score_at: rated, ..Marks::default() };
    // У списков, в отличие от оценок, есть место в списке. Без оценки это «хочу посмотреть»
    if score.is_none() && l.get("position").is_some() {
        (marks.listed, marks.listed_at) = (true, l.get("created").and_then(|d| day(&d)));
    } else if kind == Some("movie") {
        watched(&mut marks, rated, 1);
    } else if score.is_none() {
        (marks.mark, marks.mark_at) = (Some(Mark::Completed), rated);
    }
    Some(Entry {
        title: l.get("title").unwrap_or_else(|| id.clone()),
        names: l.get("originaltitle").into_iter().collect(),
        kind: kind.map(str::to_string),
        year: l.get("year").and_then(|y| y.parse().ok()),
        ids: Ids { imdb: Some(id), ..Ids::default() },
        marks,
        ..Entry::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn short(e: &Entry) -> (&str, Option<i16>, bool, Option<String>, i32) {
        let s = e.marks.seen.first();
        (&e.title, e.marks.score, e.marks.listed, s.map(|s| s.at.format("%Y-%m-%d").to_string()), s.map_or(0, |s| s.plays))
    }

    #[test]
    fn letterboxd_archive_is_one_list() {
        let files: [(&str, &[u8]); 7] = [
            ("watched.csv", b"Date,Name,Year,Letterboxd URI\n2024-01-02,Salt Pier,2001,a\n2024-01-03,Last Ferry,2010,b\n"),
            ("watchlist.csv", b"Date,Name,Year,Letterboxd URI\n2024-02-01,Tomorrow Storm,2030,c\n2024-02-01,Last Ferry,2010,b\n"),
            ("ratings.csv", b"Date,Name,Year,Letterboxd URI,Rating\n2024-01-05,Salt Pier,2001,a,3.5\n"),
            ("diary.csv", b"Date,Name,Year,Letterboxd URI,Rating,Rewatch,Tags,Watched Date\n2024-01-02,Salt Pier,2001,x,3,,,2023-12-31\n2024-01-04,Salt Pier,2001,y,4,Yes,,2024-01-04\n"),
            ("deleted/diary.csv", b"Date,Name,Year\n2020-01-01,Forgotten,1999\n"),
            ("lists/noir.csv", b"junk"),
            ("likes/films.csv", b"junk"),
        ];
        let list = archive(&zip::tests::pack(&files)).unwrap();
        let mut all: Vec<_> = list.iter().map(short).collect();
        all.sort_by_key(|x| x.0);
        assert_eq!(
            all,
            [
                ("Last Ferry", None, false, Some("2024-01-03".into()), 1),
                ("Salt Pier", Some(7), false, Some("2024-01-04".into()), 2),
                ("Tomorrow Storm", None, true, None, 0),
            ]
        );
        assert!(archive(&zip::tests::pack(&files[4..])).is_err());
    }

    #[test]
    fn imdb_lists_and_ratings() {
        let ratings = "Const,Your Rating,Date Rated,Title,Original Title,URL,Title Type,Year\n\
            tt0000011,8,2024-03-01,Маяк,Lighthouse,u,Movie,2001\ntt0000012,9,2024-03-02,Станция,,u,TV Series,2010\ntt0000013,7,2024-03-02,Серия,,u,TV Episode,2010\nмусор,1,,,,,,\n";
        let (source, list) = csv(ratings, "ratings.csv").unwrap();
        assert_eq!((source, list.len()), ("imdb", 3));
        assert_eq!(short(&list[0]), ("Маяк", Some(8), false, Some("2024-03-01".into()), 1));
        assert_eq!((short(&list[1]).3, list[1].marks.mark), (None, None));
        assert_eq!(list[2].kind.as_deref(), Some("other"));
        let watchlist = "Position,Const,Created,Modified,Description,Title,Title Type,Year,Your Rating,Date Rated\n1,tt0000014,2024-04-01,2024-04-01,,Буй,Movie,2020,,\n";
        assert_eq!(short(&csv(watchlist, "x").unwrap().1[0]), ("Буй", None, true, None, 0));
    }

    #[test]
    fn a_film_without_a_day_is_just_completed() {
        let e = &csv("tmdbID,Title,Year,Rating10,WatchedDate\n55,'-30-,1959,9,\n", "x").unwrap().1[0];
        assert_eq!((e.title.as_str(), e.ids.tmdb, e.marks.score, e.marks.mark), ("-30-", Some(55), Some(9), Some(Mark::Completed)));
        assert!(e.marks.seen.is_empty() && csv("a,b\n1,2", "x").is_none());
        assert!(csv("Date,Name,Year,Letterboxd URI\n2024-01-01,Буй,2020,a", "watchlist-2.csv").unwrap().1[0].marks.listed);
    }
}
