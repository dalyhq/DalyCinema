//! Запись `.nfo` рядом с видео: описание переживёт базу и пригодится Kodi с Jellyfin.
//!
//! Меняется только то, что знаем сами: чужие поля, пометки и номера остаются дословно. Файл, который не разобрать,
//! не трогаем. Первой строкой стоит отметка — по ней видно, правил ли файл кто-то ещё.

use std::fmt::Write;

use roxmltree::{Document, Node, NodeType};
use sha2::{Digest, Sha256};
use sqlx::{PgPool, types::Json};
use uuid::Uuid;

use super::{
    disk,
    follow::choice::ended,
    nfo::{self, When, text, wrapped},
};
use crate::{
    AppState,
    jobs::{self, New},
    metadata::Trailer,
};

const MARK: &str = "<!-- DalyCinema:";

pub struct Stamp {
    /// После нас файл не правили
    pub intact: bool,
    pub locked: Vec<String>,
}
fn digest(body: &str) -> String {
    hex::encode(&Sha256::digest(body)[..8])
}
/// Отметка файла; None — писали не мы.
pub fn stamp(xml: &str) -> Option<Stamp> {
    let (before, rest) = xml.split_once(MARK)?;
    let (mark, after) = rest.split_once("-->")?;
    let (hash, locked) = mark.trim().split_once(':')?;
    let body = format!("{before}{}", after.strip_prefix('\n').unwrap_or(after));
    let name = |l: &&str| !l.is_empty() && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '.');
    Some(Stamp { intact: digest(&body) == hash, locked: locked.split(',').filter(name).map(str::to_string).collect() })
}
fn stamped(body: &str, locked: &[String]) -> String {
    let (head, rest) = body.split_at(HEAD.len());
    format!("{head}{MARK}{}:{} -->\n{rest}", digest(body), locked.join(","))
}
const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";

fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            // Этим знакам в XML места нет вовсе
            c if (c as u32) < 0x20 && !matches!(c, '\n' | '\t') || matches!(c, '\u{fffe}' | '\u{ffff}') => {}
            c => out.push(c),
        }
    }
    out
}

/// Поле описания со всеми его значениями. Пустой список — поле очистили.
struct Field {
    tag: &'static str,
    items: Vec<Item>,
    /// Пишем, только если такое в файле уже есть: так ту же вещь называют другие
    alias: bool,
}
struct Item {
    /// По чему узнать то же самое в файле: у актёра это имя и роль
    key: Option<String>,
    xml: String,
}
struct Part {
    root: &'static str,
    /// Сезон и серия
    at: Option<(i32, i32)>,
    fields: Vec<Field>,
}
impl Part {
    fn put(&mut self, tag: &'static str, items: Vec<Item>) {
        self.fields.push(Field { tag, items, alias: false });
    }
    /// Неизвестное не трогает то, что в файле есть; очищенное человеком — убирает.
    fn one(&mut self, tag: &'static str, v: Option<String>, cleared: bool) {
        if v.is_some() || cleared {
            let items = v.into_iter().map(|v| Item { key: None, xml: format!("<{tag}>{}</{tag}>", escape(&v)) }).collect();
            self.put(tag, items);
        }
    }
    fn many(&mut self, tag: &'static str, v: &[String], cleared: bool) {
        if !v.is_empty() || cleared {
            self.put(tag, v.iter().map(|v| Item { key: None, xml: format!("<{tag}>{}</{tag}>", escape(v)) }).collect());
        }
    }
    fn alias(&mut self, tag: &'static str, v: Option<String>) {
        self.one(tag, v, false);
        if let Some(f) = self.fields.last_mut().filter(|f| f.tag == tag) {
            f.alias = true;
        }
    }
}

fn key_of(n: Node) -> Option<String> {
    match n.tag_name().name() {
        "actor" => Some(format!("{}|{}", text(n, "name")?, text(n, "role").unwrap_or_default())),
        "set" => text(n, "name").or_else(|| n.text().map(|t| t.trim().to_string())),
        "uniqueid" => Some(n.attribute("type")?.to_lowercase()),
        _ => None,
    }
}

