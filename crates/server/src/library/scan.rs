//! Обход папки медиатеки: новые, изменённые, переименованные и пропавшие файлы.

use std::{
    collections::{HashMap, HashSet},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

use anyhow::{bail, ensure};
use chrono::{DateTime, SubsecRound, Utc};
use dalycinema_naming::{Extra, FileKind, Hint, StudioDict, file_kind, parse_with, track_info};
use futures_util::{StreamExt, stream};
use serde_json::json;
use sqlx::{PgPool, types::Json};
use uuid::Uuid;

use super::{anime::dubs, matching, queue_prepare};
use crate::{
    AppState, jobs,
    media::probe::{self, Probe, Stream},
    notices,
};

const PROBES: usize = 4;
const SKIP_DIRS: [&str; 7] = ["@eaDir", "#recycle", "$RECYCLE.BIN", "System Volume Information", "lost+found", "Sample", "sample"];
/// Файл, которого касались недавно, может ещё дописываться
const TOUCHED: i64 = 15;
/// За столько дописываемый файл успеет измениться
const LOOK_AGAIN: Duration = Duration::from_secs(2);

struct Found {
    path: PathBuf,
    kind: &'static str,
    extra: Option<&'static str>,
    size: i64,
    mtime: DateTime<Utc>,
    /// Последняя перемена с файлом, секунды: её не подделать, как время изменения
    ctime: i64,
}
#[derive(Default)]
struct Walk {
    files: Vec<Found>,
    /// `.nfo` и когда их меняли
    notes: Vec<(PathBuf, DateTime<Utc>)>,
    /// Папки, которые не прочитались: диск отключён или нет прав. Что в них лежит, неизвестно
    broken: Vec<PathBuf>,
}

/// По размеру и времени изменения файл узнаётся при следующем обходе.
pub fn stamp(meta: &std::fs::Metadata) -> (i64, DateTime<Utc>) {
    let mtime: DateTime<Utc> = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH).into();
    // Postgres хранит микросекунды: без округления файл казался бы изменённым всегда
    (meta.len() as i64, mtime.trunc_subsecs(3))
}

/// Файлы медиа в папке. Скрытые, служебные и недокачанные пропускаются.
fn walk(root: &Path) -> std::io::Result<Walk> {
    let mut out = Walk::default();
    // Папки сверяются по настоящему пути: ссылка на себя не зациклит обход
    let mut seen = HashSet::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let read = std::fs::canonicalize(&dir).and_then(|real| Ok((real, std::fs::read_dir(&dir)?)));
        let entries = match read {
            Ok((real, entries)) => {
                if !seen.insert(real) {
                    continue;
                }
                entries
            }
            Err(e) if dir != root => {
                tracing::warn!(dir = %dir.display(), error = %e, "cannot read folder");
                out.broken.push(dir);
                continue;
            }
            Err(e) => return Err(e),
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            if name.starts_with('.') || SKIP_DIRS.contains(&name) {
                continue;
            }
            let path = entry.path();
            let Ok(meta) = std::fs::metadata(&path) else {
                // Ссылка в никуда: за ней мог быть отключённый диск
                out.broken.push(path);
                continue;
            };
            if meta.is_dir() {
                stack.push(path);
                continue;
            }
            let kind = match file_kind(name) {
                FileKind::Video => "video",
                FileKind::Audio => "audio",
                FileKind::Subtitle => "subtitle",
                FileKind::Other if name.to_lowercase().ends_with(".nfo") => "note",
                FileKind::Other => continue,
            };
            if kind == "note" {
                // Не время изменения: у скопированного файла оно старое
                out.notes.push((path, DateTime::from_timestamp(meta.ctime(), 0).unwrap_or_default()));
                continue;
            }
            let (size, mtime) = stamp(&meta);
            out.files.push(Found { path, kind, extra: None, size, mtime, ctime: meta.ctime() });
        }
    }
    out.files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(out)
}

pub fn hint(kind: &str) -> Hint {
    match kind {
        "movies" => Hint::Movies,
        "anime" => Hint::Anime,
        _ => Hint::Series,
    }
}

