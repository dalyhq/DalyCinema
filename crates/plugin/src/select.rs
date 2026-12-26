//! Разбор HTML и XML — на стороне сервера: в плагин этот код не попадает.

use std::collections::{BTreeMap, HashMap};

use roxmltree::Node;
use scraper::{ElementRef, Html, Selector};

use crate::{Error, Result, fail, wire::Select};

const MAX_ROWS: usize = 2000;
const MAX_OPEN: usize = 5000;
type Row = BTreeMap<String, String>;

pub fn select(s: &Select, text: &str) -> Result<Vec<Row>> {
    let fields: Vec<_> = s.fields.iter().map(|(name, rule)| (name.as_str(), split(rule))).collect();
    let mut found = if s.xml { xml(&s.rows, &fields, text) } else { html(&s.rows, &fields, text) }?;
    if let Some(base) = s.base.as_deref().and_then(|b| b.parse::<url::Url>().ok()) {
        let links: Vec<&str> =
            fields.iter().filter(|f| f.1.1.is_some_and(|a| ["href", "src", "action"].contains(&a))).map(|f| f.0).collect();
        for (_, v) in found.iter_mut().flatten().filter(|(name, _)| links.contains(&name.as_str())) {
            if let Ok(full) = base.join(v) {
                *v = full.into();
            }
        }
    }
    Ok(found)
}

/// `a.name@href` → селектор и атрибут. Собачка бывает и внутри кавычек селектора.
fn split(rule: &str) -> (&str, Option<&str>) {
    let name = |a: &str| !a.is_empty() && a.chars().all(|c| c.is_ascii_alphanumeric() || "-_:.".contains(c));
    match rule.rsplit_once('@') {
        Some((select, attr)) if name(attr) => (select.trim(), Some(attr)),
        _ => (rule.trim(), None),
    }
}
fn clean(s: String) -> Option<String> {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    (!s.is_empty()).then_some(s)
}

/// Время разбора растёт с квадратом глубины: мегабайт незакрытых `<div>` занял бы минуты. Поэтому глубину прикидываем заранее.
fn bottomless(text: &str) -> bool {
    // Эти закрывать не нужно, на неряшливых страницах их тысячи
    const FREE: [&str; 21] = [
        "p", "li", "td", "th", "tr", "dt", "dd", "option", "br", "hr", "img", "input", "meta", "link", "wbr", "source", "area", "col",
        "tbody", "thead", "colgroup",
    ];
    let mut open: HashMap<String, usize> = HashMap::new();
    let mut deep = 0;
    for tag in text.split('<').skip(1) {
        let close = tag.starts_with('/');
        let name = tag.trim_start_matches('/').split(|c: char| !c.is_ascii_alphanumeric() && c != '-').next().unwrap_or_default();
        let name = name[..name.len().min(20)].to_ascii_lowercase();
        if name.is_empty() || FREE.contains(&name.as_str()) {
            continue;
        }
        let n = open.entry(name).or_default();
        if !close {
            (*n, deep) = (*n + 1, deep + 1);
        } else if *n > 0 {
            (*n, deep) = (*n - 1, deep - 1);
        }
        if deep > MAX_OPEN {
            return true;
        }
    }
    false
}

fn html(rows: &str, fields: &[(&str, (&str, Option<&str>))], text: &str) -> Result<Vec<Row>> {
    let css = |s: &str| Selector::parse(s).map_err(|_| Error::new(format!("непонятный селектор «{s}»")));
    let rows = css(rows)?;
    let fields = fields
        .iter()
        .map(|(name, (select, attr))| Ok((*name, (!select.is_empty()).then(|| css(select)).transpose()?, *attr)))
        .collect::<Result<Vec<_>>>()?;
    let value = |e: ElementRef, attr: Option<&str>| match attr {
        Some(a) => clean(e.attr(a)?.into()),
        None => clean(e.text().collect::<Vec<_>>().join(" ")),
    };
    let row = |e: ElementRef| {
        let of = |(name, css, attr): &(&str, Option<Selector>, Option<&str>)| {
            let found = match css {
                Some(css) => e.select(css).find_map(|e| value(e, *attr)),
                None => value(e, *attr),
            };
            Some((name.to_string(), found?))
        };
        fields.iter().filter_map(of).collect()
    };
    if bottomless(text) {
        return fail("слишком глубокая разметка");
    }
    let doc = Html::parse_document(text);
    Ok(doc.select(&rows).take(MAX_ROWS).map(row).collect())
}

