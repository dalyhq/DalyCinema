//! Списки человека: ввезти чужой или свой и вывезти.
//!
//! Перенос — задача с двумя шагами: прочитать и показать, что найдено, а по согласию записать. То, что человек поставил рукой,
//! и то, что он уже смотрел здесь, важнее файла, поэтому перенос можно повторять сколько угодно.

pub mod export;
mod find;
mod mal;
mod own;
mod sites;
mod table;
mod zip;

use std::{
    collections::{BTreeMap, HashMap},
    time::Duration,
};

use chrono::{DateTime, Utc};
use futures_util::{FutureExt, future::BoxFuture};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use super::refresh;
use crate::{
    AppState,
    auth::User,
    error::{AppResult, bad},
    jobs::{self, New},
    metadata::{Hit, anilist},
    routes::discover::{self, LIBRARY, owned},
};

/// Сам файл и он же после распаковки
pub const MAX: usize = 10 << 20;
const MAX_PLAIN: usize = 40 << 20;
/// Длиннее списков у людей не бывает
const MAX_ENTRIES: usize = 10_000;
const MAX_SEEN: usize = 300_000;
/// Больше за один запрос AniList не отдаёт
const BATCH: usize = 50;
/// Столько раз ждём, если AniList просит не торопиться
const TRIES: u32 = 8;
const SLOWLY: Duration = Duration::from_secs(20);
/// Описание каждого заведённого тайтла — несколько запросов к AniList: тянем их не все разом. TMDB терпеливее
const SPREAD: f64 = 6.0;
const SPREAD_TMDB: f64 = 0.5;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mark {
    Watching,
    Planned,
    Completed,
    Paused,
    Dropped,
}
impl Mark {
    pub fn key(self) -> &'static str {
        match self {
            Self::Watching => "watching",
            Self::Planned => "planned",
            Self::Completed => "completed",
            Self::Paused => "paused",
            Self::Dropped => "dropped",
        }
    }
    fn anilist(s: &str) -> Option<Self> {
        Some(match s {
            "CURRENT" | "REPEATING" => Self::Watching,
            "PLANNING" => Self::Planned,
            "COMPLETED" => Self::Completed,
            "PAUSED" => Self::Paused,
            "DROPPED" => Self::Dropped,
            _ => return None,
        })
    }
}

/// Номера в чужих базах.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ids {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tmdb: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub imdb: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub anilist: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mal: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tvmaze: Option<i64>,
}

/// Просмотр серии или, без номеров, фильма.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Seen {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub season: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub episode: Option<i32>,
    #[serde(default)]
    pub watched: bool,
    #[serde(default, skip_serializing_if = "zero")]
    pub position_ms: i64,
    #[serde(default, skip_serializing_if = "zero")]
    pub duration_ms: i64,
    #[serde(default)]
    pub plays: i32,
    pub at: DateTime<Utc>,
}
/// Серий бывают десятки тысяч: пустое в файл не пишем.
fn zero(n: &i64) -> bool {
    *n == 0
}
impl Seen {
    /// Фильм досмотрен в этот день.
    fn film(at: DateTime<Utc>, plays: i32) -> Self {
        Self { season: None, episode: None, watched: true, position_ms: 0, duration_ms: 0, plays, at }
    }
}

/// Что человек сказал о тайтле и что в нём видел.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Marks {
    pub mark: Option<Mark>,
    pub mark_at: Option<DateTime<Utc>>,
    /// Лежит в «Моём списке», каким бы ни был статус
    pub listed: bool,
    pub listed_at: Option<DateTime<Utc>>,
    /// Статус и оценка поставлены рукой — в своём файле это известно
    pub by_hand: bool,
    pub score: Option<i16>,
    pub score_at: Option<DateTime<Utc>>,
    pub score_by_hand: bool,
    pub liked: i16,
    pub liked_at: Option<DateTime<Utc>>,
    /// Убран из «Продолжить»
    pub hidden: bool,
    pub seen: Vec<Seen>,
}
impl Marks {
    fn none(&self) -> bool {
        self.mark.is_none() && !self.listed && self.score.is_none() && self.liked == 0 && self.seen.is_empty()
    }
    /// Каким статусом это назвать в предпросмотре.
    fn shown(&self) -> Option<Mark> {
        let watched = self.seen.iter().any(|s| s.watched && s.season.is_none());
        let begun = (!self.seen.is_empty()).then_some(if watched { Mark::Completed } else { Mark::Watching });
        self.mark.or(begun).or(self.listed.then_some(Mark::Planned))
    }
    /// Тот же тайтл встретился в файле ещё раз: первое слово главнее.
    fn join(&mut self, more: Self) {
        if self.mark.is_none() && !self.listed {
            (self.mark, self.mark_at, self.by_hand) = (more.mark, more.mark_at, more.by_hand);
            (self.listed, self.listed_at) = (more.listed, more.listed_at);
        }
        if self.score.is_none() {
            (self.score, self.score_at, self.score_by_hand) = (more.score, more.score_at, more.score_by_hand);
        }
        if self.liked == 0 {
            (self.liked, self.liked_at) = (more.liked, more.liked_at);
        }
        self.seen.extend(more.seen);
    }
}

