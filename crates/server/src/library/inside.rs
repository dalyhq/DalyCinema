//! Что внутри раздачи на самом деле: дорожки, качество и серии. Ни сети, ни базы.
//!
//! Заголовок раздачи обещает, а файл знает. Но верить можно только тому, что в файле записано: дорожка без языка и
//! студии ничего не опровергает, и тогда остаётся сказанное в названии.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

use dalycinema_naming::{DubType, FileKind, Hint, StudioDict, file_kind, lang_code, track_info};
use dalycinema_plugin::Contents;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{
    cyrillic,
    matching::{Guess, Season, place},
    scan, streaming,
};
use crate::media::{decide, probe::Probe};

/// Видео меньше этого рядом с архивами — проба, а не сам фильм
const SAMPLE: u64 = 100 << 20;
const PROGRAMS: [&str; 9] = ["exe", "scr", "bat", "cmd", "msi", "lnk", "vbs", "js", "ps1"];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    /// Заголовок файла прочитан
    Checked,
    /// Состав известен, но начала файла никто не прислал
    #[default]
    Silent,
    /// Файл дошёл, но это не видео
    Broken,
    Disc,
    Archive,
    Program,
    Empty,
}
impl State {
    /// Почему такую раздачу не включить.
    pub fn refusal(self) -> Option<&'static str> {
        match self {
            Self::Checked | Self::Silent => None,
            Self::Broken => Some("внутри: файл не читается как видео"),
            Self::Disc => Some("внутри образ диска, а не видео"),
            Self::Archive => Some("внутри архив, а не видео"),
            Self::Program => Some("внутри программа"),
            Self::Empty => Some("внутри нет видео"),
        }
    }
    /// Может измениться: заглянем ещё раз скоро.
    pub fn passing(self) -> bool {
        matches!(self, Self::Silent | Self::Broken)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Sound {
    pub lang: Option<String>,
    /// Подпись дорожки как есть
    pub name: Option<String>,
    pub studio: Option<String>,
    /// dub, multi, two, single, author, original
    pub voice: Option<String>,
    pub channels: i32,
    pub codec: Option<String>,
    /// Отдельным файлом рядом с видео
    pub outer: bool,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Text {
    pub lang: Option<String>,
    pub name: Option<String>,
    /// Только надписи и песни
    pub forced: bool,
    pub outer: bool,
}
/// Видео раздачи: номер файла и то, что сказано в его имени.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Part {
    pub index: usize,
    pub size: u64,
    pub season: Option<i32>,
    pub episodes: Vec<i32>,
    pub absolute: Option<i32>,
    pub special: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Inside {
    pub state: State,
    /// MKV, MP4, AVI, TS
    pub container: Option<String>,
    pub width: Option<i32>,
    /// Ступень качества: 1920×800 — это 1080
    pub height: Option<i32>,
    pub codec: Option<String>,
    pub hdr: Option<String>,
    pub bitrate: Option<i64>,
    pub audio: Vec<Sound>,
    pub subs: Vec<Text>,
    pub parts: Vec<Part>,
    /// Языки могли и не указать: у всех дорожек стоит то, что MKV подставляет сам
    pub loose: bool,
    /// Через сколько откликнулся первый раздающий и пришло начало файла
    pub answered_ms: Option<u32>,
    pub read_ms: Option<u32>,
}

/// Что о раздаче сказала её страница: точнее названия, но хуже самого файла.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Said {
    pub height: Option<i32>,
    pub langs: Vec<String>,
    pub studios: Vec<String>,
    pub subs: Vec<String>,
    pub state: Option<State>,
    pub parts: Vec<Part>,
}

/// Всё, что известно о раздаче помимо названия.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Known {
    pub inside: Option<Inside>,
    pub said: Option<Said>,
}

/// Файл раздачи: путь и размер.
pub struct Item<'a> {
    pub path: &'a str,
    pub size: u64,
}

fn ext(path: &str) -> String {
    Path::new(path).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}
fn rel(name: &str, files: &[Item], path: &str) -> String {
    if files.len() > 1 { format!("{name}/{path}") } else { path.to_string() }
}