/// `attr[name=seeders]` → тег и условие на атрибут.
fn tag(rule: &str) -> Result<(&str, Option<(&str, &str)>)> {
    let Some((tag, rest)) = rule.split_once('[') else { return Ok((rule, None)) };
    match rest.strip_suffix(']').and_then(|r| r.split_once('=')) {
        Some((name, value)) => Ok((tag, Some((name, value.trim_matches(['"', '\'']))))),
        None => fail(format!("непонятное правило «{rule}»")),
    }
}
fn fits(n: Node, (name, cond): (&str, Option<(&str, &str)>)) -> bool {
    n.is_element()
        && n.tag_name().name().eq_ignore_ascii_case(name.rsplit(':').next().unwrap_or(name))
        && cond.is_none_or(|(a, v)| n.attribute(a).is_some_and(|x| x.eq_ignore_ascii_case(v)))
}
fn xml(rows: &str, fields: &[(&str, (&str, Option<&str>))], text: &str) -> Result<Vec<Row>> {
    let doc = roxmltree::Document::parse(text.trim_start()).map_err(|_| Error::new("это не XML"))?;
    let rows = tag(rows)?;
    let fields = fields
        .iter()
        .map(|(name, (select, attr))| Ok((*name, (!select.is_empty()).then(|| tag(select)).transpose()?, *attr)))
        .collect::<Result<Vec<_>>>()?;
    let value = |n: Node, attr: Option<&str>| match attr {
        Some(a) => clean(n.attribute(a)?.into()),
        None => clean(n.descendants().filter_map(|t| t.is_text().then(|| t.text())?).collect::<String>()),
    };
    let row = |n: Node| {
        let of = |(name, rule, attr): &(&str, Option<_>, Option<&str>)| {
            let found = match rule {
                Some(rule) => n.descendants().skip(1).filter(|c| fits(*c, *rule)).find_map(|c| value(c, *attr)),
                None => value(n, *attr),
            };
            Some((name.to_string(), found?))
        };
        fields.iter().filter_map(of).collect()
    };
    Ok(doc.descendants().filter(|n| fits(*n, rows)).take(MAX_ROWS).map(row).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(xml: bool, rows: &str, fields: &[(&str, &str)], text: &str) -> Result<Vec<Row>> {
        let fields = fields.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
        select(&Select { rows: rows.into(), fields, xml, base: None }, text)
    }

    #[test]
    fn html_rows() {
        let page = r#"<table><tr data-id="5"><td><a class="n" href="/t/5">Северный
            <b>ветер</b></a></td></tr><tr><td></td></tr></table>"#;
        let rows = run(false, "tr", &[("title", "a.n"), ("link", "a[href*='/t/']@href"), ("id", "@data-id"), ("all", "")], page).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!((rows[0]["title"].as_str(), rows[0]["link"].as_str(), rows[0]["id"].as_str()), ("Северный ветер", "/t/5", "5"));
        assert_eq!(rows[0]["all"], "Северный ветер");
        assert!(rows[1].is_empty());
        let links =
            Select { rows: "a".into(), fields: vec![("l".into(), "@href".into())], xml: false, base: Some("https://a.example/x/".into()) };
        let found = select(&links, "<a href='t/5'></a><a href='magnet:?xt=1'></a>").unwrap();
        assert_eq!((found[0]["l"].as_str(), found[1]["l"].as_str()), ("https://a.example/x/t/5", "magnet:?xt=1"));
        assert_eq!(run(false, "tr[", &[], page).unwrap_err().text, "непонятный селектор «tr[»");
        assert_eq!(split("a[href='x@y']"), ("a[href='x@y']", None));
    }

    /// На сервере разбор идёт в потоке с обычным стеком: чужая страница не должна его переполнить.
    #[test]
    fn bottomless_pages_are_refused() {
        let deep = |xml: bool, open: &str| {
            let text = open.repeat(200_000);
            let rule = Select { rows: "a".into(), fields: vec![("t".into(), String::new())], xml, base: None };
            std::thread::Builder::new().stack_size(2 << 20).spawn(move || select(&rule, &text)).unwrap().join().unwrap()
        };
        assert!(deep(false, "<div>").unwrap_err().text.contains("глубокая") && deep(false, "<div></x>").is_err());
        assert!(deep(false, "<div><br><p>a</div>").is_ok());
        assert!(deep(true, "<a>").is_err());
    }

    #[test]
    fn xml_rows() {
        let feed = r#"<rss xmlns:t="urn:t"><channel><title>лента</title><item><title><![CDATA[Маяк & море]]></title><enclosure url="/7.torrent"/>
            <t:attr name="size" value="9"/><t:attr name="seeders" value="12"/></item></channel></rss>"#;
        let fields = [("title", "title"), ("link", "enclosure@url"), ("up", "t:attr[name=seeders]@value")];
        let rows = run(true, "item", &fields, feed).unwrap();
        assert_eq!((rows[0]["title"].as_str(), rows[0]["link"].as_str(), rows[0]["up"].as_str()), ("Маяк & море", "/7.torrent", "12"));
        assert!(run(true, "item", &[], "<html>").is_err());
    }
}