/// Строка чужого списка.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Entry {
    pub ids: Ids,
    pub title: String,
    /// Другие написания
    pub names: Vec<String>,
    /// movie или series; пусто — неизвестно, другое — такого у нас не бывает
    pub kind: Option<String>,
    pub anime: bool,
    pub year: Option<i32>,
    pub marks: Marks,
    /// Запись AniList. Пока её нет — тайтл ещё не найден
    pub media: Option<Value>,
}
impl Entry {
    /// Чужое приводится к тому, что примет база: без управляющих знаков, без будущего и без отрицательных секунд.
    fn tidy(mut self) -> Self {
        let clean = |s: &str| s.chars().filter(|c| !c.is_control()).take(300).collect::<String>().trim().to_string();
        self.title = clean(&self.title);
        self.names = self.names.iter().map(|n| clean(n)).filter(|n| !n.is_empty() && *n != self.title).take(5).collect();
        self.kind = self.kind.map(|k| clean(&k));
        self.ids.imdb = self.ids.imdb.take().filter(|i| imdb(i));
        let (now, m) = (Utc::now(), &mut self.marks);
        let old = DateTime::UNIX_EPOCH;
        for at in [&mut m.mark_at, &mut m.listed_at, &mut m.score_at, &mut m.liked_at] {
            *at = at.map(|a| a.clamp(old, now));
        }
        m.score = m.score.filter(|s| (1..=10).contains(s));
        m.liked = m.liked.clamp(-1, 1);
        for s in &mut m.seen {
            s.at = s.at.clamp(old, now);
            s.duration_ms = s.duration_ms.clamp(0, 1 << 40);
            s.position_ms = s.position_ms.clamp(0, 1 << 40);
            s.plays = s.plays.clamp(0, 10_000);
        }
        self
    }
    /// Как назвать то, чего не нашлось.
    fn label(&self) -> String {
        match self.year {
            Some(y) => format!("{} ({y})", self.title),
            None => self.title.clone(),
        }
    }
}
fn imdb(s: &str) -> bool {
    s.strip_prefix("tt").is_some_and(|n| (5..=12).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit()))
}

/// Тайтл, как он будет у нас: повторы и сезоны чужого списка сложены вместе.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Found {
    hit: Hit,
    /// У находки эти поля не пишутся, а завести тайтл без них нельзя
    names: Vec<String>,
    ids: BTreeMap<String, String>,
    marks: Marks,
    /// Для предпросмотра
    shown: Option<Mark>,
}
impl Found {
    fn new(hit: Hit, marks: Marks) -> Self {
        Self { names: hit.names.clone(), ids: hit.ids.clone(), shown: marks.shown(), hit, marks }
    }
    fn hit(&self) -> Hit {
        Hit { names: self.names.clone(), ids: self.ids.clone(), ..self.hit.clone() }
    }
}

// ─── Узнать файл ───

