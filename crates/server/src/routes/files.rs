//! Файлы тайтла для человека: трейлеры и прочие бонусы, скачивание видео и субтитров.

use std::path::{Path as FsPath, PathBuf};

use axum::{
    Router,
    extract::{Path, Request, State},
    http::{HeaderValue, header},
    response::{IntoResponse, Response},
    routing::get,
};
use dalycinema_naming::normalize;
use serde::Serialize;
use sqlx::PgPool;
use uuid::Uuid;

use super::playback::serve_file;
use crate::{
    AppState, access,
    auth::{User, Viewer},
    error::{AppError, AppResult, bad},
    images,
    library::analyze::{self, subs_dir},
    media::probe::{command, is_text_sub, run},
    torrents::is_torrent,
};

/// Отдельно от остальных: видео не сжимается.
pub fn media() -> Router<AppState> {
    Router::new().route("/api/versions/{id}/download", get(video)).route("/api/subtitles/{id}/download", get(subtitles))
}

// ─── Бонусы ───

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Extra {
    pub id: Uuid,
    pub kind: String,
    pub title: String,
    pub duration_ms: Option<i64>,
    pub still: Option<String>,
    #[serde(skip)]
    pub lang: Option<String>,
}

fn label(kind: &str) -> &'static str {
    match kind {
        "trailer" => "Трейлер",
        "behind" => "О съёмках",
        "deleted" => "Вырезанная сцена",
        "featurette" => "О фильме",
        "interview" => "Интервью",
        "short" => "Короткометражка",
        _ => "Дополнительно",
    }
}
/// Название бонуса — имя файла без пометки и без названия самого фильма. Ничего не осталось — его вид.
fn name(path: &str, kind: &str, names: &[String]) -> String {
    const MARKS: [&str; 11] =
        ["trailer", "teaser", "featurette", "behindthescenes", "deletedscene", "deleted", "interview", "scene", "clip", "short", "other"];
    let mut stem = FsPath::new(path).file_stem().and_then(|s| s.to_str()).unwrap_or("").to_string();
    let low = stem.trim_end_matches(|c: char| c.is_ascii_digit()).to_ascii_lowercase();
    if let Some(m) =
        MARKS.iter().chain(&["extra"]).find(|m| low.ends_with(**m) && low[..low.len() - m.len()].ends_with(['-', '.', '_', ' ']))
    {
        // Длина в байтах та же: `to_ascii_lowercase` меняет только латиницу
        stem.truncate(low.len() - m.len());
    }
    if !stem.contains(' ') {
        stem = stem.replace(['.', '_'], " ");
    }
    let stem = stem.trim_matches([' ', '-', '.', '_']);
    let bare = stem.rsplit_once('(').map_or(stem, |(a, year)| if year.trim_end_matches(')').parse::<u32>().is_ok() { a } else { stem });
    let key = normalize(bare);
    let empty = key.is_empty() || names.contains(&key) || MARKS.contains(&key.as_str()) || key == normalize(label(kind));
    if empty { crate::tell::say(label(kind)) } else { stem.chars().take(200).collect() }
}

/// Бонусы тайтла, которые человеку видны. Сам тайтл уже проверен.
pub async fn extras(db: &PgPool, u: &User, title: Uuid) -> sqlx::Result<Vec<Extra>> {
    type Row = (Uuid, String, String, Option<i64>, Option<Uuid>, Option<String>);
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT f.id, f.path, f.extra, f.duration_ms, f.still_id, (SELECT lang FROM tracks WHERE file_id = f.id AND kind = 'audio' ORDER BY idx LIMIT 1) FROM files f
         WHERE f.title_id = $1 AND f.kind = 'extra' AND f.state = 'matched' AND NOT f.missing AND f.probe_error IS NULL AND ($2::uuid[] IS NULL OR f.library_id = ANY($2))
         ORDER BY array_position(ARRAY['trailer', 'behind', 'featurette', 'interview', 'deleted', 'short', 'other'], f.extra), f.path",
    )
    .bind(title)
    .bind(u.shelves())
    .fetch_all(db)
    .await?;
    if rows.is_empty() {
        return Ok(vec![]);
    }
    let names: Vec<String> = sqlx::query_scalar("SELECT search_names FROM titles WHERE id = $1").bind(title).fetch_one(db).await?;
    let extra = |(id, path, kind, duration_ms, still, lang): Row| Extra {
        title: name(&path, &kind, &names),
        id,
        kind,
        duration_ms,
        still: images::url(still),
        lang,
    };
    Ok(rows.into_iter().map(extra).collect())
}

// ─── Скачивание ───