/// Состав раздачи по именам файлов: видео с номерами серий и то, чем она негодна.
pub fn shape(name: &str, files: &[Item], hint: Hint, dict: &StudioDict) -> (Option<State>, Vec<Part>) {
    // У фильма с Blu-ray главный файл играет и сам, а где в нём какая серия, по именам не понять
    let folders: &[&str] = if matches!(hint, Hint::Movies) { &["VIDEO_TS"] } else { &["VIDEO_TS", "BDMV"] };
    let disc = |p: &str| p.split('/').any(|d| folders.iter().any(|f| d.eq_ignore_ascii_case(f)));
    let videos: Vec<(usize, &Item)> =
        files.iter().enumerate().filter(|(_, f)| file_kind(f.path) == FileKind::Video && !disc(f.path)).collect();
    let any = |list: &[&str]| files.iter().any(|f| list.contains(&ext(f.path).as_str()));
    let archive = files.iter().any(|f| {
        let e = ext(f.path);
        ["rar", "zip", "7z", "tar", "gz"].contains(&e.as_str()) || e.len() == 3 && e.starts_with('r') && e[1..].parse::<u32>().is_ok()
    });
    let real = videos.iter().any(|(_, f)| f.size >= SAMPLE);
    let state = if any(&PROGRAMS) {
        Some(State::Program)
    } else if !real && (any(&["iso", "img", "mdf", "nrg", "bin"]) || files.iter().any(|f| disc(f.path))) {
        Some(State::Disc)
    } else if !real && archive {
        Some(State::Archive)
    } else {
        videos.is_empty().then_some(State::Empty)
    };
    let parts = (videos.into_iter())
        .filter_map(|(index, f)| {
            let g: Guess = serde_json::from_value(scan::guess(&rel(name, files, f.path), hint, dict)?).ok()?;
            Some(Part { index, size: f.size, season: g.season, episodes: g.episodes, absolute: g.absolute, special: g.special.is_some() })
        })
        .collect();
    (state, parts)
}

/// Отдельные озвучки и субтитры: о них всё сказано в пути, открывать их незачем. Одинаковые у разных серий — одна строка.
pub fn beside(name: &str, files: &[Item], hint: Hint, dict: &StudioDict) -> (Vec<Sound>, Vec<Text>) {
    let (mut audio, mut subs) = (Vec::new(), Vec::new());
    for f in files {
        let kind = file_kind(f.path);
        if !matches!(kind, FileKind::Audio | FileKind::Subtitle) {
            continue;
        }
        let Some(g) = scan::guess(&rel(name, files, f.path), hint, dict) else { continue };
        // Название раздачи — ещё не язык этого файла
        let own = scan::guess(f.path, hint, dict).unwrap_or(Value::Null);
        let studio = own["studio"].as_str().map(str::to_string);
        let lang = own["langs"][0].as_str().map(str::to_string);
        let lang = lang.or_else(|| (studio.is_some() || cyrillic(f.path)).then(|| "ru".into()));
        if kind == FileKind::Audio {
            let kind = track_info(Some(&f.path.replace('/', " | ")), None, dict).dub_type;
            let voice = (kind != DubType::Unknown).then(|| kind.as_str().to_string());
            let s = Sound { lang, studio, voice, codec: Some(ext(f.path)), outer: true, ..Sound::default() };
            if !audio.contains(&s) {
                audio.push(s);
            }
        } else {
            let t = Text { lang, name: studio, forced: g["forced"] == true, outer: true };
            if !subs.contains(&t) {
                subs.push(t);
            }
        }
    }
    (audio, subs)
}

