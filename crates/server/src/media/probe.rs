//! Разбор файла через ffprobe.

use std::{path::Path, process::Stdio, time::Duration};

use anyhow::{Context, ensure};
use dalycinema_naming::{DubType, StudioDict, is_telling, track_info};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::process::Command;

#[derive(Debug, Clone, Default)]
pub struct Probe {
    pub container: String,
    pub duration_ms: i64,
    pub start_ms: i64,
    pub bitrate: Option<i64>,
    pub streams: Vec<Stream>,
    pub chapters: Vec<Chapter>,
    /// Файл сделал этот сервер (`upscale.rs`): какой сетью и из какого размера
    pub upscaled: Option<Value>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Chapter {
    pub title: String,
    pub start_ms: i64,
    pub end_ms: i64,
}
#[derive(Debug, Clone, Default)]
pub struct Stream {
    pub idx: i32,
    /// Номер дорожки внутри MP4
    pub track: Option<u32>,
    pub kind: &'static str,
    pub codec: String,
    pub profile: Option<String>,
    pub level: Option<i32>,
    pub lang: Option<String>,
    pub title: Option<String>,
    pub handler: Option<String>,
    pub channels: i32,
    pub sample_rate: Option<i32>,
    pub bitrate: Option<i64>,
    pub start_ms: i64,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub fps: Option<f32>,
    pub pix_fmt: Option<String>,
    /// Цветовое пространство: bt709, bt2020nc
    pub color: Option<String>,
    pub hdr: Option<&'static str>,
    pub default: bool,
    pub forced: bool,
    pub sdh: bool,
    pub commentary: bool,
}

/// Путь для ffmpeg: `file:` не даёт имени вида `http:…` или `concat:…` стать протоколом.
/// Файл раздачи читается из торрент-сервиса.
pub fn input(path: &Path) -> std::ffi::OsString {
    if let Some(url) = crate::torrents::url(path) {
        return url.into();
    }
    let mut s = std::ffi::OsString::from("file:");
    s.push(path);
    s
}

pub fn command(bin: &str) -> Command {
    let mut c = Command::new(bin);
    c.stdin(Stdio::null()).kill_on_drop(true);
    c
}

/// Запуск до конца с общим пределом времени; ошибка содержит хвост stderr.
pub async fn run(mut cmd: Command, limit: Duration) -> anyhow::Result<Vec<u8>> {
    let out = tokio::time::timeout(limit, cmd.stderr(Stdio::piped()).stdout(Stdio::piped()).output())
        .await
        .context("ffmpeg timed out")?
        .context("cannot start ffmpeg")?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let tail: String = err.lines().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join(" | ");
        anyhow::bail!("{}: {tail}", out.status);
    }
    Ok(out.stdout)
}

fn ms(v: &Value) -> Option<i64> {
    v.as_str()?.parse::<f64>().ok().map(|s| (s * 1000.0).round() as i64)
}
fn num(v: &Value) -> Option<i64> {
    v.as_i64().or_else(|| v.as_str()?.parse().ok())
}

pub async fn probe(path: &Path) -> anyhow::Result<Probe> {
    let mut cmd = command("ffprobe");
    cmd.args(["-v", "error", "-of", "json", "-show_format", "-show_streams", "-show_chapters"]).arg(input(path));
    // Начало файла из раздачи может идти долго: сколько ждать, решает тот, кто просит
    let limit = if crate::torrents::is_torrent(path) { 600 } else { 60 };
    let raw = run(cmd, Duration::from_secs(limit)).await?;
    named(path, parse(&serde_json::from_slice(&raw).context("ffprobe answered not JSON")?)?).await
}

/// Заголовок файла раздачи, в который только заглядывают: читается самое начало.
pub async fn glance(path: &Path) -> anyhow::Result<Probe> {
    let mut cmd = command("ffprobe");
    cmd.args(["-v", "error", "-probesize", "3000000", "-analyzeduration", "2000000", "-of", "json", "-show_format", "-show_streams"])
        .arg(input(path));
    let raw = run(cmd, Duration::from_secs(120)).await?;
    named(path, parse(&serde_json::from_slice(&raw).context("ffprobe answered not JSON")?)?).await
}

