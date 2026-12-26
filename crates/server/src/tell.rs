//! Сервер думает по-русски, а отвечает на языке того, кто спросил.
//!
//! Отказы, причины и названия задач в коде записаны по-русски, жанры и страны в базе — тоже. Ответ переводит их на выходе:
//! фразы — по словарю `locales/<код>/phrases.json`, где ключ — сама фраза с `{}` на месте подстановок, жанры и страны — по
//! `server.json`. Названий, описаний и слов людей перевод не касается: он смотрит только на свои поля.

use std::{collections::HashMap, sync::LazyLock};

use axum::{
    body::{Body, to_bytes},
    extract::Request,
    http::{HeaderValue, header},
    middleware::Next,
    response::Response,
};
use serde_json::Value;

use crate::say::{self, Lang, lang};

// FILES — код языка и его phrases.json
include!(concat!(env!("OUT_DIR"), "/phrases.rs"));

/// Поля, в которых сервер говорит сам.
const WORDS: [&str; 7] = ["message", "error", "lastError", "reason", "label", "langName", "job"];
/// Больше этого ответ с фразами не бывает
const MOST: usize = 32 << 20;

tokio::task_local! { static LANG: Lang; }
/// Язык запроса, который сейчас исполняется. Вне запроса — русский.
pub fn here() -> Lang {
    LANG.try_with(|l| *l).unwrap_or(Lang::RU)
}

struct Book {
    whole: HashMap<String, String>,
    /// Фразы с подстановками: куски между ними и перевод. Сперва те, где своих слов больше
    parts: Vec<(Vec<String>, String)>,
}
static BOOKS: LazyLock<HashMap<&str, Book>> = LazyLock::new(|| FILES.iter().map(|(code, text)| (*code, book(code, text))).collect());

fn book(code: &str, text: &str) -> Book {
    let all: HashMap<String, String> = serde_json::from_str(text).unwrap_or_else(|e| {
        tracing::error!(language = code, error = %e, "cannot read the phrases");
        HashMap::new()
    });
    let (parts, whole): (Vec<_>, Vec<_>) = all.into_iter().partition(|(k, _)| k.contains("{}"));
    let mut parts: Vec<(Vec<String>, String)> = parts.into_iter().map(|(k, v)| (k.split("{}").map(String::from).collect(), v)).collect();
    parts.sort_by_key(|(p, v)| (std::cmp::Reverse(p.iter().map(String::len).sum::<usize>()), v.clone()));
    Book { whole: whole.into_iter().collect(), parts }
}

/// Что стоит на местах подстановок. Не та фраза — пусто.
fn slots<'a>(text: &'a str, parts: &[String]) -> Option<Vec<&'a str>> {
    let (first, rest) = parts.split_first()?;
    let (last, middle) = rest.split_last()?;
    let mut left = text.strip_prefix(first.as_str())?.strip_suffix(last.as_str())?;
    let mut out = Vec::with_capacity(rest.len());
    for part in middle {
        let (slot, next) = left.split_once(part.as_str())?;
        out.push(slot);
        left = next;
    }
    out.push(left);
    Some(out)
}

/// Ставит значения: `{}` — по порядку, `{2}` — по номеру.
fn put(text: &str, with: &[String]) -> String {
    let (mut out, mut rest, mut next) = (String::new(), text, 0);
    while let Some(at) = rest.find('{') {
        out += &rest[..at];
        rest = &rest[at..];
        let end = rest.find('}').map(|e| &rest[1..e]);
        let slot = match end {
            Some("") => {
                next += 1;
                Some(next)
            }
            Some(n) => n.parse::<usize>().ok(),
            None => None,
        };
        match slot.and_then(|n| with.get(n.checked_sub(1)?)) {
            Some(v) => {
                out += v;
                rest = &rest[end.map_or(0, str::len) + 2..];
            }
            None => {
                out.push('{');
                rest = &rest[1..];
            }
        }
    }
    out + rest
}

fn cyrillic(s: &str) -> bool {
    s.chars().any(|c| matches!(c, 'а'..='я' | 'А'..='Я' | 'ё' | 'Ё'))
}

