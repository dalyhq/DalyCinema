//! Как отдать файл этому клиенту. Правило одно: самое дешёвое из того, что клиент умеет.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Caps {
    pub platform: String,
    pub video: Vec<String>,
    pub audio: Vec<String>,
    pub containers: Vec<String>,
    pub hdr: bool,
    pub max_height: Option<i32>,
    pub max_channels: Option<i32>,
    pub ass: bool,
}

#[derive(Clone, Debug, Default)]
pub struct VideoIn {
    pub codec: String,
    pub profile: String,
    pub pix_fmt: String,
    /// Ступень качества, а не высота кадра
    pub height: i32,
    pub hdr: Option<String>,
    pub container: String,
    /// Дорожек звука в самом файле.
    pub audio_tracks: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum How {
    Direct,
    Copy,
    Transcode,
}

#[derive(Clone, Debug, Serialize)]
pub struct Decision {
    pub video: How,
    pub audio: How,
    pub reason: Option<String>,
}

fn has(list: &[String], v: &str) -> bool {
    list.iter().any(|x| x == v)
}

/// Почему видео нельзя отдать как есть; None — можно.
pub fn video_blocker(v: &VideoIn, caps: &Caps, target: Option<i32>, burn: bool) -> Option<String> {
    let name = v.codec.to_uppercase();
    if burn {
        return Some("графические субтитры впечатываются в кадр".into());
    }
    if let Some(t) = target.filter(|t| *t < v.height) {
        return Some(format!("выбрано качество {t}p"));
    }
    if !has(&caps.video, &v.codec) {
        return Some(format!("устройство не умеет {name}"));
    }
    // Hi10P: браузеры и Apple заявляют H.264, но 10 бит не декодируют
    if v.codec == "h264" && (v.pix_fmt.contains("10") || v.pix_fmt.contains("422") || v.pix_fmt.contains("444")) {
        return Some("устройство не умеет 10-битный H.264".into());
    }
    if v.hdr.is_some() && !caps.hdr {
        return Some("экран без HDR".into());
    }
    // Такой Dolby Vision без пересчёта цветов показывают только устройства Apple
    if v.hdr.as_deref() == Some("dv") && !matches!(caps.platform.as_str(), "ios" | "ipados" | "macos" | "tvos" | "visionos") {
        let who = match caps.platform.as_str() {
            "web" => "браузер не умеет Dolby Vision",
            "windows" => "Windows не умеет Dolby Vision",
            _ => "устройство не умеет Dolby Vision",
        };
        return Some(who.into());
    }
    if caps.max_height.is_some_and(|m| m < v.height) {
        return Some(format!("устройство не умеет {}p", v.height));
    }
    None
}

pub fn audio_copy(codec: &str, channels: i32, external: bool, caps: &Caps) -> bool {
    // Внешнюю озвучку перекодируем всегда: ей нужен точный сдвиг и тишина по краям
    !external && has(&caps.audio, codec) && matches!(codec, "aac" | "ac3" | "eac3") && channels <= caps.max_channels.unwrap_or(2).max(2)
}

pub fn direct_ok(v: &VideoIn, ext: &str, caps: &Caps) -> bool {
    let container = if v.container.contains("mp4") {
        "mp4"
    } else if ext == "webm" {
        "webm"
    } else {
        return false;
    };
    // В файле Dolby Vision обычно подписан как простой HEVC, и плеер не пересчитал бы цвета: подпись меняем на лету
    if v.hdr.as_deref() == Some("dv") {
        return false;
    }
    // Браузер и AVPlayer не дают надёжно переключать озвучку внутри обычного файла
    has(&caps.containers, container) && v.audio_tracks <= 1
}

/// Высота обычного кадра той же чёткости: 1920×804 без чёрных полос — это 1080, снятое стоя 1080×1920 — тоже.
pub fn frame(width: i32, height: i32) -> i32 {
    let (long, short) = (width.max(height), width.min(height));
    if short == 0 { height } else { short.max(long * 9 / 16) }
}
/// Ступень качества, как её называют люди: 1077 — это 1080.
pub fn step(frame: i32) -> i32 {
    match frame {
        1601.. => 2160,
        1201..=1600 => 1440,
        801..=1200 => 1080,
        621..=800 => 720,
        501..=620 => 576,
        421..=500 => 480,
        h => h,
    }
}

/// Высота для варианта качества; None — как в оригинале.
pub fn quality_height(q: &str) -> Option<i32> {
    match q {
        "1080" => Some(1080),
        "720" => Some(720),
        "480" => Some(480),
        _ => None,
    }
}
pub fn qualities(height: i32) -> Vec<&'static str> {
    let mut q = vec!["original"];
    for (name, h) in [("1080", 1080), ("720", 720), ("480", 480)] {
        if h < height {
            q.push(name);
        }
    }
    q
}
pub fn kbps(height: i32) -> u32 {
    match height {
        ..=480 => 1500,
        481..=720 => 3500,
        721..=1080 => 7000,
        1081..=1440 => 12000,
        _ => 20000,
    }
}

