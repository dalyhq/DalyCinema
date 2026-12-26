//! Название дорожки внутри файла → язык, студия, вид перевода.

use std::sync::LazyLock;

use regex::Regex;

use crate::{
    lang::{lang_code, lang_word},
    studios::StudioDict,
};

/// Вид перевода. По имени студии не угадывается: одна студия делает и дубляж, и закадр.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum DubType {
    Original,
    Dub,
    Multi,
    Two,
    Single,
    Author,
    #[default]
    Unknown,
}

impl DubType {
    /// Значение в API.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Original => "original",
            Self::Dub => "dub",
            Self::Multi => "multi",
            Self::Two => "two",
            Self::Single => "single",
            Self::Author => "author",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TrackInfo {
    pub lang: Option<String>,
    pub studio: Option<String>,
    pub dub_type: DubType,
    /// Только надписи и песни
    pub forced: bool,
    pub sdh: bool,
    pub commentary: bool,
}

macro_rules! re {
    ($s:expr) => {{
        static R: LazyLock<Regex> = LazyLock::new(|| Regex::new($s).expect("regex"));
        &*R
    }};
}

/// Разбирает название и язык дорожки. Незнакомая студия берётся как есть, но только если вид перевода
/// назван: «Русский [MVO | Новые Голоса]».
pub fn track_info(title: Option<&str>, lang: Option<&str>, dict: &StudioDict) -> TrackInfo {
    let text = title.unwrap_or_default().trim();
    let mut info = TrackInfo { lang: lang.and_then(lang_code).map(str::to_string), ..TrackInfo::default() };
    if text.is_empty() {
        return info;
    }
    info.commentary = re!(r"(?i)\b(commentary|комментари\w*)\b").is_match(text);
    info.sdh = re!(r"(?i)\b(sdh|cc|hearing impaired|для глухих|для слабослышащих)\b").is_match(text);
    info.forced = re!(r"(?i)\b(forced|signs?|songs?|надпис\w*|форсированн\w*|форс\w{0,3}|только песни)\b").is_match(text)
        && !re!(r"(?i)\b(полные|full|dialogues?|диалог\w*)\b").is_match(text);
    info.dub_type = dub_type(text);
    if info.lang.is_none() {
        info.lang = text.split(|c: char| !c.is_alphanumeric()).find_map(|w| lang_word(w, false)).map(str::to_string);
    }
    info.studio = dict.find_all(text).into_iter().next().or_else(|| {
        let voiced = !matches!(info.dub_type, DubType::Unknown | DubType::Original);
        (voiced && !info.commentary).then(|| leftover(text)).flatten()
    });
    info
}

/// Говорит ли подпись хоть что-то, кроме языка и звука: «English Stereo» — нет.
pub fn is_telling(title: &str) -> bool {
    let i = track_info(Some(title), None, StudioDict::builtin());
    i.studio.is_some() || i.dub_type != DubType::Unknown || i.forced || i.sdh || i.commentary || leftover(title).is_some()
}

fn dub_type(text: &str) -> DubType {
    // Сокращения «ПМ», «ЛД» — только прописными: строчными это просто буквы
    if re!(r"(?i)\b(avo|авторск\w*|author\w*)\b").is_match(text) || re!(r"\bАП\b").is_match(text) {
        DubType::Author
    } else if re!(r"(?i)\b(mvo|многоголос\w*|multi[ -]?voice)\b").is_match(text) || re!(r"\b[ПЛ]М\b").is_match(text) {
        DubType::Multi
    } else if re!(r"(?i)\b(dvo|дв(ух|у)голос\w*|two[ -]?voice)\b").is_match(text) || re!(r"\b[ПЛ]Д\b").is_match(text) {
        DubType::Two
    } else if re!(r"(?i)\b(s?vo|одноголос\w*|single[ -]?voice)\b").is_match(text) || re!(r"\b[ПЛ]О\b").is_match(text) {
        DubType::Single
    } else if re!(r"(?i)\b(dub(bed|bing)?|дубл(яж|ированн)?\w*|дб)\b").is_match(text) {
        DubType::Dub
    } else if re!(r"(?i)\b(original|orig|оригинал\w*)\b").is_match(text) {
        DubType::Original
    } else {
        DubType::Unknown
    }
}

/// Что осталось, если убрать язык, вид перевода и технические слова.
pub(crate) fn leftover(text: &str) -> Option<String> {
    let noise = re!(
        r"(?ix)^(a?vo|[mds]vo|dub(bed|bing)?|дубл\w*|дб|[ПЛ][МДО]|АП|авторск\w*|author\w*|много\w*|дв\w*голос\w*|одно\w*|multi|two|single
        |voice|voiceover|from|subtitles?|субтитр\w*|закадров\w*|перевод\w*|озвуч\w*|проф\w*|люб\w*|лиц\w*|полн\w*|studio|студия|от|by|sound|audio|звук\w*
        |ac-?3|e-?ac-?3|dts\w*|hd|ma|aac|flac|truehd|atmos|opus|mp3|ddp?|stereo|mono|surround|стерео|моно
        |\d+([.,]\d+)?|\d+(kbps|kbit|кбит|khz|ch|bit)|kbps|kbit|кбит|с|s|khz|ch|bit|blu-?ray|bd(rip)?|web(-?dl|rip)?|dvd\w*|itunes|netflix|по|умолчанию)$"
    );
    text.split(['|', '[', ']', '(', ')', ',', '/', ';', '«', '»', '"', ':', '@', '•', '·'])
        .map(|piece| {
            piece
                .split_whitespace()
                .map(|w| w.trim_matches(['-', '–', '—', '.', '_']))
                .filter(|w| !w.is_empty() && !noise.is_match(w) && lang_word(w, true).is_none())
                .collect::<Vec<_>>()
                .join(" ")
        })
        .find(|p| p.chars().filter(|c| c.is_alphabetic()).count() >= 2 && p.chars().count() <= 40)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracks() {
        use DubType::*;
        type Row = (&'static str, Option<&'static str>, Option<&'static str>, Option<&'static str>, DubType);
        let rows: &[Row] = &[
            ("Русский [MVO | Jaskier]", None, Some("ru"), Some("Jaskier"), Multi),
            ("DUB, Пифагор", Some("rus"), Some("ru"), Some("Пифагор"), Dub),
            ("AVO Гоблин", Some("rus"), Some("ru"), Some("Гоблин"), Author),
            ("Дублированный", Some("rus"), Some("ru"), None, Dub),
            ("MVO (LostFilm.TV) AC3 5.1 @ 384 kbps", Some("ru"), Some("ru"), Some("LostFilm"), Multi),
            ("Многоголосый закадровый, Новые Голоса", Some("rus"), Some("ru"), Some("Новые Голоса"), Multi),
            ("ПМ, Кубик в Кубе", None, None, Some("Кубик в Кубе"), Multi),
            ("Двухголосый [Persona99]", Some("rus"), Some("ru"), Some("Persona99"), Two),
            ("VO, Сербин", Some("rus"), Some("ru"), Some("Сербин"), Single),
            ("Original", Some("jpn"), Some("ja"), None, Original),
            ("English Original DTS-HD MA 5.1", None, Some("en"), None, Original),
            ("AniLibria", Some("rus"), Some("ru"), Some("AniLibria"), Unknown),
            ("", Some("und"), None, None, Unknown),
            ("Surround 5.1", Some("eng"), Some("en"), None, Unknown),
            ("Українська DUB | Так Треба Продакшн", None, Some("uk"), Some("Так Треба Продакшн"), Dub),
            ("DVO | AC3 | 192 kbps", Some("rus"), Some("ru"), None, Two),
            ("Brazilian", Some("pt-BR"), Some("pt"), None, Unknown),
            ("Russian DUB from Kinopoisk HD Stereo", Some("rus"), Some("ru"), Some("Кинопоиск"), Dub),
            ("Russian MVO HDrezka DD 5.1", Some("rus"), Some("ru"), Some("HDrezka"), Multi),
            ("Russian DVO Pazl Voice Stereo", Some("rus"), Some("ru"), Some("Pazl Voice"), Two),
            ("Russian AVO M.Yarotsky DD 5.1", Some("rus"), Some("ru"), Some("Яроцкий"), Author),
            ("Ukrainian DUB from Postmodern Stereo", Some("ukr"), Some("uk"), Some("Postmodern"), Dub),
            ("Ukrainian DUB from New Voices DD 5.1", Some("ukr"), Some("uk"), Some("New Voices"), Dub),
        ];
        for (title, lang, want_lang, studio, dub) in rows {
            let t = track_info(Some(title), *lang, StudioDict::builtin());
            assert_eq!((t.lang.as_deref(), t.studio.as_deref(), t.dub_type), (*want_lang, *studio, *dub), "{title}");
        }
    }

    #[test]
    fn empty_words() {
        for t in ["English Stereo", "English DD 5.1", "English Subtitle", "Русский", ""] {
            assert!(!is_telling(t), "{t}");
        }
        for t in ["Russian from FOCS Subtitle", "English SDH Subtitle", "Russian MVO Stereo", "Режиссёрская версия"] {
            assert!(is_telling(t), "{t}");
        }
    }

    #[test]
    fn subtitle_flags() {
        let f = |s| {
            let t = track_info(Some(s), Some("rus"), StudioDict::builtin());
            (t.forced, t.sdh, t.commentary)
        };
        assert_eq!(f("Надписи"), (true, false, false));
        assert_eq!(f("Signs & Songs"), (true, false, false));
        assert_eq!(f("Forced"), (true, false, false));
        assert_eq!(f("Полные + надписи"), (false, false, false));
        assert_eq!(f("English SDH"), (false, true, false));
        assert_eq!(f("Director's Commentary"), (false, false, true));
        assert_eq!(f("Полные"), (false, false, false));
    }
}