/// Чей это файл и что в нём. Формат виден по содержимому; `name` нужен, только чтобы отличить два одинаковых файла Letterboxd.
pub fn parse(raw: &[u8], name: &str) -> AppResult<(&'static str, Vec<Entry>)> {
    let (source, list) = if raw.starts_with(b"PK\x03\x04") { ("letterboxd", sites::archive(raw)?) } else { read_text(&text(raw)?, name)? };
    if list.is_empty() {
        return Err(bad("в этом файле списка нет: он пустой"));
    }
    if list.len() > MAX_ENTRIES {
        return Err(bad(format!("в списке больше {MAX_ENTRIES} тайтлов")));
    }
    if list.iter().map(|e| e.marks.seen.len()).sum::<usize>() > MAX_SEEN {
        return Err(bad(format!("в списке больше {MAX_SEEN} просмотров")));
    }
    Ok((source, list.into_iter().map(Entry::tidy).collect()))
}
fn read_text(text: &str, name: &str) -> AppResult<(&'static str, Vec<Entry>)> {
    if text.trim_start().starts_with('{') {
        return Ok(("dalycinema", own::read(text)?));
    }
    if text.contains("<myanimelist") || text.contains("<anime>") {
        return Ok(("mal", mal::read(text)));
    }
    sites::csv(text, name).ok_or_else(|| bad("не узнали файл: подойдут выгрузки DalyCinema, MyAnimeList, Shikimori, Letterboxd и IMDb"))
}
fn text(raw: &[u8]) -> AppResult<String> {
    use std::io::Read;
    let mut plain = Vec::new();
    let raw = if raw.starts_with(&[0x1f, 0x8b]) {
        // Оборванный архив отдаёт то, что в нём успело быть
        let _ = flate2::read::MultiGzDecoder::new(raw).take(MAX_PLAIN as u64 + 1).read_to_end(&mut plain);
        if plain.len() > MAX_PLAIN {
            return Err(bad("файл после распаковки слишком велик"));
        }
        &plain
    } else {
        raw
    };
    // Старые выгрузки и пересохранённое в Excel бывают не в UTF-8
    let coding = encoding_rs::Encoding::for_bom(raw).map_or_else(
        || if std::str::from_utf8(raw).is_ok() || raw.contains(&0) { encoding_rs::UTF_8 } else { encoding_rs::WINDOWS_1252 },
        |b| b.0,
    );
    Ok(coding.decode(raw).0.into_owned())
}

// ─── Очередь ───

/// Начинает новый перенос. Прежний, что бы он ни делал, забывается.
pub async fn begin(db: &PgPool, user: Uuid, source: &str, name: &str, entries: &[Entry]) -> AppResult<()> {
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO anime_imports (user_id, source, name, items, total) VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT (user_id) DO UPDATE SET id = uuidv7(), source = $2, name = $3, items = $4, total = $5, state = 'reading', done = 0, known = 0,
            missing = '[]', result = NULL, error = NULL, at = now() RETURNING id",
    )
    .bind(user)
    .bind(source)
    .bind(name)
    .bind(json!(entries))
    .bind(entries.len() as i32)
    .fetch_one(db)
    .await?;
    queue(db, user, id).await?;
    Ok(())
}
pub async fn queue(db: &PgPool, user: Uuid, id: Uuid) -> sqlx::Result<()> {
    let label = "Перенос списка".to_string();
    jobs::enqueue(db, New { kind: "anime-import", key: user.to_string(), label, priority: 9, payload: json!({"id": id}) }).await
}

#[derive(sqlx::FromRow)]
struct Row {
    source: String,
    name: String,
    state: String,
    items: Value,
}

/// Задача: читает список или переносит прочитанный — смотря на чём остановились.
pub async fn run(st: &AppState, user: Uuid, payload: &Value) -> anyhow::Result<()> {
    let Some(id) = payload["id"].as_str().and_then(|s| s.parse::<Uuid>().ok()) else { return Ok(()) };
    let row: Option<Row> = sqlx::query_as("SELECT source, name, state, items FROM anime_imports WHERE user_id = $1 AND id = $2")
        .bind(user)
        .bind(id)
        .fetch_optional(&st.db)
        .await?;
    let (Some(row), Some(u)) = (row, User::load(&st.db, &[user]).await?.pop()) else { return Ok(()) };
    let done = match row.state.as_str() {
        "reading" => read(st, &u, id, &row).await,
        "running" => apply(st, &u, id, serde_json::from_value(row.items)?).await,
        _ => return Ok(()),
    };
    // Повторять задачу незачем: человек видит причину и начнёт заново сам
    if let Err(e) = done {
        tracing::warn!(source = row.source, error = format!("{e:#}"), "list import failed");
        let silent = match row.source.as_str() {
            "anilist" | "mal" => "AniList сейчас не отвечает, попробуйте позже",
            _ => "каталог фильмов сейчас не отвечает, попробуйте позже",
        };
        let text = e.downcast_ref::<Refused>().map_or(silent, |r| r.0);
        sqlx::query("UPDATE anime_imports SET state = 'failed', error = $2 WHERE id = $1").bind(id).bind(text).execute(&st.db).await?;
    }
    Ok(())
}