/// Фраза сервера на этом языке. `None` — это не его слова: чужое название, ответ чужого сайта, слова человека.
fn find(b: &Book, text: &str, deep: u8) -> Option<String> {
    if !cyrillic(text) {
        return None;
    }
    // В словаре неразрывных пробелов нет, а сами фразы с ними бывают
    let plain;
    let text = if text.contains('\u{a0}') {
        plain = text.replace('\u{a0}', " ");
        plain.as_str()
    } else {
        text
    };
    if let Some(t) = b.whole.get(text) {
        return Some(t.clone());
    }
    if deep == 0 {
        return None;
    }
    let inner = |s: &str| find(b, s, deep - 1).unwrap_or_else(|| s.to_string());
    let whole = || b.parts.iter().find_map(|(p, t)| Some(put(t, &slots(text, p)?.into_iter().map(inner).collect::<Vec<_>>())));
    // Несколько причин подряд: «фильм, раздающих 5» или «не получилось удалить файл: занят»
    let several = || {
        ["; ", ", ", ": ", " · "].iter().find_map(|by| {
            let list: Vec<(&str, Option<String>)> = text.split(by).map(|s| (s, find(b, s, deep - 1))).collect();
            let some = list.len() > 1 && list.iter().any(|x| x.1.is_some());
            some.then(|| list.into_iter().map(|(s, t)| t.unwrap_or_else(|| s.into())).collect::<Vec<_>>().join(by))
        })
    };
    whole().or_else(several)
}
pub fn phrase(text: &str, lang: Lang) -> Option<String> {
    if lang == Lang::RU {
        return None;
    }
    find(BOOKS.get(lang.code()).or_else(|| BOOKS.get("en"))?, text, 4)
}
/// То же для полей, куда пишут и люди: там переводит тот, кто точно говорит от имени сервера.
pub fn say(text: impl Into<String>) -> String {
    let text = text.into();
    phrase(&text, here()).unwrap_or(text)
}

/// Названия, которые записал в базу сам сервер: пока их не переименовали, они тоже его слова.
const GIVEN: [&str; 5] = ["Друг", "Помощник", "Зритель", "Детский", "Обычный"];
pub fn given(name: String) -> String {
    if GIVEN.contains(&name.as_str()) { say(name) } else { name }
}

// ——— Жанры и страны ———

/// Как их пишут другие каталоги
const GENRES: [(&str, &str); 17] = [
    ("экшен", "action"),
    ("экшн", "action"),
    ("екшн", "action"),
    ("нф и фэнтези", "scifi_fantasy"),
    ("нф", "scifi"),
    ("science fiction", "scifi"),
    ("science-fiction", "scifi"),
    ("наукова фантастика", "scifi"),
    ("романтика", "romance"),
    ("сверхъестественное", "supernatural"),
    ("телевизионный фильм", "tv_movie"),
    ("телевізійний фільм", "tv_movie"),
    ("військовий", "war"),
    ("children", "kids"),
    ("sport", "sport"),
    ("война и политика", "war_politics"),
    ("історичний", "history"),
];
const COUNTRIES: [(&str, &str); 14] = [
    ("united states of america", "US"),
    ("usa", "US"),
    ("соединённые штаты америки", "US"),
    ("соединенные штаты", "US"),
    ("uk", "GB"),
    ("korea, republic of", "KR"),
    ("республика корея", "KR"),
    ("корея южная", "KR"),
    ("czech republic", "CZ"),
    ("russian federation", "RU"),
    ("российская федерация", "RU"),
    ("viet nam", "VN"),
    ("turkey", "TR"),
    ("palestinian territory", "PS"),
];
fn key(name: &str) -> String {
    name.trim().to_lowercase().replace(" and ", " & ")
}
/// Название на любом языке → код
struct Names(HashMap<String, String>);
impl Names {
    fn new(of: &str, more: &[(&str, &str)]) -> Self {
        let mut all: HashMap<String, String> = more.iter().map(|(n, c)| (key(n), (*c).into())).collect();
        for (code, name) in say::every(of) {
            all.entry(key(name)).or_insert_with(|| code.into());
        }
        Self(all)
    }
}
static GENRE: LazyLock<Names> = LazyLock::new(|| Names::new("genre", &GENRES));
static COUNTRY: LazyLock<Names> = LazyLock::new(|| Names::new("country", &COUNTRIES));

