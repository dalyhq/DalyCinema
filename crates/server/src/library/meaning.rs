//! Смысл описаний: скачивание модели, подсчёт векторов в фоне и память, которую она занимает.
//!
//! Всем владеет один цикл: скачать → посчитать изменившееся → отпустить память, когда моделью давно не пользовались.
//! Просмотр важнее: пока идёт перекодирование, счёт стоит, а в остальное время — один поток с передышками.

use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};

use anyhow::{Context, ensure};
use dalycinema_meaning::{Meaning, Text};
use serde::Serialize;
use serde_json::{Value, json};
use tokio::{sync::Notify, task::JoinHandle};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::free_space;
use crate::{AppState, download};

struct File {
    /// Как лежит у источника и как у нас
    path: &'static str,
    name: &'static str,
    size: u64,
    sha256: &'static str,
}
/// Коммит закреплён: по этому адресу всегда те же байты, и сумма это проверяет.
const HOME: &str = "/intfloat/multilingual-e5-small/resolve/614241f622f53c4eeff9890bdc4f31cfecc418b3";
const FILES: [File; 2] = [
    File {
        path: "tokenizer.json",
        name: "tokenizer.json",
        size: 17_082_730,
        sha256: "0b44a9d7b51c3c62626640cda0e2c2f70fdacdc25bbbd68038369d14ebdf4c39",
    },
    File {
        path: "onnx/model_qint8_avx512_vnni.onnx",
        name: "model.onnx",
        size: 118_346_824,
        sha256: "dd476dd0c2514e9b9be83aeb3853fac0763e0bdf4a71645407587d77c48a2d88",
    },
];
pub const NAME: &str = "multilingual-e5-small";
pub const LICENSE: &str = "MIT";
pub const SOURCE: &str = "https://huggingface.co/intfloat/multilingual-e5-small";
/// Модель и вид текста: изменилось одно из них — векторы считаются заново.
const VERSION: &str = "multilingual-e5-small@614241f622/1";

/// Столько ждём следующего куска: тишина дольше — обрыв
/// Память модели — сотни мегабайт: столько без дела она её держит
const IDLE: Duration = Duration::from_secs(600);
const TICK: Duration = Duration::from_secs(60);
/// Изменившиеся описания ищем и без подсказки
const LOOK: Duration = Duration::from_secs(600);
const BATCH: i64 = 24;

#[derive(Clone, Debug, Default, PartialEq)]
enum Phase {
    #[default]
    Off,
    Downloading(f32),
    Indexing,
    Ready,
    Error(String),
}

#[derive(Default)]
struct State {
    phase: Phase,
    /// Остановить начатое: модель выключают
    stop: CancellationToken,
}

