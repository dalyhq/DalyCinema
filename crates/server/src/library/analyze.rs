//! Подготовка файла: ключевые кадры, субтитры, шрифты, кадр для карточки, спрайты для таймлайна.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::Context;
use serde_json::json;
use sqlx::{PgPool, types::Json};
use tokio::fs;
use uuid::Uuid;

use crate::{
    AppState, images,
    jobs::{self, New},
    library::frames,
    media::{
        dovi, hw, index,
        probe::{self, command, input, is_text_sub, run},
    },
    torrents::is_torrent,
};

const HOUR: Duration = Duration::from_secs(3600);
const MAX_TEXT: u64 = 64 << 20;
/// Столько ждём кусок субтитров: плеер спросит ещё раз
const PATIENCE: Duration = Duration::from_secs(60);

#[derive(sqlx::FromRow)]
struct FileRow {
    path: String,
    kind: String,
    title_id: Option<Uuid>,
    duration_ms: Option<i64>,
    start_ms: i64,
}
async fn file(db: &PgPool, id: Uuid) -> sqlx::Result<Option<FileRow>> {
    sqlx::query_as("SELECT path, kind, title_id, duration_ms, start_ms FROM files WHERE id = $1 AND NOT missing AND probe_error IS NULL")
        .bind(id)
        .fetch_optional(db)
        .await
}

pub fn subs_dir(st: &AppState, file: Uuid) -> PathBuf {
    st.config.data_dir.join("subs").join(file.to_string())
}

pub async fn prepare(st: &AppState, id: Uuid) -> anyhow::Result<()> {
    let Some(f) = file(&st.db, id).await? else { return Ok(()) };
    if matches!(f.kind.as_str(), "video" | "extra") {
        match keyframes(st, Path::new(&f.path), f.start_ms).await {
            Ok(k) => {
                sqlx::query("UPDATE files SET keyframes = $2 WHERE id = $1").bind(id).bind(k).execute(&st.db).await?;
            }
            // Без ключевых кадров файл всё равно играется — с перекодированием
            Err(e) => tracing::warn!(path = f.path, error = format!("{e:#}"), "no keyframes"),
        }
        if f.kind == "video" {
            still(st, id, &f).await?;
        } else {
            extra_still(st, id, &f).await;
        }
    }
    if let Err(e) = extract(st, id, None).await {
        tracing::warn!(path = f.path, error = format!("{e:#}"), "cannot extract subtitles");
    }
    sqlx::query("UPDATE files SET analyzed_at = now() WHERE id = $1").bind(id).execute(&st.db).await?;
    if f.kind != "video" {
        return Ok(());
    }
    super::upkeep::file(st, id).await?;
    let settings = st.settings().await?;
    let name = super::file_name(&f.path);
    // Отметки и кадры для перемотки улучшенная версия берёт у исходной
    let (made, board): (bool, bool) =
        sqlx::query_as("SELECT upscaled IS NOT NULL, storyboard IS NOT NULL FROM files WHERE id = $1").bind(id).fetch_one(&st.db).await?;
    if settings.markers_enabled && !made {
        super::markers::queue(&st.db, id).await?;
    }
    if settings.storyboards_enabled && !(made && board) {
        jobs::enqueue(
            &st.db,
            New {
                kind: "storyboard",
                key: id.to_string(),
                label: format!("Превью для перемотки: {name}"),
                priority: 0,
                payload: json!({}),
            },
        )
        .await?;
    }
    Ok(())
}

/// Реже — сегменты вышли бы слишком длинными: оглавление неполное.
const SPARSE_MS: i32 = 12_000;

/// Ключевые кадры из оглавления файла.
pub async fn indexed(st: &AppState, path: &Path, start_ms: i64) -> anyhow::Result<Vec<i32>> {
    let k = if is_torrent(path) {
        index::keyframes(&mut index::Remote(&st.torrents, path), start_ms).await?
    } else {
        index::keyframes(&mut fs::File::open(path).await?, start_ms).await?
    };
    anyhow::ensure!(k.windows(2).all(|w| w[1] - w[0] <= SPARSE_MS), "index is too sparse");
    Ok(k)
}
/// Оглавление, а если оно не годится — чтение всего файла.
pub async fn keyframes(st: &AppState, path: &Path, start_ms: i64) -> anyhow::Result<Vec<i32>> {
    match indexed(st, path, start_ms).await {
        Ok(k) => Ok(k),
        Err(_) => probe::keyframes(path, start_ms).await,
    }
}

