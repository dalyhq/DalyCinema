//! Мемы поверх фильма: приём картинок, звуков и видео от людей.

use std::{io::Cursor, time::Duration};

use anyhow::ensure;
use image::{AnimationDecoder, ImageFormat, ImageReader, codecs::jpeg::JpegEncoder, codecs::webp::WebPDecoder, imageops::FilterType};
use uuid::Uuid;

use crate::{AppState, media::probe};

pub const MAX_IMAGE: usize = 4 << 20;
/// Целая песня: нужное место из неё выбирает человек
pub const MAX_SOUND: usize = 20 << 20;
/// Ролик с телефона: нужное место из него тоже выбирает человек
pub const MAX_CLIP: usize = 50 << 20;
/// Больше на экране не разглядеть
const SIDE: u32 = 640;
/// Длиннее мем перестаёт быть смешным и мешает фильму
const SOUND_SECS: &str = "6";
const CLIP_SECS: &str = "10";
/// Встроенные: картинки лежат у сайта, `/stickers/{имя}.png`
pub const BUILT_IN: [&str; 12] =
    ["glasses", "moustache", "nose", "crown", "tears", "lasers", "wig", "horns", "party", "hearts", "steam", "boom"];
/// Эмодзи крупно: их рисует сам клиент
pub const EMOJI: [&str; 12] = ["💀", "🤡", "🗿", "🍅", "💩", "🍿", "😱", "🤯", "👀", "💅", "🐸", "🥶"];
/// Значки звуков: смайлик и цвет под ним. Список общий с сайтом и приложениями
#[rustfmt::skip]
pub const ICONS: [&str; 40] = [
    "🔊", "🎵", "😂", "🤣", "😭", "😱", "💀", "🤡", "🗿", "😡", "🤯", "🥶", "😏", "😎", "🤨", "🤔", "😴", "🤮", "🙈", "👀",
    "👏", "👍", "👎", "💪", "🙏", "💩", "🔥", "💥", "💣", "🚨", "📢", "🥁", "🎺", "🎸", "🎉", "❤️", "💔", "🐸", "🐱", "🐶",
];
pub const COLORS: [&str; 8] = ["red", "orange", "yellow", "green", "teal", "blue", "purple", "pink"];

pub struct Picture {
    pub data: Vec<u8>,
    pub mime: &'static str,
    pub width: u32,
    pub height: u32,
}

/// Живые картинки остаются как есть, остальные ужимаются и теряют всё лишнее: место съёмки, имя телефона.
pub fn picture(raw: &[u8]) -> anyhow::Result<Picture> {
    picture_to(raw, SIDE)
}

/// То же с другим размером длинной стороны.
pub fn picture_to(raw: &[u8], side: u32) -> anyhow::Result<Picture> {
    if raw.starts_with(b"GIF87a") || raw.starts_with(b"GIF89a") {
        ensure!(raw.len() > 13, "broken gif");
        let length = |at: usize| u32::from(u16::from_le_bytes([raw[at], raw[at + 1]]));
        let (width, height) = (length(6), length(8));
        ensure!((1..=2000).contains(&width) && (1..=2000).contains(&height), "gif is too large");
        return Ok(Picture { data: raw.to_vec(), mime: "image/gif", width, height });
    }
    let mut reader = ImageReader::new(Cursor::new(raw)).with_guessed_format()?;
    let format = reader.format();
    ensure!(matches!(format, Some(ImageFormat::Jpeg | ImageFormat::Png | ImageFormat::WebP)), "unsupported image");
    // Маленький файл умеет развернуться в гигабайты
    let mut limits = image::Limits::default();
    (limits.max_image_width, limits.max_image_height, limits.max_alloc) = (Some(8000), Some(8000), Some(256 << 20));
    reader.limits(limits);
    if format == Some(ImageFormat::WebP) {
        let webp = WebPDecoder::new(Cursor::new(raw))?;
        if webp.has_animation() {
            let (width, height) = image::ImageDecoder::dimensions(&webp);
            ensure!(width <= 2000 && height <= 2000, "webp is too large");
            // Первый кадр обязан читаться
            ensure!(webp.into_frames().next().is_some_and(|f| f.is_ok()), "broken webp");
            return Ok(Picture { data: raw.to_vec(), mime: "image/webp", width, height });
        }
    }
    let mut decoder = reader.into_decoder()?;
    // Снимок с телефона лежит на боку, пока не повернуть по метке
    let turn = image::ImageDecoder::orientation(&mut decoder)?;
    let mut img = image::DynamicImage::from_decoder(decoder)?;
    img.apply_orientation(turn);
    if img.width().max(img.height()) > side {
        img = img.resize(side, side, FilterType::Lanczos3);
    }
    let (width, height) = (img.width(), img.height());
    let mut data = Vec::new();
    if img.color().has_alpha() && img.to_rgba8().pixels().any(|p| p[3] < 255) {
        img.to_rgba8().write_to(&mut Cursor::new(&mut data), ImageFormat::Png)?;
        return Ok(Picture { data, mime: "image/png", width, height });
    }
    JpegEncoder::new_with_quality(&mut data, 88).encode_image(&img.to_rgb8())?;
    Ok(Picture { data, mime: "image/jpeg", width, height })
}