#[derive(sqlx::FromRow)]
struct Source {
    path: String,
    kind: String,
    title_id: Option<Uuid>,
    title: Option<String>,
    year: Option<i32>,
    extra: Option<String>,
    names: Option<Vec<String>>,
    height: Option<i32>,
    /// Высота кадра 16:9 той же ширины: 1920×800 — это «1080p»
    shape: Option<i32>,
    season: Option<i32>,
    numbers: Vec<i32>,
    episode: Option<String>,
}
/// Файл, который человеку можно забрать. Скрытый отвечает как несуществующий.
async fn source(st: &AppState, u: &User, id: Uuid) -> AppResult<Source> {
    let s: Source = sqlx::query_as(
        "SELECT f.path, f.kind, f.title_id, t.title, t.year, f.extra, t.search_names AS names,
            v.height, greatest(v.height, v.width * 9 / 16) AS shape,
            e.season, coalesce(e.numbers, '{}') AS numbers, e.name AS episode
         FROM files f LEFT JOIN titles t ON t.id = f.title_id
         LEFT JOIN LATERAL (SELECT height, width FROM tracks WHERE file_id = f.id AND kind = 'video' ORDER BY idx LIMIT 1) v ON true
         LEFT JOIN LATERAL (SELECT min(x.season) AS season, array_agg(x.number ORDER BY x.number) AS numbers, min(x.title) AS name
            FROM file_episodes fe JOIN episodes x ON x.id = fe.episode_id WHERE fe.file_id = f.id) e ON true
         WHERE f.id = $1 AND f.state = 'matched' AND NOT f.missing AND ($2::uuid[] IS NULL OR f.library_id = ANY($2))",
    )
    .bind(id)
    .bind(u.shelves())
    .fetch_one(&st.db)
    .await?;
    access::title(&st.db, u, s.title_id.ok_or(AppError::NotFound)?).await?;
    if !u.can_save(0) {
        return Err(AppError::Forbidden("скачивать файлы вам не открыто: это решает администратор"));
    }
    if !u.can_save(s.height.unwrap_or(0)) {
        return Err(AppError::Forbidden("качество этого файла выше того, что вам открыто"));
    }
    if is_torrent(s.path.as_ref()) {
        return Err(bad("этот файл ещё скачивается на сервер"));
    }
    Ok(s)
}
impl Source {
    /// Имя, понятное вне медиатеки: «Маяк (2020) S01E02 Прилив [1080p]».
    fn name(&self) -> String {
        let mut out = self.title.clone().unwrap_or_default();
        if let Some(y) = self.year {
            out += &format!(" ({y})");
        }
        if let (Some(s), false) = (self.season, self.numbers.is_empty()) {
            out += &format!(" S{s:02}");
            self.numbers.iter().for_each(|n| out += &format!("E{n:02}"));
            // У двойной серии названий два: длинное имя файла никому не нужно
            if let Some(t) = self.episode.as_ref().filter(|_| self.numbers.len() == 1) {
                out += &format!(" {t}");
            }
        }
        if let Some(k) = &self.extra {
            out += &format!(" - {}", name(&self.path, k, self.names.as_deref().unwrap_or_default()));
        }
        let marks =
            [(1600, "2160p"), (1200, "1440p"), (940, "1080p"), (860, "900p"), (800, "1080p"), (620, "720p"), (500, "576p"), (420, "480p")];
        if let Some((_, m)) = self.shape.and_then(|h| marks.into_iter().find(|m| h > m.0)) {
            out += &format!(" [{m}]");
        }
        file_safe(&out)
    }
}
/// Без знаков, которые не примет Windows или проводник телефона.
fn file_safe(s: &str) -> String {
    let s: String = s.chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { ' ' } else { c }).collect();
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out: String = s.chars().take(150).collect();
    // Предел имени — в байтах, а кириллица занимает по два
    while out.len() > 200 {
        out.pop();
    }
    out.trim_matches(['.', ' ']).to_string()
}
fn attachment(name: &str) -> HeaderValue {
    let plain: String = name.chars().map(|c| if c.is_ascii_graphic() && !"\"\\%;".contains(c) || c == ' ' { c } else { '_' }).collect();
    let full: String = url::form_urlencoded::byte_serialize(name.as_bytes()).collect::<String>().replace('+', "%20").replace('*', "%2A");
    HeaderValue::from_str(&format!("attachment; filename=\"{plain}\"; filename*=UTF-8''{full}"))
        .unwrap_or(HeaderValue::from_static("attachment"))
}

/// Видео или бонус целиком; прерванное продолжается с места по Range.
async fn video(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>, req: Request) -> AppResult<Response> {
    let s = source(&st, &u, id).await?;
    if !matches!(s.kind.as_str(), "video" | "extra") {
        return Err(AppError::NotFound);
    }
    let ext = FsPath::new(&s.path).extension().and_then(|e| e.to_str()).unwrap_or("mkv").to_lowercase();
    let mut res = resumable(FsPath::new(&s.path), req, None).await?;
    res.headers_mut().insert(header::CONTENT_DISPOSITION, attachment(&format!("{}.{ext}", s.name())));
    Ok(res)
}