/// Кадр из видео — если у серии или фильма нет картинки. Серый и чёрный кадры отсеивает `thumbnail`.
async fn still(st: &AppState, id: Uuid, f: &FileRow) -> anyhow::Result<()> {
    let episodes: Vec<Uuid> = sqlx::query_scalar(
        "SELECT e.id FROM episodes e JOIN file_episodes fe ON fe.episode_id = e.id WHERE fe.file_id = $1 AND e.still_id IS NULL",
    )
    .bind(id)
    .fetch_all(&st.db)
    .await?;
    let bare: bool = match f.title_id {
        Some(t) => {
            sqlx::query_scalar("SELECT poster_id IS NULL OR backdrop_id IS NULL FROM titles WHERE id = $1")
                .bind(t)
                .fetch_one(&st.db)
                .await?
        }
        None => false,
    };
    if episodes.is_empty() && !bare {
        return Ok(());
    }
    let dir = tempdir(st).await?;
    let out = dir.join("still.jpg");
    let result = async {
        frame(st, id, f, f.duration_ms.unwrap_or(0) * 28 / 100, "thumbnail=60,", 1920, &out).await?;
        let image = images::import(st, &out, &format!("frame-{id}")).await?;
        sqlx::query("UPDATE episodes SET still_id = $2 WHERE id = ANY($1)").bind(&episodes).bind(image).execute(&st.db).await?;
        if let Some(t) = f.title_id {
            // Описание могло прийти, пока снимался кадр: своё найденное не затираем
            sqlx::query("UPDATE titles SET backdrop_id = coalesce(backdrop_id, $2) WHERE id = $1")
                .bind(t)
                .bind(image)
                .execute(&st.db)
                .await?;
        }
        anyhow::Ok(())
    }
    .await;
    let _ = fs::remove_dir_all(&dir).await;
    if let Err(e) = result {
        tracing::warn!(path = f.path, error = format!("{e:#}"), "cannot take a still");
    }
    Ok(())
}

/// Один кадр из видео в JPEG. `pick` — чем выбирать среди соседних.
async fn frame(st: &AppState, id: Uuid, f: &FileRow, at_ms: i64, pick: &str, width: i32, out: &Path) -> anyhow::Result<()> {
    let hdr: Option<String> = sqlx::query_scalar("SELECT hdr FROM tracks WHERE file_id = $1 AND kind = 'video' LIMIT 1")
        .bind(id)
        .fetch_optional(&st.db)
        .await?
        .flatten();
    let mut c = command("ffmpeg");
    c.args(["-v", "error", "-y", "-ss", &format!("{:.2}", at_ms as f64 / 1000.0)]).arg("-i").arg(input(Path::new(&f.path)));
    let tone = match hdr.as_deref() {
        Some("dv") => dovi::still(&mut c, Path::new(&f.path), at_ms, Some("dv"))?,
        Some(_) if hw::has_zscale().await => format!("{},", hw::tone("hable").await),
        _ => String::new(),
    };
    dovi::picture(&mut c, &format!("{pick}{tone}scale='min({width},iw)':-2"));
    c.args(["-frames:v", "1", "-q:v", "3"]).arg(out);
    run(c, Duration::from_secs(120)).await?;
    Ok(())
}

/// Кадр трейлера и прочих бонусов. Не вышло — карточка останется без картинки.
async fn extra_still(st: &AppState, id: Uuid, f: &FileRow) {
    let made = async {
        let dir = tempdir(st).await?;
        let out = dir.join("still.jpg");
        let image = match frame(st, id, f, f.duration_ms.unwrap_or(0) * 28 / 100, "thumbnail=60,", 960, &out).await {
            Ok(()) => images::import(st, &out, &format!("frame-{id}")).await,
            Err(e) => Err(e),
        };
        let _ = fs::remove_dir_all(&dir).await;
        sqlx::query("UPDATE files SET still_id = $2 WHERE id = $1").bind(id).bind(image?).execute(&st.db).await?;
        anyhow::Ok(())
    };
    if let Err(e) = made.await {
        tracing::warn!(path = f.path, error = format!("{e:#}"), "cannot take a still");
    }
}