/// Формат по первым байтам: ffmpeg не гадает сам, иначе присланный «звук» оказался бы списком чужих файлов.
fn sound_format(raw: &[u8]) -> Option<&'static str> {
    match raw {
        [b'I', b'D', b'3', ..] => Some("mp3"),
        [0xff, b, ..] if b & 0xe0 == 0xe0 && b & 0x06 != 0 => Some("mp3"),
        [b'O', b'g', b'g', b'S', ..] => Some("ogg"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'A', b'V', b'E', ..] => Some("wav"),
        [_, _, _, _, b'f', b't', b'y', b'p', ..] => Some("mp4"),
        [0x1a, 0x45, 0xdf, 0xa3, ..] => Some("matroska"),
        _ => None,
    }
}

/// Видео, а не картинка и не песня: тем же ftyp начинаются снимки HEIC и музыка M4A.
pub fn is_video(raw: &[u8]) -> bool {
    match sound_format(raw) {
        Some("mp4") => !matches!(raw.get(8..12), Some(b"heic" | b"heix" | b"mif1" | b"msf1" | b"avif" | b"avis" | b"M4A " | b"M4B ")),
        Some("matroska") => true,
        _ => false,
    }
}

const LOUD: &str = "loudnorm=I=-20:TP=-2,aresample=48000";

/// Любой звук — в короткий AAC одной громкости: чужой мем не должен оглушать.
/// `from` — с какой миллисекунды брать.
pub async fn sound(st: &AppState, raw: &[u8], from_ms: u32) -> anyhow::Result<Vec<u8>> {
    let args = ["-t", SOUND_SECS, "-map", "0:a:0", "-af", LOUD, "-ac", "2", "-c:a", "aac", "-b:a", "96k", "-f", "mp4"];
    Ok(cut(st, raw, from_ms, &args, None, 20).await?.0)
}

/// Видео — в небольшой mp4, который играет везде, и кадр из него: его видно в лотке и в прежних приложениях.
pub async fn clip(st: &AppState, raw: &[u8], from_ms: u32) -> anyhow::Result<(Picture, Vec<u8>)> {
    let size = "scale='min(720,iw)':'min(720,ih)':force_original_aspect_ratio=decrease:force_divisible_by=2,setsar=1,format=yuv420p";
    #[rustfmt::skip]
    let args = [
        "-t", CLIP_SECS, "-map", "0:v:0", "-map", "0:a:0?", "-sn", "-dn", "-vf", size, "-fpsmax", "30", "-af", LOUD, "-c:v", "libx264", "-preset", "veryfast",
        "-crf", "25", "-maxrate", "2500k", "-bufsize", "5000k", "-profile:v", "high", "-ac", "2", "-c:a", "aac", "-b:a", "96k", "-f", "mp4",
    ];
    let (film, still) = cut(st, raw, from_ms, &args, Some(size), 90).await?;
    let still = tokio::task::spawn_blocking(move || picture(&still)).await??;
    Ok((still, film))
}