#[derive(Default)]
pub struct Meanings {
    state: Mutex<State>,
    loaded: Mutex<Option<(Instant, Arc<Meaning>)>>,
    opening: tokio::sync::Mutex<()>,
    /// Держит тот, кто качает или считает: удаление ждёт, пока он остановится
    work: tokio::sync::Mutex<()>,
    wake: Notify,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Meanings {
    fn set(&self, phase: Phase) {
        lock(&self.state).phase = phase;
    }
    fn phase(&self) -> Phase {
        lock(&self.state).phase.clone()
    }
    /// Описания изменились или появились новые кандидаты.
    pub fn wake(&self) {
        self.wake.notify_one();
    }
}

fn full(dir: &Path) -> bool {
    FILES.iter().all(|f| dir.join(f.name).is_file())
}
/// Готовая модель владельца: сама в папке или в папке со своим именем.
fn given(st: &AppState) -> Option<PathBuf> {
    let dir = st.config.models_dir.as_ref()?;
    [dir.clone(), dir.join(NAME)].into_iter().find(|d| full(d))
}
fn own(st: &AppState) -> PathBuf {
    st.config.data_dir.join("models").join(NAME)
}
fn place(st: &AppState) -> Option<PathBuf> {
    given(st).or_else(|| Some(own(st)).filter(|d| full(d)))
}

/// Включена ли модель. Пока администратор не решал, готовая из `DALYCINEMA_MODELS_DIR` включена сама.
async fn wanted(st: &AppState) -> anyhow::Result<bool> {
    Ok(st.settings().await?.meaning.unwrap_or_else(|| given(st).is_some()))
}
async fn decide(st: &AppState, on: bool) -> sqlx::Result<()> {
    sqlx::query("UPDATE server_settings SET data = data || jsonb_build_object('meaning', $1)").bind(on).execute(&st.db).await?;
    Ok(())
}

/// «Скачать и включить». Уже начатое второй раз не начинается.
pub async fn enable(st: &AppState) -> anyhow::Result<()> {
    decide(st, true).await?;
    {
        let mut s = lock(&st.meanings.state);
        if matches!(s.phase, Phase::Off | Phase::Error(_)) {
            s.phase = if place(st).is_some() { Phase::Indexing } else { Phase::Downloading(0.0) };
        }
    }
    st.meanings.wake();
    Ok(())
}

/// Выключает и удаляет скачанное и посчитанное. Файлы, которые принёс владелец, остаются.
pub async fn disable(st: &AppState) -> anyhow::Result<()> {
    decide(st, false).await?;
    lock(&st.meanings.state).stop.cancel();
    let _work = st.meanings.work.lock().await;
    lock(&st.meanings.state).stop = CancellationToken::new();
    *lock(&st.meanings.loaded) = None;
    wipe(&own(st)).await?;
    sqlx::query("TRUNCATE meanings").execute(&st.db).await?;
    st.meanings.set(Phase::Off);
    st.recommend.reset();
    Ok(())
}

async fn wipe(dir: &Path) -> anyhow::Result<()> {
    match tokio::fs::remove_dir_all(dir).await {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e).context("remove the model"),
        _ => Ok(()),
    }
}

pub fn spawn(st: AppState) -> JoinHandle<()> {
    tokio::spawn(async move {
        let (mut looked, mut seen): (Option<Instant>, u64) = (None, 0);
        loop {
            // Скачивание само не повторяется: решит администратор
            let failed = matches!(st.meanings.phase(), Phase::Error(_)) && place(&st).is_none();
            let changes = st.taste.changes();
            if (looked.is_none_or(|at| at.elapsed() > LOOK) || seen != changes) && !failed {
                (looked, seen) = (Some(Instant::now()), changes);
                if let Err(e) = round(&st).await {
                    let text = crate::logs::clean(&format!("{e:#}"));
                    tracing::error!(error = %text, "the meaning model is not working");
                    st.meanings.set(Phase::Error(text));
                }
            }
            // Память отпускается, когда ни поиск, ни счёт модель давно не звали
            lock(&st.meanings.loaded).take_if(|m| m.0.elapsed() > IDLE);
            tokio::select! {
                () = tokio::time::sleep(TICK) => {}
                () = st.meanings.wake.notified() => looked = None,
            }
        }
    })
}

async fn round(st: &AppState) -> anyhow::Result<()> {
    let _work = st.meanings.work.lock().await;
    let stop = lock(&st.meanings.state).stop.clone();
    if !wanted(st).await? {
        st.meanings.set(Phase::Off);
        // Сервер могли остановить посреди удаления
        return wipe(&own(st)).await;
    }
    if place(st).is_none() {
        st.meanings.set(Phase::Downloading(0.0));
        let done = tokio::select! {
            () = stop.cancelled() => return Ok(()),
            done = download(st) => done,
        };
        if done.is_err() {
            wipe(&own(st)).await?;
        }
        done?;
    }
    index(st, &stop).await
}

// ─── Скачивание ───