/// Дописывает подписи дорожек MP4. Без них фильм всё равно играет, поэтому неудача — не ошибка.
async fn named(path: &Path, mut p: Probe) -> anyhow::Result<Probe> {
    let bare = |s: &Stream| s.title.is_none() && matches!(s.kind, "audio" | "subtitle");
    if !p.container.contains("mp4") || !p.streams.iter().any(bare) {
        return Ok(p);
    }
    match tokio::time::timeout(Duration::from_secs(60), super::mp4::names(path)).await {
        Ok(Ok(names)) => {
            for s in p.streams.iter_mut().filter(|s| bare(s)) {
                s.title = s.track.and_then(|t| names.get(&t).filter(|n| is_telling(n)).cloned());
            }
        }
        Ok(Err(e)) => tracing::info!(path = %path.display(), error = format!("{e:#}"), "cannot read the names of tracks"),
        Err(_) => tracing::info!(path = %path.display(), "the names of tracks take too long"),
    }
    for s in p.streams.iter_mut().filter(|s| bare(s)) {
        s.title = s.handler.take().filter(|h| telling(h));
    }
    Ok(p)
}
/// В имени обработчика одни программы пишут подпись дорожки, другие — себя: «SoundHandler», «Core Media Audio».
fn telling(handler: &str) -> bool {
    let i = track_info(Some(handler), None, StudioDict::builtin());
    i.studio.is_some() || i.dub_type != DubType::Unknown || i.forced || i.sdh || i.commentary
}

fn parse(v: &Value) -> anyhow::Result<Probe> {
    let format = &v["format"];
    let streams: Vec<Stream> = v["streams"].as_array().context("no streams")?.iter().filter_map(stream).collect();
    ensure!(!streams.is_empty(), "no media streams");
    let duration_ms =
        ms(&format["duration"]).or_else(|| v["streams"].as_array()?.iter().filter_map(|s| ms(&s["duration"])).max()).unwrap_or(0);
    Ok(Probe {
        container: format["format_name"].as_str().unwrap_or("").to_string(),
        duration_ms,
        start_ms: ms(&format["start_time"]).unwrap_or(0),
        bitrate: num(&format["bit_rate"]),
        streams,
        upscaled: format["tags"][crate::upscale::TAG].as_str().and_then(crate::upscale::from_tag),
        chapters: v["chapters"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|c| {
                Some(Chapter {
                    title: c["tags"]["title"].as_str().unwrap_or("").to_string(),
                    start_ms: ms(&c["start_time"])?,
                    end_ms: ms(&c["end_time"])?,
                })
            })
            .collect(),
    })
}

fn stream(s: &Value) -> Option<Stream> {
    let codec = s["codec_name"].as_str().unwrap_or("unknown").to_string();
    let disp = |k: &str| s["disposition"][k].as_i64() == Some(1);
    let kind = match s["codec_type"].as_str()? {
        // Обложка внутри файла — тоже «видео», но показывать её как видео нельзя
        "video" if disp("attached_pic") => return None,
        "video" => "video",
        "audio" => "audio",
        "subtitle" => "subtitle",
        "attachment" => "attachment",
        _ => return None,
    };
    let tag = |k: &str| {
        let tags = s["tags"].as_object()?;
        tags.iter().find(|(n, _)| n.eq_ignore_ascii_case(k)).and_then(|(_, v)| v.as_str()).map(str::to_string).filter(|v| !v.is_empty())
    };
    let transfer = s["color_transfer"].as_str().unwrap_or("");
    let dovi =
        s["side_data_list"].as_array().into_iter().flatten().find(|d| d["side_data_type"].as_str().is_some_and(|t| t.starts_with("DOVI")));
    let hdr = match transfer {
        // Профиль 5 без HDR10-слоя: обычный декодер покажет зелёно-фиолетовую картинку
        _ if dovi.is_some_and(|d| d["dv_bl_signal_compatibility_id"].as_i64() == Some(0)) => Some("dv"),
        "smpte2084" => Some("hdr10"),
        "arib-std-b67" => Some("hlg"),
        _ => None,
    };
    let fps = |k: &str| {
        let (a, b) = s[k].as_str()?.split_once('/')?;
        let (a, b): (f32, f32) = (a.parse().ok()?, b.parse().ok()?);
        (a > 0.0 && b > 0.0).then_some(a / b)
    };
    // Название вложения (шрифта) — это имя файла
    let title = if kind == "attachment" { tag("filename") } else { tag("title").or_else(|| tag("name").filter(|n| is_telling(n))) };
    // Повёрнутое видео с телефона: ширина и высота меняются местами
    let turned = s["side_data_list"].as_array().into_iter().flatten().filter_map(|d| d["rotation"].as_i64()).any(|r| r.abs() % 180 == 90);
    let (w, h) = (num(&s["width"]).map(|v| v as i32), num(&s["height"]).map(|v| v as i32));
    let (width, height) = if turned { (h, w) } else { (w, h) };
    Some(Stream {
        idx: num(&s["index"])? as i32,
        kind,
        codec,
        profile: s["profile"].as_str().map(str::to_string),
        level: num(&s["level"]).map(|v| v as i32),
        lang: tag("language").filter(|l| l != "und"),
        title,
        handler: tag("handler_name"),
        track: s["id"].as_str().and_then(|i| u32::from_str_radix(i.strip_prefix("0x")?, 16).ok()),
        channels: num(&s["channels"]).unwrap_or(0) as i32,
        sample_rate: num(&s["sample_rate"]).map(|v| v as i32),
        bitrate: num(&s["bit_rate"]).or_else(|| tag("BPS")?.parse().ok()),
        start_ms: ms(&s["start_time"]).unwrap_or(0),
        width,
        height,
        // Склеенный файл средней частоты не знает, и ffprobe называет вместо неё шаг часов — 1000
        fps: fps("avg_frame_rate").filter(|f| *f <= 300.0).or_else(|| fps("r_frame_rate")),
        pix_fmt: s["pix_fmt"].as_str().map(str::to_string),
        color: s["color_space"].as_str().filter(|c| *c != "unknown").map(str::to_string),
        hdr,
        default: disp("default"),
        forced: disp("forced"),
        sdh: disp("hearing_impaired"),
        commentary: disp("comment"),
    })
}