/// Высота и битрейт перекодированного видео: выше предела картинка меньше, но не каша из квадратов.
pub fn fit(height: i32, limit: Option<i64>) -> (i32, u32) {
    let Some(limit) = limit.map(|l| u32::try_from(l / 1000).unwrap_or(u32::MAX).max(300)) else { return (height, kbps(height)) };
    // На две трети обычного битрейта кадр ещё держится
    let fits = |h: i32| u64::from(kbps(h)) * 2 <= u64::from(limit) * 3;
    let h = std::iter::once(height).chain([1440, 1080, 720, 480]).filter(|h| *h <= height).find(|h| fits(*h)).unwrap_or(height.min(480));
    (h, kbps(h).min(limit))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(ToString::to_string).collect()
    }
    fn chrome() -> Caps {
        Caps {
            platform: "web".into(),
            video: s(&["h264", "vp9", "av1"]),
            audio: s(&["aac", "opus", "flac"]),
            containers: s(&["mp4", "webm"]),
            ..Caps::default()
        }
    }
    fn file(codec: &str, pix: &str) -> VideoIn {
        VideoIn {
            codec: codec.into(),
            pix_fmt: pix.into(),
            height: 1080,
            container: "matroska,webm".into(),
            audio_tracks: 1,
            ..VideoIn::default()
        }
    }

    #[test]
    fn wide_picture_keeps_its_step() {
        let named = |w, h| step(frame(w, h));
        assert_eq!(
            [(1920, 804), (1916, 796), (1440, 1080), (1080, 1920), (3840, 1600), (1280, 536), (640, 360), (720, 576), (0, 0)]
                .map(|(w, h)| named(w, h)),
            [1080, 1080, 1080, 1080, 2160, 720, 360, 576, 0]
        );
        assert_eq!(qualities(named(1920, 804)), ["original", "720", "480"]);
    }
    #[test]
    fn dolby_vision_goes_only_where_colours_are_right() {
        let caps = |platform: &str| Caps { platform: platform.into(), video: s(&["hevc"]), hdr: true, ..chrome() };
        let film = VideoIn { hdr: Some("dv".into()), container: "mov,mp4".into(), ..file("hevc", "yuv420p10le") };
        assert!(video_blocker(&film, &caps("macos"), None, false).is_none());
        assert!(!direct_ok(&film, "mp4", &caps("macos")));
        for p in ["web", "android", "windows"] {
            assert!(video_blocker(&film, &caps(p), None, false).is_some_and(|w| w.contains("Dolby Vision")));
        }
    }
    #[test]
    fn unsupported_audio_does_not_touch_video() {
        assert!(video_blocker(&file("h264", "yuv420p"), &chrome(), None, false).is_none());
        assert!(!audio_copy("dts", 6, false, &chrome()));
        assert!(audio_copy("aac", 2, false, &chrome()));
        assert!(!audio_copy("aac", 6, false, &chrome()), "шесть каналов при двух колонках");
        assert!(!audio_copy("aac", 2, true, &chrome()), "внешняя озвучка со сдвигом");
    }

    #[test]
    fn video_is_transcoded_only_for_a_reason() {
        let c = chrome();
        assert!(video_blocker(&file("hevc", "yuv420p"), &c, None, false).is_some());
        assert!(video_blocker(&file("h264", "yuv420p10le"), &c, None, false).is_some());
        assert!(video_blocker(&file("h264", "yuv420p"), &c, Some(720), false).is_some());
        assert!(video_blocker(&file("h264", "yuv420p"), &c, Some(1080), false).is_none(), "то же качество — копия");
        assert!(video_blocker(&file("h264", "yuv420p"), &c, None, true).is_some());
        let hdr = VideoIn { hdr: Some("hdr10".into()), ..file("av1", "yuv420p10le") };
        assert!(video_blocker(&hdr, &c, None, false).is_some());
        assert!(video_blocker(&hdr, &Caps { hdr: true, ..c }, None, false).is_none());
    }

    #[test]
    fn direct_only_for_simple_mp4() {
        let mp4 = VideoIn { container: "mov,mp4,m4a,3gp,3g2,mj2".into(), ..file("h264", "yuv420p") };
        assert!(direct_ok(&mp4, "mp4", &chrome()));
        assert!(!direct_ok(&VideoIn { audio_tracks: 3, ..mp4 }, "mp4", &chrome()));
        assert!(!direct_ok(&file("h264", "yuv420p"), "mkv", &chrome()));
    }

    #[test]
    fn limit_shrinks_the_picture() {
        assert_eq!(fit(1080, None), (1080, 7000));
        assert_eq!(fit(1080, Some(20_000_000)), (1080, 7000));
        assert_eq!(fit(1080, Some(5_000_000)), (1080, 5000));
        assert_eq!(fit(1080, Some(2_500_000)), (720, 2500));
        assert_eq!(fit(800, Some(2_500_000)), (720, 2500));
        assert_eq!(fit(1080, Some(500_000)), (480, 500));
        assert_eq!(fit(360, Some(500_000)), (360, 500));
    }
}