async fn download(st: &AppState) -> anyhow::Result<()> {
    let dir = own(st);
    // Обрывок прошлого запуска: его сумма неизвестна, честнее начать заново
    wipe(&dir).await?;
    tokio::fs::create_dir_all(&dir).await?;
    let total: u64 = FILES.iter().map(|f| f.size).sum();
    if let Some(free) = free_space(vec![dir.clone()]).await? {
        ensure!(free > total * 2, "мало места: нужно {} МБ, свободно {} МБ", total * 2 / 1_000_000, free / 1_000_000);
    }
    let mut before = 0;
    for f in &FILES {
        let part = dir.join(format!("{}.part", f.name));
        let url = format!("{}{HOME}/{}", st.config.hosts.models, f.path);
        download::get(&st.http, &download::File { url: &url, name: f.name, size: f.size, sha256: f.sha256 }, &part, |have| {
            st.meanings.set(Phase::Downloading((before + have) as f32 / total as f32))
        })
        .await?;
        tokio::fs::rename(&part, dir.join(f.name)).await?;
        before += f.size;
    }
    tracing::info!(bytes = total, "the meaning model is downloaded");
    Ok(())
}

// ─── Счёт ───

/// Из чего складывается смысл. Без описания и тем одно название ни о чём не говорит.
fn texts() -> String {
    let text = |t: &str| {
        format!(
            "concat_ws('. ', {t}.title, nullif(lower(array_to_string({t}.genres, ', ')), ''), nullif(array_to_string({t}.keywords[1:12], ', '), ''), left({t}.overview, 1200))"
        )
    };
    let full = |t: &str| format!("(coalesce({t}.overview, '') <> '' OR cardinality({t}.keywords) > 0)");
    // Своё — раньше: ради чужого поиск по своим файлам ждать не должен
    format!(
        "SELECT t.id AS title_id, NULL::uuid AS universe_id, {} AS text, 0 AS turn FROM titles t WHERE {}
         UNION ALL SELECT NULL, n.id, {}, 1 FROM universe n WHERE {} AND NOT EXISTS (
            SELECT 1 FROM titles t WHERE t.kind = n.kind AND n.external_id = CASE n.source WHEN 'tmdb' THEN t.tmdb_id ELSE t.anilist_id END)",
        text("t"),
        full("t"),
        text("n"),
        full("n")
    )
}
/// Посчитанное этой моделью и по нынешнему тексту.
const DONE: &str = "EXISTS (SELECT 1 FROM meanings m WHERE (m.title_id = x.title_id OR m.universe_id = x.universe_id)
    AND m.model = $1 AND m.text_hash = sha256(convert_to(x.text, 'UTF8')))";

async fn index(st: &AppState, stop: &CancellationToken) -> anyhow::Result<()> {
    let find = format!("SELECT x.title_id, x.universe_id, x.text FROM ({}) x WHERE NOT {DONE} ORDER BY x.turn LIMIT {BATCH}", texts());
    let mut made = 0;
    loop {
        type Row = (Option<Uuid>, Option<Uuid>, String);
        let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(find.clone())).bind(VERSION).fetch_all(&st.db).await?;
        if rows.is_empty() || stop.is_cancelled() {
            break;
        }
        st.meanings.set(Phase::Indexing);
        // Перекодирование просмотра важнее
        while st.sessions.transcodes() > 0 && !stop.is_cancelled() {
            tokio::time::sleep(Duration::from_secs(5)).await;
        }
        let model = open(st).await?;
        for (title, other, text) in rows {
            if stop.is_cancelled() {
                return Ok(());
            }
            let started = Instant::now();
            let (m, t) = (model.clone(), text.clone());
            let v = tokio::task::spawn_blocking(move || m.vector(Text::Passage, &t)).await??;
            let mut tx = st.db.begin().await?;
            sqlx::query("DELETE FROM meanings WHERE title_id = $1 OR universe_id = $2").bind(title).bind(other).execute(&mut *tx).await?;
            // Тайтл могли удалить, пока считали: тогда и вставлять нечего
            made += sqlx::query(
                "INSERT INTO meanings (title_id, universe_id, model, text_hash, vector)
                 SELECT t.id, n.id, $3, sha256(convert_to($4, 'UTF8')), $5::real[]::halfvec
                 FROM (SELECT 1) one LEFT JOIN titles t ON t.id = $1 LEFT JOIN universe n ON n.id = $2 WHERE num_nonnulls(t.id, n.id) = 1",
            )
            .bind(title)
            .bind(other)
            .bind(VERSION)
            .bind(&text)
            .bind(&v)
            .execute(&mut *tx)
            .await?
            .rows_affected();
            tx.commit().await?;
            // Кто-то смотрит — отдыхаем втрое дольше
            let rest = if st.sessions.live().is_empty() { 1 } else { 3 };
            tokio::time::sleep(started.elapsed() / 2 * rest).await;
        }
        st.recommend.reset();
    }
    if !stop.is_cancelled() {
        st.meanings.set(Phase::Ready);
        if made > 0 {
            tracing::info!(made, "descriptions are measured");
        }
    }
    Ok(())
}