/// Файл для скачивания: прерванное продолжается, а если файл тем временем заменили — начинается сначала.
pub async fn resumable(path: &FsPath, mut req: Request, mime: Option<&'static str>) -> AppResult<Response> {
    if !tokio::fs::try_exists(path).await.unwrap_or_default() {
        return Err(AppError::Unavailable("файл сейчас недоступен: диск отключён?".into()));
    }
    // Браузеры возвращают дату, загрузки Apple — метку файла
    let mark = req.headers_mut().remove(header::IF_RANGE);
    let res = serve_file(path, req, mime, "private, no-cache").await?;
    if mark.is_none_or(|m| [header::ETAG, header::LAST_MODIFIED].iter().any(|h| res.headers().get(h) == Some(&m))) {
        return Ok(res);
    }
    serve_file(path, Request::default(), mime, "private, no-cache").await
}

async fn subtitles(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>) -> AppResult<Response> {
    let (file, codec, lang, forced, uploaded): (Uuid, String, Option<String>, bool, bool) =
        sqlx::query_as("SELECT file_id, codec, lang, forced, uploaded FROM tracks WHERE id = $1 AND kind = 'subtitle'")
            .bind(id)
            .fetch_one(&st.db)
            .await?;
    let s = source(&st, &u, file).await?;
    if !is_text_sub(&codec) {
        return Err(bad("графические субтитры — часть видео: они сохранятся вместе с ним"));
    }
    let ass = matches!(codec.as_str(), "ass" | "ssa");
    let dir = subs_dir(&st, if uploaded { id } else { file });
    let path = dir.join(format!("{id}.{}", if ass { "ass" } else { "vtt" }));
    if !tokio::fs::try_exists(&path).await? {
        analyze::extract(&st, file, Some(id)).await?;
    }
    // SRT читает любой плеер и телевизор, WebVTT — почти никто, кроме браузера
    let (ext, text) = if ass { ("ass", tokio::fs::read(&path).await?) } else { ("srt", srt(path).await?) };
    let tail = [lang.as_deref(), forced.then_some("forced"), Some(ext)].into_iter().flatten().collect::<Vec<_>>().join(".");
    let headers = [
        (header::CONTENT_TYPE, HeaderValue::from_static("application/octet-stream")),
        (header::CACHE_CONTROL, HeaderValue::from_static("private, no-cache")),
        (header::CONTENT_DISPOSITION, attachment(&format!("{}.{tail}", s.name()))),
    ];
    Ok((headers, text).into_response())
}
async fn srt(vtt: PathBuf) -> anyhow::Result<Vec<u8>> {
    let mut c = command("ffmpeg");
    c.args(["-v", "error", "-f", "webvtt", "-i"]).arg(vtt).args(["-c:s", "srt", "-f", "srt", "-"]);
    run(c, std::time::Duration::from_secs(60)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extras_are_named_by_their_files() {
        let names = [normalize("Дюна"), normalize("Dune")];
        for (path, kind, want) in [
            ("/m/Дюна (2021)/Дюна (2021)-trailer.mkv", "trailer", "Трейлер"),
            ("/m/Дюна (2021)/Trailers/trailer.mkv", "trailer", "Трейлер"),
            ("/m/Дюна (2021)/Trailers/Второй трейлер.mkv", "trailer", "Второй трейлер"),
            ("/m/Дюна (2021)/Behind The Scenes/Как снимали пустыню.mkv", "behind", "Как снимали пустыню"),
            ("/m/Dune/Making.of.the.worm-featurette.mkv", "featurette", "Making of the worm"),
            ("/m/Dune/dune-deletedscene2.mkv", "deleted", "Вырезанная сцена"),
            ("/m/Dune/Ёж-short.mkv", "short", "Ёж"),
            ("/m/Dune/Coming short.mkv", "other", "Coming"),
        ] {
            assert_eq!(name(path, kind, &names), want, "{path}");
        }
    }

    #[test]
    fn saved_files_have_plain_names() {
        let s = Source {
            path: "/m/x.mkv".into(),
            kind: "video".into(),
            title_id: None,
            title: Some("Маяк: \"Начало\"/конец".into()),
            year: Some(2020),
            extra: None,
            names: None,
            height: Some(800),
            shape: Some(1080),
            season: Some(1),
            numbers: vec![2],
            episode: Some("Прилив?".into()),
        };
        assert_eq!(s.name(), "Маяк Начало конец (2020) S01E02 Прилив [1080p]");
        assert_eq!(Source { numbers: vec![2, 3], shape: Some(300), ..s }.name(), "Маяк Начало конец (2020) S01E02E03");
        let h = attachment("Маяк \"x\".mkv");
        assert_eq!(h.to_str().unwrap(), "attachment; filename=\"____ _x_.mkv\"; filename*=UTF-8''%D0%9C%D0%B0%D1%8F%D0%BA%20%22x%22.mkv");
        assert!(file_safe(&"я".repeat(300)).len() <= 200);
    }
}
