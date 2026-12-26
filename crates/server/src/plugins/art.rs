//! Значки и снимки плагинов. Лежат в базе по сумме содержимого, поэтому в ответах — короткий адрес, а не вся картинка.
//!
//! Картинки из чужих каталогов забирает сервер, и только когда их попросили: браузер к чужим адресам не ходит.

use std::{collections::HashSet, io::Cursor};

use axum::{
    extract::{Path, Query, State},
    http::header,
    response::{IntoResponse, Response},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use dalycinema_plugin::About;
use image::{ImageFormat, ImageReader};
use resvg::{tiny_skia, usvg};
use serde::Deserialize;
use sqlx::PgPool;

use super::{about::SCREENSHOTS, icon};
use crate::{
    AppState,
    crypto::sha256,
    error::{AppError, AppResult, bad},
};

const PLACE: &str = "/api/plugins/art/";

#[derive(Clone, Copy, PartialEq)]
pub enum Art {
    Icon,
    Screenshot,
}
impl Art {
    fn max(self) -> usize {
        if self == Self::Icon { 64 << 10 } else { 300 << 10 }
    }
    fn as_str(self) -> &'static str {
        if self == Self::Icon { "icon" } else { "screenshot" }
    }
    /// Проверенная картинка и её вид. Верим содержимому, а не названию.
    fn check(self, raw: Vec<u8>) -> Result<(&'static str, Vec<u8>), &'static str> {
        if raw.len() > self.max() {
            return Err(if self == Self::Icon { "значок — до 64 КБ" } else { "снимок — до 300 КБ" });
        }
        let what = if self == Self::Icon { "значок — SVG, PNG или WebP" } else { "снимок — PNG, JPEG или WebP" };
        let reader = ImageReader::new(Cursor::new(&raw)).with_guessed_format().map_err(|_| what)?;
        let kind = match (reader.format(), self) {
            (Some(ImageFormat::Png), _) => "image/png",
            (Some(ImageFormat::WebP), _) => "image/webp",
            (Some(ImageFormat::Jpeg), Self::Screenshot) => "image/jpeg",
            (None, Self::Icon) => return Ok(("image/svg+xml", icon::clean(&raw)?)),
            _ => return Err(what),
        };
        let (w, h) = reader.into_dimensions().map_err(|_| what)?;
        match self {
            Self::Icon if w != h || !(24..=1024).contains(&w) => Err("значок — квадрат от 24 до 1024 точек"),
            Self::Screenshot if w.max(h) > 4096 || w.min(h) < 200 => Err("снимок — от 200 до 4096 точек по стороне"),
            _ => Ok((kind, raw)),
        }
    }
}

/// Забирает картинки из описания в базу; в описании остаются адреса.
pub async fn keep(st: &AppState, a: &mut About) -> AppResult<()> {
    let all = a.icon.iter_mut().map(|i| (i, Art::Icon)).chain(a.screenshots.iter_mut().map(|s| (s, Art::Screenshot)));
    for (address, art) in all {
        *address = take(&st.db, address, art).await?.map_err(|e| bad(format!("описание плагина: {e}")))?;
    }
    Ok(())
}
async fn take(db: &PgPool, address: &str, art: Art) -> sqlx::Result<Result<String, &'static str>> {
    let raw = address.strip_prefix("data:image/").and_then(|a| STANDARD.decode(a.split_once(";base64,")?.1).ok());
    let (kind, data) = match raw.ok_or("картинка не читается").and_then(|r| art.check(r)) {
        Ok(done) => done,
        Err(e) => return Ok(Err(e)),
    };
    let id = hex::encode(sha256(&data));
    sqlx::query("INSERT INTO plugin_art (id, kind, data) VALUES ($1, $2, $3) ON CONFLICT (id) DO UPDATE SET at = now()")
        .bind(&id)
        .bind(kind)
        .bind(data)
        .execute(db)
        .await?;
    Ok(Ok(format!("{PLACE}{id}")))
}

/// То же для каталога: `data:` кладём сразу, а адрес https только записываем. Негодная картинка каталогу не мешает.
pub async fn adopt(db: &PgPool, icon: &mut Option<String>, screenshots: &mut Vec<String>) -> sqlx::Result<()> {
    if let Some(i) = icon.take() {
        *icon = one(db, &i, Art::Icon).await?;
    }
    for s in std::mem::take(screenshots).into_iter().take(SCREENSHOTS) {
        screenshots.extend(one(db, &s, Art::Screenshot).await?);
    }
    Ok(())
}
async fn one(db: &PgPool, address: &str, art: Art) -> sqlx::Result<Option<String>> {
    if !address.starts_with("http") {
        return Ok(take(db, address, art).await?.ok());
    }
    let source = format!("{}|{address}", art.as_str());
    let id = hex::encode(sha256(source.as_bytes()));
    sqlx::query("INSERT INTO plugin_art (id, source) VALUES ($1, $2) ON CONFLICT (id) DO UPDATE SET at = now()")
        .bind(&id)
        .bind(source)
        .execute(db)
        .await?;
    Ok(Some(format!("{PLACE}{id}")))
}