/// Встроенные студии плюс те, что добавлены или переименованы на этом сервере.
pub async fn studio_dict(db: &PgPool) -> sqlx::Result<StudioDict> {
    let mut dict = StudioDict::builtin().clone();
    let rows: Vec<(String, Vec<String>)> = sqlx::query_as("SELECT name, aliases FROM studios").fetch_all(db).await?;
    for (name, aliases) in rows {
        dict.insert(&name, &aliases);
    }
    Ok(dict)
}

pub async fn studio_id(db: &PgPool, name: &str) -> sqlx::Result<Uuid> {
    // Название могло стать псевдонимом после слияния студий
    if let Some(id) = sqlx::query_scalar(
        "SELECT id FROM studios WHERE lower(name) = lower($1) OR lower($1) = ANY (SELECT lower(a) FROM unnest(aliases) a) LIMIT 1",
    )
    .bind(name)
    .fetch_optional(db)
    .await?
    {
        return Ok(id);
    }
    sqlx::query_scalar("INSERT INTO studios (name) VALUES ($1) ON CONFLICT (name) DO UPDATE SET name = excluded.name RETURNING id")
        .bind(name)
        .fetch_one(db)
        .await
}

/// Какая это папка на диске: путь у отключённого диска и у пустого места под ним один.
fn mark(root: &Path) -> Option<String> {
    std::fs::metadata(root).ok().map(|m| format!("{}:{}", m.dev(), m.ino()))
}