/// Понятная человеку причина.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
struct Refused(&'static str);

/// Показывает ход; `false` — человек остановил перенос или начал другой.
async fn progress(db: &PgPool, id: Uuid, done: usize, total: usize) -> sqlx::Result<bool> {
    let still = sqlx::query("UPDATE anime_imports SET done = $2, total = $3 WHERE id = $1")
        .bind(id)
        .bind(done as i32)
        .bind(total as i32)
        .execute(db)
        .await?;
    Ok(still.rows_affected() > 0)
}

fn refused(e: &anyhow::Error) -> bool {
    let text = format!("{e:#}");
    text.contains(" answered 4") && !text.contains(" answered 429")
}

/// Просят подождать — ждём: список читается в фоне, и человек видит ход.
async fn patiently<'a, T>(ask: impl Fn() -> BoxFuture<'a, anyhow::Result<T>>) -> anyhow::Result<T> {
    let mut tries = 0;
    loop {
        match ask().await {
            Ok(v) => return Ok(v),
            // Отказ по существу повтором не исправить, а 429 — это «помедленнее»
            Err(e) if tries == TRIES || refused(&e) => return Err(e),
            Err(_) => tokio::time::sleep(SLOWLY.min(Duration::from_secs(1 << tries))).await,
        }
        tries += 1;
    }
}

// ─── Прочитать ───

async fn read(st: &AppState, u: &User, id: Uuid, row: &Row) -> anyhow::Result<()> {
    if !st.config.catalogs && matches!(row.source.as_str(), "anilist" | "mal") {
        return Err(Refused("на этом сервере внешние каталоги выключены, а без них списки аниме не прочитать").into());
    }
    let list: Vec<Entry> = if row.source == "anilist" {
        let found = patiently(|| anilist::user_list(st, &row.name).boxed()).await.map_err(|e| {
            if refused(&e) {
                Refused("такого человека на AniList нет, или его список закрыт").into()
            } else {
                e
            }
        })?;
        found.into_iter().map(entry).collect()
    } else {
        serde_json::from_value(row.items.clone())?
    };
    if list.is_empty() {
        return Err(Refused("в этом списке ничего нет").into());
    }
    let (found, mut missing) = if matches!(row.source.as_str(), "anilist" | "mal") {
        chained(st, id, list).await?
    } else {
        let Some(hits) = find::all(st, id, &list).await? else { return Ok(()) };
        let (mut found, mut missing) = (vec![], vec![]);
        for (e, h) in list.into_iter().zip(hits) {
            match h {
                Some(h) => found.push(Found::new(h, e.marks)),
                None => missing.push(e.label()),
            }
        }
        (merged(found), missing)
    };
    // Чего человеку не видно по возрасту, того для него нет
    let (mut open, mut known) = (Vec::new(), 0);
    let mut tx = st.db.begin().await?;
    for part in found.chunks(200) {
        let hits: Vec<Hit> = part.iter().map(Found::hit).collect();
        let own = owned(&st.db, u, &hits.iter().collect::<Vec<_>>()).await?;
        for (f, h) in part.iter().zip(&hits) {
            if !own.shows(u, h) {
                missing.push(h.title.clone());
                continue;
            }
            // Примеряем и откатываем: так «уже есть» считает то же правило, что и сам перенос
            if let Some(t) = own.find(h) {
                known += i32::from(!put(&mut tx, u.id, t.id, &f.marks).await?.0);
            }
            open.push(f);
        }
    }
    tx.rollback().await?;
    missing.retain(|t| !t.is_empty());
    sqlx::query(
        "UPDATE anime_imports SET state = 'ready', items = $2, missing = $3, done = $4, total = $4, known = $5 WHERE id = $1 AND state = 'reading'",
    )
    .bind(id)
    .bind(json!(open))
    .bind(json!(missing))
    .bind(open.len() as i32)
    .bind(known)
    .execute(&st.db)
    .await?;
    Ok(())
}
/// Один тайтл мог найтись по нескольким строкам.
fn merged(list: Vec<Found>) -> Vec<Found> {
    let mut out: Vec<Found> = Vec::new();
    let mut at = HashMap::new();
    for f in list {
        let key = (f.ids.get(LIBRARY).unwrap_or(&f.hit.provider).clone(), f.hit.id, f.hit.kind.clone());
        match at.get(&key) {
            Some(&i) => {
                let same: &mut Found = &mut out[i];
                same.marks.join(f.marks);
                same.shown = same.marks.shown();
            }
            None => {
                at.insert(key, out.len());
                out.push(f);
            }
        }
    }
    out
}