/// Заголовок прочитан: дорожки и качество. `parts`, `audio` и `subs` уже известны из списка файлов.
pub fn read(p: &Probe, mut known: Inside, dict: &StudioDict) -> Inside {
    let Some(v) = p.streams.iter().find(|s| s.kind == "video") else { return Inside { state: State::Broken, ..known } };
    let matroska = p.container.contains("matroska");
    known.container = Some(
        match p.container.as_str() {
            c if c.contains("matroska") => "MKV",
            c if c.contains("mp4") => "MP4",
            "avi" => "AVI",
            "mpegts" => "TS",
            c => c.split(',').next().unwrap_or(c),
        }
        .to_uppercase(),
    );
    let frame = decide::frame(v.width.unwrap_or(0), v.height.unwrap_or(0));
    (known.width, known.height) = (v.width, (frame > 0).then(|| tier(frame)));
    known.codec = Some(match v.codec.as_str() {
        "mpeg2video" => "mpeg2".into(),
        c => c.to_string(),
    });
    known.hdr = v.hdr.map(str::to_string);
    known.bitrate = p.bitrate.filter(|b| *b > 0);
    let (mut audio, mut subs) = (Vec::new(), Vec::new());
    for s in &p.streams {
        let i = track_info(s.title.as_deref(), s.lang.as_deref(), dict);
        let name = s.title.clone().map(|t| t.chars().take(200).collect());
        match s.kind {
            "audio" if !(s.commentary || i.commentary) => audio.push(Sound {
                lang: i.lang,
                name,
                studio: i.studio,
                voice: (i.dub_type != DubType::Unknown).then(|| i.dub_type.as_str().to_string()),
                channels: s.channels,
                codec: Some(s.codec.clone()),
                outer: false,
            }),
            "subtitle" => subs.push(Text { lang: i.lang, name, forced: s.forced || i.forced, outer: false }),
            _ => {}
        }
    }
    // Язык у MKV по умолчанию английский: если о дорожках не сказано ничего, это ещё не ответ
    known.loose = matroska && audio.iter().all(|a| a.name.is_none() && a.lang.as_deref().is_none_or(|l| l == "en"));
    audio.append(&mut known.audio);
    subs.append(&mut known.subs);
    Inside { state: State::Checked, audio, subs, ..known }
}
/// 1600×900 — не 1080p, хотя ближе всего к нему.
fn tier(frame: i32) -> i32 {
    if (861..=940).contains(&frame) { 900 } else { decide::step(frame) }
}

/// Слова страницы в нашем виде. Непонятное отбрасывается.
pub fn said(c: &Contents, hint: Hint, dict: &StudioDict) -> Option<Said> {
    fn short(list: &[String]) -> impl Iterator<Item = String> {
        list.iter().map(|s| s.trim().chars().take(100).collect::<String>()).filter(|s| !s.is_empty()).take(30)
    }
    let langs = |list: &[String]| {
        let mut out: Vec<String> = Vec::new();
        for l in short(list).filter_map(|l| lang_code(&l).map(str::to_string)) {
            if !out.contains(&l) {
                out.push(l);
            }
        }
        out
    };
    let mut studios: Vec<String> = Vec::new();
    for s in short(&c.studios) {
        let s = dict.exact(&s).map_or_else(|| s.clone(), str::to_string);
        if !studios.contains(&s) {
            studios.push(s);
        }
    }
    let files: Vec<Item> = c.files.iter().take(5000).map(|f| Item { path: &f.path, size: f.size_bytes.max(0) as u64 }).collect();
    let (mut state, parts) = if files.is_empty() { (None, vec![]) } else { shape("", &files, hint, dict) };
    // Размер на странице пишут не всегда, а без него проба похожа на фильм
    if files.iter().any(|f| f.size == 0) && !parts.is_empty() {
        state = None;
    }
    let s =
        Said { height: c.height.filter(|h| (100..=4400).contains(h)), langs: langs(&c.langs), studios, subs: langs(&c.subs), state, parts };
    (s != Said::default()).then_some(s)
}

/// Какие серии каталога даёт этот файл. `release` — сезоны из названия раздачи: в именах файлов их может не быть.
fn spots(p: &Part, release: &[i32], seasons: &[Season]) -> Vec<(i32, i32)> {
    let first = seasons.iter().find(|s| s.0 == 1).map_or(0, |s| s.2);
    // Как и в каталоге: сквозной номер за пределами первого сезона — серия следующих
    if let (None, Some(absolute)) = (p.season, p.absolute.filter(|a| first > 0 && *a > first))
        && let Some(at) = place(seasons, absolute)
    {
        return vec![at];
    }
    let only = match release {
        [s] => Some(*s),
        _ => None,
    };
    let g = Guess { season: p.season, episodes: p.episodes.clone(), special: p.special.then(String::new), ..Guess::default() };
    streaming::spot(&g, only, seasons).map(|(s, n)| n.into_iter().map(|n| (s, n)).collect()).unwrap_or_default()
}