/// Обход всех папок медиатеки. Недоступная папка не мешает остальным, и её файлы остаются в каталоге.
pub async fn library(st: &AppState, id: Uuid, job: Uuid) -> anyhow::Result<()> {
    type Lib = (Vec<String>, String, Option<DateTime<Utc>>, Json<HashMap<String, String>>);
    let Some((folders, kind, last, Json(roots))): Option<Lib> =
        sqlx::query_as("SELECT ARRAY[path] || extra_paths, kind, last_scan_at, roots FROM libraries WHERE id = $1 AND enabled")
            .bind(id)
            .fetch_optional(&st.db)
            .await?
    else {
        return Ok(());
    };
    #[allow(clippy::type_complexity)]
    let known: Vec<(Uuid, String, i64, DateTime<Utc>, bool, bool)> = sqlx::query_as(
        "SELECT id, path, size_bytes, mtime, missing, probe_error IS NOT NULL FROM files WHERE library_id = $1 AND torrent_id IS NULL",
    )
    .bind(id)
    .fetch_all(&st.db)
    .await?;
    let started = Utc::now();
    let (mut found, mut notes, mut broken) = (Vec::new(), Vec::new(), Vec::new());
    let mut away: Vec<String> = Vec::new();
    let mut seen: HashMap<&str, String> = HashMap::new();
    for folder in &folders {
        let root = PathBuf::from(folder);
        let (w, same) = tokio::task::spawn_blocking({
            let root = root.clone();
            move || {
                let before = mark(&root);
                let w = walk(&root);
                (w, before.filter(|b| Some(b) == mark(&root).as_ref()))
            }
        })
        .await?;
        match w {
            // Отключённый диск выглядит пустой папкой, но папка это уже другая: каталог из-за неё не трогаем.
            // Опустела та же самая — видео и правда удалили
            Ok(w)
                if w.files.is_empty()
                    && (same.is_none() || roots.get(folder) != same.as_ref())
                    && known.iter().any(|k| !k.4 && Path::new(&k.1).starts_with(&root)) =>
            {
                away.push(format!("папка «{folder}» пуста, а в каталоге есть файлы: диск подключён?"));
                broken.push(root);
            }
            Ok(w) => {
                match same {
                    Some(same) => drop(seen.insert(folder, same)),
                    // Диск отключили посреди обхода: чего не нашли, то не пропало
                    None => broken.push(root),
                }
                found.extend(w.files);
                notes.extend(w.notes);
                broken.extend(w.broken);
            }
            Err(e) => {
                away.push(format!("папка «{folder}» не читается: {e}"));
                broken.push(root);
            }
        }
    }
    ensure!(away.len() < folders.len(), away.join("; "));

    #[allow(clippy::type_complexity)]
    let mut by_path: HashMap<String, (Uuid, i64, DateTime<Utc>, bool, bool)> =
        known.into_iter().map(|k| (k.1, (k.0, k.2, k.3, k.4, k.5))).collect();
    let mut fresh = Vec::new();
    for f in found {
        let Some(path) = f.path.to_str().map(str::to_string) else { continue };
        match by_path.remove(&path) {
            // Прошлый раз файл не прочитался: диск мог моргнуть, пробуем ещё раз
            Some((file, size, mtime, missing, false)) if size == f.size && mtime == f.mtime => {
                if missing {
                    sqlx::query("UPDATE files SET missing = false WHERE id = $1").bind(file).execute(&st.db).await?;
                }
            }
            Some((file, ..)) => fresh.push((path, f, Some(file))),
            None => fresh.push((path, f, None)),
        }
    }
    // Папку передали от одной медиатеки другой: файл тот же, и отметки на нём остаются
    let new: Vec<&str> = fresh.iter().filter(|f| f.2.is_none()).map(|f| f.0.as_str()).collect();
    let elsewhere: HashMap<String, Uuid> = sqlx::query_as("SELECT path, id FROM files WHERE path = ANY($1) AND library_id <> $2")
        .bind(&new)
        .bind(id)
        .fetch_all(&st.db)
        .await?
        .into_iter()
        .collect();
    for (path, _, file) in &mut fresh {
        *file = file.or_else(|| elsewhere.get(path).copied());
    }
    let later = settled(&mut fresh).await;
    // Осталось в by_path — на диске нет. Тот же размер и время у нового пути — переименование
    by_path.retain(|p, _| !broken.iter().any(|b| Path::new(p).starts_with(b)));
    let mut gone: HashMap<(i64, DateTime<Utc>), Uuid> = by_path.values().map(|v| ((v.1, v.2), v.0)).collect();
    for (_, f, file) in &mut fresh {
        if file.is_none() {
            *file = gone.remove(&(f.size, f.mtime));
        }
    }
    let lost: Vec<Uuid> = gone.into_values().collect();
    sqlx::query("UPDATE files SET missing = true WHERE id = ANY($1)").bind(&lost).execute(&st.db).await?;

    let dict = studio_dict(&st.db).await?;
    let total = fresh.len().max(1) as f32;
    let probed = stream::iter(fresh)
        .map(|(path, f, file)| async move {
            let p = probe::probe(&f.path).await;
            (path, f, file, p)
        })
        .buffer_unordered(PROBES);
    tokio::pin!(probed);
    let mut ids = Vec::new();
    let mut n = 0.0;
    while let Some((path, mut f, file, p)) = probed.next().await {
        n += 1.0;
        jobs::progress(&st.db, job, n / total * 0.9).await;
        let rel = inner(&folders, &path).1.replace('\\', "/");
        let (guess, extra) = guess_any(&rel, hint(&kind), &dict);
        if let Some(e) = extra {
            // Пробник — не бонус, а звук и субтитры к бонусам не ищем
            if e == Extra::Sample || f.kind != "video" {
                continue;
            }
            (f.kind, f.extra) = ("extra", Some(extra_kind(e)));
        }
        let (p, error) = match p {
            Ok(p) => (p, None),
            Err(e) => {
                tracing::warn!(path, error = format!("{e:#}"), "cannot probe");
                (Probe::default(), Some(format!("{e:#}")))
            }
        };
        ids.push(store(st, id, &path, &f, file, &p, error, &guess, &dict).await?);
    }

    // Видео раньше звука и субтитров: те прикрепляются к уже известным сериям
    let mut touched = matching::run(st, id, None, hint(&kind), &folders).await?;
    // Поправили `.nfo` — описание перечитывается, даже если видео не менялось
    let edited: Vec<PathBuf> = notes.into_iter().filter(|n| last.is_some_and(|l| n.1 >= l.trunc_subsecs(0))).map(|n| n.0).collect();
    touched.extend(super::nfo::owners(&st.db, &folders, &edited).await?);
    touched.sort_unstable();
    touched.dedup();
    for (n, title) in touched.iter().enumerate() {
        jobs::progress(&st.db, job, 0.9 + 0.1 * n as f32 / touched.len() as f32).await;
        super::nfo::apply(st, *title, super::nfo::When::Seen).await?;
        let fresh: bool = sqlx::query_scalar("SELECT metadata_at IS NULL FROM titles WHERE id = $1").bind(title).fetch_one(&st.db).await?;
        // У известного тайтла появились серии: описания нужны и им
        let holes: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM episodes WHERE title_id = $1 AND title IS NULL)")
            .bind(title)
            .fetch_one(&st.db)
            .await?;
        if fresh || holes {
            super::queue_metadata(&st.db, *title, json!({})).await?;
        }
    }
    for file in ids {
        let row: Option<(String,)> =
            sqlx::query_as("SELECT path FROM files WHERE id = $1 AND kind <> 'audio' AND probe_error IS NULL AND analyzed_at IS NULL")
                .bind(file)
                .fetch_optional(&st.db)
                .await?;
        if let Some((path,)) = row {
            queue_prepare(&st.db, file, super::file_name(&path)).await?;
        }
    }
    if last.is_none() {
        notices::known_already(&st.db, id).await?;
        dubs::sync(&mut *st.db.acquire().await?).await?;
    }
    sqlx::query("UPDATE libraries SET last_scan_at = $2, roots = roots || $3 WHERE id = $1")
        .bind(id)
        .bind(started)
        .bind(Json(&seen))
        .execute(&st.db)
        .await?;
    crate::upscale::relink(&st.db, id).await?;
    notices::new_episodes(st).await?;
    // Просивший узнаёт сразу, а не на ближайшем обходе слежения
    crate::routes::requests::settle(st).await?;
    super::upkeep::library(st, id).await?;
    st.taste.reset();
    if later {
        let db = st.db.clone();
        tokio::spawn(async move {
            tokio::time::sleep(super::watch::QUIET).await;
            let _ = super::queue_scan(&db, id).await;
        });
    }
    if !away.is_empty() {
        bail!("{}", away.join("; "));
    }
    Ok(())
}
/// Откладывает файлы, которые ещё дописываются: полфильма в каталоге хуже, чем фильм минутой позже.
async fn settled(fresh: &mut Vec<(String, Found, Option<Uuid>)>) -> bool {
    let now = Utc::now().timestamp();
    let recent = |f: &Found| f.size == 0 || now - f.ctime < TOUCHED;
    if !fresh.iter().any(|x| recent(&x.1)) {
        return false;
    }
    tokio::time::sleep(LOOK_AGAIN).await;
    let had = fresh.len();
    fresh.retain(|(path, f, _)| {
        let same = || std::fs::metadata(path).is_ok_and(|m| (m.len() as i64, m.ctime()) == (f.size, f.ctime));
        !recent(f) || f.size > 0 && same()
    });
    fresh.len() < had
}
/// Папка медиатеки, где лежит файл, и путь внутри неё.
pub fn inner<'a>(folders: &'a [String], path: &'a str) -> (&'a str, &'a str) {
    let own =
        folders.iter().filter_map(|f| Some((f.as_str(), path.strip_prefix(f.as_str())?.strip_prefix('/')?))).max_by_key(|f| f.0.len());
    own.unwrap_or(("", path))
}
fn extra_kind(e: Extra) -> &'static str {
    match e {
        Extra::Trailer => "trailer",
        Extra::Behind => "behind",
        Extra::Deleted => "deleted",
        Extra::Featurette => "featurette",
        Extra::Interview => "interview",
        Extra::Short => "short",
        _ => "other",
    }
}