/// Список аниме: у AniList каждый сезон отдельно, у нас сериал один.
async fn chained(st: &AppState, id: Uuid, mut list: Vec<Entry>) -> anyhow::Result<(Vec<Found>, Vec<String>)> {
    let total = list.len();
    let numbers: Vec<i64> = list.iter().filter(|e| e.media.is_none()).filter_map(|e| e.ids.mal).collect();
    let mut by_mal: HashMap<i64, Value> = HashMap::new();
    for part in numbers.chunks(BATCH) {
        for mut m in patiently(|| anilist::many(st, part, true).boxed()).await? {
            trim(&mut m);
            by_mal.extend(m["idMal"].as_i64().map(|n| (n, m)));
        }
        progress(&st.db, id, by_mal.len(), total).await?;
    }
    for e in list.iter_mut().filter(|e| e.media.is_none()) {
        e.media = e.ids.mal.and_then(|n| by_mal.get(&n).cloned());
    }
    let (known, missing): (Vec<Entry>, Vec<Entry>) = list.into_iter().partition(|e| e.media.as_ref().is_some_and(|m| m["isAdult"] != true));
    let mut media: HashMap<i64, Value> =
        known.iter().filter_map(|e| e.media.clone()).filter_map(|m| Some((m["id"].as_i64()?, m))).collect();
    // Идём к первому сезону каждой записи
    for _ in 0..16 {
        let ahead: Vec<i64> = media.values().filter_map(earlier).filter(|p| !media.contains_key(p)).collect();
        if ahead.is_empty() {
            break;
        }
        let mut got = 0;
        for part in ahead.chunks(BATCH) {
            for mut m in patiently(|| anilist::many(st, part, false).boxed()).await? {
                trim(&mut m);
                got += usize::from(m["id"].as_i64().is_some_and(|n| media.insert(n, m).is_none()));
            }
        }
        if got == 0 {
            break;
        }
    }
    Ok((fold(&known, &media), missing.iter().map(Entry::label).collect()))
}
fn entry(v: Value) -> Entry {
    let mut media = v["media"].clone();
    trim(&mut media);
    let marks = Marks {
        mark: v["status"].as_str().and_then(Mark::anilist),
        score: v["score"].as_f64().map(|s| s.round() as i16).filter(|s| (1..=10).contains(s)),
        ..Marks::default()
    };
    Entry {
        title: media["title"]["romaji"].as_str().or(media["title"]["english"].as_str()).unwrap_or_default().to_string(),
        marks,
        media: Some(media),
        ..Entry::default()
    }
}
/// Описание придёт с остальным, а в очереди на тысячу тайтлов оно только место.
fn trim(m: &mut Value) {
    if let Some(m) = m.as_object_mut() {
        m.remove("description");
    }
}
fn hit(m: &Value) -> Option<Hit> {
    anilist::hit(m, anilist::kind_of(m))
}
/// Предыдущий сезон. Фильмы и отдельные выпуски живут сами по себе.
fn earlier(m: &Value) -> Option<i64> {
    matches!(m["format"].as_str(), Some("TV" | "TV_SHORT" | "ONA")).then(|| anilist::prequel(m))?
}

/// Складывает сезоны: статус — у самого позднего, до которого дошёл человек, а «смотрю» важнее любого; оценка — средняя.
fn fold(list: &[Entry], media: &HashMap<i64, Value>) -> Vec<Found> {
    // Первый сезон → (который по счёту, строка списка)
    let mut groups: BTreeMap<i64, Vec<(usize, &Entry)>> = BTreeMap::new();
    for e in list {
        let Some(mut at) = e.media.as_ref().and_then(|m| m["id"].as_i64()) else { continue };
        let mut n = 0;
        while let Some(p) = media.get(&at).and_then(earlier).filter(|p| media.contains_key(p)).filter(|_| n < 16) {
            (at, n) = (p, n + 1);
        }
        groups.entry(at).or_default().push((n, e));
    }
    groups
        .into_iter()
        .filter_map(|(root, mut parts)| {
            parts.sort_by_key(|p| p.0);
            let marks = || parts.iter().filter_map(|p| p.1.marks.mark);
            let mark = marks().find(|m| *m == Mark::Watching).or_else(|| marks().next_back());
            let scores: Vec<i32> = parts.iter().filter_map(|p| p.1.marks.score).map(i32::from).collect();
            let score = (!scores.is_empty()).then(|| (scores.iter().sum::<i32>() as f32 / scores.len() as f32).round() as i16);
            let marks = Marks { mark, score, ..Marks::default() };
            Some(Found::new(hit(media.get(&root)?).filter(|_| !marks.none())?, marks))
        })
        .collect()
}

// ─── Перенести ───

