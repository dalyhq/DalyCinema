//! Отпечатки звука и отметки опенингов, эндингов и титров.

use std::{path::Path, process::Stdio, time::Duration};

use anyhow::Context;
use dalycinema_markers::{
    BlackRange, Chapter, Config, EpisodeAudio, Fingerprinter, Found, credits_from_black, detect as find, from_chapters, merge,
};
use serde_json::json;
use sqlx::{PgPool, types::Json};
use tokio::io::AsyncReadExt;
use uuid::Uuid;

use crate::{
    AppState,
    jobs::{self, New},
    media::probe::{self, command, input},
    plugins,
};

/// Меняется вместе с алгоритмом: старые отпечатки пересчитаются
const VERSION: i32 = 1;
const HEAD_MS: i64 = 600_000;
const TAIL_MS: i64 = 480_000;

async fn print(path: &str, stream: i32, from_ms: i64, len_ms: i64) -> anyhow::Result<Vec<u32>> {
    let mut c = command("ffmpeg");
    c.args(["-v", "error", "-nostdin", "-threads", "1"]);
    if from_ms > 0 {
        c.args(["-ss", &format!("{:.3}", from_ms as f64 / 1000.0)]);
    }
    c.args(["-t", &format!("{:.3}", len_ms as f64 / 1000.0)]).arg("-i").arg(input(Path::new(path)));
    c.args(["-map", &format!("0:{stream}"), "-ac", "1", "-ar", "11025", "-f", "s16le", "pipe:1"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = c.spawn().context("cannot start ffmpeg")?;
    let mut out = child.stdout.take().context("no stdout")?;
    let mut pcm = Vec::new();
    tokio::time::timeout(Duration::from_secs(900), out.read_to_end(&mut pcm)).await.context("fingerprint timed out")??;
    child.wait().await?;
    Ok(tokio::task::spawn_blocking(move || {
        let mut f = Fingerprinter::new();
        for chunk in pcm.chunks(1 << 16) {
            let samples: Vec<i16> = chunk.as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b)).collect();
            f.push(&samples);
        }
        f.finish()
    })
    .await?)
}

fn pack(v: &[u32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}
fn unpack(b: &[u8]) -> Vec<u32> {
    b.as_chunks::<4>().0.iter().map(|c| u32::from_le_bytes(*c)).collect()
}

pub async fn fingerprint(st: &AppState, id: Uuid) -> anyhow::Result<()> {
    let row: Option<(String, Option<Uuid>, i64, Option<i32>)> = sqlx::query_as(
        "SELECT f.path, f.title_id, coalesce(f.duration_ms, 0), (SELECT e.season FROM file_episodes fe JOIN episodes e ON e.id = fe.episode_id WHERE fe.file_id = f.id LIMIT 1)
         FROM files f WHERE f.id = $1 AND NOT f.missing AND f.kind = 'video'",
    ).bind(id).fetch_optional(&st.db).await?;
    let Some((path, Some(title), duration, season)) = row else { return Ok(()) };
    let Some(season) = season else { return movie(st, id, &path, duration).await };
    let done: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM fingerprints WHERE file_id = $1 AND version = $2)")
        .bind(id)
        .bind(VERSION)
        .fetch_one(&st.db)
        .await?;
    if !done && duration > 60_000 {
        // Сравнивать лучше одну и ту же дорожку: оригинал, если он есть в каждой серии
        let stream: Option<i32> = sqlx::query_scalar(
            "SELECT t.idx FROM tracks t JOIN files f ON f.id = t.file_id JOIN titles x ON x.id = f.title_id WHERE t.file_id = $1 AND t.kind = 'audio' AND NOT t.commentary
             ORDER BY (t.lang IS NOT DISTINCT FROM coalesce(x.original_lang, CASE WHEN x.anime THEN 'ja' END)) DESC, t.idx LIMIT 1",
        ).bind(id).fetch_optional(&st.db).await?;
        if let Some(stream) = stream {
            let tail_at = (duration - TAIL_MS).max(0);
            let head = print(&path, stream, 0, HEAD_MS.min(duration)).await?;
            let tail = print(&path, stream, tail_at, TAIL_MS).await?;
            sqlx::query("INSERT INTO fingerprints (file_id, version, head, tail, tail_offset_ms) VALUES ($1,$2,$3,$4,$5) ON CONFLICT (file_id) DO UPDATE SET version = $2, head = $3, tail = $4, tail_offset_ms = $5")
                .bind(id).bind(VERSION).bind(pack(&head)).bind(pack(&tail)).bind(tail_at).execute(&st.db).await?;
        }
    }
    let name: String = sqlx::query_scalar("SELECT title FROM titles WHERE id = $1").bind(title).fetch_one(&st.db).await?;
    // Приоритет ниже, чем у отпечатков: сравнение начнётся, когда готов весь сезон
    jobs::enqueue(
        &st.db,
        New {
            kind: "markers",
            key: format!("{title}:{season}"),
            label: format!("Отметки: {name}, сезон {season}"),
            priority: 1,
            payload: json!({}),
        },
    )
    .await?;
    Ok(())
}

pub async fn queue(db: &PgPool, file: Uuid) -> sqlx::Result<()> {
    let path: String = sqlx::query_scalar("SELECT path FROM files WHERE id = $1").bind(file).fetch_one(db).await?;
    let label = format!("Поиск опенинга: {}", super::file_name(&path));
    jobs::enqueue(db, New { kind: "fingerprint", key: file.to_string(), label, priority: 2, payload: json!({}) }).await
}

fn chapters(list: Vec<probe::Chapter>, duration: i64) -> Vec<Found> {
    let list: Vec<Chapter> = list.into_iter().map(|c| Chapter { title: c.title, start_ms: c.start_ms, end_ms: c.end_ms }).collect();
    from_chapters(&list, duration)
}