/// Что говорит о файле его путь. None — трейлер, проба и прочее не для каталога.
pub fn guess(rel: &str, hint: Hint, dict: &StudioDict) -> Option<serde_json::Value> {
    let (g, extra) = guess_any(rel, hint, dict);
    extra.is_none().then_some(g)
}
fn guess_any(rel: &str, hint: Hint, dict: &StudioDict) -> (serde_json::Value, Option<Extra>) {
    let p = parse_with(rel, hint, dict);
    (
        json!({
            "title": p.title, "altTitles": p.alt_titles, "year": p.year, "season": p.season,
            "episode": p.episodes.first(), "episodes": p.episodes, "absolute": p.absolute,
            "special": p.special.map(|s| format!("{s:?}").to_lowercase()), "episodeTitle": p.episode_title,
            "studio": p.studios.first(), "langs": p.langs, "forced": p.subs_only_forced, "height": p.height,
            "source": p.source, "edition": p.edition, "group": p.group, "confidence": p.confidence,
            "tmdb": p.ids.tmdb, "imdb": p.ids.imdb, "anilist": p.ids.anilist,
        }),
        p.extra,
    )
}

pub fn label(p: &Probe, guess: &serde_json::Value) -> String {
    let v = p.streams.iter().find(|s| s.kind == "video");
    if p.upscaled.is_some() {
        return crate::upscale::label(v.and_then(|v| v.width).unwrap_or(0), v.and_then(|v| v.height).unwrap_or(0));
    }
    let quality = v
        .map(|v| {
            // Кадр 1920×800 — это «1080p»: у широких фильмов смотрим на ширину
            let by_width = v.width.unwrap_or(0) * 9 / 16;
            let h = v.height.unwrap_or(0).max(by_width);
            match h {
                0 => String::new(),
                1..=420 => format!("{h}p"),
                421..=500 => "480p".into(),
                501..=620 => "576p".into(),
                621..=800 => "720p".into(),
                // 1600×900 — не 1080p, хотя ближе всего к нему
                861..=940 => "900p".into(),
                801..=1200 => "1080p".into(),
                1201..=1600 => "1440p".into(),
                1601..=2400 => "4K".into(),
                _ => "8K".into(),
            }
        })
        .unwrap_or_default();
    let hdr = v.and_then(|v| v.hdr).map(|h| match h {
        "dv" => "Dolby Vision",
        "hlg" => "HLG",
        _ => "HDR",
    });
    [Some(quality.as_str()), guess["source"].as_str(), hdr, guess["edition"].as_str()]
        .into_iter()
        .flatten()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

#[allow(clippy::too_many_arguments)]
async fn store(
    st: &AppState,
    library: Uuid,
    path: &str,
    f: &Found,
    file: Option<Uuid>,
    p: &Probe,
    error: Option<String>,
    guess: &serde_json::Value,
    dict: &StudioDict,
) -> anyhow::Result<Uuid> {
    let mut tx = st.db.begin().await?;
    let id = file.unwrap_or_else(Uuid::now_v7);
    let old: Option<(i64, DateTime<Utc>)> = sqlx::query_as("SELECT size_bytes, mtime FROM files WHERE id = $1 AND probe_error IS NULL")
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
    // Переименованный файл сохраняет анализ, отметки и сдвиги озвучки: содержимое то же
    let same = old == Some((f.size, f.mtime));
    sqlx::query(
        "INSERT INTO files (id, library_id, path, kind, size_bytes, mtime, guess, label, container, duration_ms, start_ms, bitrate, chapters, probe_error, extra, upscaled)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$16,$17)
         ON CONFLICT (id) DO UPDATE SET library_id = $2, kind = $4, extra = $16, path = $3, size_bytes = $5, mtime = $6, guess = $7, label = $8, container = $9, duration_ms = $10,
             start_ms = $11, bitrate = $12, chapters = $13, probe_error = $14, missing = false,
             upscaled = CASE WHEN $15 THEN files.upscaled ELSE $17 END,
             state = CASE WHEN files.manual THEN files.state ELSE 'unmatched' END,
             title_id = CASE WHEN files.manual THEN files.title_id END,
             analyzed_at = CASE WHEN $15 THEN files.analyzed_at END, keyframes = CASE WHEN $15 THEN files.keyframes END,
             storyboard = CASE WHEN $15 THEN files.storyboard END, markers_checked = $15 AND files.markers_checked,
             chapter_images = CASE WHEN $15 THEN files.chapter_images ELSE '{}' END, still_id = CASE WHEN $15 THEN files.still_id END",
    )
    .bind(id).bind(library).bind(path).bind(f.kind).bind(f.size).bind(f.mtime).bind(guess).bind(label(p, guess))
    .bind(&p.container).bind((p.duration_ms > 0).then_some(p.duration_ms)).bind(p.start_ms).bind(p.bitrate).bind(Json(&p.chapters)).bind(error).bind(same).bind(f.extra).bind(&p.upscaled)
    .execute(&mut *tx).await?;
    // Серии привяжет сопоставление. Если оно до файла не дойдёт, серия не должна казаться доступной
    sqlx::query("DELETE FROM file_episodes WHERE file_id = $1 AND NOT (SELECT manual FROM files WHERE id = $1)")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    if !same {
        sqlx::query("DELETE FROM tracks WHERE file_id = $1 AND NOT uploaded").bind(id).execute(&mut *tx).await?;
        sqlx::query("DELETE FROM markers WHERE file_id = $1").bind(id).execute(&mut *tx).await?;
        sqlx::query("DELETE FROM fingerprints WHERE file_id = $1").bind(id).execute(&mut *tx).await?;
        put_tracks(st, &mut tx, id, f.kind, path, &p.streams, guess, dict).await?;
    }
    tx.commit().await?;
    Ok(id)
}

/// Записывает дорожки файла. У тех, что уже были, номера сохраняются: на них ссылаются выбор человека и сдвиги.
#[allow(clippy::too_many_arguments)]
pub async fn put_tracks(
    st: &AppState,
    db: &mut sqlx::PgConnection,
    id: Uuid,
    kind: &str,
    path: &str,
    streams: &[Stream],
    guess: &serde_json::Value,
    dict: &StudioDict,
) -> anyhow::Result<()> {
    let own: Vec<&Stream> = streams.iter().filter(|s| kind != "audio" || s.kind != "video").collect();
    let idx: Vec<i32> = own.iter().map(|s| s.idx).collect();
    sqlx::query("DELETE FROM tracks WHERE file_id = $1 AND idx <> ALL($2) AND NOT uploaded").bind(id).bind(idx).execute(&mut *db).await?;
    for s in own {
        let info = track_info(s.title.as_deref(), s.lang.as_deref(), dict);
        // У отдельного файла студия и язык чаще написаны в пути, чем внутри
        let outer = matches!(kind, "audio" | "subtitle");
        let studio = info.studio.or_else(|| outer.then(|| guess["studio"].as_str().map(str::to_string)).flatten());
        let lang = info
            .lang
            .or_else(|| outer.then(|| guess["langs"][0].as_str().map(str::to_string)).flatten())
            .or_else(|| (outer && (studio.is_some() || super::cyrillic(path))).then(|| "ru".to_string()));
        let studio = match studio.filter(|_| s.kind == "audio") {
            Some(n) => Some(studio_id(&st.db, &n).await?),
            None => None,
        };
        sqlx::query(
            "INSERT INTO tracks (file_id, idx, kind, codec, profile, lang, title, studio_id, dub_type, channels, sample_rate, bitrate, start_ms, width, height, fps, pix_fmt, hdr, level, is_default, forced, sdh, commentary, color)
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20,$21,$22,$23,$24)
             ON CONFLICT (file_id, idx) DO UPDATE SET kind = $3, codec = $4, profile = $5, lang = $6, title = $7, studio_id = $8, dub_type = $9, channels = $10, sample_rate = $11,
                 bitrate = $12, start_ms = $13, width = $14, height = $15, fps = $16, pix_fmt = $17, hdr = $18, level = $19, is_default = $20, forced = $21, sdh = $22, commentary = $23, color = $24",
        )
        .bind(id).bind(s.idx).bind(s.kind).bind(&s.codec).bind(&s.profile).bind(lang).bind(&s.title).bind(studio).bind(info.dub_type.as_str())
        .bind(s.channels).bind(s.sample_rate).bind(s.bitrate).bind(s.start_ms).bind(s.width).bind(s.height).bind(s.fps).bind(&s.pix_fmt).bind(s.hdr).bind(s.level)
        .bind(s.default).bind(s.forced || info.forced || (outer && guess["forced"] == true)).bind(s.sdh || info.sdh).bind(s.commentary || info.commentary).bind(&s.color)
        .execute(&mut *db).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn walk_skips_noise() {
        let d = tempfile::tempdir().unwrap();
        for f in ["Фильм/a.mkv", "Фильм/Rus Sound/a.mka", "Фильм/readme.txt", ".hidden/b.mkv", "@eaDir/c.mkv", "Фильм/.d.mkv"]
        {
            let p = d.path().join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, b"x").unwrap();
        }
        std::os::unix::fs::symlink(d.path(), d.path().join("Фильм/loop")).unwrap();
        let found: Vec<_> = walk(d.path()).unwrap().files.into_iter().map(|f| f.kind).collect();
        assert_eq!(found, ["audio", "video"]);
    }

    #[test]
    fn dead_link_is_not_an_empty_folder() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("a.mkv"), b"x").unwrap();
        std::os::unix::fs::symlink("/нет/такого/диска", d.path().join("диск")).unwrap();
        let w = walk(d.path()).unwrap();
        assert_eq!((w.files.len(), w.broken), (1, vec![d.path().join("диск")]));
        assert!(walk(&d.path().join("нет")).is_err());
    }

    #[tokio::test]
    async fn half_written_file_waits() {
        let d = tempfile::tempdir().unwrap();
        let (done, going) = (d.path().join("a.mkv"), d.path().join("b.mkv"));
        std::fs::write(&done, b"x").unwrap();
        std::fs::write(&going, b"x").unwrap();
        std::fs::write(d.path().join("c.mkv"), b"").unwrap();
        let mut fresh: Vec<_> =
            walk(d.path()).unwrap().files.into_iter().map(|f| (f.path.to_string_lossy().into_owned(), f, None)).collect();
        let writer = async {
            tokio::time::sleep(LOOK_AGAIN / 2).await;
            std::fs::write(&going, b"xx").unwrap();
        };
        let (later, ()) = tokio::join!(settled(&mut fresh), writer);
        assert!(later);
        assert_eq!(fresh.iter().map(|f| f.0.as_str()).collect::<Vec<_>>(), [done.to_str().unwrap()]);
    }

    #[test]
    fn nearest_folder_owns_the_file() {
        let folders = ["/m/a".to_string(), "/m/b".into()];
        assert_eq!(inner(&folders, "/m/b/Фильм/1.mkv"), ("/m/b", "Фильм/1.mkv"));
        assert_eq!(inner(&folders, "/m/bc/1.mkv"), ("", "/m/bc/1.mkv"));
    }

    #[test]
    fn wide_movie_is_1080p() {
        let p = Probe {
            streams: vec![Stream { kind: "video", width: Some(1920), height: Some(800), hdr: Some("hdr10"), ..Stream::default() }],
            ..Probe::default()
        };
        assert_eq!(label(&p, &json!({"source": "BluRay"})), "1080p BluRay HDR");
        let of = |w, h| {
            label(
                &Probe {
                    streams: vec![Stream { kind: "video", width: Some(w), height: Some(h), ..Stream::default() }],
                    ..Probe::default()
                },
                &json!({}),
            )
        };
        assert_eq!(
            [(1600, 900), (1600, 672), (1920, 1080), (1440, 1080), (1280, 720)].map(|(w, h)| of(w, h)),
            ["900p", "900p", "1080p", "1080p", "720p"]
        );
    }
}
