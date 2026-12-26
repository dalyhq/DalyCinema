//! Размеры, числа и даты так, как их пишут на сайтах.

use std::sync::LazyLock;

use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};
use regex::Regex;

pub fn size(s: &str) -> Option<i64> {
    static RE: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"(?i)(\d[\d\s.,]*)(?:([kmgtкмгт])(?:i?b|и?б))?").ok());
    let c = RE.as_ref()?.captures(s)?;
    let mut n: String = c[1].chars().filter(|c| !c.is_whitespace()).collect();
    let power = match c.get(2).map(|u| u.as_str().to_lowercase()).as_deref() {
        Some("k" | "к") => 1,
        Some("m" | "м") => 2,
        Some("g" | "г") => 3,
        Some("t" | "т") => 4,
        _ => 0,
    };
    n.truncate(n.trim_end_matches(['.', ',']).len());
    // Последний разделитель — дробная часть, если он один такой; «1,234 MB» и «1.234.567» — это тысячи
    if let Some(at) = n.rfind(['.', ',']) {
        let (sep, tail) = (n[at..].chars().next()?, n.len() - at - 1);
        let thousands = n.matches(sep).count() > 1 || (tail == 3 && (sep == ',' || power == 0));
        let whole = n[..at].replace(['.', ','], "");
        n = if thousands { whole + &n[at + 1..] } else { whole + "." + &n[at + 1..] };
    }
    Some((n.parse::<f64>().ok()? * 1024f64.powi(power)).round() as i64)
}

pub fn count(s: &str) -> Option<i64> {
    static RE: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"\d{1,3}(?:[\s,.]\d{3})+\b|\d+").ok());
    RE.as_ref()?.find(s)?.as_str().chars().filter(char::is_ascii_digit).collect::<String>().parse().ok()
}

pub fn date(s: &str) -> Option<DateTime<Utc>> {
    let s = s.trim();
    if let Ok(n) = s.parse::<i64>() {
        // Двенадцать цифр и больше — миллисекунды
        return if n >= 100_000_000_000 { DateTime::from_timestamp_millis(n) } else { DateTime::from_timestamp(n, 0) };
    }
    DateTime::parse_from_rfc2822(s)
        .or_else(|_| DateTime::parse_from_rfc3339(s))
        .or_else(|_| DateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S%.f %z"))
        .map(|d| d.to_utc())
        .ok()
        .or_else(|| {
            ["%Y-%m-%d %H:%M:%S%.f", "%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%d %H:%M", "%Y-%m-%dT%H:%M"]
                .iter()
                .find_map(|f| NaiveDateTime::parse_from_str(s, f).ok())
                .or_else(|| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()?.and_hms_opt(0, 0, 0))
                .map(|d| d.and_utc())
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        const MB: i64 = 1 << 20;
        for (s, n) in [
            ("1.5 GB", 1536 * MB),
            ("1,5 ГБ", 1536 * MB),
            ("700 МБ", 700 * MB),
            ("Размер: 1\u{a0}024 KiB", MB),
            ("1,024 MB", 1024 * MB),
            ("1.024,5 MB", 1024 * MB + MB / 2),
            ("0.5TB", 512 * 1024 * MB),
            ("734003200", 734_003_200),
            ("1 234 567 байт", 1_234_567),
            ("1.234.567", 1_234_567),
            ("123 bytes", 123),
            ("1808654383.0", 1_808_654_383),
        ] {
            assert_eq!(size(s), Some(n), "{s}");
        }
        assert_eq!(size("—"), None);
    }

    #[test]
    fn counts_and_dates() {
        for (s, n) in [("12", Some(12)), ("1 234", Some(1234)), ("1,234", Some(1234)), ("7 (3)", Some(7)), ("—", None)] {
            assert_eq!(count(s), n, "{s}");
        }
        for s in [
            "Mon, 06 Jul 2026 10:00:00 +0000",
            "Mon, 06 Jul 2026 13:00:00 +0300",
            "2026-07-06T10:00:00Z",
            "2026-07-06 10:00:00",
            "2026-07-06 10:00",
            "1783332000",
            "1783332000000",
        ] {
            assert_eq!(date(s).map(|d| d.to_rfc3339()).as_deref(), Some("2026-07-06T10:00:00+00:00"), "{s}");
        }
        assert!(date("2026-07-06").is_some() && date("вчера").is_none());
    }
}