/// Описание поверх того, что было в файле. None — файл не разобрать или он о другом.
fn render(existing: Option<&str>, parts: &[Part]) -> Option<String> {
    let source = existing.map(wrapped).unwrap_or_else(|| "<nfo/>".into());
    let doc = Document::parse(&source).ok()?;
    let raw = |n: Node| source[n.range()].trim().to_string();
    let mut out = HEAD.to_string();
    let mut done = vec![false; parts.len()];
    let whole = doc.root_element().children().filter(Node::is_element).count() == 1 && parts.len() == 1;
    for n in doc.root_element().children() {
        match n.node_type() {
            NodeType::Element => {
                let at = || Some((text(n, "season")?.parse().ok()?, text(n, "episode")?.parse().ok()?));
                let mine = parts.iter().position(|p| n.has_tag_name(p.root) && (whole || p.at.is_none() || p.at == at()));
                match mine {
                    Some(i) if !done[i] => {
                        done[i] = true;
                        element(&mut out, Some(n), &parts[i], &raw);
                    }
                    _ if parts.iter().any(|p| n.has_tag_name(p.root)) => out.push_str(&format!("{}\n", raw(n))),
                    _ => return None,
                }
            }
            NodeType::Comment if raw(n).starts_with(MARK) => {}
            _ if raw(n).is_empty() => {}
            _ => out.push_str(&format!("{}\n", raw(n))),
        }
    }
    // Просто текст: так релиз-группы кладут рядом своё описание релиза
    if existing.is_some() && !done.contains(&true) && doc.root_element().children().any(|n| n.is_text() && !raw(n).is_empty()) {
        return None;
    }
    for (p, _) in parts.iter().zip(done).filter(|x| !x.1) {
        element(&mut out, None, p, &raw);
    }
    Some(out)
}
fn element(out: &mut String, was: Option<Node>, p: &Part, raw: &dyn Fn(Node) -> String) {
    let had = |tag: &str| was.into_iter().flat_map(|w| w.children()).filter(|c| c.has_tag_name(tag)).collect::<Vec<_>>();
    // Открывающий тег остаётся со всеми атрибутами
    let open = was.and_then(|w| {
        let (all, first) = (raw(w), w.first_child()?);
        Some(all[..first.range().start - w.range().start].to_string())
    });
    let _ = writeln!(out, "{}", open.unwrap_or_else(|| format!("<{}>", p.root)));
    let mut line = |xml: &str| {
        let _ = writeln!(out, "  {xml}");
    };
    for f in &p.fields {
        let old = had(f.tag);
        if f.alias && old.is_empty() {
            continue;
        }
        for i in &f.items {
            let same = old.iter().find(|n| i.key.is_some() && f.tag != "uniqueid" && key_of(**n) == i.key);
            if f.tag == "ratings" {
                // Чужие оценки остаются рядом с нашей
                let others: String = old
                    .iter()
                    .flat_map(|n| n.children())
                    .filter(|n| n.has_tag_name("rating") && n.attribute("name") != Some("default"))
                    .map(|n| format!("\n    {}", raw(n)))
                    .collect();
                line(&format!("<ratings>\n    {}{others}\n  </ratings>", i.xml));
            } else {
                line(&same.map_or_else(|| i.xml.clone(), |n| raw(*n)));
            }
        }
        if f.tag == "uniqueid" {
            for n in old.iter().filter(|n| !f.items.iter().any(|i| i.key == key_of(**n))) {
                line(&raw(*n));
            }
        }
    }
    for n in was.into_iter().flat_map(|w| w.children()) {
        let ours = n.is_element() && p.fields.iter().any(|f| n.has_tag_name(f.tag));
        let s = raw(n);
        if !ours && !s.is_empty() {
            line(&s);
        }
    }
    let _ = writeln!(out, "</{}>", p.root);
}

#[derive(sqlx::FromRow)]
struct Row {
    kind: String,
    title: String,
    original_title: Option<String>,
    native_title: Option<String>,
    sort_title: Option<String>,
    tagline: Option<String>,
    overview: Option<String>,
    year: Option<i32>,
    release_date: Option<chrono::NaiveDate>,
    rating: Option<f64>,
    votes: Option<i32>,
    critic: Option<f32>,
    age_rating: Option<String>,
    status: Option<String>,
    runtime_ms: Option<i64>,
    genres: Vec<String>,
    keywords: Vec<String>,
    studios: Vec<String>,
    countries: Vec<String>,
    tmdb_id: Option<i64>,
    imdb_id: Option<String>,
    anilist_id: Option<i64>,
    tvmaze_id: Option<i64>,
    trailers: Json<Vec<Trailer>>,
    franchise: Option<String>,
    locked: Vec<String>,
    all_locked: Vec<String>,
}