impl Known {
    fn parts(&self) -> &[Part] {
        match (&self.inside, &self.said) {
            (Some(i), _) if !i.parts.is_empty() => &i.parts,
            (_, Some(s)) => &s.parts,
            _ => &[],
        }
    }
    /// Почему раздача не годится никому.
    pub fn refusal(&self) -> Option<&'static str> {
        match &self.inside {
            Some(i) => i.state.refusal(),
            None => self.said.as_ref()?.state?.refusal(),
        }
    }
    pub fn silent(&self) -> bool {
        self.inside.as_ref().is_some_and(|i| i.state == State::Silent)
    }
    pub fn checked(&self) -> Option<&Inside> {
        self.inside.as_ref().filter(|i| i.state == State::Checked)
    }
    /// Серии, которые внутри на самом деле. Пусто — по именам файлов не понять.
    pub fn episodes(&self, release: &[i32], seasons: &[Season]) -> BTreeSet<(i32, i32)> {
        self.parts().iter().flat_map(|p| spots(p, release, seasons)).collect()
    }
}

/// Файл, в который заглянуть: нужная серия, иначе первая из `next` по порядку, иначе самое начало.
pub fn pick(parts: &[Part], release: &[i32], seasons: &[Season], movie: bool, next: &[(i32, i32)]) -> Option<usize> {
    if movie {
        return parts.iter().max_by_key(|p| p.size).map(|p| p.index);
    }
    let mut at: BTreeMap<(i32, i32), &Part> = BTreeMap::new();
    for p in parts {
        for s in spots(p, release, seasons) {
            at.entry(s).or_insert(p);
        }
    }
    let first = at.iter().find(|(s, _)| s.0 > 0).or_else(|| at.iter().next()).map(|(_, p)| *p);
    next.iter().find_map(|n| at.get(n).copied()).or(first).or_else(|| parts.iter().max_by_key(|p| p.size)).map(|p| p.index)
}

