//! Резервная копия: люди, просмотры, списки, каталог и настройки — всё из базы, кроме того, что сервер соберёт заново.
//!
//! Файл зашифрован ключом сервера целиком. Копию скачивает администратор, а история просмотров — личное: она не
//! должна открываться ему в обход настройки. Поэтому и восстановить копию можно только с тем же `DALYCINEMA_SECRET_KEY`.
//!
//! Устройство файла: `MAGIC`, 16 байт номера копии и куски «длина, шифротекст». Внутри куска — сжатый JSON:
//! сначала [`Head`], потом строки таблиц, в конце — [`Tail`]. Место куска входит в шифр: переставить, выкинуть
//! или обрезать нельзя.

use std::{
    collections::HashSet,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
};

use anyhow::{Context, bail, ensure};
use chrono::{DateTime, Utc};
use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use futures_util::TryStreamExt;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::value::RawValue;
use sqlx::{AssertSqlSafe, PgConnection, PgPool};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use uuid::Uuid;

use crate::{AppState, Config, MIGRATOR, crypto::Vault, error::AppResult};

const MAGIC: &[u8] = b"DALYCINEMA-BACKUP-1\n";
const KEEP: usize = 7;
const CHUNK: usize = 4 << 20;
/// Больше куска не бывает и с самой длинной строкой: защита от испорченного файла
const MAX_CHUNK: usize = 1 << 30;
/// Входы не переносятся: на новом сервере люди войдут заново. Остальное — очередь, следы и то, что считается само.
const SKIP: [&str; 26] = [
    "_sqlx_migrations",
    "sessions",
    "device_codes",
    "login_links",
    "jobs",
    "fingerprints",
    "notifications",
    "push_devices",
    "push_queue",
    "plugin_log",
    "plugin_ticks",
    "plugin_abilities",
    "plugin_watching",
    "schedule",
    "universe",
    "universe_asked",
    "meanings",
    "flows",
    "flow_lines",
    "anime_cache",
    "anime_seasons",
    "anime_imports",
    "premieres",
    "looks",
    "look_links",
    "offline",
];

#[derive(Serialize, Deserialize)]
struct Head {
    at: DateTime<Utc>,
    version: String,
    migration: i64,
}
#[derive(Deserialize)]
struct Rows {
    table: String,
    rows: Box<RawValue>,
}
#[derive(Serialize, Deserialize)]
struct Tail {
    end: u64,
}

fn dir(data: &Path) -> PathBuf {
    data.join("backups")
}
fn place(id: Uuid, n: u64) -> String {
    format!("backup:{id}:{n}")
}
fn migration() -> i64 {
    MIGRATOR.iter().map(|m| m.version).max().unwrap_or(0)
}