/// Время ключевых кадров первой видеодорожки в мс от начала файла.
pub async fn keyframes(path: &Path, start_ms: i64) -> anyhow::Result<Vec<i32>> {
    let mut cmd = command("ffprobe");
    cmd.args(["-v", "error", "-select_streams", "V:0", "-show_entries", "packet=pts_time,flags", "-of", "csv=p=0"]).arg(input(path));
    let raw = run(cmd, Duration::from_secs(1800)).await?;
    let mut out: Vec<i32> = String::from_utf8_lossy(&raw)
        .lines()
        .filter_map(|l| {
            let (t, flags) = l.split_once(',')?;
            flags.starts_with('K').then(|| t.parse::<f64>().ok()).flatten()
        })
        .map(|t| ((t * 1000.0).round() as i64 - start_ms).max(0) as i32)
        .collect();
    out.sort_unstable();
    out.dedup();
    ensure!(!out.is_empty(), "no keyframes");
    Ok(out)
}

pub fn is_text_sub(codec: &str) -> bool {
    matches!(codec, "ass" | "ssa" | "subrip" | "srt" | "webvtt" | "mov_text" | "text")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn cover_art_is_not_video_and_dovi5_is_marked() {
        let v = json!({"format": {"format_name": "matroska,webm", "duration": "10.5", "start_time": "0.021"}, "streams": [
            {"index": 0, "codec_type": "video", "codec_name": "hevc", "width": 3840, "height": 2160, "avg_frame_rate": "24000/1001", "color_transfer": "smpte2084",
             "side_data_list": [{"side_data_type": "DOVI configuration record", "dv_bl_signal_compatibility_id": 0}]},
            {"index": 1, "codec_type": "video", "codec_name": "mjpeg", "disposition": {"attached_pic": 1}},
            {"index": 2, "codec_type": "audio", "codec_name": "eac3", "channels": 6, "tags": {"LANGUAGE": "rus", "title": "Jaskier"}},
            {"index": 3, "codec_type": "data", "codec_name": "bin_data"}]});
        let p = parse(&v).unwrap();
        assert_eq!((p.duration_ms, p.start_ms, p.streams.len()), (10500, 21, 2));
        assert_eq!(p.streams[0].hdr, Some("dv"));
        assert_eq!(p.streams[1].lang.as_deref(), Some("rus"));
    }
    #[test]
    fn handlers_rarely_say_anything() {
        for h in [
            "SoundHandler",
            "Core Media Audio",
            "GPAC ISO Audio Handler",
            "Mainconcept MP4 Sound Media Handler",
            "Stereo",
            "SubtitleHandler",
        ] {
            assert!(!telling(h), "{h}");
        }
        for h in ["MVO (LostFilm)", "Дублированный", "Forced"] {
            assert!(telling(h), "{h}");
        }
    }
    #[test]
    fn clock_step_is_not_a_frame_rate() {
        let fps = |avg: &str, r: &str| {
            let v = json!({"format": {"format_name": "matroska,webm", "duration": "10"}, "streams": [
                {"index": 0, "codec_type": "video", "codec_name": "hevc", "avg_frame_rate": avg, "r_frame_rate": r}]});
            parse(&v).unwrap().streams[0].fps
        };
        assert_eq!(
            (fps("1000/1", "24/1"), fps("0/0", "25/1"), fps("60/1", "120/1"), fps("1000/1", "1000/1")),
            (Some(24.0), Some(25.0), Some(60.0), Some(1000.0))
        );
    }
}