/// То, что обещано названием, — и что от этого остаётся после осмотра.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Claims {
    pub height: Option<i32>,
    pub sd: bool,
    pub hdr: Option<&'static str>,
    pub codec: Option<&'static str>,
    pub voice: Option<DubType>,
    pub original: bool,
    pub langs: Vec<String>,
    pub subs: Vec<String>,
    pub studios: Vec<String>,
}
fn add(list: &mut Vec<String>, more: impl IntoIterator<Item = String>) {
    for x in more {
        if !list.contains(&x) {
            list.push(x);
        }
    }
}
fn known_as(list: &[&'static str], s: Option<&str>) -> Option<&'static str> {
    list.iter().copied().find(|x| Some(*x) == s)
}
const VOICES: [DubType; 5] = [DubType::Dub, DubType::Multi, DubType::Two, DubType::Single, DubType::Author];

impl Claims {
    pub fn hear(&mut self, s: &Said) {
        if s.height.is_some() {
            (self.height, self.sd) = (s.height, false);
        }
        for (mine, theirs) in [(&mut self.langs, &s.langs), (&mut self.subs, &s.subs), (&mut self.studios, &s.studios)] {
            if !theirs.is_empty() {
                mine.clone_from(theirs);
            }
        }
    }
    pub fn check(&mut self, i: &Inside) {
        if i.height.is_some() {
            (self.height, self.sd) = (i.height, false);
        }
        self.codec = known_as(&["hevc", "h264", "av1", "vp9", "mpeg4", "mpeg2"], i.codec.as_deref()).or(self.codec);
        // HDR10+ в заголовке не виден: он уточняет HDR10, а не спорит с ним
        self.hdr = match known_as(&["dv", "hdr10", "hlg"], i.hdr.as_deref()) {
            Some("hdr10") if matches!(self.hdr, Some("hdr10+" | "dv")) => self.hdr,
            h => h,
        };
        let ru = |s: &&Sound| s.lang.as_deref() == Some("ru");
        let unsure = i.loose || i.audio.iter().any(|a| a.lang.is_none());
        let mut langs = Vec::new();
        add(&mut langs, i.audio.iter().filter_map(|a| a.lang.clone()));
        let voiced = i.audio.iter().any(|a| ru(&a));
        // Русская дорожка впереди: ради неё и ищут
        langs.sort_by_key(|l| l != "ru");
        let mut studios = Vec::new();
        add(&mut studios, i.audio.iter().filter_map(|a| a.studio.clone()));
        let kind = |a: &Sound| VOICES.into_iter().position(|v| Some(v.as_str()) == a.voice.as_deref());
        let best = i.audio.iter().filter(ru).filter_map(kind).min().map(|n| VOICES[n]);
        if voiced {
            // Подписаны не все — остальные студии могли назвать только в заголовке
            if !i.audio.iter().filter(ru).all(|a| a.studio.is_some()) {
                add(&mut studios, std::mem::take(&mut self.studios));
            }
            self.voice = best.or(self.voice);
            self.original = i.audio.iter().any(|a| a.lang.as_deref().is_some_and(|l| l != "ru" && l != "uk")) || unsure && self.original;
        } else if unsure {
            add(&mut langs, std::mem::take(&mut self.langs));
            add(&mut studios, std::mem::take(&mut self.studios));
        } else {
            (self.voice, self.original) = (None, !langs.is_empty());
        }
        if unsure && voiced {
            add(&mut langs, std::mem::take(&mut self.langs));
        }
        (self.langs, self.studios) = (langs, studios);
        let mut subs = Vec::new();
        add(&mut subs, i.subs.iter().filter(|s| !s.forced).filter_map(|s| s.lang.clone()));
        if i.subs.iter().any(|s| s.lang.is_none()) {
            add(&mut subs, std::mem::take(&mut self.subs));
        }
        self.subs = subs;
    }
}

/// Для сайта и приложений: только то, что доказано файлом.
pub fn shown(i: &Inside) -> Value {
    let mut v = json!(i);
    if let Some(o) = v.as_object_mut() {
        o.insert("files".into(), json!(i.parts.len()));
        for k in ["parts", "loose"] {
            o.remove(k);
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::probe::Stream;

    fn dict() -> &'static StudioDict {
        StudioDict::builtin()
    }
    fn files<'a>(list: &[(&'a str, u64)]) -> Vec<Item<'a>> {
        list.iter().map(|(path, mb)| Item { path, size: mb << 20 }).collect()
    }
    fn audio(lang: Option<&str>, title: Option<&str>) -> Stream {
        Stream {
            kind: "audio",
            codec: "ac3".into(),
            lang: lang.map(Into::into),
            title: title.map(Into::into),
            channels: 6,
            ..Stream::default()
        }
    }
    fn probe(tracks: Vec<Stream>) -> Probe {
        let v = Stream { kind: "video", codec: "h264".into(), width: Some(1280), height: Some(536), ..Stream::default() };
        Probe { container: "matroska,webm".into(), streams: [vec![v], tracks].concat(), ..Probe::default() }
    }
    fn claims() -> Claims {
        Claims {
            height: Some(1080),
            hdr: Some("hdr10"),
            voice: Some(DubType::Multi),
            langs: vec!["ru".into()],
            studios: vec!["Северный".into()],
            ..Claims::default()
        }
    }
    fn after(tracks: Vec<Stream>) -> Claims {
        let mut c = claims();
        c.check(&read(&probe(tracks), Inside::default(), dict()));
        c
    }

    #[test]
    fn unfit_contents() {
        let state = |list: &[(&str, u64)]| shape("Маяк", &files(list), Hint::Movies, dict()).0;
        assert_eq!(state(&[("Маяк.mkv", 4000), ("readme.txt", 1)]), None);
        assert_eq!(state(&[("Маяк.iso", 7000)]), Some(State::Disc));
        assert_eq!(state(&[("VIDEO_TS/VTS_01_1.VOB", 1000), ("VIDEO_TS/VTS_01_2.VOB", 1000)]), Some(State::Disc));
        assert_eq!(state(&[("mayak.rar", 900), ("mayak.r00", 900), ("Sample/sample.mkv", 20)]), Some(State::Archive));
        assert_eq!(state(&[("Маяк.mkv", 4000), ("codec.exe", 2)]), Some(State::Program));
        assert_eq!(state(&[("обложка.jpg", 1)]), Some(State::Empty));
    }

    #[test]
    fn episodes_come_from_names() {
        let list = files(&[("S02E01.mkv", 700), ("S02E02.mkv", 700), ("S02E04.mkv", 700), ("Rus Sound/Новый голос/S02E01.mka", 90)]);
        let (state, parts) = shape("Quiet Beacon", &list, Hint::Series, dict());
        assert_eq!(state, None);
        let seasons = [(1, 1, 7), (2, 1, 13)];
        let k = Known { inside: Some(Inside { parts: parts.clone(), ..Inside::default() }), said: None };
        assert_eq!(k.episodes(&[2], &seasons), [(2, 1), (2, 2), (2, 4)].into());
        assert_eq!(pick(&parts, &[2], &seasons, false, &[(2, 3), (2, 4)]), Some(2));
        assert_eq!(pick(&parts, &[2], &seasons, false, &[]), Some(0));
        let (audio, _) = beside("Quiet Beacon", &list, Hint::Series, dict());
        assert_eq!((audio.len(), audio[0].lang.as_deref(), audio[0].outer), (1, Some("ru"), true));
        // Номера без сезона в раздаче второго сезона — его серии
        let (_, parts) = shape("Quiet Beacon", &files(&[("01.mkv", 700), ("02.mkv", 700)]), Hint::Series, dict());
        let k = Known { inside: Some(Inside { parts, ..Inside::default() }), said: None };
        assert_eq!(k.episodes(&[2], &seasons), [(2, 1), (2, 2)].into());
    }

    #[test]
    fn the_file_corrects_the_title() {
        let c = after(vec![audio(Some("jpn"), Some("Original")), audio(Some("eng"), Some("Dub"))]);
        assert_eq!((c.height, c.hdr, c.codec, c.voice), (Some(720), None, Some("h264"), None));
        assert_eq!((c.langs, c.studios, c.original), (vec!["ja".to_string(), "en".into()], vec![], true));
        let c = after(vec![audio(Some("eng"), None), audio(Some("rus"), Some("Дубляж"))]);
        assert_eq!((c.voice, c.langs, c.original), (Some(DubType::Dub), vec!["ru".to_string(), "en".into()], true));
        // Студия дорожки не названа — верим названию
        assert_eq!(c.studios, ["Северный"]);
        let c = after(vec![audio(Some("rus"), Some("MVO | Новые Голоса"))]);
        assert_eq!(c.studios, ["Новые Голоса"]);
    }

    #[test]
    fn unproven_stays_as_said() {
        // Язык не указан вовсе, либо MKV подставил английский сам
        for lang in [None, Some("eng")] {
            let c = after(vec![audio(lang, None)]);
            assert!(c.langs.contains(&"ru".into()) && c.studios == ["Северный"] && c.voice == Some(DubType::Multi), "{c:?}");
        }
        let c = after(vec![audio(None, None), audio(Some("jpn"), Some("Original"))]);
        assert!(c.langs.contains(&"ru".into()), "{c:?}");
    }

    #[test]
    fn page_words() {
        let c = Contents {
            height: Some(720),
            langs: vec!["Русский".into(), "rus".into(), "???".into()],
            files: vec![dalycinema_plugin::ReleaseFile { path: "S01E01.mkv".into(), size_bytes: 700 << 20 }],
            ..Contents::default()
        };
        let s = said(&c, Hint::Series, dict()).unwrap();
        assert_eq!((s.height, s.parts.len(), s.state), (Some(720), 1, None));
        let mut k = claims();
        k.hear(&s);
        assert_eq!((k.height, k.studios), (Some(720), vec!["Северный".to_string()]));
        assert_eq!(said(&Contents::default(), Hint::Series, dict()), None);
    }
}
