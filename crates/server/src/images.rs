//! Картинки: копия на диске сервера и уменьшенные варианты по запросу.

use std::{
    io::Cursor,
    path::{Path, PathBuf},
};

use anyhow::{Context, ensure};
use axum::{
    extract::{Path as UrlPath, Query, State},
    http::header,
    response::{IntoResponse, Response},
};
use image::{DynamicImage, ImageFormat, ImageReader, codecs::jpeg::JpegEncoder, imageops::FilterType};
use serde::Deserialize;
use uuid::Uuid;

use crate::{
    AppState, access,
    auth::AnyUser,
    error::{AppError, AppResult},
    plugins,
};

const MAX_BYTES: usize = 25 << 20;
/// Размеры, которые делает сервер: иначе перебором `w` можно забить диск
const WIDTHS: [u32; 7] = [160, 320, 480, 780, 1280, 1920, 2560];

fn dir(st: &AppState) -> PathBuf {
    st.config.data_dir.join("images")
}

/// Уменьшенная копия: `jpg`, а с прозрачностью — `png`. Метка меняется вместе с тем, как сжимаем: прежние копии больше не годятся.
fn small_name(id: Uuid, w: u32, ext: &str) -> String {
    format!("{id}-{w}-2.{ext}")
}

pub fn url(id: Option<Uuid>) -> Option<String> {
    id.map(|id| format!("/api/images/{id}"))
}

async fn known(st: &AppState, source: &str) -> sqlx::Result<Option<Uuid>> {
    sqlx::query_scalar("SELECT id FROM images WHERE source = $1 AND ext IS NOT NULL").bind(source).fetch_optional(&st.db).await
}
/// Заводит картинку, не скачивая: это сделает `serve`, когда её попросят.
pub async fn reserve(st: &AppState, source: &str) -> sqlx::Result<Uuid> {
    sqlx::query_scalar("INSERT INTO images (source) VALUES ($1) ON CONFLICT (source) DO UPDATE SET source = images.source RETURNING id")
        .bind(source)
        .fetch_one(&st.db)
        .await
}

/// Скачивает картинку провайдера. Уже скачанная не качается снова.
pub async fn fetch(st: &AppState, address: &str) -> anyhow::Result<Uuid> {
    if let Some(id) = known(st, address).await? {
        return Ok(id);
    }
    if let Some(data) = plugins::info::download(st, address, MAX_BYTES).await {
        return save(st, address, data?).await;
    }
    let mut res = st.http.get(address).send().await?.error_for_status()?;
    let mut data = Vec::new();
    while let Some(chunk) = res.chunk().await? {
        ensure!(data.len() + chunk.len() <= MAX_BYTES, "image is too large");
        data.extend_from_slice(&chunk);
    }
    save(st, address, data).await
}

/// Картинка по адресу от человека, только https: в домашнюю сеть по нему не пускаем, даже через переадресацию.
pub async fn fetch_link(st: &AppState, address: &str) -> anyhow::Result<Uuid> {
    let url = url::Url::parse(address)?;
    if let Some(id) = known(st, url.as_str()).await? {
        return Ok(id);
    }
    let data = dalycinema_indexers::download(url.as_str(), false, MAX_BYTES).await?;
    save(st, url.as_str(), data).await
}

/// Картинка с диска: `poster.jpg` рядом с видео или кадр, снятый ffmpeg. `version` меняется вместе с файлом.
pub async fn import(st: &AppState, path: &Path, version: &str) -> anyhow::Result<Uuid> {
    let source = format!("{}#{version}", path.display());
    if let Some(id) = known(st, &source).await? {
        return Ok(id);
    }
    let meta = tokio::fs::metadata(path).await?;
    ensure!(meta.len() as usize <= MAX_BYTES, "image is too large");
    save(st, &source, tokio::fs::read(path).await?).await
}

pub async fn save(st: &AppState, source: &str, data: Vec<u8>) -> anyhow::Result<Uuid> {
    let reader = ImageReader::new(Cursor::new(&data)).with_guessed_format()?;
    let ext = match reader.format().context("not an image")? {
        ImageFormat::Jpeg => "jpg",
        ImageFormat::Png => "png",
        ImageFormat::WebP => "webp",
        f => anyhow::bail!("unsupported image format {f:?}"),
    };
    let (w, h) = reader.into_dimensions()?;
    ensure!(u64::from(w) * u64::from(h) < 100_000_000, "image is too large");
    let id = reserve(st, source).await?;
    write(st, &format!("{id}.{ext}"), &data).await?;
    sqlx::query("UPDATE images SET ext = $2, width = $3, height = $4 WHERE id = $1")
        .bind(id)
        .bind(ext)
        .bind(w as i32)
        .bind(h as i32)
        .execute(&st.db)
        .await?;
    Ok(id)
}
/// Целиком или никак: ту же картинку может в этот миг сохранять или отдавать сосед.
async fn write(st: &AppState, name: &str, data: &[u8]) -> std::io::Result<()> {
    let tmp = dir(st).join(format!("{name}.{}.tmp", Uuid::new_v4()));
    tokio::fs::write(&tmp, data).await?;
    tokio::fs::rename(&tmp, dir(st).join(name)).await
}

