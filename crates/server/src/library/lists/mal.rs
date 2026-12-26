//! Файл MyAnimeList (такой же отдаёт Shikimori): XML, часто в gzip.
//!
//! Разбираем его поиском нужных меток, а не настоящим разбором XML: в чужих файлах встречаются голые «&», управляющие знаки и
//! оборванный конец, и из-за одной строки терять весь список незачем. Заодно файлу нечем нас занять: сущностей и вложенных
//! описаний мы не раскрываем.

use chrono::{DateTime, Utc};

use super::{Entry, Ids, MAX_ENTRIES, Mark, Marks};

pub fn read(xml: &str) -> Vec<Entry> {
    xml.split("<anime>").skip(1).take(MAX_ENTRIES + 1).filter_map(|block| entry(block.split("</anime>").next()?)).collect()
}
fn entry(block: &str) -> Option<Entry> {
    let mal: i64 = tag(block, "series_animedb_id")?.parse().ok().filter(|n| (1..=i64::from(i32::MAX)).contains(n))?;
    let mark = match tag(block, "my_status").unwrap_or_default().to_lowercase().replace([' ', '-', '_'], "").as_str() {
        "1" | "watching" | "currentlywatching" | "rewatching" => Some(Mark::Watching),
        "2" | "completed" => Some(Mark::Completed),
        "3" | "onhold" => Some(Mark::Paused),
        "4" | "dropped" => Some(Mark::Dropped),
        "6" | "plantowatch" => Some(Mark::Planned),
        _ => None,
    };
    let score = tag(block, "my_score").and_then(|s| s.parse::<f32>().ok()).map(|s| s.round() as i16).filter(|s| (1..=10).contains(s));
    let title: String = tag(block, "series_title").unwrap_or_default().chars().filter(|c| !c.is_control()).take(200).collect();
    let title = title.trim();
    Some(Entry {
        ids: Ids { mal: Some(mal), ..Ids::default() },
        title: if title.is_empty() { format!("№ {mal}") } else { title.to_string() },
        marks: Marks { mark, score, ..Marks::default() },
        ..Entry::default()
    })
}

/// Содержимое метки: без обёртки CDATA и с раскрытыми простыми сущностями.
fn tag(block: &str, name: &str) -> Option<String> {
    let from = block.find(&format!("<{name}>"))? + name.len() + 2;
    let rest = &block[from..];
    let text = match rest.trim_start().strip_prefix("<![CDATA[") {
        Some(inner) => return Some(inner.split("]]>").next()?.trim().to_string()),
        None => &rest[..rest.find('<').unwrap_or(rest.len())],
    };
    Some(plain(text.trim()))
}
fn plain(s: &str) -> String {
    let named = [("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&apos;", "'"), ("&#39;", "'"), ("&#039;", "'"), ("&amp;", "&")];
    named.iter().fold(s.to_string(), |s, (from, to)| s.replace(from, to))
}

// ─── Записать ───

pub const HEAD: &str =
    "<?xml version=\"1.0\" encoding=\"UTF-8\" ?>\n<myanimelist>\n<myinfo>\n<user_export_type>1</user_export_type>\n</myinfo>\n";
pub const TAIL: &str = "</myanimelist>\n";

