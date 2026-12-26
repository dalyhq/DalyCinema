//! Заголовок раздачи: откуда запись, какое качество, чей перевод и какие субтитры.
//!
//! Имя файла говорит об этом метками, а заголовок — словами: «… [2010, США, драма, DVDRip] MVO (Новые Голоса) +
//! Original + Sub (Rus, Eng)». Студию отсюда берём и незнакомую: место после вида перевода — для неё.

use std::sync::LazyLock;

use regex::Regex;

use crate::{
    lang::lang_word,
    normalize::{is_cyrillic, tidy},
    parse::height,
    studios::StudioDict,
    track::{DubType, leftover},
};

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Release {
    pub height: Option<i32>,
    /// Высота не названа, но по виду записи это обычное, не HD, качество
    pub sd: bool,
    /// «BDRip», «WEB-DL», «DVDRip»…
    pub rip: Option<&'static str>,
    /// Лучший из русских или украинских переводов
    pub voice: Option<DubType>,
    /// Есть дорожка оригинала
    pub original: bool,
    /// Языки звука
    pub langs: Vec<String>,
    /// Языки субтитров, если названы
    pub subs: Vec<String>,
    pub studios: Vec<String>,
}

macro_rules! re {
    ($s:expr) => {{
        static R: LazyLock<Regex> = LazyLock::new(|| Regex::new($s).expect("regex"));
        &*R
    }};
}

/// От точного к общему: «WEB-DLRip» — не «WEB-DL», «DVDRemux» — не «Remux».
const RIPS: &[(&str, &str)] = &[
    ("CAM", r"(?i)\b(cam-?rip|telesync|telecine|ts-?rip|hd-?ts)\b|\bCAM\b"),
    ("DVDRip", r"(?i)\bdvd[- .]?rip\b"),
    ("DVD", r"(?i)\bdvd[- .]?(scr|remux|video|[59r])?\b"),
    ("Remux", r"(?i)\b(uhd[- .]?)?(bd|blu-?ray)?[- .]?remux\b"),
    ("BDRip", r"(?i)\b(bd|br|blu-?ray)[- .]?rip\b"),
    ("WEB-DLRip", r"(?i)\bweb[- .]?dl[- .]?rip\b"),
    ("WEB-DL", r"(?i)\bweb[- .]?dl\b"),
    ("WEBRip", r"(?i)\bweb[- .]?rip\b"),
    ("HDTVRip", r"(?i)\bhd[- .]?tv[- .]?rip\b"),
    ("HDTV", r"(?i)\bhd[- .]?tv\b"),
    ("HDRip", r"(?i)\bhd[- .]?rip\b"),
    ("SATRip", r"(?i)\b(sat|dvb|iptv)[- .]?rip\b"),
    ("TVRip", r"(?i)\btv[- .]?rip\b"),
    ("VHSRip", r"(?i)\bvhs([- .]?rip)?\b"),
    ("BluRay", r"(?i)\bblu-?ray\b|\bBD(MV|25|50|66|100)?\b"),
    ("WEB-DL", r"\bWEB\b"),
];

/// Виды перевода от лучшего к худшему. Сокращения — только прописными: строчными это просто буквы.
const VOICES: &[(DubType, &str)] = &[
    (DubType::Dub, r"\b(?:Dub|DUB|ДБ|Дб)\b|(?i:\b(?:dubbed|дубл\w*))|\|\s*D\d?\b"),
    (DubType::Multi, r"\b(?:MVO|МВО|[ПЛ]М)\d?\b|(?i:\bмногоголос\w*)|\|(?:\s*D\d?,)?\s*[PL]\d?\b"),
    (DubType::Two, r"\b(?:DVO|ДВО|[ПЛ]Д)\d?\b|(?i:\bдв(?:ух|у)голос\w*)"),
    (DubType::Author, r"\b(?:AVO|АВО|АП)\d?\b|(?i:\bавторск(?:ий|ая)\b)|\|\s*A\d?\b"),
    (DubType::Single, r"\b(?:VO|SVO|[ПЛ]О)\d?\b|(?i:\bодноголос\w*)"),
];