async fn title_part(db: &PgPool, id: Uuid) -> sqlx::Result<Option<(Part, Vec<String>)>> {
    let Some(t): Option<Row> = sqlx::query_as(
        "SELECT t.kind, title, original_title, native_title, sort_title, tagline, overview, year, release_date, round(rating::numeric, 1)::float8 AS rating, votes, critic, age_rating, status,
            runtime_ms, genres, keywords, studios, countries, tmdb_id, imdb_id, anilist_id, tvmaze_id, trailers, f.name AS franchise, locked,
            array(SELECT DISTINCT l FROM unnest(locked || nfo_locked) l ORDER BY l) AS all_locked
         FROM titles t LEFT JOIN franchises f ON f.id = t.franchise_id WHERE t.id = $1",
    )
    .bind(id)
    .fetch_optional(db)
    .await?
    else {
        return Ok(None);
    };
    let people: Vec<(String, String, Option<String>)> = sqlx::query_as(
        "SELECT p.name, c.job, nullif(c.role, '') FROM credits c JOIN people p ON p.id = c.person_id WHERE c.title_id = $1 ORDER BY c.ord",
    )
    .bind(id)
    .fetch_all(db)
    .await?;
    let movie = t.kind == "movie";
    let cleared = |f: &str| t.locked.iter().any(|l| l == f);
    let mut p = Part { root: if movie { "movie" } else { "tvshow" }, at: None, fields: vec![] };
    p.one("title", Some(t.title), false);
    p.one("originaltitle", t.original_title, cleared("originalTitle"));
    p.one("nativetitle", t.native_title, cleared("nativeTitle"));
    p.one("sorttitle", t.sort_title, cleared("sortTitle"));
    if let Some(r) = t.rating {
        let votes = t.votes.map(|v| format!("<votes>{v}</votes>")).unwrap_or_default();
        p.put(
            "ratings",
            vec![Item {
                key: None,
                xml: format!("<rating name=\"default\" max=\"10\" default=\"true\"><value>{r:.1}</value>{votes}</rating>"),
            }],
        );
        p.alias("rating", Some(format!("{r:.1}")));
    }
    p.one("criticrating", t.critic.map(|c| format!("{c:.0}")), false);
    p.one("year", t.year.map(|y| y.to_string()), cleared("year"));
    if movie {
        let day = t.release_date.map(|d| d.to_string());
        p.one("premiered", day.clone(), cleared("releaseDate"));
        p.alias("releasedate", day);
    } else {
        let status = ended(t.status.as_deref()).map(|e| if e { "Ended" } else { "Continuing" });
        p.one("status", status.map(str::to_string), cleared("status"));
    }
    p.one("plot", t.overview, cleared("overview"));
    p.one("tagline", t.tagline, cleared("tagline"));
    p.one("runtime", t.runtime_ms.map(|r| r / 60_000).filter(|m| *m > 0).map(|m| m.to_string()), false);
    p.one("mpaa", t.age_rating, cleared("ageRating"));
    p.many("genre", &t.genres, cleared("genres"));
    p.many("tag", &t.keywords, cleared("tags"));
    p.many("country", &t.countries, cleared("countries"));
    p.many("studio", &t.studios, cleared("studios"));
    if let Some(f) = t.franchise {
        p.put("set", vec![Item { xml: format!("<set><name>{}</name></set>", escape(&f)), key: Some(f) }]);
    }
    if let Some(v) = t.trailers.0.first() {
        p.one("trailer", Some(format!("plugin://plugin.video.youtube/?action=play_video&videoid={}", v.id)), false);
    }
    let ids = [
        ("tmdb", t.tmdb_id.map(|v| v.to_string())),
        ("imdb", t.imdb_id.clone()),
        ("anilist", t.anilist_id.map(|v| v.to_string())),
        ("tvmaze", t.tvmaze_id.map(|v| v.to_string())),
    ];
    let known = ids.into_iter().filter_map(|(k, v)| Some((k, v?)));
    let ids: Vec<Item> = known
        .enumerate()
        .map(|(i, (k, v))| {
            let main = if i == 0 { " default=\"true\"" } else { "" };
            Item { key: Some(k.into()), xml: format!("<uniqueid type=\"{k}\"{main}>{}</uniqueid>", escape(&v)) }
        })
        .collect();
    if !ids.is_empty() {
        p.put("uniqueid", ids);
    }
    p.alias("tmdbid", t.tmdb_id.map(|v| v.to_string()));
    p.alias("imdbid", t.imdb_id);
    if !people.is_empty() || cleared("people") {
        let of = |job: &str| people.iter().filter(|p| p.1 == job).map(|p| p.0.clone()).collect::<Vec<_>>();
        for (tag, job) in [("director", "Режиссёр"), ("credits", "Сценарист"), ("composer", "Композитор")] {
            p.many(tag, &of(job), true);
        }
        let actors = people.iter().filter(|p| p.1 == "Актёр").map(|(name, _, role)| {
            let role = role.clone().unwrap_or_default();
            let tag = if role.is_empty() { String::new() } else { format!("\n    <role>{}</role>", escape(&role)) };
            Item { xml: format!("<actor>\n    <name>{}</name>{tag}\n  </actor>", escape(name)), key: Some(format!("{name}|{role}")) }
        });
        p.put("actor", actors.collect());
    }
    Ok(Some((p, t.all_locked)))
}