async fn apply(st: &AppState, u: &User, id: Uuid, found: Vec<Found>) -> anyhow::Result<()> {
    let (total, mut moved, mut kept, mut added, mut lost, mut wait) = (found.len(), 0, 0, 0, 0, 0.0);
    for (n, f) in found.iter().enumerate() {
        let h = f.hit();
        let have = owned(&st.db, u, &[&h]).await?;
        if !have.shows(u, &h) {
            continue;
        }
        let title = match have.find(&h).map(|t| t.id) {
            Some(t) => t,
            // Своё успели удалить, пока человек думал
            None if h.provider == LIBRARY => continue,
            None => {
                let (t, new) = discover::register(st, &h).await?;
                if new {
                    added += 1;
                    later(&st.db, t, &h.title, wait).await?;
                    wait += if h.provider == "anilist" { SPREAD } else { SPREAD_TMDB };
                }
                t
            }
        };
        complete(st, title, &f.marks.seen).await?;
        let mut tx = st.db.begin().await?;
        let (changed, gone) = put(&mut tx, u.id, title, &f.marks).await?;
        tx.commit().await?;
        lost += gone;
        if changed {
            moved += 1
        } else {
            kept += 1
        }
        // Человек отменил перенос — останавливаемся
        if n % 10 == 9 && !progress(&st.db, id, n + 1, total).await? {
            return Ok(());
        }
    }
    sqlx::query("UPDATE anime_imports SET state = 'done', done = total, items = '[]', result = $2 WHERE id = $1")
        .bind(id)
        .bind(json!({"moved": moved, "kept": kept, "added": added, "lost": lost}))
        .execute(&st.db)
        .await?;
    Ok(())
}

/// Описание заведённого тайтла — своей очередью, чтобы не занять поставщика надолго.
async fn later(db: &PgPool, title: Uuid, name: &str, seconds: f64) -> sqlx::Result<()> {
    let label = format!("Описание: {name}");
    jobs::enqueue(db, New { kind: "metadata", key: title.to_string(), label, priority: 1, payload: json!({}) }).await?;
    sqlx::query("UPDATE jobs SET run_at = now() + make_interval(secs => $2) WHERE kind = 'metadata' AND key = $1 AND state = 'queued'")
        .bind(title.to_string())
        .bind(seconds)
        .execute(db)
        .await?;
    Ok(())
}

/// Сезоны, в которых серий из файла здесь нет.
async fn absent(db: &PgPool, title: Uuid, seen: &[Seen]) -> sqlx::Result<Vec<i32>> {
    sqlx::query_scalar(
        "SELECT DISTINCT s FROM unnest($2::int[], $3::int[]) x(s, n) WHERE s BETWEEN 0 AND 60
            AND NOT EXISTS (SELECT 1 FROM episodes e WHERE e.title_id = $1 AND e.season = s AND e.number = n)
            AND EXISTS (SELECT 1 FROM titles WHERE id = $1 AND kind = 'series')",
    )
    .bind(title)
    .bind(seen.iter().map(|s| s.season).collect::<Vec<_>>())
    .bind(seen.iter().map(|s| s.episode).collect::<Vec<_>>())
    .fetch_all(db)
    .await
}
/// Отметке нужна серия, а у нового тайтла их ещё нет, и сезонов без файлов каталог не заводит. Сами мы серий не выдумываем:
/// чего не назвал поставщик, того не появится — файл прислал человек, а каталог общий.
async fn complete(st: &AppState, title: Uuid, seen: &[Seen]) -> anyhow::Result<()> {
    if absent(&st.db, title, seen).await?.is_empty() {
        return Ok(());
    }
    // Описание со всеми сезонами: у нового тайтла этого обычно хватает
    if let Err(e) = discover::describe(st, title).await {
        tracing::warn!(%title, error = %e, "cannot describe an imported title");
    }
    let seasons = absent(&st.db, title, seen).await?;
    let added: Vec<i32> = sqlx::query_scalar(
        "INSERT INTO seasons (title_id, number) SELECT $1, n FROM unnest($2::int[]) n ON CONFLICT DO NOTHING RETURNING number",
    )
    .bind(title)
    .bind(seasons)
    .fetch_all(&st.db)
    .await?;
    if added.is_empty() {
        return Ok(());
    }
    if let Err(e) = refresh::title(st, title, &json!({})).await {
        tracing::warn!(%title, error = format!("{e:#}"), "cannot learn about imported seasons");
    }
    sqlx::query("DELETE FROM seasons s WHERE title_id = $1 AND number = ANY($2) AND NOT EXISTS (SELECT 1 FROM episodes e WHERE e.title_id = $1 AND e.season = s.number)")
        .bind(title)
        .bind(added)
        .execute(&st.db)
        .await?;
    Ok(())
}