/// Одна запись MyAnimeList: сезон сериала или фильм.
pub struct Season<'a> {
    pub mal: i64,
    pub title: &'a str,
    pub film: bool,
    /// Сколько серий в сезоне, если известно
    pub episodes: Option<i32>,
    pub watched: i32,
    pub mark: Mark,
    pub score: Option<i16>,
    pub finished: Option<DateTime<Utc>>,
}
pub fn write(s: &Season) -> String {
    let status = match s.mark {
        Mark::Watching => "Watching",
        Mark::Completed => "Completed",
        Mark::Paused => "On-Hold",
        Mark::Dropped => "Dropped",
        Mark::Planned => "Plan to Watch",
    };
    let finished = s.finished.map_or("0000-00-00".to_string(), |d| d.format("%Y-%m-%d").to_string());
    // «]]>» внутри CDATA закрыло бы её раньше времени
    let title = s.title.replace("]]>", "]]]]><![CDATA[>");
    let mut out = String::from("<anime>\n");
    let mut tag = |name: &str, value: &str| out += &format!("<{name}>{value}</{name}>\n");
    tag("series_animedb_id", &s.mal.to_string());
    tag("series_title", &format!("<![CDATA[{title}]]>"));
    tag("series_type", if s.film { "Movie" } else { "TV" });
    tag("series_episodes", &s.episodes.unwrap_or(0).to_string());
    tag("my_watched_episodes", &s.watched.to_string());
    tag("my_start_date", "0000-00-00");
    tag("my_finish_date", &finished);
    tag("my_score", &s.score.unwrap_or(0).to_string());
    tag("my_status", status);
    tag("my_times_watched", "0");
    // Без этой метки сайт не тронет то, что в списке уже есть
    tag("update_on_import", "1");
    out + "</anime>\n"
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::{super::MAX_PLAIN, *};
    use crate::{error::AppResult, library::lists::parse};

    fn read(raw: &[u8]) -> AppResult<(&'static str, Vec<Entry>)> {
        parse(raw, "animelist.xml")
    }

    fn anime(id: &str, title: &str, status: &str, score: &str) -> String {
        format!(
            "<anime>\n<series_animedb_id>{id}</series_animedb_id>\n<series_title>{title}</series_title>\n<my_score>{score}</my_score><my_status>{status}</my_status>\n</anime>"
        )
    }
    fn gz(data: &[u8]) -> Vec<u8> {
        let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        e.write_all(data).unwrap();
        e.finish().unwrap()
    }

    #[test]
    fn reads_what_both_sites_write() {
        let xml = format!(
            "\u{feff}<?xml version=\"1.0\"?><myanimelist><myinfo><user_name>x</user_name></myinfo>{}{}{}{}{}{}</myanimelist>",
            anime("11", "<![CDATA[Станция <Сайто> & ко]]>", "Completed", "9"),
            anime("12", "Tom &amp; Jerry", "On-Hold", "0"),
            anime("13", "Голый & знак \u{1}", "Plan to Watch", "7.6"),
            anime("14", "Числом", "4", "11"),
            anime("не число", "Мимо", "Completed", "5"),
            anime("15", "", "Rewatching", "")
        );
        let list = read(xml.as_bytes()).unwrap().1;
        let short: Vec<_> = list.iter().map(|e| (e.ids.mal.unwrap(), e.title.as_str(), e.marks.mark, e.marks.score)).collect();
        assert_eq!(
            short,
            [
                (11, "Станция <Сайто> & ко", Some(Mark::Completed), Some(9)),
                (12, "Tom & Jerry", Some(Mark::Paused), None),
                (13, "Голый & знак", Some(Mark::Planned), Some(8)),
                (14, "Числом", Some(Mark::Dropped), None),
                (15, "№ 15", Some(Mark::Watching), None),
            ]
        );
        assert_eq!(read(&gz(xml.as_bytes())).unwrap().1.len(), 5);
    }

    #[test]
    fn broken_files_do_no_harm() {
        let two =
            format!("<myanimelist>{}{}", anime("1", "Целый", "Completed", "8"), "<anime><series_animedb_id>2</series_animedb_id><my_sta");
        assert_eq!(read(two.as_bytes()).unwrap().1.len(), 2);
        let packed = gz(anime("1", "Целый", "Completed", "8").repeat(400).as_bytes());
        assert!(!read(&packed[..packed.len() - 9]).unwrap().1.is_empty());
        assert!(read(b"<myanimelist><manga></manga></myanimelist>").is_err());
        // Маленький архив, большой внутри
        assert!(read(&gz(&vec![b' '; MAX_PLAIN + 10])).is_err());
    }

    #[test]
    fn written_is_read_back() {
        let s = Season {
            mal: 7,
            title: "Рельсы ]]> & <тень>",
            film: false,
            episodes: Some(12),
            watched: 5,
            mark: Mark::Paused,
            score: Some(6),
            finished: None,
        };
        let list = super::read(&format!("{HEAD}{}{TAIL}", write(&s)));
        assert_eq!((list.len(), list[0].ids.mal, list[0].marks.mark, list[0].marks.score), (1, Some(7), Some(Mark::Paused), Some(6)));
        assert!(roxmltree::Document::parse(&format!("{HEAD}{}{TAIL}", write(&s))).is_ok());
    }
}