/// Кадр к каждой главе. Больше глав, чем бывает у фильма, — это не главы.
const MAX_CHAPTERS: usize = 200;
pub async fn chapter_images(st: &AppState, id: Uuid) -> anyhow::Result<()> {
    let Some(f) = file(&st.db, id).await?.filter(|f| f.kind == "video") else { return Ok(()) };
    let (Json(chapters), have): (Json<Vec<probe::Chapter>>, i32) =
        sqlx::query_as("SELECT chapters, cardinality(chapter_images) FROM files WHERE id = $1").bind(id).fetch_one(&st.db).await?;
    if chapters.is_empty() || chapters.len() > MAX_CHAPTERS || have as usize == chapters.len() {
        return Ok(());
    }
    let dir = tempdir(st).await?;
    let made = async {
        let mut ids = Vec::new();
        for (i, c) in chapters.iter().enumerate() {
            // Глава часто начинается с чёрного кадра
            let at = c.start_ms + ((c.end_ms - c.start_ms) / 2).clamp(0, 5_000);
            let out = dir.join(format!("{i}.jpg"));
            frame(st, id, &f, at, "", 640, &out).await?;
            ids.push(images::import(st, &out, &format!("chapter-{id}-{i}")).await?);
        }
        anyhow::Ok(ids)
    }
    .await;
    let _ = fs::remove_dir_all(&dir).await;
    sqlx::query("UPDATE files SET chapter_images = $2 WHERE id = $1").bind(id).bind(made?).execute(&st.db).await?;
    Ok(())
}

async fn tempdir(st: &AppState) -> anyhow::Result<PathBuf> {
    let d = st.config.data_dir.join("tmp").join(Uuid::new_v4().to_string());
    fs::create_dir_all(&d).await?;
    Ok(d)
}

/// Текст в любой распространённой кодировке. Без пометки она угадывается: половина старых русских .srt — в Windows-1251.
pub fn decode_text(raw: &[u8]) -> String {
    let encoding = match encoding_rs::Encoding::for_bom(raw) {
        Some((marked, _)) => marked,
        None if std::str::from_utf8(raw).is_ok() => encoding_rs::UTF_8,
        None => {
            let mut d = chardetng::EncodingDetector::new(chardetng::Iso2022JpDetection::Allow);
            d.feed(raw, true);
            d.guess(Some(b"ru"), chardetng::Utf8Detection::Deny)
        }
    };
    encoding.decode(raw).0.into_owned()
}

/// Вид субтитров по содержимому: имени у присланного файла нет.
fn sniff(text: &str) -> Option<&'static str> {
    let text = text.trim_start();
    if text.starts_with("WEBVTT") {
        Some("vtt")
    } else if text.contains("[Script Info]") || text.contains("[Events]") {
        Some("ass")
    } else {
        text.contains("-->").then_some("srt")
    }
}

/// Кладёт присланные субтитры в папку дорожки `track`. Возвращает их вид.
pub async fn import(st: &AppState, track: Uuid, raw: &[u8]) -> anyhow::Result<&'static str> {
    let text = decode_text(raw);
    let kind = sniff(&text).context("unknown format")?;
    let tmp = tempdir(st).await?;
    let result = async {
        let source = tmp.join("in");
        fs::write(&source, &text).await?;
        let mut c = command("ffmpeg");
        // Вид задан явно: иначе ffmpeg мог бы увидеть в присланном плейлист и пойти по его ссылкам
        c.args(["-v", "error", "-y", "-protocol_whitelist", "file", "-f", if kind == "vtt" { "webvtt" } else { kind }, "-i"]).arg(&source);
        if kind == "ass" {
            c.args(["-map", "0:s:0", "-c:s", "ass"]).arg(tmp.join(format!("{track}.ass")));
        }
        c.args(["-map", "0:s:0", "-c:s", "webvtt"]).arg(tmp.join(format!("{track}.vtt")));
        run(c, PATIENCE).await?;
        let vtt = fs::read_to_string(tmp.join(format!("{track}.vtt"))).await?;
        anyhow::ensure!(vtt.contains("-->"), "no cues");
        fs::remove_file(&source).await?;
        fs::rename(&tmp, subs_dir(st, track)).await?;
        anyhow::Ok(kind)
    }
    .await;
    if result.is_err() {
        let _ = fs::remove_dir_all(&tmp).await;
    }
    result
}
/// Убирает тексты файла или загруженной дорожки.
pub async fn forget(st: &AppState, id: Uuid) {
    let _ = fs::remove_dir_all(subs_dir(st, id)).await;
}