/// Описание тайтла из базы поверх `existing`, без отметки.
pub async fn title_xml(db: &PgPool, id: Uuid, existing: Option<&str>) -> sqlx::Result<Option<String>> {
    Ok(title_part(db, id).await?.and_then(|p| render(existing, &[p.0])))
}

async fn episode_parts(db: &PgPool, ids: &[Uuid]) -> sqlx::Result<(Vec<Part>, Vec<String>)> {
    type Ep = (i32, i32, Option<String>, Option<String>, Option<chrono::NaiveDate>, Option<i64>, Vec<String>);
    let rows: Vec<Ep> = sqlx::query_as(
        "SELECT season, number, title, overview, air_date, runtime_ms::int8, locked FROM episodes WHERE id = ANY($1) ORDER BY season, number",
    )
    .bind(ids)
    .fetch_all(db)
    .await?;
    let mut locks: Vec<String> = rows.iter().flat_map(|r| r.6.clone()).collect();
    locks.sort_unstable();
    locks.dedup();
    let part = |(season, number, title, overview, day, runtime, locked): Ep| {
        let cleared = |f: &str| locked.iter().any(|l| l == f);
        let mut p = Part { root: "episodedetails", at: Some((season, number)), fields: vec![] };
        p.one("title", title, cleared("title"));
        p.one("season", Some(season.to_string()), false);
        p.one("episode", Some(number.to_string()), false);
        p.one("plot", overview, cleared("overview"));
        p.one("aired", day.map(|d| d.to_string()), cleared("airDate"));
        p.one("runtime", runtime.map(|r| r / 60_000).filter(|m| *m > 0).map(|m| m.to_string()), false);
        p
    };
    Ok((rows.into_iter().map(part).collect(), locks))
}

/// Пишет `.nfo` тайтла и его серий, если медиатека этого просит.
pub async fn title(st: &AppState, id: Uuid) -> anyhow::Result<()> {
    // Правки, сделанные в самом файле, сначала забираем: иначе мы бы их стёрли
    nfo::apply(st, id, When::Seen).await?;
    let Some(place) = nfo::place(&st.db, id).await?.filter(|p| p.options.write_nfo && !p.first) else { return Ok(()) };
    if let Some(path) = place.nfo().await
        && let Some((part, locked)) = title_part(&st.db, id).await?
    {
        put(&path, &[part], &locked, &place.folders).await?;
    }
    for (path, episodes) in place.files.iter().filter(|f| place.is_series() && !f.1.is_empty()) {
        let ids: Vec<Uuid> = episodes.iter().map(|e| e.0).collect();
        let (parts, locked) = episode_parts(&st.db, &ids).await?;
        put(&path.with_extension("nfo"), &parts, &locked, &place.folders).await?;
    }
    Ok(())
}
async fn put(path: &std::path::Path, parts: &[Part], locked: &[String], folders: &[String]) -> anyhow::Result<()> {
    let had = nfo::load(path).await;
    // Есть, но не текст или слишком велик — это не описание
    let unknown = had.is_none() && tokio::fs::symlink_metadata(path).await.is_ok();
    let Some(body) = render(had.as_deref(), parts).filter(|_| !unknown) else {
        tracing::warn!(path = %path.display(), "foreign .nfo is left alone");
        return Ok(());
    };
    let text = stamped(&body, locked);
    if had.as_ref() != Some(&text) {
        disk::replace(path, folders, &text).await?;
    }
    Ok(())
}

