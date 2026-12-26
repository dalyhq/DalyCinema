//! Разбор пути: каждый уровень (папки и файл) разбирается одинаково, потом уровни складываются.

use std::sync::LazyLock;

use regex::Regex;

use crate::{
    lang::lang_word,
    normalize::{is_cyrillic, similarity},
    studios::StudioDict,
};

/// Вид библиотеки: от него зависит, считать ли голое число номером серии.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hint {
    Movies,
    Series,
    Anime,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FileKind {
    Video,
    Audio,
    Subtitle,
    #[default]
    Other,
}

/// Вид файла по расширению.
pub fn file_kind(path: &str) -> FileKind {
    let ext = split_ext(path.rsplit('/').next().unwrap_or(path)).1.to_lowercase();
    match ext.as_str() {
        "mkv" | "mp4" | "m4v" | "mov" | "webm" | "avi" | "ts" | "m2ts" | "mts" | "mpg" | "mpeg" | "wmv" | "flv" | "ogv" | "vob" | "3gp"
        | "divx" => FileKind::Video,
        "mka" | "m4a" | "aac" | "ac3" | "eac3" | "ec3" | "dts" | "dtshd" | "thd" | "flac" | "wav" | "mp3" | "opus" | "ogg" | "oga"
        | "wv" | "alac" | "w64" => FileKind::Audio,
        "ass" | "ssa" | "srt" | "vtt" | "sup" | "sub" | "idx" => FileKind::Subtitle,
        _ => FileKind::Other,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Special {
    Ova,
    /// Спецвыпуск, SP, рекап с дробным номером
    Special,
    /// Полнометражка внутри аниме-папки
    Movie,
}

/// Не сам фильм, а материалы к нему.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Extra {
    Trailer,
    Sample,
    /// Опенинг или эндинг без титров
    Creditless,
    /// О съёмках
    Behind,
    /// Вырезанные сцены
    Deleted,
    Featurette,
    Interview,
    Short,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Ids {
    pub tmdb: Option<i64>,
    pub imdb: Option<String>,
    pub tvdb: Option<i64>,
    pub anilist: Option<i64>,
}

impl Ids {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// Что удалось понять из пути. Как читать поля — в описании крейта.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Parsed {
    pub kind: FileKind,
    pub title: String,
    /// Другие написания: оригинальное название, название из имени файла, если главным стала папка
    pub alt_titles: Vec<String>,
    /// Название серии из «02. Название.mkv» или «S01E02 - Название»
    pub episode_title: Option<String>,
    pub year: Option<i32>,
    pub season: Option<i32>,
    pub episodes: Vec<i32>,
    pub absolute: Option<i32>,
    pub special: Option<Special>,
    pub height: Option<i32>,
    pub source: Option<&'static str>,
    pub codec: Option<&'static str>,
    pub hdr: Option<&'static str>,
    pub edition: Option<String>,
    pub group: Option<String>,
    pub studios: Vec<String>,
    pub langs: Vec<String>,
    pub subs_only_forced: bool,
    pub extra: Option<Extra>,
    pub ids: Ids,
    pub confidence: f32,
}

macro_rules! re {
    ($s:expr) => {{
        static R: LazyLock<Regex> = LazyLock::new(|| Regex::new($s).expect("regex"));
        &*R
    }};
}

/// Насколько явно назван номер серии.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Default)]
enum EpStyle {
    #[default]
    None,
    /// «07. Название», «Title 07»
    Loose,
    /// «Title - 07», «[07]»
    Dash,
    /// S01E02, 1x02, «2 сезон 7 серия»
    Explicit,
}

#[derive(Debug, Default, Clone)]
struct Seg {
    title: String,
    alts: Vec<String>,
    episode_title: Option<String>,
    year: Option<i32>,
    /// Год диапазоном: «(1999-2003)» — папка со сборником
    year_range: bool,
    season: Option<i32>,
    episodes: Vec<i32>,
    style: EpStyle,
    /// Номер стоял первым: до него названия нет
    leading: bool,
    special: Option<Special>,
    height: Option<i32>,
    source: Option<&'static str>,
    codec: Option<&'static str>,
    hdr: Option<&'static str>,
    edition: Option<String>,
    group: Option<String>,
    studios: Vec<String>,
    langs: Vec<String>,
    forced: bool,
    extra: Option<Extra>,
    ids: Ids,
}

fn split_ext(name: &str) -> (&str, &str) {
    match name.rsplit_once('.') {
        Some((stem, ext))
            if !stem.is_empty()
                && (2..=5).contains(&ext.len())
                && ext.chars().all(|c| c.is_ascii_alphanumeric())
                && ext.chars().any(|c| c.is_ascii_alphabetic()) =>
        {
            (stem, ext)
        }
        _ => (name, ""),
    }
}

/// Разбор со встроенным списком студий.
pub fn parse(rel_path: &str, hint: Hint) -> Parsed {
    parse_with(rel_path, hint, StudioDict::builtin())
}

/// Разбор пути относительно корня библиотеки, разделитель — `/`.
pub fn parse_with(rel_path: &str, hint: Hint, dict: &StudioDict) -> Parsed {
    let kind = file_kind(rel_path);
    let mut parts: Vec<&str> = rel_path.split('/').map(str::trim).filter(|p| !p.is_empty()).collect();
    let Some(file) = parts.pop() else {
        return Parsed::default();
    };
    let stem = if kind == FileKind::Other { file } else { split_ext(file).0 };
    let sidecar = matches!(kind, FileKind::Audio | FileKind::Subtitle);
    let mut f = segment(stem, hint, true, sidecar, dict);

    // Папки — от ближайшей к файлу к корню
    let mut folder: Option<Seg> = None;
    let mut season = f.season;
    let mut special = f.special;
    let mut extra = f.extra;
    let mut studios = std::mem::take(&mut f.studios);
    let mut langs = std::mem::take(&mut f.langs);
    let mut forced = f.forced;
    let mut inherited: Vec<Seg> = Vec::new();
    let count = parts.len();
    for (back, name) in parts.iter().rev().enumerate() {
        let top = back + 1 == count;
        match folder_role(name, top) {
            Role::Season(n) => {
                season = season.or(Some(n));
                continue;
            }
            Role::Special(s) => {
                special = special.or(Some(s));
                if s == Special::Special {
                    season = season.or(Some(0));
                }
                continue;
            }
            Role::Extra(e) => {
                extra = extra.or(Some(e));
                continue;
            }
            Role::Media => {
                push_langs(&mut langs, name, true);
                forced |= is_forced(name);
                continue;
            }
            Role::Title => {}
        }
        let bare = name.trim_matches(['[', ']', '(', ')', ' ']);
        if folder.is_none() && sidecar {
            // Папка внутри «Rus Sound» — чья озвучка; незнакомое имя — тоже студия
            if let Some(s) = dict.exact(bare) {
                push(&mut studios, s.to_string());
                continue;
            }
            let under_media = parts[..count - back - 1].last().is_some_and(|p| matches!(folder_role(p, false), Role::Media));
            if under_media {
                forced |= is_forced(name);
                let found = dict.find_all(name);
                if !found.is_empty() {
                    found.into_iter().for_each(|s| push(&mut studios, s));
                } else if !is_forced(name) && kind == FileKind::Audio {
                    push(&mut studios, bare.to_string());
                }
                push_langs(&mut langs, name, false);
                continue;
            }
        }
        let seg = segment(name, hint, false, false, dict);
        season = season.or(seg.season);
        if folder.is_none() && !seg.title.is_empty() {
            folder = Some(seg.clone());
        }
        inherited.push(seg);
        if folder.is_some() {
            // Дальше к корню — франшизы и полки: их названия к этому тайтлу не относятся
            break;
        }
    }

    let mut out = Parsed {
        kind,
        year: f.year,
        season,
        episodes: f.episodes.clone(),
        special,
        height: f.height,
        source: f.source,
        codec: f.codec,
        hdr: f.hdr,
        edition: f.edition.clone(),
        group: f.group.clone(),
        subs_only_forced: forced,
        extra,
        ids: f.ids.clone(),
        episode_title: f.episode_title.clone(),
        ..Parsed::default()
    };
    for seg in inherited {
        out.height = out.height.or(seg.height);
        out.source = out.source.or(seg.source);
        out.codec = out.codec.or(seg.codec);
        out.hdr = out.hdr.or(seg.hdr);
        out.edition = out.edition.take().or(seg.edition);
        out.group = out.group.take().or(seg.group);
        out.special = out.special.or(seg.special);
        // Студии релиза из имени папки к отдельной озвучке не относятся: у неё своя
        if !sidecar {
            seg.studios.into_iter().for_each(|s| push(&mut studios, s));
            seg.langs.into_iter().for_each(|l| push(&mut langs, l));
        }
        let ids = seg.ids;
        out.ids.tmdb = out.ids.tmdb.or(ids.tmdb);
        out.ids.imdb = out.ids.imdb.take().or(ids.imdb);
        out.ids.tvdb = out.ids.tvdb.or(ids.tvdb);
        out.ids.anilist = out.ids.anilist.or(ids.anilist);
    }
    out.studios = studios;
    out.langs = langs;

    choose_title(&mut out, &f, folder.as_ref(), hint);

    if out.season.is_none() && f.style < EpStyle::Explicit && hint != Hint::Movies && out.special.is_none() {
        out.absolute = out.episodes.first().copied();
    }
    if out.season == Some(0) {
        out.special = out.special.or(Some(Special::Special));
    }
    out.confidence = confidence(&out, &f, folder.is_some(), hint);
    out
}

/// Название из файла или из папки.
fn choose_title(out: &mut Parsed, f: &Seg, folder: Option<&Seg>, hint: Hint) {
    let letters = f.title.chars().filter(|c| c.is_alphabetic()).count();
    let generic = re!(r"(?i)^(movie|video|film|фильм|видео|title|disc|disk|cd|dvd|bdmv|stream|episode|серия|эпизод|часть|part)?\s*\d*$");
    let poor = f.title.is_empty()
        || f.leading
        || (folder.is_some() && generic.is_match(&f.title) && !(hint == Hint::Movies && f.year.is_some()))
        || (hint != Hint::Movies && f.style == EpStyle::None)
        || (letters < 2 && f.year.is_none() && folder.is_some() && f.style < EpStyle::Dash);
    let from_folder = match folder {
        None => false,
        Some(_) if poor => true,
        // Папка-сборник: «Трилогия (1999-2003)/Матрица (1999).mkv»
        Some(d) if d.year_range && hint == Hint::Movies => false,
        Some(d) => {
            let told = d.year.is_some() || !d.ids.is_empty();
            if hint == Hint::Movies {
                let same_year = f.year.is_none() || d.year == f.year;
                told && same_year && (f.year.is_none() || similarity(&d.title, &f.title) > 0.5)
            } else {
                // У сериала папка тайтла — самое надёжное место
                told || d.title.chars().any(is_cyrillic) && !f.title.chars().any(is_cyrillic)
            }
        }
    };
    let (main, other) = match folder {
        Some(d) if from_folder => (d, Some(f)),
        _ => (f, None),
    };
    out.title = main.title.clone();
    out.alt_titles = main.alts.clone();
    if from_folder {
        if out.year.is_none() || main.year.is_some() {
            out.year = main.year;
        }
        if let Some(o) = other
            && !poor
        {
            push(&mut out.alt_titles, o.title.clone());
            o.alts.iter().for_each(|a| push(&mut out.alt_titles, a.clone()));
        }
        if hint != Hint::Movies && f.leading && out.episode_title.is_none() && !f.title.is_empty() {
            out.episode_title = Some(f.title.clone());
        }
    } else if let Some(d) = folder {
        // Папка другого тайтла (сборник) запасным названием быть не должна
        if hint != Hint::Movies || similarity(&d.title, &out.title) > 0.5 {
            out.year = out.year.or(d.year.filter(|_| !d.year_range));
            push(&mut out.alt_titles, d.title.clone());
            d.alts.iter().for_each(|a| push(&mut out.alt_titles, a.clone()));
        }
    }
    let title = out.title.clone();
    out.alt_titles.retain(|a| !a.is_empty() && *a != title);
}

fn confidence(p: &Parsed, f: &Seg, has_folder: bool, hint: Hint) -> f32 {
    if !p.ids.is_empty() && (hint == Hint::Movies || !p.episodes.is_empty()) {
        return 1.0;
    }
    if p.title.is_empty() {
        return 0.0;
    }
    let mut c: f32 = 0.35;
    if p.year.is_some() {
        c += 0.3;
    }
    if hint == Hint::Movies {
        if p.height.is_some() || p.source.is_some() {
            c += 0.15;
        }
        if p.year.is_none() && has_folder {
            c += 0.05;
        }
    } else {
        c += match f.style {
            EpStyle::Explicit => 0.5,
            EpStyle::Dash => 0.35,
            EpStyle::Loose if p.season.is_some() || has_folder => 0.3,
            EpStyle::Loose => 0.15,
            EpStyle::None if p.special.is_some() => 0.2,
            EpStyle::None => 0.0,
        };
    }
    if p.title.chars().filter(|c| c.is_alphanumeric()).count() < 3 {
        c -= 0.1;
    }
    c.clamp(0.0, 0.95)
}

fn push(list: &mut Vec<String>, value: String) {
    if !value.is_empty() && !list.contains(&value) {
        list.push(value);
    }
}

fn push_langs(list: &mut Vec<String>, text: &str, short: bool) {
    for w in text.split(|c: char| !c.is_alphanumeric()) {
        if let Some(l) = lang_word(w, short) {
            push(list, l.to_string());
        }
    }
}

/// Папка сезона или спецвыпусков внутри сериала.
pub fn is_season_dir(name: &str) -> bool {
    matches!(folder_role(name, false), Role::Season(_) | Role::Special(_))
}

fn is_forced(text: &str) -> bool {
    re!(r"(?i)\b(forced|signs?|songs?|надпис\w*|форс\w*)\b").is_match(text)
}

enum Role {
    Title,
    Season(i32),
    Special(Special),
    Extra(Extra),
    /// «Rus Sound», «Subs», «Надписи», «BDMV» — о тайтле ничего не говорит
    Media,
}

/// Роль папки. Верхняя папка библиотеки — почти всегда тайтл: бывает сериал «Extras».
fn folder_role(name: &str, top: bool) -> Role {
    let n = name.replace(['_', '.'], " ");
    let n = n.trim_matches(['[', ']', '(', ')', ' ', '-']);
    if let Some(c) = re!(r"(?i)^(?:season|сезон|series|s|тв|tv)[ -]*(\d{1,2})$").captures(n) {
        return Role::Season(num(&c[1]));
    }
    if let Some(c) = re!(r"(?i)^(\d{1,2})(?:st|nd|rd|th|[- ]?й)? *(?:season|сезон)$").captures(n) {
        return Role::Season(num(&c[1]));
    }
    if re!(r"(?i)^((rus|eng|jap|ukr|рус|русск\w*|external|внешн\w*|доп\w*)? *(sounds?|audio|dub\w*|звук|аудио|озвуч\w*|sub(s|titles?)?|саб\w*|субтитр\w*|tracks?|дорожк\w*|voice)( *(rus|eng|jap|ukr|рус|русск\w*))?|надписи?|signs?|signs *(&|and|и) *songs|полные|full|fonts?|шрифты|bdmv|stream|video_ts|video|видео|cd *\d|disc *\d|disk *\d|rus|eng|ukr|forced)$").is_match(n) {
        return Role::Media;
    }
    if top {
        return Role::Title;
    }
    if re!(r"(?i)^(specials?|sp|спец\w*|спэшл\w*)$").is_match(n) {
        return Role::Special(Special::Special);
    }
    if re!(r"(?i)^(ova|oad|ovas|ова)( *\d+)?$").is_match(n) {
        return Role::Special(Special::Ova);
    }
    if re!(r"(?i)^(movies?|films?|фильмы?|полнометражк\w*)$").is_match(n) {
        return Role::Special(Special::Movie);
    }
    if re!(r"(?i)^(trailers?|трейлеры?|teasers?|pv|cm|pv *(&|and) *cm)$").is_match(n) {
        return Role::Extra(Extra::Trailer);
    }
    if re!(r"(?i)^(samples?|сэмплы?)$").is_match(n) {
        return Role::Extra(Extra::Sample);
    }
    if re!(r"(?i)^(nc(op|ed)?|nc *op *(&|and)? *(nc)? *ed|creditless|clean|op *(&|and) *ed)$").is_match(n) {
        return Role::Extra(Extra::Creditless);
    }
    // Папки Jellyfin и Kodi, рядом — как их же называют по-русски
    if re!(r"(?i)^(behind[ -]the[ -]scenes|making[ -]of|о съ[её]мках|как снимали)$").is_match(n) {
        return Role::Extra(Extra::Behind);
    }
    if re!(r"(?i)^(deleted( and extended)?[ -]scenes|вырезанн\w* сцены|удал[её]нн\w* сцены)$").is_match(n) {
        return Role::Extra(Extra::Deleted);
    }
    if re!(r"(?i)^featurettes?$").is_match(n) {
        return Role::Extra(Extra::Featurette);
    }
    if re!(r"(?i)^(interviews?|интервью)$").is_match(n) {
        return Role::Extra(Extra::Interview);
    }
    if re!(r"(?i)^(shorts?|короткометражк\w*)$").is_match(n) {
        return Role::Extra(Extra::Short);
    }
    if re!(r"(?i)^(extras?|bonus(es)?|scenes|clips|other|menus?|scans?|backdrops|бонусы?|доп\w*( материалы)?|допы)$").is_match(n)
    {
        return Role::Extra(Extra::Other);
    }
    Role::Title
}

fn num(s: &str) -> i32 {
    s.parse().unwrap_or(0)
}

/// Метки релиза, после которых названия уже нет.
fn tags() -> &'static Regex {
    re!(r"(?ix)\b(
          (2160|1440|1080|1072|960|900|816|804|800|720|576|540|480|360)\s?[pi]\d{0,3} | \d{3,4}x(2160|1440|1080|1072|960|816|804|800|720|576|540|480) | 4k | uhd
        | blu-?ray(rip)? | bd-?(rip|remux) | br-?rip | remux | web-?(dl|rip)(rip)? | hd-?tv(rip)? | hd-?rip | dvd-?(rip|scr|\d)? | sat-?rip | tv-?rip | vhs-?rip | camrip | telesync
        | [xh][.\ ]?26[45] | hevc | xvid | divx | av1 | vp9 | mpeg-?[24]
        | hdr(10)?\+? | dolby[.\ ]vision | (8|10|12)-?bits? | hi10p?
        | e?-?ac-?3 | aac(\d[.\ ]\d)? | ddp?\d[.\ ]\d | dts(-?hd|-?x)? | truehd
        | [mda]vo | s01-s?\d\d
        )\b")
}

pub(crate) fn height(s: &str) -> Option<(i32, usize)> {
    if let Some(c) = re!(r"(?i)\b(2160|1440|1080|1072|960|900|816|804|800|720|576|540|480|360)\s?[pi](?:\d{2,3})?\b").captures(s) {
        // 1920×800 без чёрных полос — это 1080p
        let h = match num(&c[1]) {
            1072 | 960 | 816 | 804 | 800 => 1080,
            h => h,
        };
        return Some((h, c.get(0)?.start()));
    }
    if let Some(c) = re!(r"(?i)\b(\d{3,4})x(\d{3,4})\b").captures(s) {
        let (w, h) = (num(&c[1]), num(&c[2]));
        // Широкий кадр 1920×800 — это всё равно 1080p
        let by_width = match w {
            3200.. => 2160,
            1800.. => 1080,
            1200.. => 720,
            _ => h,
        };
        return Some((by_width.max(h), c.get(0)?.start()));
    }
    re!(r"(?i)\b(4k|uhd)\b").find(s).map(|m| (2160, m.start()))
}

const SOURCES: &[(&str, &str)] = &[
    ("Remux", r"(?i)\b(bd-?)?remux\b"),
    ("BluRay", r"(?i)\b(blu-?ray|bd-?rip|br-?rip|bdrip|bd)\b"),
    ("WEB-DL", r"(?i)\bweb-?dl(rip)?\b"),
    ("WEBRip", r"(?i)\bweb-?rip\b"),
    ("WEB-DL", r"\bWEB\b"),
    ("HDTV", r"(?i)\b(hd-?tv(rip)?|sat-?rip|tv-?rip)\b"),
    ("HDRip", r"(?i)\bhd-?rip\b"),
    ("DVD", r"(?i)\bdvd(-?rip|\d)?\b"),
    ("CAM", r"\b(CAM(Rip)?|TS|TeleSync|telesync)\b"),
];
const CODECS: &[(&str, &str)] = &[
    ("hevc", r"(?i)\b([xh][. ]?265|hevc)\b"),
    ("h264", r"(?i)\b([xh][. ]?264|avc|hi10p?)\b"),
    ("av1", r"(?i)\bav1\b"),
    ("vp9", r"(?i)\bvp9\b"),
    ("mpeg4", r"(?i)\b(xvid|divx)\b"),
    ("mpeg2", r"(?i)\bmpeg-?2\b"),
];
const HDRS: &[(&str, &str)] = &[
    ("dv", r"(?i)\b(dolby[. ]vision|dovi|DV)\b"),
    ("hdr10+", r"(?i)\bhdr10(\+|plus)"),
    ("hdr10", r"(?i)\bhdr(10)?\b"),
    ("hlg", r"(?i)\bhlg\b"),
];
const EDITIONS: &[(&str, &str)] = &[
    ("Режиссёрская версия", r"(?i)\b(director'?s?[. ]cut|режисс[её]рская[. ]версия)\b"),
    ("Расширенная версия", r"(?i)\b(extended([. ](cut|edition))?|расширенная([. ]версия)?)\b"),
    ("Final Cut", r"(?i)\bfinal[. ]cut\b"),
    ("Без цензуры", r"(?i)\b(unrated|uncut|uncensored|без[. ]цензуры)\b"),
    ("Театральная версия", r"(?i)\btheatrical([. ]cut)?\b"),
    ("IMAX", r"\bIMAX\b"),
    ("Open Matte", r"(?i)\bopen[. ]matte\b"),
    ("Ремастер", r"(?i)\bremaster(ed)?\b"),
];

type Table = Vec<(&'static str, Regex)>;

fn table(src: &'static [(&'static str, &'static str)]) -> Table {
    src.iter().map(|(n, r)| (*n, Regex::new(r).expect("regex"))).collect()
}

fn lookup(t: &Table, s: &str) -> Option<&'static str> {
    t.iter().find(|(_, r)| r.is_match(s)).map(|(n, _)| *n)
}

/// Один уровень пути.
fn segment(raw: &str, hint: Hint, is_file: bool, sidecar: bool, dict: &StudioDict) -> Seg {
    let mut seg = Seg::default();
    let mut t = raw.replace('_', " ");

    // id провайдеров и издание в фигурных или квадратных скобках (Plex, Jellyfin)
    t = re!(r"(?i)[\[{(]\s*(tmdb|imdb|tvdb|anilist)(?:id)?\s*[-=: ]\s*(tt\d+|\d+)\s*[\]})]")
        .replace_all(&t, |c: &regex::Captures| {
            let v = c[2].to_lowercase();
            match c[1].to_lowercase().as_str() {
                "imdb" => {
                    seg.ids.imdb = Some(if v.starts_with("tt") { v } else { format!("tt{v}") });
                }
                "tmdb" => seg.ids.tmdb = v.parse().ok(),
                "tvdb" => seg.ids.tvdb = v.parse().ok(),
                _ => seg.ids.anilist = v.parse().ok(),
            }
            " "
        })
        .into_owned();
    t = re!(r"(?i)\{edition-([^}]*)\}")
        .replace_all(&t, |c: &regex::Captures| {
            seg.edition = Some(c[1].trim().to_string()).filter(|e| !e.is_empty());
            " "
        })
        .into_owned();

    // Язык и пометки в хвосте имени субтитров и озвучек: «Фильм.ru.forced»
    if sidecar {
        while let Some(c) = re!(r"[. ]([\p{L}-]{2,12})$").captures(&t) {
            let w = c[1].to_string();
            let from = c.get(0).map_or(0, |m| m.start());
            let dotted = t[from..].starts_with('.');
            if is_forced(&w) {
                seg.forced = true;
            } else if let Some(l) = lang_word(&w, dotted) {
                push(&mut seg.langs, l.to_string());
            } else if !re!(r"(?i)^(full|полные|default|sdh|cc|dub|sub|subs)$").is_match(&w) {
                break;
            }
            if from == 0 {
                break;
            }
            t.truncate(from);
        }
    }

    // [Группа] в начале
    if let Some(c) = re!(r"^\s*\[([^\[\]]+)\]").captures(&t) {
        let inner = c[1].trim().to_string();
        let end = c.get(0).map_or(0, |m| m.end());
        let rest_has_text = t[end..].chars().any(char::is_alphanumeric);
        let simple = re!(r"^\d{1,4}$").is_match(&inner) || tags().is_match(&inner);
        if rest_has_text && !simple {
            if let Some(s) = dict.exact(&inner) {
                push(&mut seg.studios, s.to_string());
            }
            seg.group = Some(inner);
            t.replace_range(..end, " ");
        }
    }

    let mut cut = t.len();

    // Метки релиза
    if let Some(m) = tags().find(&t) {
        cut = cut.min(m.start());
    }
    if let Some((h, pos)) = height(&t) {
        seg.height = Some(h);
        cut = cut.min(pos);
    }

    // Год: в скобках надёжнее, иначе последний подходящий; первое слово — это название («1917», «2012»)
    let first_word = t.find(char::is_alphanumeric).unwrap_or(0);
    let mut year_pos = None;
    if let Some(c) =
        re!(r"[(\[]\s*((?:19|20)\d\d)(\s*[-–—]\s*(?:(?:19|20)\d\d|н\.? ?в\.?|\.{3})?)?\s*(?:г\.?)?\s*[)\]]").captures_iter(&t).last()
    {
        let y = num(&c[1]);
        if plausible_year(y) {
            seg.year = Some(y);
            seg.year_range = c.get(2).is_some();
            year_pos = c.get(0).map(|m| m.start());
        }
    }

    let ep = if is_file || hint != Hint::Movies { episode(&t, cut, hint, is_file) } else { None };
    if seg.year.is_none() {
        let limit = ep.as_ref().map_or(t.len(), |e| e.from);
        let found = re!(r"\b((?:19|20)\d\d)\b")
            .find_iter(&t)
            .filter(|m| m.start() > first_word && m.start() < limit)
            .filter(|m| plausible_year(num(m.as_str())))
            // «Название 2001 - 07» в библиотеке аниме бывает, поэтому год ищем и там
            .last();
        if let Some(m) = found {
            seg.year = Some(num(m.as_str()));
            year_pos = Some(m.start());
        }
    }
    if let Some(p) = year_pos
        && p > 0
        && t[..p].chars().any(char::is_alphanumeric)
    {
        cut = cut.min(p);
    }
    if let Some(e) = &ep {
        seg.season = e.season;
        seg.episodes.clone_from(&e.episodes);
        seg.style = e.style;
        seg.special = seg.special.or(e.special);
        seg.leading = e.leading;
        if e.leading {
            // «07. Туннель без света»: дальше идёт название серии, а не тайтла
            t.replace_range(..e.to, &" ".repeat(e.to));
        } else {
            let tail_from = e.to;
            let tail = &t[tail_from..];
            let tail_end = [tags().find(tail).map(|m| m.start()), height(tail).map(|h| h.1), tail.find(['[', '('])]
                .into_iter()
                .flatten()
                .min()
                .unwrap_or(tail.len());
            let name = clean(&tail[..tail_end]);
            if name.chars().filter(|c| c.is_alphabetic()).count() >= 3 && !only_noise(&name, dict) {
                seg.episode_title = Some(name);
            }
            cut = cut.min(e.from);
        }
    }

    // Сезон без серии: папка «Title S2 1080p», «Title 2nd Season»
    if seg.season.is_none()
        && hint != Hint::Movies
        && let Some((n, from)) = season_only(&t)
    {
        seg.season = Some(n);
        cut = cut.min(from);
    }

    // OVA и спецвыпуски; «Movie» — часть названия, его не отрезаем
    if hint != Hint::Movies {
        if let Some(m) = re!(r"(?i)\b(ova|oad|ова)\b").find(&t) {
            seg.special = Some(Special::Ova);
            if t[..m.start()].chars().any(char::is_alphanumeric) {
                cut = cut.min(m.start());
            }
        } else if let Some(m) = re!(r"(?i)\b(specials?|спецвыпуск\w*|спэшл)\b|\bSP ?\d{0,2}\b").find(&t) {
            seg.special = seg.special.or(Some(Special::Special));
            if t[..m.start()].chars().any(char::is_alphanumeric) {
                cut = cut.min(m.start());
            }
        } else if hint == Hint::Anime
            && let Some(m) = re!(r"(?i)\b(movie|gekijou?ban|the movie|фильм)\b").find(&t)
            && m.start() > first_word
        {
            seg.special = Some(Special::Movie);
        }
    }

    // Материалы к фильму
    if is_file {
        seg.extra = file_extra(&t, first_word);
    }

    // Скобки: студии, языки, другое название
    let mut alts = Vec::new();
    let mut head = t.clone();
    for c in re!(r"[\[(]([^\[\]()]*)[\])]").captures_iter(&t) {
        let (Some(whole), inner) = (c.get(0), c[1].trim()) else {
            continue;
        };
        if whole.start() >= cut {
            break;
        }
        let known = !dict.find_all(inner).is_empty()
            || only_noise(inner, dict)
            || tags().is_match(inner)
            || re!(r"(?i)^([0-9a-f]{8}|tv|тв|bd|full|complete|полностью|\d+ *(из|of|/) *\d+.*|\d{1,3}-\d{1,3}.*|[+\d ]+)$").is_match(inner);
        if known {
            if t[..whole.start()].chars().any(char::is_alphanumeric) {
                cut = cut.min(whole.start());
            }
        } else if inner.chars().count() > 3 && inner.chars().any(char::is_alphabetic) {
            alts.push(clean(inner));
        } else {
            // «Shameless (US)» — часть названия
            continue;
        }
        head.replace_range(whole.range(), &" ".repeat(whole.len()));
    }

    let mut cut = cut.min(head.len());
    while !head.is_char_boundary(cut) {
        cut -= 1;
    }
    let rest = &t[cut..];
    static TABLES: LazyLock<[Table; 4]> = LazyLock::new(|| [table(SOURCES), table(CODECS), table(HDRS), table(EDITIONS)]);
    seg.source = lookup(&TABLES[0], rest);
    seg.codec = lookup(&TABLES[1], rest);
    seg.hdr = lookup(&TABLES[2], rest);
    seg.edition = seg.edition.or_else(|| lookup(&TABLES[3], &t).map(str::to_string));
    dict.find_all(rest).into_iter().for_each(|s| push(&mut seg.studios, s));
    // Название серии языком не бывает, поэтому смотрим только на хвост с метками
    push_langs(&mut seg.langs, rest, sidecar && !rest.contains(' '));
    if seg.group.is_none()
        && tags().is_match(rest)
        && let Some(c) = re!(r"-([A-Za-z0-9]{2,20})$").captures(rest.trim_end())
        && !tags().is_match(&c[1])
        && !re!(r"(?i)^(dl|rip|hd|ma|x|3|\d+)$").is_match(&c[1])
    {
        seg.group = Some(c[1].to_string());
    }

    let title = strip_weak(&clean(&head[..cut]));
    let (title, other) = split_scripts(&title);
    seg.title = title;
    other.into_iter().for_each(|a| push(&mut seg.alts, a));
    alts.into_iter().for_each(|a| push(&mut seg.alts, a));
    seg
}

fn plausible_year(y: i32) -> bool {
    (1900..=2035).contains(&y)
}

fn file_extra(t: &str, first_word: usize) -> Option<Extra> {
    if re!(r"(?i)(^|[-. ])sample$").is_match(t) {
        return Some(Extra::Sample);
    }
    if re!(r"\b(NC ?(OP|ED)|NC(OP|ED)\d+)\d*(v\d)?\b").is_match(t)
        || re!(r"(?i)\b(creditless|textless|clean) (op|ed|opening|ending)").is_match(t)
    {
        return Some(Extra::Creditless);
    }
    if re!(r"(?i)[-.](trailer|teaser)\d*$|^(trailer|трейлер|teaser)\d*$").is_match(t)
        || re!(r"\b(PV|CM) ?\d{1,2}\b").find(t).is_some_and(|m| m.start() > first_word)
    {
        return Some(Extra::Trailer);
    }
    let tail = re!(r"(?i)[-](featurette|behindthescenes|deleted(scene)?|interview|scene|clip|short|other|extra)$").captures(t)?;
    Some(match tail[1].to_lowercase().as_str() {
        "featurette" => Extra::Featurette,
        "behindthescenes" => Extra::Behind,
        "interview" => Extra::Interview,
        "short" => Extra::Short,
        d if d.starts_with("deleted") => Extra::Deleted,
        _ => Extra::Other,
    })
}

struct Ep {
    season: Option<i32>,
    episodes: Vec<i32>,
    style: EpStyle,
    special: Option<Special>,
    leading: bool,
    from: usize,
    to: usize,
}

/// Номер серии. `tag` — где начинаются метки релиза: голые числа ищем только до них.
fn episode(t: &str, tag: usize, hint: Hint, is_file: bool) -> Option<Ep> {
    let ep = |season, episodes, style, from, to| Ep { season, episodes, style, special: None, leading: false, from, to };

    // S01E02, S01E02E03, S01E02-E03, S01.E02
    if let Some(c) = re!(r"(?i)\bs(\d{1,2})[ ._-]*(?:e|ep)[ ._]?(\d{1,4})(?:v\d)?").captures(t) {
        let (from, mut to) = span(&c);
        let mut list = vec![num(&c[2])];
        // Продолжение: «E03», «-E03», «-03», но не «-1080p»
        while let Some(m) = re!(r"(?i)^(?:[ ._]?[-&+]?[ ._]?ep?|-)(\d{1,3})\b").captures(&t[to..]) {
            let n = num(&m[1]);
            let last = list.last().copied().unwrap_or(0);
            if n <= last || n - last > 10 {
                break;
            }
            let ranged = m[0].contains('-');
            if ranged {
                list.extend(last + 1..=n);
            } else {
                list.push(n);
            }
            to += m[0].len();
        }
        return Some(ep(Some(num(&c[1])), list, EpStyle::Explicit, from, to));
    }
    // 1x02
    if let Some(c) = re!(r"(?i)\b(\d{1,2})[xх](\d{2,3})(?:-(?:\d{1,2}[xх])?(\d{2,3}))?\b").captures(t) {
        let (from, to) = span(&c);
        let a = num(&c[2]);
        let b = c.get(3).map_or(a, |m| num(m.as_str()));
        let list = if b > a && b - a <= 10 { (a..=b).collect() } else { vec![a] };
        return Some(ep(Some(num(&c[1])), list, EpStyle::Explicit, from, to));
    }
    // «2 сезон 7 серия», «Сезон 2 Серия 7», «Season 2 Episode 7»
    for r in [
        re!(
            r"(?i)\b(\d{1,2})[- ]?(?:й|ый|ой|ий|st|nd|rd|th)?[ .]*(?:сезон|season)[ .,-]*(\d{1,4})[- ]?(?:я|ая|ья)?[ .]*(?:сери[яи]|эпизод|episode)"
        ),
        re!(r"(?i)\b(?:сезон|season)[ .]*(\d{1,2})[ .,-]*(?:серия|эпизод|episode|ep)[ .]*(\d{1,4})"),
    ] {
        if let Some(c) = r.captures(t) {
            let (from, to) = span(&c);
            return Some(ep(Some(num(&c[1])), vec![num(&c[2])], EpStyle::Explicit, from, to));
        }
    }
    if hint == Hint::Movies || !is_file {
        return None;
    }
    let head = &t[..tag.min(t.len())];

    // «Title SP2», «Title OVA 1», «OVA - 01»
    if let Some(c) = re!(r"\b(SP|OVA|OAD|ОВА|Special|Спецвыпуск)[ ._-]*(\d{1,2})\b").captures(head) {
        let (from, to) = span(&c);
        let sp = matches!(&c[1], "SP" | "Special" | "Спецвыпуск");
        let mut e = ep(sp.then_some(0), vec![num(&c[2])], EpStyle::Dash, from, to);
        e.special = Some(if sp { Special::Special } else { Special::Ova });
        return Some(e);
    }
    // «Episode 7», «E07», «7 серия», «Серия 7»
    for r in [
        re!(r"(?i)\b(?:episode|ep|эпизод|серия|выпуск)[ ._№#-]*(\d{1,4})\b"),
        re!(r"\b[Ee](\d{2,4})\b"),
        re!(r"(?i)\b(\d{1,4})[- ]?(?:я|ая|ья)?[ .]*(?:серия|эпизод|выпуск)\b"),
        re!(r"#(\d{1,4})\b"),
    ] {
        if let Some(c) = r.captures(head) {
            let (mut from, to) = span(&c);
            let season = season_only(&head[..from]);
            if let Some((_, p)) = season {
                from = p;
            }
            return Some(ep(season.map(|s| s.0), vec![num(&c[1])], EpStyle::Dash, from, to));
        }
    }

    let leading = re!(r"^\s*\[?(\d{1,3})(?:v\d)?\]?(?:\s*[-.–—)]\s*|\s+|$)").captures(head);
    let season = season_only(head);
    let made = |c: &regex::Captures, at: usize| {
        let (from, to) = (at + c.get(0).map_or(0, |m| m.start()), at + c.get(0).map_or(0, |m| m.end()));
        let from = season.map_or(from, |(_, p)| p.min(from));
        (from, to)
    };
    // «Title - 07», «Title S2 - 07v2», «Title - 07.5», «Title - 01-02»
    let dash = re!(r"[\s.]+[-–—][\s.]+(\d{1,4})(\.5)?(?:-(\d{1,3}))?(?:v\d)?(?:$|[\s.\[(])").captures_iter(t).find(|c| {
        let n = num(&c[1]);
        let start = c.get(0).map_or(0, |m| m.start());
        // «01 - 24 часа»: первое число уже номер, второе — часть названия серии
        let after_number = leading.as_ref().is_some_and(|l| l.get(0).is_some_and(|m| m.end() >= start));
        !(1900..=2035).contains(&n)
            && t[..start].chars().any(char::is_alphanumeric)
            && !(after_number && t[c.get(0).map_or(0, |m| m.end())..].starts_with(char::is_alphabetic))
    });
    if let Some(c) = dash {
        let (from, to) = made(&c, 0);
        let a = num(&c[1]);
        let b = c.get(3).map_or(a, |m| num(m.as_str()));
        // Больше трёх серий в одном имени — это пачка, а не файл
        let list = if b > a && b - a <= 3 { (a..=b).collect() } else { vec![a] };
        let mut e = ep(season.map(|s| s.0), list, EpStyle::Dash, from, to);
        if c.get(2).is_some() {
            e.special = Some(Special::Special);
            e.season = Some(0);
        }
        return Some(e);
    }
    // «Title [07] [1080p]»
    if let Some(c) = re!(r"[\[(](\d{1,3})(?:v\d)?[\])]").captures(t)
        && t[..c.get(0).map_or(0, |m| m.start())].chars().any(char::is_alphanumeric)
    {
        let (from, to) = made(&c, 0);
        return Some(ep(season.map(|s| s.0), vec![num(&c[1])], EpStyle::Dash, from, to));
    }
    // «Title S2 07», «Title S2.07»
    if let Some((n, p)) = season {
        let tail = &head[p..];
        if let Some(c) =
            re!(r"(?i)^(?:s\d{1,2}|(?:season|сезон|тв|tv)[- .]*\d{1,2}|\d{1,2}\w{0,2}[- .]*(?:season|сезон))[ ._-]+(\d{1,3})\b")
                .captures(tail)
        {
            return Some(ep(Some(n), vec![num(&c[1])], EpStyle::Dash, p, p + c[0].len()));
        }
    }
    // «07. Туннель», «07.mkv»
    if let Some(c) = leading {
        let (from, to) = span(&c);
        return Some(Ep { leading: true, ..ep(season.map(|s| s.0), vec![num(&c[1])], EpStyle::Loose, from, to) });
    }
    // «Title 07»
    if let Some(c) = re!(r"[\s.](\d{2,3})(?:v\d)?[\s.\[(-]*$").captures(head)
        && head[..c.get(0).map_or(0, |m| m.start())].chars().any(char::is_alphanumeric)
    {
        let (from, to) = made(&c, 0);
        return Some(ep(season.map(|s| s.0), vec![num(&c[1])], EpStyle::Loose, from, to));
    }
    None
}

fn span(c: &regex::Captures) -> (usize, usize) {
    c.get(0).map_or((0, 0), |m| (m.start(), m.end()))
}

/// «S2», «Season 2», «2nd Season», «2 сезон», «ТВ-2» → номер и где начинается.
fn season_only(t: &str) -> Option<(i32, usize)> {
    [
        re!(r"\b[Ss](\d{1,2})\b"),
        re!(r"(?i)\b(?:season|сезон)[ ._-]*(\d{1,2})\b"),
        re!(r"(?i)\b(\d{1,2})(?:st|nd|rd|th|[- ]?й|[- ]?ый|[- ]?ой|[- ]?ий)?[ ._]+(?:season|сезон)\b"),
        re!(r"\b(?:ТВ|TV)[ -]?(\d)\b"),
    ]
    .iter()
    .filter_map(|r| r.captures(t))
    .filter_map(|c| Some((num(&c[1]), c.get(0)?.start())))
    .min_by_key(|(_, p)| *p)
}

/// Только языки, метки и студии — для названия ничего нет.
fn only_noise(s: &str, dict: &StudioDict) -> bool {
    if dict.exact(s).is_some() {
        return true;
    }
    let mut any = false;
    for w in s.split(|c: char| !(c.is_alphanumeric() || c == '-')).filter(|w| !w.is_empty()) {
        any = true;
        if !(tags().is_match(w)
            || lang_word(w, false).is_some()
            || dict.exact(w).is_some()
            || weak(w)
            || w.chars().all(|c| c.is_ascii_digit() || c == '-'))
        {
            return false;
        }
    }
    any
}

/// Слова, которые в конце названия почти всегда — метка релиза.
fn weak(w: &str) -> bool {
    re!(r"^(MULTI|Multi|DUAL|Dual|DUB|Dub|SUB|Sub|SUBS|Subs|PROPER|Proper|REPACK|Repack|INTERNAL|LIMITED|WEB|BD|TS|CAM|RUS|Rus|ENG|Eng|UKR|JAP|JPN|IMAX|UNCUT|UNRATED|EXTENDED|REMASTERED|THEATRICAL|COMPLETE|OPUS|FLAC|ATMOS|AVC|DV|MVO|DVO|AVO|VO)$")
        .is_match(w)
}

fn strip_weak(s: &str) -> String {
    let mut words: Vec<&str> = s.split(' ').collect();
    while words.len() > 1 && words.last().is_some_and(|w| weak(w)) {
        words.pop();
    }
    clean(
        &re!(r"(?i)\s+(director'?s cut|final cut|extended (cut|edition)|open matte|режисс[её]рская версия|расширенная версия)$")
            .replace(&words.join(" "), ""),
    )
}

/// Точки вместо пробелов, лишние пробелы, висячая пунктуация.
fn clean(s: &str) -> String {
    let dots = s.matches('.').count();
    let spaces = s.trim().matches(' ').count();
    let s = if dots > 0 && spaces < dots { s.replace('.', " ") } else { s.to_string() };
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let t = s.trim_matches([' ', '-', '–', '—', ',', '_', '[', ']', '(', '{', '}', '.', '~', '|', '+']);
    // «Название (US)» закрывающую скобку сохраняет, одинокую — нет
    let t = if t.contains('(') { t } else { t.trim_end_matches(')') };
    // «Dr.», «Jr.» и многоточие в конце — часть названия, но сравнению они не важны
    t.trim().to_string()
}

/// «Матрица The Matrix» → «Матрица» и «The Matrix»: русское имя рядом с оригинальным.
pub fn split_scripts(title: &str) -> (String, Option<String>) {
    let words: Vec<&str> = title.split(' ').collect();
    let script = |w: &str| {
        let cyr = w.chars().any(is_cyrillic);
        let lat = w.chars().any(|c| c.is_ascii_alphabetic());
        match (cyr, lat) {
            (true, false) => Some(true),
            (false, true) => Some(false),
            _ => None,
        }
    };
    let Some(first) = words.iter().find_map(|w| script(w)) else {
        return (title.to_string(), None);
    };
    let Some(at) = words.iter().position(|w| script(w) == Some(!first)) else {
        return (title.to_string(), None);
    };
    let tail_ok = words[at..].iter().all(|w| script(w) != Some(first));
    let letters = |ws: &[&str]| ws.iter().flat_map(|w| w.chars()).filter(|c| c.is_alphabetic()).count();
    if at == 0 || !tail_ok || letters(&words[..at]) < 3 || letters(&words[at..]) < 4 {
        return (title.to_string(), None);
    }
    let (a, b) = (clean(&words[..at].join(" ")), clean(&words[at..].join(" ")));
    if a.is_empty() || b.is_empty() {
        return (title.to_string(), None);
    }
    (a, Some(b))
}
