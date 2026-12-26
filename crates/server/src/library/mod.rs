//! Медиатека: сканирование папок, сопоставление, метаданные и анализ файлов.

pub mod analyze;
pub mod anime;
pub mod cleanup;
pub mod disk;
pub mod follow;
pub mod frames;
pub mod heading;
pub mod inside;
pub mod lists;
pub mod looks;
pub mod markers;
pub mod matching;
pub mod meaning;
pub mod network;
pub mod nfo;
pub mod nfo_write;
pub mod options;
pub mod premieres;
pub mod recommend;
pub mod refresh;
pub mod releases;
pub mod scan;
pub mod spelling;
pub mod streaming;
pub mod subs_auto;
pub mod taste;
pub mod themes;
pub mod universe;
pub mod upkeep;
pub mod watch;
pub mod watching;

use std::path::PathBuf;

use anyhow::Context;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    AppState,
    jobs::{self, Job, New},
};

pub async fn run_job(st: &AppState, job: &Job) -> anyhow::Result<()> {
    let id = || Uuid::parse_str(job.key.split(':').next().unwrap_or("")).context("bad job key");
    match job.kind.as_str() {
        "scan" => scan::library(st, id()?, job.id).await,
        "metadata" => refresh::title(st, id()?, &job.payload).await,
        "prepare" => analyze::prepare(st, id()?).await,
        "nfo" => nfo_write::title(st, id()?).await,
        "chapters" => analyze::chapter_images(st, id()?).await,
        "subtitles" => upkeep::subtitles(st, id()?).await,
        "storyboard" => analyze::storyboard(st, id()?).await,
        "fingerprint" => markers::fingerprint(st, id()?).await,
        "markers" => markers::detect(st, id()?, job.key.split(':').nth(1).and_then(|s| s.parse().ok())).await,
        "offline" => crate::offline::make(st, job).await,
        crate::upscale::KIND => crate::upscale::make(st, job).await,
        "anime-import" => lists::run(st, id()?, &job.payload).await,
        other => anyhow::bail!("unknown job kind {other}"),
    }
}

pub async fn queue_scan(db: &PgPool, library: Uuid) -> sqlx::Result<()> {
    let name: String = sqlx::query_scalar("SELECT name FROM libraries WHERE id = $1").bind(library).fetch_one(db).await?;
    jobs::enqueue(
        db,
        New { kind: "scan", key: library.to_string(), label: format!("Поиск файлов: {name}"), priority: 10, payload: json!({}) },
    )
    .await
}

pub async fn queue_metadata(db: &PgPool, title: Uuid, payload: serde_json::Value) -> sqlx::Result<()> {
    let name: String = sqlx::query_scalar("SELECT title FROM titles WHERE id = $1").bind(title).fetch_one(db).await?;
    jobs::enqueue(db, New { kind: "metadata", key: title.to_string(), label: format!("Описание: {name}"), priority: 8, payload }).await
}

pub async fn queue_prepare(db: &PgPool, file: Uuid, name: &str) -> sqlx::Result<()> {
    jobs::enqueue(db, New { kind: "prepare", key: file.to_string(), label: format!("Подготовка: {name}"), priority: 5, payload: json!({}) })
        .await
}

/// Сколько свободно там, где теснее всего.
pub async fn free_space(paths: Vec<PathBuf>) -> anyhow::Result<Option<u64>> {
    Ok(tokio::task::spawn_blocking(move || {
        let disks = sysinfo::Disks::new_with_refreshed_list().ok()?;
        let free = |p: &PathBuf| {
            let p = std::fs::canonicalize(p).ok()?;
            let own = disks.iter().filter(|d| p.starts_with(d.mount_point())).max_by_key(|d| d.mount_point().as_os_str().len())?;
            Some(own.available_space())
        };
        paths.iter().filter_map(free).min()
    })
    .await?)
}

pub fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// Дорожка с кириллицей в названии почти наверняка от русскоязычного релиза.
pub fn cyrillic(s: &str) -> bool {
    s.chars().any(|c| ('а'..='я').contains(&c.to_lowercase().next().unwrap_or(c)) || c == 'ё')
}