/// Убирает с диска картинку, строки которой в базе больше нет.
pub async fn remove(st: &AppState, id: Uuid, ext: Option<&str>) {
    let small = WIDTHS.iter().flat_map(|w| [small_name(id, *w, "jpg"), small_name(id, *w, "png"), format!("{id}-{w}.jpg")]);
    for name in ext.map(|e| format!("{id}.{e}")).into_iter().chain(small) {
        let _ = tokio::fs::remove_file(dir(st).join(name)).await;
    }
}

#[derive(Deserialize)]
pub struct Size {
    w: Option<u32>,
    /// Название картинкой поверх кадра: так его ждёт верхняя полка Apple TV, сама она названия не пишет
    logo: Option<Uuid>,
}

/// Без входа: адрес случайный и угадать его нельзя, а приложениям так проще показывать картинки.
/// Но кто вошёл и ограничен, тот и по адресу скрытого не увидит.
pub async fn serve(
    State(st): State<AppState>,
    UrlPath(id): UrlPath<Uuid>,
    Query(q): Query<Size>,
    u: Result<AnyUser, AppError>,
) -> AppResult<Response> {
    match u {
        Ok(AnyUser(u)) => access::image(&st.db, &u, id).await?,
        Err(AppError::Unauthorized) => {}
        Err(e) => return Err(e),
    }
    let (mut data, mut mime) = load(&st, id, q.w).await?;
    if let Some(logo) = q.logo {
        // Только своя пара: иначе перебором адресов сервер можно занять работой
        let pair = sqlx::query_scalar::<_, bool>("SELECT EXISTS (SELECT 1 FROM titles WHERE backdrop_id = $1 AND logo_id = $2)");
        if !pair.bind(id).bind(logo).fetch_one(&st.db).await? {
            return Err(AppError::NotFound);
        }
        let (over, _) = load(&st, logo, q.w.map(|w| w / 2)).await?;
        data = tokio::task::spawn_blocking(move || named(&data, &over)).await.map_err(anyhow::Error::from)??;
        mime = "image/jpeg";
    }
    Ok((
        [
            (header::CONTENT_TYPE, mime),
            (header::CACHE_CONTROL, "private, max-age=31536000, immutable"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        data,
    )
        .into_response())
}

async fn load(st: &AppState, id: Uuid, w: Option<u32>) -> AppResult<(Vec<u8>, &'static str)> {
    let row = || {
        sqlx::query_as::<_, (Option<String>, Option<i32>, String)>("SELECT ext, width, source FROM images WHERE id = $1")
            .bind(id)
            .fetch_one(&st.db)
    };
    let mut image = row().await?;
    if image.0.is_none() {
        fetch(st, &image.2).await.map_err(|e| {
            tracing::warn!(error = format!("{e:#}"), "cannot fetch image");
            AppError::Unavailable("картинка пока недоступна".into())
        })?;
        image = row().await?;
    }
    let (Some(ext), width, _) = image else { return Err(AppError::NotFound) };
    let original = dir(st).join(format!("{id}.{ext}"));
    let target = w.and_then(|w| WIDTHS.into_iter().find(|s| *s >= w)).filter(|w| width.is_none_or(|have| *w < have as u32));
    Ok(match target {
        None => (
            tokio::fs::read(&original).await?,
            match ext.as_str() {
                "png" => "image/png",
                "webp" => "image/webp",
                _ => "image/jpeg",
            },
        ),
        Some(w) => {
            let kept = async |e: &str| tokio::fs::read(dir(st).join(small_name(id, w, e))).await.ok();
            let mut small = kept("jpg").await.map(|d| (d, "jpg"));
            // Прозрачной бывает только копия с PNG и WebP
            if small.is_none() && ext != "jpg" {
                small = kept("png").await.map(|d| (d, "png"));
            }
            let (data, ext) = match small {
                Some(s) => s,
                None => {
                    let raw = tokio::fs::read(&original).await?;
                    let (d, ext) = tokio::task::spawn_blocking(move || shrink(&raw, w)).await.map_err(anyhow::Error::from)??;
                    write(st, &small_name(id, w, ext), &d).await?;
                    let _ = tokio::fs::remove_file(dir(st).join(format!("{id}-{w}.jpg"))).await;
                    (d, ext)
                }
            };
            (data, if ext == "png" { "image/png" } else { "image/jpeg" })
        }
    })
}

/// Кадр с названием слева внизу: над кнопками и рядом приложений, которые система рисует поверх. Под названием кадр
/// темнее, иначе белые буквы пропадают на светлом небе.
fn named(frame: &[u8], logo: &[u8]) -> Result<Vec<u8>, AppError> {
    let open = |raw: &[u8]| -> anyhow::Result<DynamicImage> { Ok(ImageReader::new(Cursor::new(raw)).with_guessed_format()?.decode()?) };
    let (mut img, logo) = (open(frame)?.to_rgb8(), open(logo)?.to_rgba8());
    let (w, h) = (img.width() as f32, img.height() as f32);
    // Поля у логотипов разные, а край должен стоять вровень с кнопками
    let ink = |i: usize| logo.enumerate_pixels().filter(|(_, _, p)| p[3] > 16).map(move |(x, y, _)| [x, y][i]);
    let edges = |i| ink(i).min().zip(ink(i).max());
    let (Some((x0, x1)), Some((y0, y1))) = (edges(0), edges(1)) else { return Ok(frame.to_vec()) };
    let logo = image::imageops::crop_imm(&logo, x0, y0, x1 - x0 + 1, y1 - y0 + 1).to_image();
    let k = (w * 0.34 / logo.width() as f32).min(h * 0.155 / logo.height() as f32);
    let size = |v: u32| ((v as f32 * k) as u32).max(1);
    let logo = image::imageops::resize(&logo, size(logo.width()), size(logo.height()), FilterType::Lanczos3);
    let (lw, lh) = (logo.width() as f32, logo.height() as f32);
    let (x, y) = (w * 0.047, h * 0.7 - lh);
    let (cx, cy, rx, ry) = (x + lw / 2.0, y + lh / 2.0, lw / 2.0 + w * 0.2, lh / 2.0 + h * 0.28);
    for (px, py, p) in img.enumerate_pixels_mut() {
        let d = (((px as f32 - cx) / rx).powi(2) + ((py as f32 - cy) / ry).powi(2)).sqrt();
        if d < 1.0 {
            let shade = 1.0 - 0.6 * (1.0 - d * d * (3.0 - 2.0 * d));
            p.0 = p.0.map(|c| (f32::from(c) * shade).round() as u8);
        }
    }
    let mut img = DynamicImage::ImageRgb8(img);
    image::imageops::overlay(&mut img, &DynamicImage::ImageRgba8(logo), x as i64, y as i64);
    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, 90).encode_image(&img.to_rgb8()).map_err(anyhow::Error::from)?;
    Ok(out)
}

/// Логотип остаётся прозрачным, поэтому он PNG; остальное — JPEG: он в разы легче.
fn shrink(raw: &[u8], w: u32) -> Result<(Vec<u8>, &'static str), AppError> {
    let img = ImageReader::new(Cursor::new(raw)).with_guessed_format()?.decode().map_err(anyhow::Error::from)?;
    let h = (u64::from(img.height()) * u64::from(w) / u64::from(img.width().max(1))).max(1) as u32;
    let small = img.resize_exact(w, h, FilterType::Lanczos3);
    let mut out = Vec::new();
    if small.color().has_alpha() {
        let rgba = small.to_rgba8();
        if rgba.pixels().any(|p| p[3] < 255) {
            rgba.write_to(&mut Cursor::new(&mut out), ImageFormat::Png).map_err(anyhow::Error::from)?;
            return Ok((out, "png"));
        }
    }
    JpegEncoder::new_with_quality(&mut out, 90).encode_image(&small.to_rgb8()).map_err(anyhow::Error::from)?;
    Ok((out, "jpg"))
}

#[cfg(test)]
mod tests {
    use image::{Rgba, RgbaImage};

    use super::*;

    #[test]
    fn logo_stays_transparent() {
        let png = |alpha: u8| {
            let mut out = Vec::new();
            RgbaImage::from_pixel(600, 200, Rgba([200, 10, 10, alpha])).write_to(&mut Cursor::new(&mut out), ImageFormat::Png).unwrap();
            out
        };
        let (data, ext) = shrink(&png(0), 320).unwrap();
        let small = image::load_from_memory(&data).unwrap();
        assert_eq!((ext, small.width(), small.height(), small.to_rgba8().get_pixel(5, 5)[3]), ("png", 320, 106, 0));
        assert_eq!(shrink(&png(255), 320).unwrap().1, "jpg");
    }

    #[test]
    fn title_lies_over_the_frame() {
        let png = |i: RgbaImage| {
            let mut out = Vec::new();
            i.write_to(&mut Cursor::new(&mut out), ImageFormat::Png).unwrap();
            out
        };
        let frame = png(RgbaImage::from_pixel(1920, 1080, Rgba([200, 200, 200, 255])));
        // Вокруг букв пустые поля: в счёт они не идут
        let logo = RgbaImage::from_fn(500, 300, |x, y| {
            Rgba([255, 0, 0, if (100..400).contains(&x) && (100..200).contains(&y) { 255 } else { 0 }])
        });
        let out = image::load_from_memory(&named(&frame, &png(logo)).unwrap()).unwrap().to_rgb8();
        let at = |x, y| out.get_pixel(x, y).0;
        assert_eq!((out.width(), out.height()), (1920, 1080));
        assert!(at(100, 740)[0] > 240 && at(100, 740)[1] < 20, "{:?}", at(100, 740));
        assert!(at(80, 740)[1] < 150 && at(300, 500)[1] < 170, "под названием темнее");
        assert_eq!(at(1800, 100), [200, 200, 200]);
        assert_eq!(named(&frame, &png(RgbaImage::new(50, 50))).unwrap(), frame);
    }
}