/// Достаёт текстовые субтитры (все или одну дорожку) в WebVTT, ASS — ещё и как есть, плюс шрифты.
pub async fn extract(st: &AppState, id: Uuid, only: Option<Uuid>) -> anyhow::Result<()> {
    let Some(f) = file(&st.db, id).await? else { return Ok(()) };
    let tracks: Vec<(Uuid, i32, String, String, Option<String>)> = sqlx::query_as("SELECT id, idx, kind, codec, title FROM tracks WHERE file_id = $1 AND kind IN ('subtitle', 'attachment') AND NOT uploaded AND ($2::uuid IS NULL OR id = $2) ORDER BY idx")
        .bind(id).bind(only).fetch_all(&st.db).await?;
    let texts: Vec<_> = tracks.iter().filter(|t| t.2 == "subtitle" && is_text_sub(&t.3)).collect();
    let fonts: Vec<_> = tracks.iter().filter(|t| t.2 == "attachment" && is_font(t.4.as_deref())).collect();
    if texts.is_empty() && fonts.is_empty() {
        return Ok(());
    }
    let out = subs_dir(st, id);
    fs::create_dir_all(&out).await?;
    let tmp = tempdir(st).await?;
    let result = async {
        let mut source = PathBuf::from(&f.path);
        if f.kind == "subtitle" {
            // Отдельный файл сначала приводится к UTF-8
            let raw = if is_torrent(&source) { st.torrents.read(&source, 0, MAX_TEXT).await? } else { fs::read(&source).await? };
            source = tmp.join(format!("in.{}", source.extension().and_then(|e| e.to_str()).unwrap_or("srt")));
            fs::write(&source, decode_text(&raw)).await?;
        }
        let mut c = command("ffmpeg");
        c.args(["-v", "error", "-y"]);
        for t in &fonts {
            c.arg(format!("-dump_attachment:{}", t.1)).arg(tmp.join(format!("{}.ttf", t.0)));
        }
        c.arg("-i").arg(input(&source));
        for (track, idx, _, codec, _) in &texts {
            if matches!(codec.as_str(), "ass" | "ssa") {
                c.args(["-map", &format!("0:{idx}"), "-c:s", "ass"]).arg(tmp.join(format!("{track}.ass")));
            }
            c.args(["-map", &format!("0:{idx}"), "-c:s", "webvtt"]).arg(tmp.join(format!("{track}.vtt")));
        }
        let done = run(c, HOUR).await;
        // Одни шрифты без субтитров: ffmpeg жалуется на отсутствие вывода, но файлы уже достал
        if !texts.is_empty() {
            done?;
        }
        let mut dir = fs::read_dir(&tmp).await?;
        while let Some(e) = dir.next_entry().await? {
            if !e.file_name().to_string_lossy().starts_with("in.") {
                fs::rename(e.path(), out.join(e.file_name())).await?;
            }
        }
        anyhow::Ok(())
    }
    .await;
    let _ = fs::remove_dir_all(&tmp).await;
    result
}

/// Кусок субтитров из файла раздачи, который ещё качается: от `from` до `to` мс. Время в нём — от начала файла.
pub async fn window(st: &AppState, path: &Path, idx: i32, start_ms: i64, (from, to): (i64, i64), ass: bool) -> anyhow::Result<Vec<u8>> {
    let sec = |ms: i64| format!("{:.3}", ms as f64 / 1000.0);
    let format = if ass { "ass" } else { "webvtt" };
    let tmp = tempdir(st).await?;
    let result = async {
        let mut c = command("ffmpeg");
        c.args(["-v", "error", "-copyts"]);
        let mut file = index::Remote(&st.torrents, path);
        let cut = index::subtitles(&mut file, idx, (from + start_ms, to + start_ms));
        match tokio::time::timeout(PATIENCE, cut).await? {
            Ok(b) => {
                let f = tmp.join("cut.mkv");
                fs::write(&f, b).await?;
                c.arg("-i").arg(f).args(["-map", "0:0"]);
            }
            // Не Matroska: в MP4 место каждой реплики известно, и ffmpeg читает только их
            Err(_) => {
                c.args(["-ss", &sec(from), "-i"]).arg(input(path)).args(["-map", &format!("0:{idx}"), "-to", &sec(to + start_ms)]);
            }
        }
        c.args(["-c:s", format, "-output_ts_offset", &sec(-start_ms), "-f", format, "-"]);
        run(c, PATIENCE).await
    }
    .await;
    let _ = fs::remove_dir_all(&tmp).await;
    result
}