/// Копии, новые — первыми.
async fn files(data: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut all = Vec::new();
    let mut list = match tokio::fs::read_dir(dir(data)).await {
        Ok(l) => l,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(all),
        Err(e) => return Err(e),
    };
    while let Some(f) = list.next_entry().await? {
        if f.file_name().to_string_lossy().ends_with(".dcbackup") {
            all.push(f.path());
        }
    }
    // Время в имени: порядок имён — порядок копий
    all.sort_unstable_by(|a, b| b.cmp(a));
    Ok(all)
}
pub async fn latest(st: &AppState) -> std::io::Result<Option<PathBuf>> {
    Ok(files(&st.config.data_dir).await?.into_iter().next())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct State {
    pub at: Option<DateTime<Utc>>,
    size_bytes: Option<u64>,
    pub state: &'static str,
    pub error: Option<String>,
}
pub async fn state(st: &AppState) -> AppResult<State> {
    let file = match latest(st).await? {
        Some(p) => tokio::fs::metadata(p).await.ok(),
        None => None,
    };
    let error: Option<String> = sqlx::query_scalar::<_, Option<String>>("SELECT last_error FROM schedule WHERE key = 'backup'")
        .fetch_optional(&st.db)
        .await?
        .flatten();
    let state = match (&file, &error) {
        _ if st.schedule.running("backup") => "running",
        (_, Some(_)) => "error",
        (Some(_), None) => "ok",
        (None, None) => "none",
    };
    Ok(State { at: file.as_ref().and_then(|f| f.modified().ok()).map(Into::into), size_bytes: file.map(|f| f.len()), state, error })
}

// ─── Создание ───

struct Writer {
    file: tokio::fs::File,
    vault: Arc<Vault>,
    id: Uuid,
    n: u64,
}
impl Writer {
    async fn put(&mut self, data: Vec<u8>) -> anyhow::Result<()> {
        let (vault, place) = (self.vault.clone(), place(self.id, self.n));
        self.n += 1;
        let sealed = tokio::task::spawn_blocking(move || {
            let mut gz = GzEncoder::new(Vec::new(), Compression::fast());
            gz.write_all(&data)?;
            vault.seal_bytes(&place, gz.finish()?)
        })
        .await??;
        self.file.write_u32(u32::try_from(sealed.len())?).await?;
        self.file.write_all(&sealed).await?;
        Ok(())
    }
}

pub async fn make(st: &AppState) -> anyhow::Result<()> {
    let folder = dir(&st.config.data_dir);
    tokio::fs::create_dir_all(&folder).await?;
    let now = Utc::now();
    let path = folder.join(format!("dalycinema-{}.dcbackup", now.format("%Y%m%d-%H%M%S%3f")));
    let tmp = path.with_extension("tmp");
    let done = write(st, &tmp, now).await;
    if let Err(e) = done {
        let _ = tokio::fs::remove_file(&tmp).await;
        return Err(e);
    }
    tokio::fs::rename(&tmp, &path).await?;
    for old in files(&st.config.data_dir).await?.into_iter().skip(KEEP) {
        tokio::fs::remove_file(old).await?;
    }
    let size = tokio::fs::metadata(&path).await?.len();
    tracing::info!(size, "backup is ready");
    Ok(())
}

async fn write(st: &AppState, path: &Path, at: DateTime<Utc>) -> anyhow::Result<()> {
    let mut open = tokio::fs::OpenOptions::new();
    open.write(true).create(true).truncate(true);
    #[cfg(unix)]
    open.mode(0o600);
    let mut out = Writer { file: open.open(path).await?, vault: st.vault.clone(), id: Uuid::new_v4(), n: 0 };
    out.file.write_all(MAGIC).await?;
    out.file.write_all(out.id.as_bytes()).await?;
    let head = Head { at, version: env!("CARGO_PKG_VERSION").into(), migration: migration() };
    out.put(serde_json::to_vec(&head)?).await?;
    // Все таблицы — на один и тот же миг: иначе строка сослалась бы на то, чего в копии нет
    let mut tx = st.db.begin_with("BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY").await?;
    for table in tables(&mut tx).await? {
        let start = format!("{{\"table\":{},\"rows\":[", serde_json::to_string(&table)?).into_bytes();
        let mut chunk = start.clone();
        let sql = format!("SELECT to_json(t)::text FROM \"{table}\" t");
        let mut rows = sqlx::query_scalar::<_, String>(AssertSqlSafe(sql)).fetch(&mut *tx);
        while let Some(row) = rows.try_next().await? {
            if chunk.len() > start.len() {
                chunk.push(b',');
            }
            chunk.extend_from_slice(row.as_bytes());
            if chunk.len() > CHUNK {
                chunk.extend_from_slice(b"]}");
                out.put(std::mem::replace(&mut chunk, start.clone())).await?;
            }
        }
        if chunk.len() > start.len() {
            chunk.extend_from_slice(b"]}");
            out.put(chunk).await?;
        }
    }
    tx.commit().await?;
    let end = out.n;
    out.put(serde_json::to_vec(&Tail { end })?).await?;
    out.file.sync_all().await?;
    Ok(())
}
/// Новая таблица попадает в копию сама.
async fn tables(db: &mut PgConnection) -> sqlx::Result<Vec<String>> {
    sqlx::query_scalar("SELECT tablename::text FROM pg_tables WHERE schemaname = 'public' AND tablename <> ALL($1) ORDER BY tablename")
        .bind(SKIP.map(String::from).to_vec())
        .fetch_all(db)
        .await
}

// ─── Восстановление ───

struct Reader {
    file: tokio::io::BufReader<tokio::fs::File>,
    vault: Vault,
    id: Uuid,
    n: u64,
}
impl Reader {
    async fn open(path: &Path, vault: Vault) -> anyhow::Result<Self> {
        let mut file = tokio::io::BufReader::new(tokio::fs::File::open(path).await.with_context(|| format!("open {}", path.display()))?);
        let mut magic = [0; MAGIC.len()];
        file.read_exact(&mut magic).await.context("the file is too short")?;
        ensure!(magic == *MAGIC, "this is not a DalyCinema backup");
        let mut id = [0; 16];
        file.read_exact(&mut id).await.context("the file is too short")?;
        Ok(Self { file, vault, id: Uuid::from_bytes(id), n: 0 })
    }
    async fn next(&mut self) -> anyhow::Result<Vec<u8>> {
        let len = self.file.read_u32().await.context("the backup is cut short")? as usize;
        ensure!(len <= MAX_CHUNK, "the backup is damaged");
        let mut sealed = vec![0; len];
        self.file.read_exact(&mut sealed).await.context("the backup is cut short")?;
        let packed = self.vault.open_bytes(&place(self.id, self.n), sealed).with_context(|| match self.n {
            0 => "cannot open the backup: DALYCINEMA_SECRET_KEY must be the same as on the server that made it",
            _ => "the backup is damaged",
        })?;
        self.n += 1;
        let mut data = Vec::new();
        GzDecoder::new(&packed[..]).read_to_end(&mut data)?;
        Ok(data)
    }
}
fn read<T: DeserializeOwned>(data: &[u8]) -> anyhow::Result<T> {
    serde_json::from_slice(data).context("the backup is damaged")
}

/// `dalycinema restore <файл> [--replace]`. Сервер на это время остановлен.
pub async fn restore(db: &PgPool, config: &Config, args: &[String]) -> anyhow::Result<()> {
    let replace = args.iter().any(|a| a == "--replace");
    let files: Vec<&String> = args.iter().filter(|a| *a != "--replace").collect();
    let [file] = files[..] else { bail!("usage: dalycinema restore <file> [--replace]") };
    let mut from = Reader::open(Path::new(file), Vault::new(&config.secret_key)?).await?;
    let head: Head = read(&from.next().await?)?;
    ensure!(head.migration <= migration(), "the backup is made by a newer version ({}): update the server first", head.version);
    let busy: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users)").fetch_one(db).await?;
    ensure!(replace || !busy, "the database is not empty: add --replace to erase it and restore the backup");

    let mut tx = db.begin().await?;
    let known: HashSet<String> = tables(&mut tx).await?.into_iter().collect();
    let all: Vec<String> =
        sqlx::query_scalar("SELECT format('%I', tablename) FROM pg_tables WHERE schemaname = 'public' AND tablename <> '_sqlx_migrations'")
            .fetch_all(&mut *tx)
            .await?;
    // Строки ссылаются друг на друга по кругу: связи проверяются в конце, когда на месте уже все
    let links: Vec<(String, String)> = sqlx::query_as(
        "SELECT conrelid::regclass::text, format('%I', conname) FROM pg_constraint WHERE contype = 'f' AND connamespace = 'public'::regnamespace AND NOT condeferrable",
    )
    .fetch_all(&mut *tx)
    .await?;
    for (table, link) in &links {
        run(&mut tx, format!("ALTER TABLE {table} ALTER CONSTRAINT {link} DEFERRABLE INITIALLY DEFERRED")).await?;
    }
    run(&mut tx, format!("TRUNCATE {}", all.join(", "))).await?;
    let mut rows = 0;
    loop {
        let n = from.n;
        let data = from.next().await?;
        if let Ok(Tail { end }) = serde_json::from_slice(&data) {
            ensure!(end == n, "the backup is damaged");
            break;
        }
        let part: Rows = read(&data)?;
        // Таблицу могли убрать в новой версии
        if known.contains(&part.table) {
            rows += fill(&mut tx, &part.table, part.rows.get()).await.with_context(|| format!("restore {}", part.table))?;
        }
    }
    run(&mut tx, "SET CONSTRAINTS ALL IMMEDIATE".into()).await.context("the backup does not agree with itself")?;
    for (table, link) in &links {
        run(&mut tx, format!("ALTER TABLE {table} ALTER CONSTRAINT {link} NOT DEFERRABLE")).await?;
    }
    let counters: Vec<(String, String)> = sqlx::query_as(
        "SELECT table_name::text, column_name::text FROM information_schema.columns WHERE table_schema = 'public' AND is_identity = 'YES'",
    )
    .fetch_all(&mut *tx)
    .await?;
    for (table, column) in counters {
        run(
            &mut tx,
            format!(
                "SELECT setval(pg_get_serial_sequence('\"{table}\"', '{column}'), greatest((SELECT max(\"{column}\") FROM \"{table}\"), 1))"
            ),
        )
        .await?;
    }
    forget_files(&mut tx, &config.data_dir).await?;
    tx.commit().await?;
    tracing::info!(rows, made = %head.at, "backup is restored: start the server");
    Ok(())
}
async fn run(db: &mut PgConnection, sql: String) -> sqlx::Result<()> {
    sqlx::query(AssertSqlSafe(sql)).execute(db).await.map(drop)
}
async fn fill(db: &mut PgConnection, table: &str, rows: &str) -> anyhow::Result<u64> {
    // Столбцы новее копии остаются со своими значениями по умолчанию, вычисляемые база посчитает сама
    let columns: Vec<String> = sqlx::query_scalar(
        "SELECT format('%I', column_name) FROM information_schema.columns WHERE table_schema = 'public' AND table_name = $1 AND is_generated = 'NEVER'
            AND column_name IN (SELECT json_object_keys($2::json -> 0))",
    )
    .bind(table)
    .bind(rows)
    .fetch_all(&mut *db)
    .await?;
    let columns = columns.join(", ");
    let sql = format!(
        "INSERT INTO \"{table}\" ({columns}) OVERRIDING SYSTEM VALUE SELECT {columns} FROM json_populate_recordset(NULL::\"{table}\", $1::json)"
    );
    Ok(sqlx::query(AssertSqlSafe(sql)).bind(rows).execute(db).await?.rows_affected())
}
/// Картинок и превью в копии нет: чего нет и на диске, сервер скачает и сделает снова.
async fn forget_files(db: &mut PgConnection, data: &Path) -> anyhow::Result<()> {
    let gone = |rows: Vec<(Uuid, String)>, path: fn(&Path, Uuid, &str) -> PathBuf| -> Vec<Uuid> {
        rows.into_iter().filter(|(id, x)| !path(data, *id, x).exists()).map(|r| r.0).collect()
    };
    let images = sqlx::query_as("SELECT id, ext FROM images WHERE ext IS NOT NULL").fetch_all(&mut *db).await?;
    let images = gone(images, |d, id, ext| d.join("images").join(format!("{id}.{ext}")));
    sqlx::query("UPDATE images SET ext = NULL WHERE id = ANY($1)").bind(images).execute(&mut *db).await?;
    let boards = sqlx::query_as("SELECT id, '' FROM files WHERE storyboard IS NOT NULL").fetch_all(&mut *db).await?;
    let boards = gone(boards, |d, id, _| d.join("boards").join(id.to_string()));
    sqlx::query("UPDATE files SET storyboard = NULL WHERE id = ANY($1)").bind(&boards).execute(&mut *db).await?;
    sqlx::query(
        "INSERT INTO jobs (kind, key, label) SELECT 'prepare', id::text, 'Подготовка: ' || regexp_replace(path, '^.*/', '') FROM files WHERE id = ANY($1)",
    )
    .bind(boards)
    .execute(db)
    .await?;
    Ok(())
}
