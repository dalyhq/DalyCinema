//! Значок SVG собирается заново из одних рисующих частей.
//!
//! Сайт показывает значок только картинкой, где скрипты и так не выполняются; чистка — на случай, если его откроют иначе.

use std::fmt::Write;

use roxmltree::{Document, Node};

const TAGS: [&str; 16] = [
    "svg",
    "g",
    "path",
    "circle",
    "ellipse",
    "rect",
    "line",
    "polyline",
    "polygon",
    "defs",
    "linearGradient",
    "radialGradient",
    "stop",
    "clipPath",
    "mask",
    "title",
];
const ATTRIBUTES: [&str; 45] = [
    "id",
    "viewBox",
    "width",
    "height",
    "x",
    "y",
    "x1",
    "y1",
    "x2",
    "y2",
    "cx",
    "cy",
    "r",
    "rx",
    "ry",
    "fx",
    "fy",
    "d",
    "points",
    "transform",
    "fill",
    "fill-rule",
    "fill-opacity",
    "stroke",
    "stroke-width",
    "stroke-linecap",
    "stroke-linejoin",
    "stroke-dasharray",
    "stroke-dashoffset",
    "stroke-miterlimit",
    "stroke-opacity",
    "opacity",
    "clip-path",
    "clip-rule",
    "mask",
    "color",
    "offset",
    "stop-color",
    "stop-opacity",
    "gradientUnits",
    "gradientTransform",
    "spreadMethod",
    "clipPathUnits",
    "maskUnits",
    "preserveAspectRatio",
];

/// SVG из одних рисующих частей. Чистое не меняется.
pub fn clean(raw: &[u8]) -> Result<Vec<u8>, &'static str> {
    let text = std::str::from_utf8(raw).map_err(|_| "значок SVG — не в UTF-8")?;
    // Объявления сущностей разбор не принимает: ни подстановок, ни чужих файлов
    let doc = Document::parse(text).map_err(|_| "значок SVG не читается")?;
    let root = doc.root_element();
    if root.tag_name().name() != "svg" {
        return Err("значок — не SVG");
    }
    let sides: Vec<f32> =
        root.attribute("viewBox").unwrap_or_default().split([' ', ',']).filter(|s| !s.is_empty()).filter_map(|s| s.parse().ok()).collect();
    if !matches!(sides[..], [_, _, w, h] if w > 0.0 && w == h) {
        return Err("значку SVG нужен квадратный viewBox");
    }
    let mut out = String::new();
    draw(root, &mut out, 0).ok_or("значок SVG слишком сложный")?;
    Ok(out.into_bytes())
}

fn draw(n: Node, out: &mut String, depth: usize) -> Option<()> {
    let tag = n.tag_name().name();
    if !TAGS.contains(&tag) {
        return Some(());
    }
    if depth > 30 {
        return None;
    }
    let _ = write!(out, "<{tag}");
    if depth == 0 {
        out.push_str(r#" xmlns="http://www.w3.org/2000/svg""#);
    }
    for a in n.attributes().filter(|a| a.namespace().is_none() && ATTRIBUTES.contains(&a.name()) && harmless(a.value())) {
        let _ = write!(out, r#" {}="{}""#, a.name(), escape(a.value()));
    }
    out.push('>');
    for c in n.children() {
        if c.is_element() {
            draw(c, out, depth + 1)?;
        } else if tag == "title" {
            out.push_str(&escape(c.text().unwrap_or_default()));
        }
    }
    let _ = write!(out, "</{tag}>");
    Some(())
}
/// Ссылаться можно только на части этого же значка: `url(#круг)`.
fn harmless(value: &str) -> bool {
    let v: String = value.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_lowercase();
    !v.contains(['\\', '<']) && !v.contains("script") && !v.contains("data:") && v.matches("url(").count() == v.matches("url(#").count()
}
fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn svg(text: &str) -> Result<String, &'static str> {
        clean(text.as_bytes()).map(|b| String::from_utf8(b).unwrap())
    }

    #[test]
    fn only_drawing_is_left() {
        let evil = r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 24 24" onload="alert(1)">
            <script>alert(1)</script><style>@import url(https://a.example/x.css);</style>
            <a href="javascript:alert(1)"><path d="M0 0"/></a><foreignObject><iframe src="https://a.example"/></foreignObject>
            <image href="https://a.example/spy.png"/><use xlink:href="https://a.example/x.svg#a"/>
            <animate attributeName="href" values="javascript:alert(1)"/>
            <path d="M1 2" fill="url(#g)" stroke="url( https://a.example/s )" style="fill:url(https://a.example)" onclick="alert(1)"/></svg>"##;
        let left = svg(evil).unwrap();
        for bad in ["script", "alert", "example", "on", "style", "href", "image", "iframe"] {
            assert!(!left.contains(bad), "{bad}: {left}");
        }
        assert!(left.contains(r##"<path d="M1 2" fill="url(#g)"></path>"##) && left.contains(r#"viewBox="0 0 24 24""#));
        assert_eq!(svg(&left).unwrap(), left, "чистое не меняется");
    }

    #[test]
    fn strangers_are_refused() {
        let bomb = r#"<!DOCTYPE svg [<!ENTITY a "aaaa">]><svg viewBox="0 0 1 1">&a;</svg>"#;
        assert!(svg(bomb).is_err() && svg("<html/>").is_err() && svg("не SVG").is_err() && clean(&[0xff, 0xfe]).is_err());
        assert!(svg(&format!(r#"<svg viewBox="0 0 1 1">{}{}</svg>"#, "<g>".repeat(40), "</g>".repeat(40))).is_err());
        assert!(svg(r#"<svg viewBox="0 0 24 12"/>"#).is_err() && svg("<svg/>").is_err() && svg(r#"<svg viewBox="0,0,24,24"/>"#).is_ok());
    }
}
