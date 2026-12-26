//! Список адресов, куда разрешено ходить: `example.org`, `*.example.org`, `example.org:8080`.

use url::Url;

fn split(rule: &str) -> (&str, Option<u16>) {
    // У адреса IPv6 двоеточия внутри скобок
    match rule.rsplit_once(':').filter(|(_, p)| !p.contains(']')) {
        Some((host, port)) => (host, port.parse().ok()),
        None => (rule, None),
    }
}

/// Записано ли правило верно. `*` и `*.org` слишком широки: это уже «куда угодно».
pub fn valid(rule: &str) -> bool {
    let (host, port) = split(rule);
    let name = host.strip_prefix("*.").unwrap_or(host);
    let wide = name.len() != host.len() && !name.contains('.');
    let same = Url::parse(&format!("http://{name}/")).is_ok_and(|u| u.host_str() == Some(name));
    // Непонятный порт не должен молча превратиться в «любой»
    same && !wide && !name.contains('*') && (port.is_some() || !rule[host.len()..].starts_with(':'))
}

/// Подходит ли адрес хотя бы под одно правило. Без порта в правиле — только обычные 80 и 443: другой порт — другая служба.
pub fn allowed(rules: &[String], url: &Url) -> bool {
    let (Some(host), Some(port)) = (url.host_str(), url.port_or_known_default()) else { return false };
    rules.iter().any(|r| {
        let (rule, own) = split(r);
        named(rule, host) && own.map_or(matches!(port, 80 | 443), |p| p == port)
    })
}
fn named(rule: &str, host: &str) -> bool {
    match rule.strip_prefix("*.") {
        Some(base) => host.strip_suffix(base).is_some_and(|sub| sub.len() > 1 && sub.ends_with('.')),
        None => rule == host,
    }
}

/// Не шире ли правило `new`, чем `old`.
pub fn within(old: &str, new: &str) -> bool {
    let ((rule, own), (name, port)) = (split(old), split(new));
    old == new || own == port && !name.starts_with("*.") && named(rule, name)
}

/// Каких адресов в прежнем списке не было.
pub fn added(before: &[String], now: &[String]) -> Vec<String> {
    now.iter().filter(|h| !before.iter().any(|old| within(old, h))).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(all: &[&str]) -> Vec<String> {
        all.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn only_listed_hosts() {
        let rules = list(&["films.example", "*.cdn.example", "home.example:8080", "127.0.0.1:9"]);
        let ok = |u: &str| allowed(&rules, &u.parse().unwrap());
        for u in
            ["https://films.example/x", "http://FILMS.example/", "https://a.b.cdn.example/", "http://home.example:8080/", "http://127.1:9/"]
        {
            assert!(ok(u), "{u}");
        }
        for u in [
            "https://films.example.evil.example/",
            "https://www.films.example/",
            "https://cdn.example/",
            "https://evilcdn.example/",
            "https://films.example:8443/",
            "https://home.example/",
            "https://films.example@evil.example/",
        ] {
            assert!(!ok(u), "{u}");
        }
    }

    #[test]
    fn rules_are_checked() {
        for r in ["films.example", "*.films.example", "localhost:8080", "10.0.0.2", "[::1]:80", "xn--80aswg.example"] {
            assert!(valid(r), "{r}");
        }
        for r in [
            "",
            "*",
            "*.org",
            "a.*.example",
            "https://films.example",
            "films.example/x",
            "Films.example",
            "films.example:x",
            "a b",
            "a@b.example",
        ] {
            assert!(!valid(r), "{r}");
        }
    }

    #[test]
    fn new_hosts_are_noticed() {
        let before = list(&["films.example", "*.cdn.example"]);
        assert!(added(&before, &list(&["films.example", "a.cdn.example"])).is_empty());
        let now = list(&["*.films.example", "films.example:8080", "cdn.example", "*.cdn.example", "*.a.cdn.example"]);
        assert_eq!(added(&before, &now), ["*.films.example", "films.example:8080", "cdn.example", "*.a.cdn.example"]);
    }
}