/// Отметки из глав: их видно сразу, ещё до того, как файл скачан целиком.
pub async fn from_file(st: &AppState, id: Uuid, list: Vec<probe::Chapter>, duration: i64) -> anyhow::Result<()> {
    save(st, id, merge(chapters(list, duration))).await
}

/// Титры фильма: по главам, иначе по чёрному кадру перед ними.
async fn movie(st: &AppState, id: Uuid, path: &str, duration: i64) -> anyhow::Result<()> {
    let Json(list): Json<Vec<probe::Chapter>> =
        sqlx::query_scalar("SELECT chapters FROM files WHERE id = $1").bind(id).fetch_one(&st.db).await?;
    let mut found = chapters(list, duration);
    if found.is_empty() && duration > 20 * 60_000 {
        let from = duration * 85 / 100;
        let mut c = command("ffmpeg");
        c.args(["-v", "info", "-nostats", "-nostdin", "-threads", "2", "-ss", &format!("{:.3}", from as f64 / 1000.0)])
            .arg("-i")
            .arg(input(Path::new(path)));
        c.args(["-map", "0:V:0", "-vf", "scale=320:-2,blackdetect=d=0.4:pix_th=0.10", "-f", "null", "-"])
            .stderr(Stdio::piped())
            .stdout(Stdio::null());
        let out = tokio::time::timeout(Duration::from_secs(1800), c.output()).await.context("blackdetect timed out")??;
        found.extend(credits_from_black(&parse_black(&String::from_utf8_lossy(&out.stderr), from), duration));
    }
    save(st, id, merge(found)).await?;
    plugins::fill_markers(st, id).await
}

fn parse_black(log: &str, from: i64) -> Vec<BlackRange> {
    log.lines()
        .filter_map(|l| {
            let value = |k: &str| l.split_once(k)?.1.split_whitespace().next()?.parse::<f64>().ok();
            Some(BlackRange {
                start_ms: from + (value("black_start:")? * 1000.0) as i64,
                end_ms: from + (value("black_end:")? * 1000.0) as i64,
            })
        })
        .collect()
}

async fn save(st: &AppState, file: Uuid, found: Vec<Found>) -> anyhow::Result<()> {
    let mut tx = st.db.begin().await?;
    // Человек уже проверил отметки, даже если удалил все: файл больше не трогаем
    let manual: bool = sqlx::query_scalar("SELECT markers_checked FROM files WHERE id = $1").bind(file).fetch_one(&mut *tx).await?;
    if manual {
        return Ok(());
    }
    sqlx::query("DELETE FROM markers WHERE file_id = $1").bind(file).execute(&mut *tx).await?;
    for f in found.iter().filter(|f| f.end_ms > f.start_ms) {
        sqlx::query("INSERT INTO markers (file_id, type, start_ms, end_ms, confidence, source) VALUES ($1,$2,$3,$4,$5,$6)")
            .bind(file)
            .bind(f.kind.as_str())
            .bind(f.start_ms.max(0))
            .bind(f.end_ms)
            .bind(f.confidence)
            .bind(f.source.as_str())
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(())
}

#[derive(sqlx::FromRow)]
struct Print {
    id: Uuid,
    duration_ms: i64,
    chapters: Json<Vec<probe::Chapter>>,
    head: Option<Vec<u8>>,
    tail: Option<Vec<u8>>,
    tail_offset_ms: Option<i64>,
}

pub async fn detect(st: &AppState, title: Uuid, season: Option<i32>) -> anyhow::Result<()> {
    let rows: Vec<Print> = sqlx::query_as(
        "SELECT DISTINCT ON (f.id) f.id, coalesce(f.duration_ms, 0) AS duration_ms, f.chapters, p.head, p.tail, p.tail_offset_ms
         FROM files f JOIN file_episodes fe ON fe.file_id = f.id JOIN episodes e ON e.id = fe.episode_id LEFT JOIN fingerprints p ON p.file_id = f.id
         WHERE f.title_id = $1 AND f.kind = 'video' AND f.upscaled IS NULL AND NOT f.missing AND ($2::int IS NULL OR e.season = $2) ORDER BY f.id",
    ).bind(title).bind(season).fetch_all(&st.db).await?;
    let audio: Vec<EpisodeAudio> = rows
        .iter()
        .enumerate()
        .map(|(i, r)| EpisodeAudio {
            id: i,
            duration_ms: r.duration_ms,
            head: unpack(r.head.as_deref().unwrap_or(&[])),
            head_offset_ms: 0,
            tail: unpack(r.tail.as_deref().unwrap_or(&[])),
            tail_offset_ms: r.tail_offset_ms.unwrap_or(0),
        })
        .collect();
    let found = tokio::task::spawn_blocking(move || find(&audio, &Config::default())).await?;
    for (i, r) in rows.into_iter().enumerate() {
        let mut all = chapters(r.chapters.0, r.duration_ms);
        // Главы не знают, чей это файл
        all.iter_mut().for_each(|f| f.id = i);
        all.extend(found.iter().filter(|f| f.id == i).cloned());
        save(st, r.id, merge(all)).await?;
        plugins::fill_markers(st, r.id).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn black_log_and_packing() {
        let log = "[blackdetect @ 0x1] black_start:12.5 black_end:13.25 black_duration:0.75\nframe=1";
        let b = parse_black(log, 1000);
        assert_eq!((b.len(), b[0].start_ms, b[0].end_ms), (1, 13_500, 14_250));
        assert_eq!(unpack(&pack(&[1, u32::MAX])), [1, u32::MAX]);
    }
}