async fn open(st: &AppState) -> anyhow::Result<Arc<Meaning>> {
    let kept = || {
        let mut m = lock(&st.meanings.loaded);
        m.as_mut().map(|m| {
            m.0 = Instant::now();
            m.1.clone()
        })
    };
    if let Some(m) = kept() {
        return Ok(m);
    }
    let _one = st.meanings.opening.lock().await;
    if let Some(m) = kept() {
        return Ok(m);
    }
    let dir = place(st).context("файлов модели нет")?;
    let m = Arc::new(tokio::task::spawn_blocking(move || Meaning::open(&dir)).await??);
    *lock(&st.meanings.loaded) = Some((Instant::now(), m.clone()));
    Ok(m)
}

/// Вектор запроса. `None` — модель не включена или ещё не готова.
pub async fn query(st: &AppState, text: &str) -> anyhow::Result<Option<Vec<f32>>> {
    if !matches!(st.meanings.phase(), Phase::Indexing | Phase::Ready) || place(st).is_none() {
        return Ok(None);
    }
    let model = open(st).await?;
    let text: String = text.chars().take(500).collect();
    Ok(Some(tokio::task::spawn_blocking(move || model.vector(Text::Query, &text)).await??))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct About {
    state: &'static str,
    progress: Option<f32>,
    size_bytes: u64,
    model: &'static str,
    license: &'static str,
    source: &'static str,
    titles: i64,
    total: i64,
    error: Option<String>,
}
/// Часть `meaning` ответа `GET /api/admin/taste`.
pub async fn about(st: &AppState) -> anyhow::Result<Value> {
    let count = format!("SELECT count(*) FILTER (WHERE {DONE}), count(*) FROM ({}) x", texts());
    let (titles, total): (i64, i64) = sqlx::query_as(sqlx::AssertSqlSafe(count)).bind(VERSION).fetch_one(&st.db).await?;
    let phase = st.meanings.phase();
    let size = match place(st).filter(|_| phase != Phase::Off) {
        Some(dir) => FILES.iter().filter_map(|f| std::fs::metadata(dir.join(f.name)).ok()).map(|m| m.len()).sum(),
        None => FILES.iter().map(|f| f.size).sum(),
    };
    let (state, progress, error) = match phase {
        Phase::Off => ("off", None, None),
        Phase::Downloading(p) => ("downloading", Some(p), None),
        Phase::Indexing => ("indexing", Some(titles as f32 / total.max(1) as f32), None),
        Phase::Ready => ("ready", None, None),
        Phase::Error(e) => ("error", None, Some(e)),
    };
    let about = About { state, progress, size_bytes: size, model: NAME, license: LICENSE, source: SOURCE, titles, total, error };
    Ok(json!(about))
}
