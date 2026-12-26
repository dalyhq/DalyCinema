//! Настройки: что хранится, что можно поставить и какой CSS безопасен.
//!
//! Сервер — просмотр, оформление, миниатюры. Человек — главная, каталог, вид субтитров и плеер.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::{AppResult, field};

fn within<T: PartialOrd + std::fmt::Display + Copy>(name: &str, v: T, from: T, to: T) -> AppResult<()> {
    if v >= from && v <= to { Ok(()) } else { Err(field(name, format!("допустимо от {from} до {to}"))) }
}
fn one_of(name: &str, v: &str, all: &[&str]) -> AppResult<()> {
    if all.contains(&v) { Ok(()) } else { Err(field(name, format!("допустимо: {}", all.join(", ")))) }
}
fn color(name: &str, v: &str) -> AppResult<()> {
    let hex = v.strip_prefix('#').is_some_and(|h| h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit()));
    if hex { Ok(()) } else { Err(field(name, "цвет — #rrggbb")) }
}

// ─── Сервер ───

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Playback {
    /// Меньше этой доли, % — ещё не «Продолжить», больше `resume_max_pct` — уже просмотрено
    pub resume_min_pct: i64,
    pub resume_max_pct: i64,
    /// У видео короче этого место не запоминается
    pub resume_min_ms: i64,
    /// Бит/с; None — без предела
    pub max_bitrate: Option<i64>,
    /// Перекодировать не дальше, чем скоро понадобится
    pub throttle: bool,
    /// Скорость и качество программного кодировщика; у аппаратных — ближайшее, что они умеют
    pub preset: String,
    pub crf: i64,
    /// 0 — сколько решит ffmpeg
    pub threads: i64,
    pub tone_mapping: String,
    pub tone_mapping_algorithm: String,
    pub hevc_output: bool,
    /// Во сколько раз громче, когда 5.1 сводится в стерео
    pub stereo_boost: f64,
}
impl Default for Playback {
    fn default() -> Self {
        Self {
            resume_min_pct: 0,
            resume_max_pct: 93,
            resume_min_ms: 0,
            max_bitrate: None,
            throttle: true,
            preset: "veryfast".into(),
            crf: 21,
            threads: 0,
            tone_mapping: "auto".into(),
            tone_mapping_algorithm: "hable".into(),
            hevc_output: false,
            stereo_boost: 1.0,
        }
    }
}
pub const PRESETS: [&str; 8] = ["ultrafast", "superfast", "veryfast", "faster", "fast", "medium", "slow", "slower"];
pub const TONES: [&str; 6] = ["hable", "mobius", "reinhard", "gamma", "linear", "clip"];
impl Playback {
    pub fn validate(&self) -> AppResult<()> {
        within("playback.resumeMinPct", self.resume_min_pct, 0, 50)?;
        within("playback.resumeMaxPct", self.resume_max_pct, 51, 100)?;
        within("playback.resumeMinMs", self.resume_min_ms, 0, 3_600_000)?;
        if let Some(b) = self.max_bitrate {
            within("playback.maxBitrate", b, 500_000, 500_000_000)?;
        }
        one_of("playback.preset", &self.preset, &PRESETS)?;
        within("playback.crf", self.crf, 14, 35)?;
        within("playback.threads", self.threads, 0, 64)?;
        one_of("playback.toneMapping", &self.tone_mapping, &["auto", "off"])?;
        one_of("playback.toneMappingAlgorithm", &self.tone_mapping_algorithm, &TONES)?;
        within("playback.stereoBoost", self.stereo_boost, 1.0, 3.0)
    }
    /// Досмотрено ли до конца.
    pub fn done(&self, position: i64, duration: i64) -> bool {
        duration > 0 && position * 100 >= duration * self.resume_max_pct
    }
    /// Рано ли запоминать место.
    pub fn too_early(&self, position: i64, duration: i64) -> bool {
        duration < self.resume_min_ms || position * 100 < duration * self.resume_min_pct
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Branding {
    /// Приветствие на странице входа
    pub login_text: Option<String>,
    pub css: Option<String>,
    pub accent_logo: bool,
}
impl Branding {
    pub fn clean(&mut self) -> AppResult<()> {
        self.login_text = self.login_text.take().map(|t| t.trim().to_string()).filter(|t| !t.is_empty());
        if self.login_text.as_ref().is_some_and(|t| t.chars().count() > 2000) {
            return Err(field("branding.loginText", "не длиннее 2000 знаков"));
        }
        if self.css.as_ref().is_some_and(|c| c.len() > 100_000) {
            return Err(field("branding.css", "не больше 100 КБ"));
        }
        self.css = self.css.take().map(|c| safe_css(&c)).filter(|c| !c.trim().is_empty());
        Ok(())
    }
}

/// Стили без единого способа сходить наружу: ни адресов, ни подключений, ни старых лазеек браузеров.
///
/// Обратная косая черта убирается совсем: через неё `url` пишется как `\75 rl`. Знак «меньше» — тоже: он закрыл бы `<style>`.
/// Опасное слово заменяется, а не вырезается: вырезание склеило бы соседние куски в новое такое же.
pub fn safe_css(css: &str) -> String {
    let mut plain = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(i) = rest.find("/*") {
        plain.push_str(&rest[..i]);
        plain.push(' ');
        rest = rest[i + 2..].find("*/").map_or("", |e| &rest[i + 2 + e + 2..]);
    }
    plain.push_str(rest);
    plain.retain(|c| c != '\\' && c != '<' && (!c.is_control() || c == '\n' || c == '\t'));
    // Длина у нижнего регистра латиницы та же, поэтому места совпадают
    let low = plain.to_ascii_lowercase();
    let mut out = String::with_capacity(plain.len());
    let mut i = 0;
    'next: while i < plain.len() {
        for word in [
            "url(",
            "src(",
            "image(",
            "image-set(",
            "expression(",
            "element(",
            "paint(",
            "cross-fade(",
            "@import",
            "@namespace",
            "@charset",
            "-moz-binding",
            "behavior",
        ] {
            if low[i..].starts_with(word) {
                out.push_str(match word.as_bytes() {
                    [.., b'('] => "none(",
                    [b'@', ..] => "@none",
                    _ => "none",
                });
                i += word.len();
                continue 'next;
            }
        }
        let c = plain[i..].chars().next().unwrap_or(' ');
        out.push(c);
        i += c.len_utf8();
    }
    out
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Trickplay {
    pub interval_ms: i64,
    pub width: i32,
}
impl Default for Trickplay {
    fn default() -> Self {
        Self { interval_ms: 10_000, width: 320 }
    }
}
impl Trickplay {
    pub fn validate(&self) -> AppResult<()> {
        within("trickplay.intervalMs", self.interval_ms, 1000, 60_000)?;
        within("trickplay.width", self.width, 160, 640)
    }
}

// ─── Человек ───

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Section {
    pub id: String,
    #[serde(default)]
    pub hidden: bool,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Home {
    pub sections: Vec<Section>,
    pub hide_watched: bool,
    pub rows: Vec<Uuid>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CatalogView {
    pub view: String,
    pub size: String,
}
impl Default for CatalogView {
    fn default() -> Self {
        Self { view: "poster".into(), size: "m".into() }
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SubtitleStyle {
    /// Проценты от обычного
    pub size: i32,
    pub font: String,
    pub color: String,
    pub background: String,
    /// Непрозрачность подложки
    pub opacity: f64,
    pub outline: String,
    /// Процентов от низа кадра
    pub position: i32,
}
impl Default for SubtitleStyle {
    fn default() -> Self {
        Self {
            size: 100,
            font: "default".into(),
            color: "#ffffff".into(),
            background: "#000000".into(),
            opacity: 0.0,
            outline: "outline".into(),
            position: 6,
        }
    }
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Bitrates {
    pub home: Option<i64>,
    pub away: Option<i64>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Player {
    pub skip_back_ms: i64,
    pub skip_forward_ms: i64,
    /// Через сколько серий подряд спросить «Ещё смотрите?»
    pub still_watching: Option<i32>,
    pub remember_speed: bool,
    /// Последняя выбранная скорость: с ней начинают, если просили помнить
    pub speed: f64,
    pub show_remaining: bool,
    pub auto_fullscreen: bool,
    pub max_bitrate: Bitrates,
}
impl Default for Player {
    fn default() -> Self {
        Self {
            skip_back_ms: 10_000,
            skip_forward_ms: 10_000,
            still_watching: None,
            remember_speed: false,
            speed: 1.0,
            show_remaining: false,
            auto_fullscreen: false,
            max_bitrate: Bitrates::default(),
        }
    }
}

/// Улучшение аниме на устройстве. Выбор один на человека, а что потянет, каждое устройство решает само
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Upscale {
    pub mode: String,
    /// Сеть, которая заодно убирает шум и размытие
    pub clean: bool,
}
impl Default for Upscale {
    fn default() -> Self {
        Self { mode: "off".into(), clean: false }
    }
}
impl Upscale {
    pub fn validate(&self) -> AppResult<()> {
        one_of("upscale.mode", &self.mode, &["off", "auto", "light", "fine", "max"])
    }
}
/// Совместный просмотр
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Together {
    pub stickers: bool,
    pub sticker_sound: bool,
    /// Последние слова чата поверх видео
    pub chat_over: bool,
}
impl Default for Together {
    fn default() -> Self {
        Self { stickers: true, sticker_sound: true, chat_over: true }
    }
}

impl Home {
    pub fn validate(&self) -> AppResult<()> {
        if self.sections.len() > 200 || self.sections.iter().any(|s| s.id.is_empty() || s.id.len() > 200) {
            return Err(field("home.sections", "слишком длинный список"));
        }
        if self.rows.len() > 100 {
            return Err(field("home.rows", "слишком длинный список"));
        }
        Ok(())
    }
}
impl CatalogView {
    pub fn validate(&self) -> AppResult<()> {
        one_of("catalog.view", &self.view, &["poster", "thumb", "list"])?;
        one_of("catalog.size", &self.size, &["s", "m", "l"])
    }
}
impl SubtitleStyle {
    pub fn validate(&self) -> AppResult<()> {
        within("subtitleStyle.size", self.size, 50, 250)?;
        one_of("subtitleStyle.font", &self.font, &["default", "serif", "mono", "casual"])?;
        color("subtitleStyle.color", &self.color)?;
        color("subtitleStyle.background", &self.background)?;
        within("subtitleStyle.opacity", self.opacity, 0.0, 1.0)?;
        one_of("subtitleStyle.outline", &self.outline, &["none", "outline", "shadow"])?;
        within("subtitleStyle.position", self.position, 0, 40)
    }
}
impl Player {
    pub fn validate(&self) -> AppResult<()> {
        within("player.skipBackMs", self.skip_back_ms, 1000, 300_000)?;
        within("player.skipForwardMs", self.skip_forward_ms, 1000, 300_000)?;
        if let Some(n) = self.still_watching {
            within("player.stillWatching", n, 1, 50)?;
        }
        within("player.speed", self.speed, 0.25, 4.0)?;
        for (name, b) in [("player.maxBitrate.home", self.max_bitrate.home), ("player.maxBitrate.away", self.max_bitrate.away)] {
            if let Some(b) = b {
                within(name, b, 500_000, 500_000_000)?;
            }
        }
        Ok(())
    }
}
pub fn dates(v: &str) -> AppResult<()> {
    one_of("dates", v, &["auto", "dmy", "mdy", "ymd"])
}

/// Настройки из JSON. Что не разобралось — ошибка с именем поля.
pub fn parse<T: serde::de::DeserializeOwned>(v: serde_json::Value) -> AppResult<T> {
    serde_path_to_error::deserialize(v).map_err(|e| field(e.path().to_string(), format!("неверное значение: {}", e.inner())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn css_cannot_call_home() {
        let bad = [
            "a{background:url(http://evil.test/x)}",
            "a{background:URL ( 'x' );background:uRl(x)}",
            "a{background:u/**/rl(http://evil.test)}",
            r"a{background:\75rl(http://evil.test);background:\000075 rl(x)}",
            "ururl(l(http://evil.test)",
            "@import 'http://evil.test/x.css';",
            "@im@importport 'x';",
            "a{background:-webkit-image-set('http://evil.test/x' 1x)}",
            "a{behavior:none;-moz-binding:none}</style><script>alert(1)</script>",
            "/* не закрыт a{background:url(x)}",
        ];
        for css in bad {
            let c = safe_css(css).to_lowercase();
            for w in ["url(", "@import", "image-set(", "behavior", "binding", "<", "\\", "/*"] {
                assert!(!c.contains(w), "{css} → {c}");
            }
        }
        let good = ":root{--accent:#e5484d}\n.btn:hover{border-radius:calc(4px + 1vw);content:'Ёлка'}";
        assert_eq!(safe_css(good), good);
    }

    #[test]
    fn wrong_field_is_named() {
        let named = |r: AppResult<()>| match r {
            Err(crate::error::AppError::Field { field, .. }) => field,
            _ => String::new(),
        };
        assert_eq!(named(Playback { crf: 60, ..Playback::default() }.validate()), "playback.crf");
        assert_eq!(
            named(Playback { preset: "veryfast -vf movie=/etc/passwd".into(), ..Playback::default() }.validate()),
            "playback.preset"
        );
        assert_eq!(named(SubtitleStyle { color: "red".into(), ..SubtitleStyle::default() }.validate()), "subtitleStyle.color");
        assert_eq!(
            named(parse::<crate::auth::Settings>(serde_json::json!({"player": {"skipBackMs": "x"}})).map(|_| ())),
            "player.skipBackMs"
        );
        assert!(Playback::default().validate().is_ok() && Trickplay::default().validate().is_ok());
        assert!(
            SubtitleStyle::default().validate().is_ok()
                && Player::default().validate().is_ok()
                && CatalogView::default().validate().is_ok()
        );
    }

    #[test]
    fn thresholds() {
        let p = Playback { resume_min_pct: 5, resume_max_pct: 90, resume_min_ms: 300_000, ..Playback::default() };
        let hour = 3_600_000;
        assert!(p.too_early(hour / 100, hour) && !p.too_early(hour / 10, hour) && !p.done(hour / 10, hour) && p.done(hour * 9 / 10, hour));
        assert!(p.too_early(100_000, 200_000), "короткое место не запоминает");
        assert!(!p.done(0, 0));
    }
}