pub fn is_font(name: Option<&str>) -> bool {
    let n = name.unwrap_or("").to_lowercase();
    [".ttf", ".otf", ".ttc", ".woff", ".woff2"].iter().any(|e| n.ends_with(e))
}

/// Спрайты для перемотки: берутся только ключевые кадры, поэтому двухчасовой фильм — это минуты.
pub async fn storyboard(st: &AppState, id: Uuid) -> anyhow::Result<()> {
    let Some(f) = file(&st.db, id).await? else { return Ok(()) };
    let Some(spec) = frames::spec(st, id).await? else { return Ok(()) };
    let (cols, rows) = (5, 5);
    let dir = frames::dir(st, id);
    let _ = fs::remove_dir_all(&dir).await;
    fs::create_dir_all(&dir).await?;
    let mut c = command("ffmpeg");
    c.args(["-v", "error", "-y", "-skip_frame", "nokey", "-threads", "2"]).arg("-i").arg(input(Path::new(&f.path)));
    let hdr: Option<Option<String>> =
        sqlx::query_scalar("SELECT hdr FROM tracks WHERE file_id = $1 AND kind = 'video' LIMIT 1").bind(id).fetch_optional(&st.db).await?;
    // Таблица цветов одна на весь фильм, со сцены в его середине: для картинок с ноготь этого довольно
    let colors = dovi::still(&mut c, Path::new(&f.path), f.duration_ms.unwrap_or(0) / 2, hdr.flatten().as_deref())?;
    let filter = format!("fps=1000/{}:round=up,scale={}:{},{colors}tile={cols}x{rows}", spec.interval_ms, spec.width, spec.height);
    dovi::picture(&mut c, &filter);
    c.args(["-an", "-sn", "-q:v", "5", "-start_number", "0"]).arg(dir.join("%d.jpg"));
    run(c, HOUR).await.context("storyboard")?;
    sqlx::query("UPDATE files SET storyboard = $2 WHERE id = $1").bind(id).bind(spec.board(cols, rows)).execute(&st.db).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_of_subtitles() {
        assert_eq!(sniff("\nWEBVTT\n\n00:01.000 --> 00:02.000\nx"), Some("vtt"));
        assert_eq!(sniff("[Script Info]\nTitle: x --> y"), Some("ass"));
        assert_eq!(sniff("1\n00:00:01,000 --> 00:00:02,000\nx"), Some("srt"));
        assert_eq!(sniff("#EXTM3U\nhttp://example.test/"), None);
    }

    #[test]
    fn old_russian_subtitles_are_decoded() {
        assert_eq!(decode_text(&[0xcf, 0xf0, 0xe8, 0xe2, 0xe5, 0xf2, b' ', 0xb8, 0xa8, 0x97]), "Привет ёЁ—");
        assert_eq!(decode_text("\u{feff}Ёлка".as_bytes()), "Ёлка");
        assert_eq!(decode_text(&[0xff, 0xfe, 0x1f, 0x04]), "П");
        assert_eq!(decode_text(&[0xfe, 0xff, 0x04, 0x1f]), "П");
        for (name, text) in [
            ("windows-1251", "Огни в порту погасли раньше, чем мы дошли до причала."),
            ("koi8-r", "Огни в порту погасли раньше, чем мы дошли до причала."),
            ("windows-1252", "Für später: die Straße führt über die Brücke zurück, natürlich."),
            ("shift_jis", "港の灯りが消えた。わたしたちはまだ歩いていた。"),
        ] {
            let raw = encoding_rs::Encoding::for_label(name.as_bytes()).unwrap().encode(text).0;
            assert_eq!(decode_text(&raw), text, "{name}");
        }
        for b in 0..=255u8 {
            decode_text(&[b, 0xff]);
        }
    }
}