fn named(all: &Names, of: &str, name: &str, lang: Lang) -> Option<&'static str> {
    lang.look(&format!("{of}.{}", all.0.get(&key(name))?))
}
pub fn genre(name: &str, lang: Lang) -> String {
    named(&GENRE, "genre", name, lang).unwrap_or(name).into()
}
fn country(name: &str, lang: Lang) -> String {
    named(&COUNTRY, "country", name, lang).unwrap_or(name).into()
}
fn all(list: Vec<String>, one: fn(&str, Lang) -> String) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(list.len());
    for name in list {
        let name = one(&name, Lang::RU);
        if !out.contains(&name) {
            out.push(name);
        }
    }
    out
}
/// Жанры так, как они лежат в базе: один жанр — одно название, на каком бы языке и откуда бы он ни пришёл.
pub fn genres(list: Vec<String>) -> Vec<String> {
    all(list, genre)
}
pub fn countries(list: Vec<String>) -> Vec<String> {
    all(list, country)
}

/// Приводит к одному виду то, что записали прежние версии и другие каталоги.
pub async fn tidy(db: &sqlx::PgPool) -> sqlx::Result<()> {
    for table in ["titles", "universe"] {
        for (column, one) in [("genres", genre as fn(&str, Lang) -> String), ("countries", country)] {
            let have: Vec<String> =
                sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT DISTINCT unnest({column}) FROM {table}"))).fetch_all(db).await?;
            let (from, to): (Vec<String>, Vec<String>) =
                have.into_iter().map(|h| (one(&h, Lang::RU), h)).filter(|(t, h)| t != h).map(|(t, h)| (h, t)).unzip();
            if from.is_empty() {
                continue;
            }
            // Два прежних названия могли стать одним: повтор убираем, порядок остаётся
            let done = sqlx::query(sqlx::AssertSqlSafe(format!(
                "UPDATE {table} t SET {column} = array(
                    SELECT n FROM (SELECT coalesce(m.b, x.v) AS n, min(x.i) AS i FROM unnest(t.{column}) WITH ORDINALITY x(v, i)
                        LEFT JOIN unnest($1::text[], $2::text[]) m(a, b) ON m.a = x.v GROUP BY 1) y ORDER BY i)
                 WHERE t.{column} && $1::text[]"
            )))
            .bind(&from)
            .bind(&to)
            .execute(db)
            .await?;
            tracing::info!(table, column, rows = done.rows_affected(), "names are tidy now");
        }
    }
    Ok(())
}

// ——— Ответ ———

/// Переводит в ответе то, что сказал сам сервер. `at` — имя поля, в котором лежит значение.
pub fn walk(v: &mut Value, at: &str, lang: Lang) {
    match v {
        Value::String(s) => {
            let new = match at {
                "genres" | "topGenres" => Some(genre(s, lang)),
                "countries" => Some(country(s, lang)),
                _ if WORDS.contains(&at) => phrase(s, lang),
                _ => None,
            };
            if let Some(new) = new {
                *s = new;
            }
        }
        Value::Array(list) => list.iter_mut().for_each(|x| walk(x, at, lang)),
        Value::Object(o) => {
            for (k, v) in o.iter_mut() {
                // Жанр с числом: {name, count}
                let at = if k == "name" && matches!(at, "genres" | "topGenres" | "countries") { at } else { k.as_str() };
                walk(v, at, lang);
            }
        }
        _ => {}
    }
}