/// Ставит запись в очередь тем из тайтлов, чья медиатека пишет `.nfo`.
pub async fn queue(db: &PgPool, ids: &[Uuid]) -> sqlx::Result<()> {
    let rows: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT id, title FROM titles t WHERE id = ANY($1) AND EXISTS (SELECT 1 FROM files f JOIN libraries l ON l.id = f.library_id
            WHERE f.title_id = t.id AND f.kind = 'video' AND f.torrent_id IS NULL AND l.options->'writeNfo' = 'true')",
    )
    .bind(ids)
    .fetch_all(db)
    .await?;
    for (id, name) in rows {
        let label = format!("Запись .nfo: {name}");
        jobs::enqueue(db, New { kind: "nfo", key: id.to_string(), label, priority: 4, payload: serde_json::json!({}) }).await?;
    }
    Ok(())
}
/// Запись включили: `.nfo` получают все тайтлы медиатеки.
pub async fn queue_library(db: &PgPool, library: Uuid) -> sqlx::Result<()> {
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT title_id FROM files WHERE library_id = $1 AND kind = 'video' AND title_id IS NOT NULL AND NOT missing",
    )
    .bind(library)
    .fetch_all(db)
    .await?;
    queue(db, &ids).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn movie(title: &str) -> Part {
        let mut p = Part { root: "movie", at: None, fields: vec![] };
        p.one("title", Some(title.into()), false);
        p.one("plot", None, false);
        p.one("tagline", None, true);
        p.many("genre", &["Драма".into()], false);
        p.alias("rating", Some("8.1".into()));
        p.alias("tmdbid", Some("42".into()));
        p.put("uniqueid", vec![Item { key: Some("tmdb".into()), xml: "<uniqueid type=\"tmdb\" default=\"true\">42</uniqueid>".into() }]);
        p.put(
            "actor",
            vec![Item {
                key: Some("Сигрид Хольм|Анна".into()), xml: "<actor><name>Сигрид Хольм</name></actor>".into()
            }],
        );
        p
    }

    #[test]
    fn foreign_parts_survive() {
        let old = "<?xml version=\"1.0\"?>\n<!-- своё -->\n<movie xmlns:x=\"urn:x\" a=\"1 > 0\">\n<title>Старое</title><plot>Что было</plot><tagline>Убрать</tagline><genre>Комедия</genre><genre>Ужасы</genre>
            <rating>5</rating><x:mine>да &amp; нет</x:mine><uniqueid type=\"kinopoisk\">7</uniqueid><uniqueid type=\"tmdb\">1</uniqueid>
            <actor><name>Сигрид Хольм</name><role>Анна</role><thumb>a.jpg</thumb></actor><lockdata>false</lockdata></movie>\nhttps://example.test/1";
        let new = render(Some(old), &[movie("Ёж & <Ко>")]).unwrap();
        for kept in [
            "<!-- своё -->",
            "<movie xmlns:x=\"urn:x\" a=\"1 > 0\">",
            "<plot>Что было</plot>",
            "<x:mine>да &amp; нет</x:mine>",
            "kinopoisk\">7<",
            "<thumb>a.jpg</thumb>",
            "<lockdata>false</lockdata>",
            "https://example.test/1",
            "<title>Ёж &amp; &lt;Ко&gt;</title>",
            "<rating>8.1</rating>",
        ] {
            assert!(new.contains(kept), "{kept}\n{new}");
        }
        for gone in ["Старое", "Комедия", "Ужасы", "Убрать", ">1<", "tmdbid"] {
            assert!(!new.contains(gone), "{gone}\n{new}");
        }
        assert_eq!(render(Some(&new), &[movie("Ёж & <Ко>")]).unwrap(), new, "повторная запись ничего не меняет");
    }

    #[test]
    fn unknown_text_is_left_alone() {
        for odd in ["Релиз группы · 1080p", "<movie><title>", "<tvshow/>", "<a href=1>"] {
            assert!(render(Some(odd), &[movie("Маяк")]).is_none(), "{odd}");
        }
    }

    #[test]
    fn stamp_tells_edits() {
        let body = render(None, &[movie("Маяк")]).unwrap();
        let mine = stamped(&body, &["title".into(), "images.poster".into()]);
        let s = stamp(&mine).unwrap();
        assert!(s.intact);
        assert_eq!(s.locked, ["title", "images.poster"]);
        assert!(!stamp(&mine.replace("Маяк", "Маяки")).unwrap().intact);
        assert!(stamp("<movie/>").is_none());
        // Отметка не копится: следующая запись ставит свою
        let again = stamped(&render(Some(&mine), &[movie("Маяк")]).unwrap(), &[]);
        assert_eq!(again.matches(MARK).count(), 1);
    }

    #[test]
    fn two_episodes_share_a_file() {
        let ep = |n: i32, title: &str| {
            let mut p = Part { root: "episodedetails", at: Some((1, n)), fields: vec![] };
            p.one("title", Some(title.into()), false);
            p.one("season", Some("1".into()), false);
            p.one("episode", Some(n.to_string()), false);
            p
        };
        let first = render(None, &[ep(1, "Прилив"), ep(2, "Отлив")]).unwrap();
        let second = render(Some(&first.replace("Отлив", "Штиль")), &[ep(1, "Прилив"), ep(2, "Отлив")]).unwrap();
        assert_eq!(first, second);
        assert_eq!(nfo::parse_episodes(&second).len(), 2);
    }
}