/// Ставит перенесённое: поменялось ли что-нибудь и сколько просмотров не нашли своей серии.
async fn put(db: &mut PgConnection, user: Uuid, title: Uuid, m: &Marks) -> sqlx::Result<(bool, i64)> {
    // Статус или просмотр: с ними приходит и «убран из „Продолжить“»
    let mut place = 0;
    // «В планах» — это «Мой список», а остальное из списка не убирает и в него не кладёт
    let planned = m.listed || m.mark == Some(Mark::Planned);
    let status = m.mark.filter(|x| *x != Mark::Planned || !m.seen.is_empty());
    let by = |hand| if hand { "hand" } else { "import" };
    if planned || status.is_some() {
        let done = sqlx::query(
            "INSERT INTO user_titles (user_id, title_id, in_list, listed_at, status, status_at, status_by)
             SELECT $1, $2, $3, CASE WHEN $3 THEN coalesce($5, now()) END, $4, coalesce($6, now()), $7
                WHERE NOT EXISTS (SELECT 1 FROM watch_state WHERE user_id = $1 AND title_id = $2)
             ON CONFLICT (user_id, title_id) DO UPDATE SET status = $4, status_at = coalesce($6, now()), status_by = $7, in_list = $3,
                 listed_at = CASE WHEN $3 AND NOT user_titles.in_list THEN coalesce($5, now()) ELSE user_titles.listed_at END
             WHERE (user_titles.status_by = 'import' OR user_titles.status_by IS NULL AND NOT user_titles.in_list)
                AND (user_titles.status, user_titles.in_list) IS DISTINCT FROM ($4, $3)",
        )
        .bind(user)
        .bind(title)
        .bind(planned)
        .bind(status.map(Mark::key))
        .bind(m.listed_at)
        .bind(m.mark_at)
        .bind(by(m.by_hand))
        .execute(&mut *db)
        .await?;
        place += done.rows_affected();
    }
    let mut opinion = 0;
    if m.score.is_some() || m.liked != 0 {
        let done = sqlx::query(
            "INSERT INTO user_titles (user_id, title_id, score, score_at, score_by, liked, liked_at)
             VALUES ($1, $2, $3, CASE WHEN $3 IS NOT NULL THEN coalesce($4, now()) END, CASE WHEN $3 IS NOT NULL THEN $5 END, $6, CASE WHEN $6 <> 0 THEN coalesce($7, now()) END)
             ON CONFLICT (user_id, title_id) DO UPDATE SET
                 score_at = CASE WHEN $3 IS NULL OR user_titles.score = $3 THEN user_titles.score_at ELSE excluded.score_at END,
                 score_by = CASE WHEN $3 IS NULL THEN user_titles.score_by ELSE $5 END, score = coalesce($3, user_titles.score),
                 liked_at = CASE WHEN user_titles.liked <> 0 THEN user_titles.liked_at ELSE excluded.liked_at END,
                 liked = CASE WHEN user_titles.liked <> 0 THEN user_titles.liked ELSE $6 END
             WHERE user_titles.score_by IS DISTINCT FROM 'hand' AND (user_titles.liked = 0 OR user_titles.liked = thumb(0::smallint, $3))
                AND (coalesce($3, user_titles.score), CASE WHEN user_titles.liked <> 0 THEN user_titles.liked ELSE $6 END) IS DISTINCT FROM (user_titles.score, user_titles.liked)",
        )
        .bind(user)
        .bind(title)
        .bind(m.score)
        .bind(m.score_at)
        .bind(by(m.score_by_hand))
        .bind(m.liked)
        .bind(m.liked_at)
        .execute(&mut *db)
        .await?;
        opinion += done.rows_affected();
    }
    // Просмотр, который здесь уже есть, остаётся как есть
    let (fresh, lost): (i64, i64) = sqlx::query_as(
        "WITH x AS (
            SELECT x.*, e.id, CASE WHEN t.kind = 'movie' THEN x.season IS NULL ELSE e.id IS NOT NULL END AS fits
            FROM unnest($3::int[], $4::int[], $5::bool[], $6::bigint[], $7::bigint[], $8::int[], $9::timestamptz[]) x(season, episode, watched, position, duration, plays, at)
            JOIN titles t ON t.id = $2 LEFT JOIN episodes e ON e.title_id = $2 AND e.season = x.season AND e.number = x.episode),
         done AS (
            INSERT INTO watch_state (user_id, title_id, episode_id, watched, position_ms, duration_ms, plays, updated_at)
            SELECT $1, $2, id, watched, position, duration, plays, at FROM x WHERE fits ON CONFLICT DO NOTHING RETURNING 1)
         SELECT (SELECT count(*) FROM done), (SELECT count(*) FROM x WHERE NOT fits)",
    )
    .bind(user)
    .bind(title)
    .bind(m.seen.iter().map(|s| s.season).collect::<Vec<_>>())
    .bind(m.seen.iter().map(|s| s.episode).collect::<Vec<_>>())
    .bind(m.seen.iter().map(|s| s.watched).collect::<Vec<_>>())
    .bind(m.seen.iter().map(|s| s.position_ms).collect::<Vec<_>>())
    .bind(m.seen.iter().map(|s| s.duration_ms).collect::<Vec<_>>())
    .bind(m.seen.iter().map(|s| s.plays).collect::<Vec<_>>())
    .bind(m.seen.iter().map(|s| s.at).collect::<Vec<_>>())
    .fetch_one(&mut *db)
    .await?;
    place += fresh as u64;
    if place > 0 && m.hidden {
        sqlx::query("INSERT INTO user_titles (user_id, title_id, hidden) VALUES ($1, $2, true) ON CONFLICT (user_id, title_id) DO UPDATE SET hidden = true")
            .bind(user)
            .bind(title)
            .execute(&mut *db)
            .await?;
    }
    Ok((place + opinion > 0, lost))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn media(id: i64, format: &str, before: Option<i64>) -> Value {
        let edges: Vec<Value> = before.into_iter().map(|p| json!({"relationType": "PREQUEL", "node": {"id": p, "format": "TV"}})).collect();
        json!({"id": id, "format": format, "title": {"romaji": format!("Тайтл {id}")}, "relations": {"edges": edges}})
    }

    #[test]
    fn seasons_become_one_title() {
        let all: HashMap<i64, Value> =
            [media(1, "TV", None), media(2, "TV", Some(1)), media(3, "TV", Some(2)), media(4, "OVA", Some(1)), media(5, "TV", None)]
                .into_iter()
                .map(|m| (m["id"].as_i64().unwrap(), m))
                .collect();
        let e = |id: i64, mark, score| Entry {
            marks: Marks { mark: Some(mark), score, ..Marks::default() },
            media: all.get(&id).cloned(),
            ..Entry::default()
        };
        let run = |list: &[Entry]| fold(list, &all).into_iter().map(|f| (f.hit.id, f.marks.mark, f.marks.score)).collect::<Vec<_>>();
        use Mark::*;
        // Дошёл до третьего и бросил; отдельный выпуск — сам по себе
        assert_eq!(
            run(&[e(3, Dropped, Some(4)), e(1, Completed, Some(9)), e(2, Completed, None), e(4, Planned, None)]),
            [(1, Some(Dropped), Some(7)), (4, Some(Planned), None)]
        );
        assert_eq!(run(&[e(2, Watching, None), e(3, Planned, None)]), [(1, Some(Watching), None)]);
        // Ни статуса, ни оценки — переносить нечего
        assert!(run(&[Entry { marks: Marks::default(), ..e(5, Planned, None) }]).is_empty());
    }

    #[test]
    fn foreign_values_are_brought_to_order() {
        let ahead = Utc::now() + chrono::TimeDelta::days(900);
        let e = Entry {
            title: " Маяк\u{0} ".into(),
            names: vec!["Маяк".into(), "Lighthouse".into(), "\u{7}".into()],
            ids: Ids { imdb: Some("tt12; DROP".into()), ..Ids::default() },
            marks: Marks {
                score: Some(99),
                liked: 7,
                seen: vec![Seen { position_ms: -5, plays: -1, ..Seen::film(ahead, 1) }],
                ..Marks::default()
            },
            ..Entry::default()
        }
        .tidy();
        assert_eq!((e.title.as_str(), e.names.as_slice(), e.ids.imdb.as_ref()), ("Маяк", &["Lighthouse".to_string()][..], None));
        assert_eq!((e.marks.score, e.marks.liked, e.marks.seen[0].position_ms, e.marks.seen[0].plays), (None, 1, 0, 0));
        assert!(e.marks.seen[0].at <= Utc::now());
    }

    #[test]
    fn files_are_known_by_what_is_inside() {
        let source = |raw: &[u8], name: &str| parse(raw, name).map(|x| (x.0, x.1.len())).ok();
        assert_eq!(source(b"\xef\xbb\xbfDate,Name,Year,Letterboxd URI\n2024-01-02,Pier,2001,x", "x"), Some(("letterboxd", 1)));
        assert_eq!(source(b"Const,Your Rating,Date Rated\ntt1234567,8,2024-01-02", "x"), Some(("imdb", 1)));
        for junk in [
            &b""[..],
            b"{}",
            b"{\"format\":\"dalycinema-settings\"}",
            b"<html>",
            b"a,b\n1,2",
            b"PK\x03\x04",
            b"\x1f\x8b\x00",
            b"\xff\xfe\x00<anime>",
            b"\x00\x01",
        ] {
            assert!(parse(junk, "x").is_err());
        }
    }
}