/// Разбирает заголовок. `each_gb` — сколько гигабайт приходится на фильм или на одну серию, если известно.
pub fn release(title: &str, each_gb: Option<f32>, dict: &StudioDict) -> Release {
    let t = tidy(title).replace('_', " ");
    let mut out = Release { height: tall(&t), ..Release::default() };
    static RIP: LazyLock<Vec<(&'static str, Regex)>> =
        LazyLock::new(|| RIPS.iter().map(|(n, r)| (*n, Regex::new(r).expect("regex"))).collect());
    let tail = tail(&t);
    out.rip = RIP.iter().find(|(_, r)| r.is_match(tail)).map(|(n, _)| *n);
    out.sd = out.height.is_none() && small(out.rip, tail, each_gb);

    let (sound, subs) = without_subs(tail);
    out.subs = subs;
    let russian = t.chars().any(is_cyrillic);
    static VOICE: LazyLock<Vec<(DubType, Regex)>> =
        LazyLock::new(|| VOICES.iter().map(|(v, r)| (*v, Regex::new(r).expect("regex"))).collect());
    // «Dual Audio Dub» без единой русской буквы — не русский дубляж
    out.voice = VOICE.iter().find(|(_, r)| russian && r.is_match(&sound)).map(|(v, _)| *v);
    out.original = re!(r"(?i:\b(original|оригинал\w*)\b)|\bOrig\b").is_match(&sound);
    for w in sound.split(|c: char| !c.is_alphanumeric()) {
        if let Some(l) = lang_word(w, false) {
            push(&mut out.langs, l);
        }
    }
    dict.find_all(&sound).iter().for_each(|s| push(&mut out.studios, s));
    // Эти показывают с субтитрами
    let subtitled = |s: &str| s == "Crunchyroll" || s == "Wakanim";
    if russian {
        credits(&sound, dict).iter().for_each(|s| push(&mut out.studios, s));
    }
    let foreign = out.langs.iter().any(|l| l == "uk");
    // «… | Jaskier»: после черты в русском заголовке — озвучка
    let named = russian && out.studios.iter().any(|s| !subtitled(s) && !["1+1", "Так Треба Продакшн", "Цікава Ідея"].contains(&s.as_str()));
    if (out.voice.is_some() || named) && !foreign && !out.langs.iter().any(|l| l == "ru") {
        out.langs.insert(0, "ru".into());
    }
    out
}

fn push(list: &mut Vec<String>, value: &str) {
    if !list.iter().any(|x| x.eq_ignore_ascii_case(value)) {
        list.push(value.to_string());
    }
}

/// Высота кадра словами заголовка.
fn tall(t: &str) -> Option<i32> {
    height(t).map(|h| h.0).or_else(|| re!(r"(?i)\b(full[- ]?hd|fhd)\b").is_match(t).then_some(1080))
}

/// Обычное качество. Рип без высоты в имени — почти всегда не HD, но большой размер говорит об обратном.
fn small(rip: Option<&str>, t: &str, each_gb: Option<f32>) -> bool {
    match rip {
        Some("DVDRip" | "DVD" | "SATRip" | "TVRip" | "VHSRip") => true,
        Some("BDRip" | "HDRip" | "WEB-DLRip" | "HDTVRip") => each_gb.is_none_or(|gb| gb < 3.5),
        _ => re!(r"(?i)\b(xvid|divx)\b").is_match(t),
    }
}

/// То, что после года или первой метки качества: до них стоит название, а в нём бывает и «Dub», и «Web».
fn tail(t: &str) -> &str {
    let at = re!(
        r"(?i)[\[(,/]\s*(?:19|20)\d\d\b|\s(?:19|20)\d\d\s|\b\d{3,4}[pi]\b|\b(?:web|bd|br|dvd|hd|hdtv|tv|sat|vhs|cam)[- .]?(?:dl|rip|remux)|\bblu-?ray|\bremux|\bhdtv|\b[MDA]VO\b|\bDub\b|[\[(]\s*(?-i:RUS|JAP|JPN|ENG|UKR)\b"
    )
    .find(t)
    .map_or(0, |m| m.start());
    &t[at..]
}

/// Заголовок без субтитров и языки, на которых они есть.
fn without_subs(t: &str) -> (String, Vec<String>) {
    let mut subs = Vec::new();
    let mut take = |text: &str| {
        for w in text.split(|c: char| !c.is_alphanumeric()) {
            if let Some(l) = lang_word(w, false) {
                push(&mut subs, l);
            }
        }
        " ".to_string()
    };
    // «Sub (Rus, Eng)», «Subs: Rus», «субтитры русские»
    let after = re!(
        r"(?i)\b(?:subs?|subtitles|субтитры|суб|сабы?)\b\s*[:(\[]?\s*((?:rus|eng|ukr|jap|jpn|ger|fre|fra|ita|spa|рус|англ|укр|яп|нем|фр)\p{L}*\.?(?:\s*(?:[,+/&]|и)?\s*(?:rus|eng|ukr|jap|jpn|ger|fre|fra|ita|spa|рус|англ|укр|яп|нем|фр)\p{L}*\.?)*)\s*[)\]]?"
    );
    let t = after.replace_all(t, |c: &regex::Captures| take(&c[1])).into_owned();
    // «Rus Sub», «русские субтитры», «RUS+SUB»; а «JAP+Sub» — японский звук и какие-то субтитры
    let before = re!(
        r"(?i)\b(?:(rus(?:sian)?|рус\p{L}*)[ .+(]*|(eng(?:lish)?|ukr(?:ainian)?|jap|jpn|англ\p{L}*|укр\p{L}*|яп\p{L}*)\.?[ .]+)(?:forced |полные |форс\p{L}* )?(?:subs?|subtitles|субтитры|суб|сабы?)\b\)?"
    );
    let t = before.replace_all(&t, |c: &regex::Captures| take(c.get(1).or(c.get(2)).map_or("", |m| m.as_str()))).into_owned();
    (t, subs)
}

/// Кто озвучил: скобки после вида перевода и хвост за последней скобкой с годом и качеством.
fn credits(t: &str, dict: &StudioDict) -> Vec<String> {
    let mut out = Vec::new();
    let mut add = |text: &str| {
        for piece in text.split(['+', ',', '/', '|', '(', ')', '[', ']', ';', '&']) {
            let known = dict.find_all(piece);
            if !known.is_empty() {
                known.iter().for_each(|s| push(&mut out, s));
            } else if let Some(name) = unknown(piece) {
                push(&mut out, &name);
            }
        }
    };
    for c in re!(r"(?:\b(?:Dub|DUB|[MDAS]?VO|ДБ|[ПЛ][МДО]|АП)\d?|(?i:\b(?:дубл\w*|(?:много|дв[ух]+|одно)голос\w*(?:\s+закадров\w*)?)))\s*[\[(]([^\[\]()]*)")
        .captures_iter(t)
    {
        add(&c[1]);
    }
    if let Some(at) = t.rfind(']')
        && let Some(open) = t[..at].rfind('[')
        && re!(r"(?i)\b(?:19|20)\d\d\b|\b\d{3,4}[pi]\b|rip\b|web|blu-?ray").is_match(&t[open..at])
    {
        add(&t[at + 1..]);
    }
    out
}

/// Незнакомое имя студии, если кусок на него похож.
fn unknown(piece: &str) -> Option<String> {
    let p = piece.trim();
    // «от Группы» — кто выложил, а не кто озвучил
    let other = re!(
        r"(?i)^(от|by|from)\s|\b(original|orig|оригинал\w*|subs?|суб\w*|саб\w*|лиценз\w*|license|itunes|netflix|amazon|disney|проф\w*|unrated|uncut|extended|расширенн\w*|режисс\w*|director\w*|полн\w*|верси\w*|avc|hevc|[xh]\.?26[45]|av1|xvid|divx|hdr\w*|sdr|dolby|vision|\d+\s?bit|\d{3,4}[pi]|web\w*|bd\w*|dvd\w*|hdtv\w*|remux|repack|proper|сезон\w*|сери[ияй]|из|мб|гб|mb|gb)\b"
    );
    if other.is_match(p) {
        return None;
    }
    let name = leftover(p)?;
    let words = name.split_whitespace().count();
    (words <= 3 && name.chars().count() <= 30).then_some(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// «качество|запись|перевод|студии|звук|субтитры»
    fn line(title: &str, gb: Option<f32>) -> String {
        let r = release(title, gb, StudioDict::builtin());
        let quality = r.height.map_or(if r.sd { "SD".into() } else { "?".into() }, |h| h.to_string());
        let mut sound = r.langs.clone();
        if r.original {
            sound.push("ориг".into());
        }
        format!(
            "{quality}|{}|{}|{}|{}|{}",
            r.rip.unwrap_or("?"),
            r.voice.map_or("", DubType::as_str),
            r.studios.join("+"),
            sound.join("+"),
            r.subs.join("+")
        )
    }

    #[test]
    fn titles() {
        const T: &str = "Тихий маяк / Quiet Beacon / Сезон 1 / Серия 1-23 (23) (Иван Петров, Анна Белл) ";
        let rows: &[(&str, Option<f32>, &str)] = &[
            ("[2008, США, Драма, DVDRip] MVO (Northern Voices)", Some(0.38), "SD|DVDRip|multi|Northern Voices|ru|"),
            ("[2008, США, Драма, детектив, BDRip 720p] ТВ3", None, "720|BDRip||ТВ3|ru|"),
            ("[2008, США, Драма, BDRip 720p] Northern Voices", None, "720|BDRip||Northern Voices|ru|"),
            ("[2008, США, драма, детектив, HDTV, 720p]", None, "720|HDTV||||"),
            ("[2008, США, триллер, драма, HDRip] Dub (ТВ3)", Some(0.38), "SD|HDRip|dub|ТВ3|ru|"),
            ("[2008 - 2009, США, BDRip] Dub (ТВ3) + Original + Sub (Eng)", Some(0.7), "SD|BDRip|dub|ТВ3|ru+ориг|en"),
            ("[2008-2009, США, HDTVRip] Original + Rus Sub", Some(0.34), "SD|HDTVRip|||ориг|ru"),
            ("[2008, США, Драма, BDRip 900p] (Northern + ТВ3)", Some(2.2), "900|BDRip||Northern+ТВ3|ru|"),
            ("[2008-2015, США, WEB-DLRip] Dub (ТВ-3)", Some(0.65), "SD|WEB-DLRip|dub|ТВ-3|ru|"),
            ("[2008, США, BDRip] Dub", Some(9.0), "?|BDRip|dub||ru|"),
            (
                "[2010, WEB-DL 1080p] 2x MVO (LostFilm, NewStudio) + Original (Eng) + Sub (Rus, Eng)",
                None,
                "1080|WEB-DL|multi|LostFilm+NewStudio|ru+en+ориг|ru+en",
            ),
            ("[2010, BDRemux 1080p] AVO (Гаврилов) + DVO + Dub (Пифагор) от Группы", None, "1080|Remux|dub|Гаврилов+Пифагор|ru|"),
            ("[2010, DVD9] Одноголосый закадровый", None, "SD|DVD|single||ru|"),
            ("[2010, WEB-DL 2160p, HDR] Dub (Ukr)", None, "2160|WEB-DL|dub||uk|"),
        ];
        let bad: Vec<String> = rows
            .iter()
            .map(|(t, gb, want)| (t, want, line(&format!("{T}{t}"), *gb)))
            .filter(|(_, want, got)| got != *want)
            .map(|(t, want, got)| format!("{t}\n  ждали {want}\n  вышло {got}"))
            .collect();
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    #[test]
    fn other_shapes() {
        for (t, want) in [
            ("Quiet.Beacon.S01E05.1080p.WEB-DL.H.264-GROUP", "1080|WEB-DL||||"),
            ("Quiet Beacon S01 1080p Dual Audio Dub", "1080|?||||"),
            ("Маяк / The Beacon (2019) BDRip 1080p | D, P", "1080|BDRip|dub||ru|"),
            ("Маяк / The Beacon / 2019 / ДБ, СТ / WEB-DL (1080p)", "1080|WEB-DL|dub||ru|"),
            ("Станция Сайто / Saitou no Eki [TV-1] [28 из 28] [RUS(int), JAP+Sub] [2023, WEB-DL 1080p]", "1080|WEB-DL|||ru+ja|"),
            ("Маяк (2019) WEB-DLRip-AVC | Jaskier", "SD|WEB-DLRip||Jaskier|ru|"),
            ("Маяк (2019) FullHD WEBRip", "1080|WEBRip||||"),
            ("Маяк (2019) CAMRip", "?|CAM||||"),
            ("Dub Web / Dub Web (2019) 1080p BluRay", "1080|BluRay||||"),
        ] {
            assert_eq!(line(t, None), want, "{t}");
        }
    }
}