type Row = (Option<String>, Option<Vec<u8>>, Option<String>, bool);
async fn row(st: &AppState, id: &str) -> AppResult<Row> {
    let row = "SELECT kind, data, source, coalesce(failed_at > now() - interval '10 minutes', false) FROM plugin_art WHERE id = $1";
    sqlx::query_as(row).bind(id).fetch_optional(&st.db).await?.ok_or(AppError::NotFound)
}
/// Приложения SVG не рисуют: просят сторону в точках и получают PNG. Прочие виды отдаются как есть.
#[derive(Deserialize)]
pub struct Raster {
    png: Option<u32>,
}
fn raster(svg: &[u8], side: u32) -> Option<Vec<u8>> {
    let tree = usvg::Tree::from_data(svg, &usvg::Options::default()).ok()?;
    let mut map = tiny_skia::Pixmap::new(side, side)?;
    let (w, h, side) = (tree.size().width(), tree.size().height(), side as f32);
    let k = side / w.max(h);
    let place = tiny_skia::Transform::from_scale(k, k).post_translate((side - w * k) / 2.0, (side - h * k) / 2.0);
    resvg::render(&tree, place, &mut map.as_mut());
    map.encode_png().ok()
}

/// Без входа, как и остальные картинки: адрес — сумма содержимого, перебором её не найти.
pub async fn serve(State(st): State<AppState>, Path(id): Path<String>, Query(want): Query<Raster>) -> AppResult<Response> {
    let mut art = row(&st, &id).await?;
    if art.1.is_none() && !art.3 {
        // Одна за раз: сколько бы ни просили, чужой сайт увидит один запрос
        let _one = st.plugins.fetching.lock().await;
        art = row(&st, &id).await?;
        if art.1.is_none()
            && !art.3
            && let Some(source) = art.2.take()
        {
            let done = download(&st, &source).await;
            if let Err(e) = &done {
                tracing::warn!(error = format!("{e:#}"), "cannot fetch a plugin picture");
            }
            let (kind, data) = done.ok().unzip();
            sqlx::query("UPDATE plugin_art SET kind = $2, data = $3, failed_at = CASE WHEN $3 IS NULL THEN now() END WHERE id = $1")
                .bind(&id)
                .bind(kind)
                .bind(&data)
                .execute(&st.db)
                .await?;
            (art.0, art.1) = (kind.map(str::to_string), data);
        }
    }
    let (Some(mut kind), Some(mut data)) = (art.0, art.1) else { return Err(AppError::NotFound) };
    if let Some(side) = want.png
        && kind == "image/svg+xml"
    {
        let side = side.clamp(16, 512);
        data = tokio::task::spawn_blocking(move || raster(&data, side)).await.ok().flatten().ok_or(AppError::NotFound)?;
        kind = "image/png".into();
    }
    let headers = [
        (header::CONTENT_TYPE, kind.as_str()),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        // Даже открытый отдельной вкладкой значок ничего не выполнит и никуда не сходит
        (header::CONTENT_SECURITY_POLICY, "default-src 'none'; sandbox"),
        (header::CACHE_CONTROL, "public, max-age=31536000, immutable"),
    ];
    Ok((headers, data).into_response())
}
async fn download(st: &AppState, source: &str) -> anyhow::Result<(&'static str, Vec<u8>)> {
    let (art, url) = source.split_once('|').unwrap_or_default();
    let art = if art == Art::Icon.as_str() { Art::Icon } else { Art::Screenshot };
    let raw = dalycinema_indexers::download(url, st.config.plugins_home, art.max()).await?;
    art.check(raw).map_err(|e| anyhow::anyhow!(e))
}

/// Убирает картинки, которых больше нигде нет.
pub async fn sweep(st: &AppState, builtin: &[Option<String>]) -> sqlx::Result<()> {
    let used: Vec<String> = sqlx::query_scalar(
        "SELECT about::text FROM plugins UNION ALL SELECT about::text FROM plugin_versions UNION ALL SELECT data::text FROM plugin_catalogs",
    )
    .fetch_all(&st.db)
    .await?;
    let texts = used.iter().map(String::as_str).chain(builtin.iter().flatten().map(String::as_str));
    let ids: HashSet<&str> = texts.flat_map(|t| t.split(PLACE).skip(1).filter_map(|rest| rest.get(..64))).collect();
    let ids: Vec<&str> = ids.into_iter().collect();
    // День отсрочки: предложение ещё могут поставить
    sqlx::query("DELETE FROM plugin_art WHERE at < now() - interval '1 day' AND id <> ALL($1)").bind(ids).execute(&st.db).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut out = Cursor::new(vec![]);
        image::DynamicImage::new_rgb8(w, h).write_to(&mut out, ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn a_vector_icon_becomes_a_square_png() {
        // Вдвое шире, чем выше: встаёт посередине, сверху и снизу прозрачно
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 20 10"><rect width="20" height="10" fill="#f00"/></svg>"##;
        let png = image::load_from_memory(&raster(svg, 64).unwrap()).unwrap().to_rgba8();
        assert_eq!(png.dimensions(), (64, 64));
        assert_eq!((png.get_pixel(32, 32).0, png.get_pixel(32, 4).0[3]), ([255, 0, 0, 255], 0));
        assert!(raster(b"<svg", 64).is_none());
    }

    #[test]
    fn pictures_are_checked_by_content() {
        assert_eq!(Art::Icon.check(png(64, 64)).unwrap().0, "image/png");
        assert_eq!(Art::Icon.check(br#"<svg viewBox="0 0 1 1"/>"#.to_vec()).unwrap().0, "image/svg+xml");
        assert_eq!(Art::Screenshot.check(png(640, 360)).unwrap().0, "image/png");
        for bad in
            [png(64, 32), png(2000, 2000), png(8, 8), b"GIF89a".to_vec(), vec![0; 70_000], b"<html/>".to_vec(), png(64, 64)[..30].to_vec()]
        {
            assert!(Art::Icon.check(bad).is_err());
        }
        for bad in [png(5000, 300), png(100, 100), br#"<svg viewBox="0 0 1 1"/>"#.to_vec()] {
            assert!(Art::Screenshot.check(bad).is_err());
        }
    }
}