/// Кусок присланного и, если просят, первый кадр из него.
async fn cut(st: &AppState, raw: &[u8], from_ms: u32, args: &[&str], still: Option<&str>, secs: u64) -> anyhow::Result<(Vec<u8>, Vec<u8>)> {
    let format = sound_format(raw).ok_or_else(|| anyhow::anyhow!("not a sound"))?;
    let dir = st.config.data_dir.join("tmp");
    tokio::fs::create_dir_all(&dir).await?;
    let id = Uuid::new_v4();
    let (from, to, face) = (dir.join(format!("{id}.in")), dir.join(format!("{id}.m4a")), dir.join(format!("{id}.jpg")));
    let made = async {
        tokio::fs::write(&from, raw).await?;
        let mut cmd = probe::command("ffmpeg");
        // Место за концом звука дало бы пустой файл без единой ошибки
        cmd.args(["-v", "error", "-abort_on", "empty_output", "-protocol_whitelist", "file", "-f", format]);
        cmd.args(["-ss", &format!("{from_ms}ms"), "-i"]).arg(probe::input(&from));
        cmd.args(args).args(["-map_metadata", "-1", "-movflags", "+faststart", "-y"]).arg(probe::input(&to));
        if let Some(size) = still {
            cmd.args(["-map", "0:v:0", "-vf", size, "-frames:v", "1", "-q:v", "3", "-update", "1", "-f", "image2", "-y"])
                .arg(probe::input(&face));
        }
        probe::run(cmd, Duration::from_secs(secs)).await?;
        let face = if still.is_some() { tokio::fs::read(&face).await? } else { Vec::new() };
        anyhow::Ok((tokio::fs::read(&to).await?, face))
    }
    .await;
    for f in [&from, &to, &face] {
        let _ = tokio::fs::remove_file(f).await;
    }
    made
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{DynamicImage, Rgba, RgbaImage};

    fn png(img: DynamicImage) -> Vec<u8> {
        let mut out = Vec::new();
        img.write_to(&mut Cursor::new(&mut out), ImageFormat::Png).unwrap();
        out
    }
    #[test]
    fn keeps_transparency_and_shrinks() {
        let clear = png(DynamicImage::ImageRgba8(RgbaImage::from_pixel(1200, 600, Rgba([255, 0, 0, 90]))));
        let p = picture(&clear).unwrap();
        assert_eq!((p.mime, p.width, p.height), ("image/png", 640, 320));
        let solid = png(DynamicImage::new_rgb8(100, 50));
        let p = picture(&solid).unwrap();
        assert_eq!((p.mime, p.width, p.height), ("image/jpeg", 100, 50));
    }
    #[test]
    fn gif_stays_alive_and_junk_is_refused() {
        let mut gif = b"GIF89a".to_vec();
        gif.extend([0x40, 0x01, 0xf0, 0x00, 0, 0, 0, 0x3b]);
        let p = picture(&gif).unwrap();
        assert_eq!((p.mime, p.width, p.height), ("image/gif", 320, 240));
        assert!(picture(b"GIF89a").is_err());
        assert!(picture(b"<svg xmlns='http://www.w3.org/2000/svg'><script/></svg>").is_err());
        assert!(picture(b"").is_err());
    }
    #[test]
    fn sound_is_known_by_its_bytes() {
        assert_eq!(sound_format(b"ID3\x04"), Some("mp3"));
        assert_eq!(sound_format(&[0xff, 0xfb, 0x90]), Some("mp3"));
        assert_eq!(sound_format(b"RIFF\0\0\0\0WAVEfmt "), Some("wav"));
        // Плейлист увёл бы ffmpeg к чужим файлам
        assert_eq!(sound_format(b"#EXTM3U\nfile:///etc/passwd"), None);
    }
    #[test]
    fn film_is_not_a_photo_or_a_song() {
        assert!(is_video(b"\0\0\0\x18ftypmp42") && is_video(b"\0\0\0\x14ftypqt  ") && is_video(&[0x1a, 0x45, 0xdf, 0xa3]));
        assert!(!is_video(b"\0\0\0\x18ftypheic") && !is_video(b"\0\0\0\x18ftypM4A ") && !is_video(b"GIF89a") && !is_video(b""));
    }
}
