//! Отметки из глав файла и по чёрному кадру.

use crate::{Found, Kind, Source};

#[derive(Debug, Clone, Default)]
pub struct Chapter {
    pub title: String,
    pub start_ms: i64,
    pub end_ms: i64,
}

/// Чёрный участок из `ffmpeg blackdetect`.
#[derive(Debug, Clone, Copy)]
pub struct BlackRange {
    pub start_ms: i64,
    pub end_ms: i64,
}

fn found(kind: Kind, start_ms: i64, end_ms: i64, confidence: f32, source: Source) -> Found {
    Found { id: 0, kind, start_ms, end_ms, confidence, group: None, source }
}

enum Name {
    Known(Kind),
    /// «Intro»: в аниме это нередко сцена до опенинга
    Intro,
    /// «Chapter 3», «Глава 3», пустое имя, таймкод
    Blank,
    Other,
}

fn name(title: &str) -> Name {
    let t = title.trim().to_lowercase().replace('ё', "е");
    let words: Vec<&str> = t.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    // «OP1», «ED 2», «NCOP»: номер варианта к делу не относится
    let has = |list: &[&str]| words.iter().any(|w| list.contains(&w.trim_end_matches(|c: char| c.is_ascii_digit())));
    let starts = |list: &[&str]| words.iter().any(|w| list.iter().any(|p| w.starts_with(p)));
    let digits = words.iter().all(|w| w.chars().all(|c| c.is_ascii_digit()));
    if digits || (words.len() <= 2 && has(&["chapter", "глава", "scene", "сцена", "part", "часть", "kapitel"])) {
        Name::Blank
    } else if starts(&["recap", "previously", "пересказ", "ранее", "краткое"]) {
        Name::Known(Kind::Recap)
    } else if has(&["preview", "анонс", "превью", "yokoku"])
        || t.contains("next episode")
        || t.contains("next time")
        || t.contains("следующей серии")
    {
        Name::Known(Kind::Preview)
    } else if has(&["ed", "ending", "эндинг", "outro", "nced"]) || t.contains("closing song") {
        Name::Known(Kind::Ending)
    } else if starts(&["credit", "титры"]) && !t.contains("opening") && !t.contains("начальные") {
        Name::Known(Kind::Credits)
    } else if has(&["op", "opening", "опенинг", "заставка", "ncop"])
        || t.contains("начальные титры")
        || t.contains("title sequence")
        || t.contains("main title")
    {
        Name::Known(Kind::Opening)
    } else if has(&["intro", "интро"]) {
        Name::Intro
    } else {
        Name::Other
    }
}

/// Отметки по названиям глав; у безымянных — по длине, с низкой уверенностью.
pub fn from_chapters(chapters: &[Chapter], duration_ms: i64) -> Vec<Found> {
    let mut out: Vec<Found> = Vec::new();
    let named_opening = chapters.iter().any(|c| matches!(name(&c.title), Name::Known(Kind::Opening)));
    let mut blanks = Vec::new();
    for c in chapters {
        let end = if duration_ms > 0 { c.end_ms.min(duration_ms) } else { c.end_ms };
        let len = end - c.start_ms;
        if c.start_ms < 0 || len <= 0 {
            continue;
        }
        let (kind, confidence) = match name(&c.title) {
            Name::Known(k) => (k, 0.95),
            // Если рядом есть настоящий опенинг, «Intro» — просто первая сцена
            Name::Intro if !named_opening => (Kind::Opening, 0.7),
            Name::Blank => {
                blanks.push((c.start_ms, end));
                continue;
            }
            _ => continue,
        };
        let sane = match kind {
            Kind::Opening => (5_000..=200_000).contains(&len),
            Kind::Recap | Kind::Preview => (3_000..=300_000).contains(&len),
            Kind::Ending => (10_000..=400_000).contains(&len),
            Kind::Credits => (10_000..=1_200_000).contains(&len),
        };
        if sane {
            out.push(found(kind, c.start_ms, end, confidence, Source::Chapters));
        }
    }
    // Полторы минуты — стандарт опенинга и эндинга у аниме
    let typical = |(s, e): &&(i64, i64)| (85_000..=95_000).contains(&(e - s));
    let has = |k: Kind, out: &[Found]| out.iter().any(|f| f.kind == k);
    if duration_ms > 0 {
        if !has(Kind::Opening, &out)
            && let Some((s, e)) = blanks.iter().filter(typical).find(|(s, _)| s * 100 <= duration_ms * 35)
        {
            out.push(found(Kind::Opening, *s, *e, 0.5, Source::Chapters));
        }
        if !has(Kind::Ending, &out)
            && let Some((s, e)) = blanks.iter().rev().filter(typical).find(|(s, _)| s * 100 >= duration_ms * 65)
        {
            out.push(found(Kind::Ending, *s, *e, 0.5, Source::Chapters));
        }
    }
    out.sort_by_key(|f| f.start_ms);
    out
}

/// Начало титров фильма: затемнение ближе к концу, за которым экран остаётся тёмным.
///
/// Способ грубый, поэтому уверенность никогда не доходит до автопропуска.
pub fn credits_from_black(black: &[BlackRange], duration_ms: i64) -> Option<Found> {
    const MIN_LEFT: i64 = 60_000;
    // Титры редко длиннее 15 минут и не занимают больше шестой части фильма
    let from = duration_ms - (duration_ms / 6).min(900_000);
    let mut tail: Vec<BlackRange> =
        black.iter().copied().filter(|b| b.end_ms > b.start_ms && b.start_ms >= from && duration_ms - b.end_ms >= MIN_LEFT).collect();
    tail.sort_by_key(|b| b.start_ms);
    let dark_after = |b: &BlackRange| -> f32 {
        let dark: i64 = black.iter().filter(|x| x.start_ms >= b.start_ms).map(|x| x.end_ms.min(duration_ms) - x.start_ms).sum();
        dark.max(0) as f32 / (duration_ms - b.start_ms).max(1) as f32
    };
    // Белые строки на чёрном blackdetect видит как череду чёрных участков
    if let Some(b) = tail.iter().find(|b| dark_after(b) >= 0.4) {
        return Some(found(Kind::Credits, b.end_ms.min(b.start_ms + 2_000), duration_ms, 0.7, Source::Black));
    }
    let b = tail.iter().filter(|b| b.end_ms - b.start_ms >= 800).max_by_key(|b| b.end_ms - b.start_ms)?;
    Some(found(Kind::Credits, b.end_ms, duration_ms, 0.45, Source::Black))
}