pub async fn answer(req: Request, next: Next) -> Response {
    let lang = lang(req.headers());
    let root = if req.uri().path().ends_with("/genres") { "genres" } else { "" };
    // Правка тайтла узнаёт работу человека по названию из базы и переводит её сама
    let edit = req.uri().path().ends_with("/edit");
    let res = LANG.scope(lang, next.run(req)).await;
    let h = res.headers();
    let ours = h.get(header::CONTENT_TYPE).is_some_and(|t| t.as_bytes().starts_with(b"application/json"))
        && !h.contains_key(header::CONTENT_DISPOSITION)
        && !h.contains_key(header::CONTENT_ENCODING);
    if lang == Lang::RU || !ours {
        return res;
    }
    let (mut parts, body) = res.into_parts();
    let Ok(data) = to_bytes(body, MOST).await else {
        tracing::error!("an answer is too big to translate");
        parts.status = axum::http::StatusCode::INTERNAL_SERVER_ERROR;
        return Response::from_parts(parts, Body::empty());
    };
    let Ok(mut v) = serde_json::from_slice::<Value>(&data) else { return Response::from_parts(parts, Body::from(data)) };
    let people = v.get_mut("people").filter(|_| edit).map(Value::take);
    walk(&mut v, root, lang);
    if let Some(p) = people {
        v["people"] = p;
    }
    parts.headers.remove(header::CONTENT_LENGTH);
    parts.headers.append(header::VARY, HeaderValue::from_static("accept-language"));
    Response::from_parts(parts, Body::from(v.to_string()))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn small() -> Book {
        book(
            "test",
            r#"{"фильм": "film", "озвучка {}: {}": "{1} dub by {2}", "раздающих {}": "{} seeders", "раздача «{}»: {}": "“{}”: {}", "внутри нет видео": "no video inside", "{} ГБ": "{} GB"}"#,
        )
    }

    #[test]
    fn phrases_are_found_whole_and_in_parts() {
        let b = small();
        let t = |s: &str| find(&b, s, 4);
        assert_eq!(t("внутри нет\u{a0}видео").as_deref(), Some("no video inside"));
        assert_eq!(
            t("раздача «Кино 5»: внутри нет видео").as_deref(),
            Some("“Кино 5”: no video inside"),
            "чужое название остаётся как есть"
        );
        assert_eq!(t("фильм, озвучка RU: Маяк, раздающих 5").as_deref(), Some("film, RU dub by Маяк, 5 seeders"));
        assert_eq!(t("Северный свет"), None);
        assert_eq!(t("Released"), None);
        assert_eq!(phrase("внутри нет видео", Lang::RU), None);
    }

    #[test]
    fn numbers_may_change_places() {
        let with = ["a".to_string(), "b".into()];
        assert_eq!(put("{2} of {1}, {page}", &with), "b of a, {page}");
        assert_eq!(put("{} — {}{", &with), "a — b{");
        assert_eq!(put("{9}", &with), "{9}");
    }

    #[test]
    fn one_genre_has_one_name() {
        let list = |l: &[&str]| l.iter().map(ToString::to_string).collect::<Vec<_>>();
        assert_eq!(genres(list(&["фантастика", "Sci-Fi", "Экшен", "боевик", "Своё"])), ["Фантастика", "Боевик", "Своё"]);
        assert_eq!(countries(list(&["United States of America", "Japan", "Япония"])), ["США", "Япония"]);
        assert_eq!(genre("драма", Lang::EN), "Drama");
        assert_eq!(genre("Своё", Lang::EN), "Своё");
    }

    #[test]
    fn only_own_words_change() {
        let mut v = json!({"title": "Драма", "name": "фильм", "genres": ["Драма"], "countries": ["Япония"], "error": {"message": "не найдено"},
            "facets": {"genres": [{"value": "Драма", "name": "Драма", "count": 2}]}});
        walk(&mut v, "", Lang::EN);
        assert_eq!((&v["title"], &v["name"]), (&json!("Драма"), &json!("фильм")));
        assert_eq!((&v["genres"][0], &v["countries"][0]), (&json!("Drama"), &json!("Japan")));
        assert_eq!(v["facets"]["genres"][0], json!({"value": "Драма", "name": "Drama", "count": 2}));
    }
}
