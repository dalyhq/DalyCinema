//! Раздачи: что качать, что держать на диске и что убрать.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    io::SeekFrom,
    num::NonZeroU32,
    path::{Component, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard, RwLock,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant, SystemTime},
};

use anyhow::{Context, ensure};
use bytes::Bytes;
use librqbit::{
    AddTorrent, AddTorrentOptions, AddTorrentResponse, DhtSessionConfig, ListenerOptions, ManagedTorrent, Session, SessionOptions,
    SessionPersistenceConfig, TorrentStatsState, api::TorrentIdOrHash, dht::DhtPersistenceConfig, limits::LimitsConfig,
    storage::StorageFactoryExt,
};
use serde::{Deserialize, Serialize};
use tokio::{io::AsyncSeekExt, sync::OnceCell};

use crate::{
    known::{self, Cut},
    storage::{Cache, Factory, Place, disk_size, shrink},
};

/// Столько файл ещё качается после последнего обращения: пауза в просмотре не должна обрывать загрузку сразу.
pub const WATCH: Duration = Duration::from_secs(120);
/// Столько живёт гость — раздача, в которую только заглянули, — после последнего обращения.
pub const GUEST: Duration = Duration::from_secs(15 * 60);
const TICK: Duration = Duration::from_secs(2);
/// Этого места на диске кэш не занимает никогда.
const RESERVE: u64 = 2 << 30;

pub struct Options {
    pub root: PathBuf,
    /// Порт для входящих соединений. Без него раздача идёт только с теми, к кому подключились сами
    pub port: Option<u16>,
    /// Сколько файл качается после последнего обращения, см. [`WATCH`]
    pub watch: Duration,
    /// Сколько живёт гость после последнего обращения, см. [`GUEST`]
    pub guest: Duration,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Limits {
    pub down_bps: Option<u32>,
    pub up_bps: Option<u32>,
    /// Место под то, что только смотрят
    pub cache_bytes: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileInfo {
    pub path: String,
    pub size: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Info {
    pub hash: String,
    pub name: String,
    pub files: Vec<FileInfo>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub error: Option<String>,
    /// Проверяет то, что уже есть на диске
    pub checking: bool,
    pub paused: bool,
    pub down_bps: u64,
    pub up_bps: u64,
    pub peers: u32,
    pub files: Vec<FileStatus>,
}
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileStatus {
    pub done: u64,
    pub complete: bool,
    pub active: bool,
}

/// Разбирает файл .torrent. Путь с `..` или от корня — попытка записать мимо папки: такая раздача отвергается.
pub fn parse(torrent: &[u8]) -> anyhow::Result<Info> {
    let meta = librqbit::torrent_from_bytes(torrent)?;
    let hash = meta.info_hash.as_string();
    let info = meta.info.data.validate()?;
    let files = info
        .iter_file_details()
        .map(|f| {
            let path = f.filename.to_pathbuf();
            ensure!(path.components().all(|c| matches!(c, Component::Normal(_))), "в раздаче опасные пути файлов");
            Ok(FileInfo { path: path.to_string_lossy().into_owned(), size: f.len })
        })
        .collect::<anyhow::Result<Vec<_>>>()?;
    let name = info.name().map(|n| n.into_owned()).filter(|n| !n.is_empty()).unwrap_or_else(|| hash.clone());
    Ok(Info { hash, name, files })
}

/// То, что переживает перезапуск.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    /// Скачать целиком и не трогать
    keep: BTreeSet<usize>,
    paused: bool,
    /// Скачаны и проверены: читаются прямо с диска
    done: BTreeSet<usize>,
    /// Скачано байт в последний раз, когда раздача была открыта: занятое на диске включает и пустоты
    got: BTreeMap<usize, u64>,
    /// Когда смотрели, секунды от 1970
    used: BTreeMap<usize, u64>,
    /// В раздачу только заглянули: останется она, если её выберет человек
    guest: bool,
}
#[derive(Default)]
struct State {
    /// Когда к гостю обращались
    seen: Option<Instant>,
    saved: Saved,
    dirty: bool,
    watch: HashMap<usize, Instant>,
    streams: HashMap<usize, usize>,
    error: Option<String>,
}
impl State {
    fn watched(&self, i: usize) -> bool {
        self.streams.contains_key(&i) || self.watch.get(&i).is_some_and(|t| *t > Instant::now())
    }
    /// Что качать: выбранное навсегда и то, что смотрят.
    fn wanted(&self) -> BTreeSet<usize> {
        let keep = self.saved.keep.iter().filter(|_| !self.saved.paused);
        let watch = self.watch.iter().filter(|(_, t)| **t > Instant::now()).map(|(i, _)| i);
        keep.chain(watch).filter(|i| !self.saved.done.contains(i)).copied().collect()
    }
}

/// Скачанные и проверенные части файла: от и до, в байтах.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Have {
    pub size: u64,
    pub ranges: Vec<(u64, u64)>,
}

struct Live {
    torrent: Arc<ManagedTorrent>,
    cache: Cache,
    selected: BTreeSet<usize>,
    /// Держат участников гостевой раздачи: в ней не выбрано ничего, и без открытого потока librqbit прощается с ними —
    /// между двумя чтениями одного заголовка или раньше, чем начнётся первое
    anchors: Vec<Box<dyn Send>>,
}

pub struct Entry {
    pub info: Info,
    torrent: Mutex<Bytes>,
    cut: Cut,
    places: Vec<Place>,
    state: Mutex<State>,
    live: tokio::sync::Mutex<Option<Live>>,
}
impl Entry {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn torrent(&self) -> Bytes {
        self.torrent.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

pub struct Engine {
    options: Options,
    session: OnceCell<Arc<Session>>,
    entries: RwLock<HashMap<String, Arc<Entry>>>,
    limits: RwLock<Limits>,
    cache_used: AtomicU64,
    /// Гостя убирают и оставляют насовсем по очереди: иначе выбранная раздача пропала бы вместе с ним
    door: tokio::sync::Mutex<()>,
}

/// Проверенные куски открытой раздачи.
fn haves(s: &Arc<Session>, l: &Live) -> Option<Vec<u8>> {
    let broken = l.torrent.stats().error.is_some();
    let (bits, _) = librqbit::Api::new(s.clone(), None).api_dump_haves(l.torrent.info_hash().into()).ok().filter(|_| !broken)?;
    Some(bits.as_raw_slice().to_vec())
}

fn now() -> u64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}
fn limit(v: Option<u32>) -> Option<NonZeroU32> {
    v.and_then(NonZeroU32::new)
}

impl Engine {
    pub fn new(options: Options) -> anyhow::Result<Arc<Self>> {
        std::fs::create_dir_all(&options.root)?;
        let limits = Limits { cache_bytes: 20 << 30, ..Limits::default() };
        let engine = Self {
            options,
            session: OnceCell::new(),
            entries: RwLock::default(),
            limits: RwLock::new(limits),
            cache_used: AtomicU64::new(0),
            door: tokio::sync::Mutex::default(),
        };
        for f in std::fs::read_dir(&engine.options.root)?.flatten().map(|f| f.path()) {
            if f.extension().is_some_and(|e| e == "torrent") {
                let saved: Saved =
                    std::fs::read(f.with_extension("json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
                if saved.guest {
                    // Тот, кто заглядывал, о нём уже не помнит
                    let _ = std::fs::remove_dir_all(f.with_extension(""));
                    let _ = std::fs::remove_file(f.with_extension("json"));
                    if let Some(hash) = f.file_stem() {
                        let _ = std::fs::remove_file(engine.known(&hash.to_string_lossy()));
                    }
                    let _ = std::fs::remove_file(&f);
                    continue;
                }
                if let Err(e) = std::fs::read(&f).map_err(Into::into).and_then(|b| engine.insert(b.into(), saved)) {
                    tracing::warn!(file = %f.display(), error = format!("{e:#}"), "cannot read a saved torrent");
                }
            }
        }
        Ok(Arc::new(engine))
    }

    /// Торрент-клиент поднимается при первой раздаче: без неё сервис не ходит в DHT и не открывает порт.
    async fn session(&self) -> anyhow::Result<&Arc<Session>> {
        self.session
            .get_or_try_init(|| async {
                let l = *self.limits.read().unwrap_or_else(|e| e.into_inner());
                let listen = self
                    .options
                    .port
                    .map(|p| ListenerOptions { listen_addr: ([0, 0, 0, 0, 0, 0, 0, 0], p).into(), ..ListenerOptions::default() });
                // Своя папка и любой свободный порт: общие для всех программ на машине не дали бы запустить вторую
                let dht = DhtPersistenceConfig { config_filename: Some(self.options.root.join("dht.json")), ..Default::default() };
                // Раздачи заводим сами, а от прошлого запуска нужна только память о проверенных кусках
                let memory = self.options.root.join("known");
                let ours: BTreeSet<PathBuf> = self.all().iter().map(|e| self.known(&e.info.hash)).collect();
                for f in std::fs::read_dir(&memory).into_iter().flatten().flatten().map(|f| f.path()) {
                    if !ours.contains(&f) {
                        let _ = std::fs::remove_file(f);
                    }
                }
                let options = SessionOptions {
                    listen,
                    fastresume: true,
                    persistence: Some(SessionPersistenceConfig::Json { folder: Some(memory) }),
                    dht: Some(DhtSessionConfig { port: Some(0), persistence: Some(dht), ..Default::default() }),
                    ratelimits: LimitsConfig { upload_bps: limit(l.up_bps), download_bps: limit(l.down_bps) },
                    disable_local_service_discovery: true,
                    // Каждый открытый поток держит место до конца просмотра, а по умолчанию их всего восемь
                    runtime_worker_threads: Some(256),
                    ..SessionOptions::default()
                };
                Session::new_with_opts(self.options.root.clone(), options).await
            })
            .await
    }

    pub fn set_limits(&self, l: Limits) {
        *self.limits.write().unwrap_or_else(|e| e.into_inner()) = l;
        if let Some(s) = self.session.get() {
            s.ratelimits.set_download_bps(limit(l.down_bps));
            s.ratelimits.set_upload_bps(limit(l.up_bps));
        }
    }

    pub fn cache_used(&self) -> u64 {
        self.cache_used.load(Ordering::Relaxed)
    }

    pub fn get(&self, hash: &str) -> Option<Arc<Entry>> {
        self.entries.read().unwrap_or_else(|e| e.into_inner()).get(hash).cloned()
    }
    fn all(&self) -> Vec<Arc<Entry>> {
        self.entries.read().unwrap_or_else(|e| e.into_inner()).values().cloned().collect()
    }

    fn insert(&self, torrent: Bytes, saved: Saved) -> anyhow::Result<Arc<Entry>> {
        let info = parse(&torrent)?;
        let meta = librqbit::torrent_from_bytes(&torrent)?;
        let info2 = meta.info.data.validate()?;
        let piece = u64::from(info2.lengths().default_piece_length());
        let total = info2.lengths().total_length();
        let mut at = 0;
        let dir = self.options.root.join(&info.hash);
        let places = info
            .files
            .iter()
            .map(|f| {
                let (from, to) = (at, at + f.size);
                at = to;
                let head = ((from / piece + 1) * piece).min(total).min(to) - from;
                let tail = (to.saturating_sub(1) / piece * piece).max(from) - from;
                Place { path: dir.join(&f.path), from, len: f.size, head, tail: tail.min(f.size) }
            })
            .collect();
        let hash = info.hash.clone();
        let entry = Arc::new(Entry {
            info,
            torrent: Mutex::new(torrent),
            cut: Cut { piece, total },
            places,
            state: Mutex::new(State { saved, ..State::default() }),
            live: tokio::sync::Mutex::default(),
        });
        self.entries.write().unwrap_or_else(|e| e.into_inner()).insert(hash, entry.clone());
        Ok(entry)
    }

    fn file(&self, hash: &str, ext: &str) -> PathBuf {
        self.options.root.join(format!("{hash}.{ext}"))
    }

    /// Где librqbit держит память о проверенных кусках. Имя файла — его.
    fn known(&self, hash: &str) -> PathBuf {
        self.options.root.join("known").join(format!("{hash}.bitv"))
    }

    fn save(&self, e: &Entry) {
        let saved = {
            let mut s = e.state();
            if !std::mem::take(&mut s.dirty) {
                return;
            }
            s.saved.clone()
        };
        let part = self.file(&e.info.hash, "part");
        let done = serde_json::to_vec(&saved)
            .map_err(std::io::Error::other)
            .and_then(|b| std::fs::write(&part, b))
            .and_then(|()| std::fs::rename(&part, self.file(&e.info.hash, "json")));
        if let Err(error) = done {
            tracing::warn!(%error, "cannot save torrent state");
        }
    }

    /// Состав раздачи по magnet-ссылке.
    pub async fn resolve(&self, magnet: String) -> anyhow::Result<Bytes> {
        let options = AddTorrentOptions { list_only: true, ..AddTorrentOptions::default() };
        match self.session().await?.add_torrent(AddTorrent::from_url(magnet), Some(options)).await? {
            AddTorrentResponse::ListOnly(l) => Ok(l.torrent_bytes),
            AddTorrentResponse::AlreadyManaged(_, h) | AddTorrentResponse::Added(_, h) => {
                Ok(h.metadata.load_full().context("нет описания раздачи")?.torrent_bytes.clone())
            }
        }
    }

    /// Заводит раздачу. `keep` — что скачать целиком; повторный вызов дополняет список. Гость останется насовсем,
    /// когда его заведут обычным вызовом: скачанное начало при этом не пропадает.
    pub async fn put(&self, torrent: Bytes, keep: &[usize], guest: bool) -> anyhow::Result<Arc<Entry>> {
        let info = parse(&torrent)?;
        let door = self.door.lock().await;
        let entry = match self.get(&info.hash) {
            Some(e) => {
                // В файле раздачи бывает личный ключ трекера: качать надо с ключом того, кто выбрал, а не того, кто заглянул
                if !guest && e.state().saved.guest && e.torrent() != torrent {
                    tokio::fs::write(self.file(&info.hash, "torrent"), &torrent).await?;
                    *e.torrent.lock().unwrap_or_else(|x| x.into_inner()) = torrent;
                    self.close(&e, &mut *e.live.lock().await).await;
                }
                e
            }
            None => {
                let saved = Saved { guest, ..Saved::default() };
                // Сначала признак: сбой между записями не должен оставить гостя навсегда
                tokio::fs::write(self.file(&info.hash, "json"), serde_json::to_vec(&saved)?).await?;
                tokio::fs::write(self.file(&info.hash, "torrent"), &torrent).await?;
                self.insert(torrent, saved)?
            }
        };
        {
            let mut s = entry.state();
            s.saved.guest &= guest;
            s.seen = Some(Instant::now());
            // Пустой файл качать нечего, а готовым клиент его никогда не назовёт
            s.saved.keep.extend(keep.iter().filter(|i| entry.places.get(**i).is_some_and(|p| p.len > 0)));
            s.error = None;
            s.dirty = true;
        }
        self.save(&entry);
        drop(door);
        self.reconcile(&entry).await?;
        Ok(entry)
    }
    /// Убирает гостей, к которым давно не обращались.
    async fn see_off(&self) {
        let gone = |e: &Entry| {
            let s = e.state();
            let quiet = s.streams.is_empty() && s.wanted().is_empty();
            s.saved.guest && quiet && s.seen.is_none_or(|t| t.elapsed() > self.options.guest)
        };
        for e in self.all().into_iter().filter(|e| gone(e)) {
            let _door = self.door.lock().await;
            // Пока ждали, раздачу могли выбрать
            if gone(&e)
                && let Err(error) = self.forget(&e.info.hash, true).await
            {
                tracing::warn!(error = format!("{error:#}"), "cannot remove a guest torrent");
            }
        }
    }

    /// Эти файлы сейчас смотрят. Повторять, пока идёт просмотр.
    pub async fn watch(&self, e: &Arc<Entry>, files: &[usize]) -> anyhow::Result<()> {
        {
            let mut s = e.state();
            for i in files.iter().filter(|i| **i < e.places.len()) {
                s.watch.insert(*i, Instant::now() + self.options.watch);
                s.saved.used.insert(*i, now());
                s.dirty = true;
            }
        }
        self.reconcile(e).await
    }

    pub async fn set_paused(&self, e: &Arc<Entry>, paused: bool) -> anyhow::Result<()> {
        {
            let mut s = e.state();
            s.saved.paused = paused;
            s.error = None;
            s.dirty = true;
        }
        self.save(e);
        self.reconcile(e).await
    }

    /// Закрывает раздачу. Память о проверенных кусках librqbit при этом стирает, поэтому она возвращается на место —
    /// если только раздача не сломалась: тогда на диске может быть не то.
    async fn close(&self, e: &Entry, live: &mut Option<Live>) {
        let (Some(l), Some(s)) = (live.take(), self.session.get()) else { return };
        let hash = l.torrent.info_hash();
        let path = self.known(&e.info.hash);
        // Ещё сверяется: что помнили, то и помним
        let bits = match haves(s, &l) {
            None if l.torrent.stats().error.is_none() => tokio::fs::read(&path).await.ok(),
            bits => bits,
        };
        let _ = s.delete(TorrentIdOrHash::Hash(hash), false).await;
        if let Some(bits) = bits
            && let Err(error) = known::save(&path, &bits)
        {
            tracing::warn!(%error, "cannot remember the checked pieces");
        }
    }
    /// Готовит память к открытию: то, чего на диске уже нет, из неё уходит.
    async fn recall(&self, e: &Entry, done: &BTreeSet<usize>) -> std::io::Result<()> {
        let path = self.known(&e.info.hash);
        let saved = tokio::fs::read(&path).await.ok();
        match known::recall(saved, e.cut, &e.places, |i| done.contains(&i))? {
            Some(bits) => known::save(&path, &bits),
            None => {
                tracing::info!(hash = e.info.hash, "nothing is known about the pieces on disk: they will be checked");
                let _ = tokio::fs::remove_file(&path).await;
                Ok(())
            }
        }
    }

    /// Забывает раздачу. `files` — вместе со скачанным.
    pub async fn remove(&self, hash: &str, files: bool) -> anyhow::Result<()> {
        let _door = self.door.lock().await;
        self.forget(hash, files).await
    }
    async fn forget(&self, hash: &str, files: bool) -> anyhow::Result<()> {
        let Some(e) = self.entries.write().unwrap_or_else(|e| e.into_inner()).remove(hash) else { return Ok(()) };
        self.close(&e, &mut *e.live.lock().await).await;
        for ext in ["torrent", "json"] {
            let _ = tokio::fs::remove_file(self.file(hash, ext)).await;
        }
        let _ = tokio::fs::remove_file(self.known(hash)).await;
        if files {
            let _ = tokio::fs::remove_dir_all(self.options.root.join(hash)).await;
        }
        Ok(())
    }

    async fn open(&self, e: &Entry, wanted: &BTreeSet<usize>) -> anyhow::Result<Live> {
        // Готовые файлы заново не проверяем: они читаются мимо клиента
        let done = e.state().saved.done.clone();
        let guest = e.state().saved.guest;
        let cache = Cache::new(e.places.clone(), |i| done.contains(&i));
        // Порядок важен: память читает сам клиент, как только раздача заведена
        self.session().await?;
        if let Err(error) = self.recall(e, &done).await {
            tracing::warn!(%error, "cannot use the memory of checked pieces");
            let _ = tokio::fs::remove_file(self.known(&e.info.hash)).await;
        }
        let options = AddTorrentOptions {
            overwrite: true,
            only_files: Some(wanted.iter().copied().collect()),
            paused: guest,
            output_folder: Some(self.options.root.join(&e.info.hash).to_string_lossy().into_owned()),
            storage_factory: Some(Factory(cache.clone()).boxed()),
            ..AddTorrentOptions::default()
        };
        let torrent = self
            .session()
            .await?
            .add_torrent(AddTorrent::from_bytes(e.torrent()), Some(options))
            .await?
            .into_handle()
            .context("no torrent handle")?;
        Ok(Live { torrent, cache, selected: wanted.clone(), anchors: vec![] })
    }
    /// Встаёт у самого хвоста файла: лишнего не качает, а хвост понадобится — у MKV там оглавление.
    async fn anchor(&self, l: &mut Live, streams: &BTreeSet<usize>) -> anyhow::Result<()> {
        for i in streams {
            let mut f = l.torrent.clone().stream(*i).await?;
            f.seek(SeekFrom::End(-1)).await?;
            l.anchors.push(Box::new(f));
        }
        Ok(())
    }

    /// Приводит клиент к тому, что нужно сейчас: открывает раздачу, меняет выбор файлов, ставит на паузу.
    async fn reconcile(&self, e: &Entry) -> anyhow::Result<()> {
        let mut live = e.live.lock().await;
        let (wanted, streams) = {
            let s = e.state();
            if s.error.is_some() {
                return Ok(());
            }
            let streams: BTreeSet<usize> = s.streams.keys().filter(|i| !s.saved.done.contains(i)).copied().collect();
            (s.wanted(), streams)
        };
        let busy = !wanted.is_empty() || !streams.is_empty();
        if let Some(l) = &*live {
            let stats = l.torrent.stats();
            if let Some(error) = stats.error {
                e.state().error = Some(error.lines().next().unwrap_or("ошибка раздачи").to_string());
                self.close(e, &mut live).await;
                return Ok(());
            }
            self.note_done(e, l, &stats.file_progress);
            if busy && wanted.iter().chain(&streams).any(|i| l.cache.is_hidden(*i) && !e.state().saved.done.contains(i)) {
                self.close(e, &mut live).await;
            }
        }
        match &mut *live {
            None if busy => {
                let mut l = self.open(e, &wanted).await?;
                if e.state().saved.guest {
                    self.anchor(&mut l, &streams).await?;
                    self.session().await?.unpause(&l.torrent).await?;
                }
                *live = Some(l);
            }
            None => {}
            Some(l) => {
                let session = self.session().await?;
                let state = l.torrent.stats().state;
                if matches!(state, TorrentStatsState::Initializing { .. }) {
                    return Ok(());
                }
                if !e.state().saved.guest {
                    l.anchors.clear();
                }
                if busy && l.selected != wanted {
                    session.update_only_files(&l.torrent, &wanted.iter().copied().collect()).await?;
                    l.selected = wanted;
                }
                match state {
                    TorrentStatsState::Paused if busy => {
                        if e.state().saved.guest {
                            self.anchor(l, &streams).await?;
                        }
                        session.unpause(&l.torrent).await?;
                    }
                    TorrentStatsState::Live if !busy => {
                        l.anchors.clear();
                        session.pause(&l.torrent).await?;
                    }
                    _ => {}
                }
            }
        }
        Ok(())
    }

    fn note_done(&self, e: &Entry, l: &Live, progress: &[u64]) {
        let mut s = e.state();
        // Пока файлы сверяются, счёт идёт с нуля
        let counted = !matches!(l.torrent.stats().state, TorrentStatsState::Initializing { .. });
        for (i, p) in e.places.iter().enumerate() {
            if counted
                && !l.cache.is_hidden(i)
                && let Some(n) = progress.get(i)
                && s.saved.got.insert(i, *n) != Some(*n)
            {
                s.dirty = true;
            }
            if p.len > 0 && progress.get(i).is_some_and(|n| *n >= p.len) && !l.cache.is_hidden(i) && s.saved.done.insert(i) {
                s.dirty = true;
            }
        }
    }

    pub async fn status(&self, e: &Entry) -> Status {
        let stats = e.live.lock().await.as_ref().map(|l| (l.torrent.stats(), l.cache.clone()));
        let s = e.state();
        let live = stats.as_ref().and_then(|x| x.0.live.as_ref());
        let speed = |mbps: f64| (mbps * 1_048_576.0) as u64;
        Status {
            error: s.error.clone(),
            checking: stats.as_ref().is_some_and(|x| matches!(x.0.state, TorrentStatsState::Initializing { .. })),
            paused: s.saved.paused,
            down_bps: live.map_or(0, |l| speed(l.download_speed.mbps)),
            up_bps: live.map_or(0, |l| speed(l.upload_speed.mbps)),
            peers: live.map_or(0, |l| l.snapshot.peer_stats.live),
            files: (e.places.iter().enumerate())
                .map(|(i, p)| {
                    let complete = p.len == 0 || s.saved.done.contains(&i);
                    let known = stats.as_ref().filter(|x| !x.1.is_hidden(i)).and_then(|x| x.0.file_progress.get(i).copied());
                    let done = if complete {
                        p.len
                    } else {
                        known.unwrap_or_else(|| s.saved.got.get(&i).map_or(0, |n| disk_size(&p.path).min(*n)))
                    };
                    FileStatus { done, complete, active: s.watched(i) }
                })
                .collect(),
        }
    }

    /// Какие части файла уже есть. Закрытая раздача о них не знает: тогда пусто.
    pub async fn have(&self, e: &Entry, i: usize) -> Option<Have> {
        let size = e.places.get(i)?.len;
        if size == 0 || e.state().saved.done.contains(&i) {
            return Some(Have { size, ranges: vec![(0, size)] });
        }
        let none = Some(Have { size, ranges: vec![] });
        let torrent = match e.live.lock().await.as_ref().filter(|l| !l.cache.is_hidden(i)) {
            Some(l) => l.torrent.clone(),
            None => return none,
        };
        let Some(session) = self.session.get() else { return none };
        let Ok((bits, _)) = librqbit::Api::new(session.clone(), None).api_dump_haves(torrent.info_hash().into()) else { return none };
        let ranges = torrent.with_metadata(|m| {
            let piece = u64::from(m.info.lengths().default_piece_length());
            let Some(f) = m.file_infos.get(i) else { return vec![] };
            let mut out: Vec<(u64, u64)> = vec![];
            for p in f.piece_range.clone().filter(|p| bits.get(*p as usize).is_some_and(|b| *b)) {
                let from = (u64::from(p) * piece).saturating_sub(f.offset_in_torrent);
                let to = ((u64::from(p) + 1) * piece - f.offset_in_torrent).min(size);
                match out.last_mut() {
                    Some(last) if last.1 >= from => last.1 = to,
                    _ => out.push((from, to)),
                }
            }
            out
        });
        Some(Have { size, ranges: ranges.unwrap_or_default() })
    }

    /// Готовый файл читается прямо с диска. Пропал или обрезан — значит, не готов.
    pub async fn ready(&self, e: &Entry, i: usize) -> Option<tokio::fs::File> {
        if !e.state().saved.done.contains(&i) {
            return None;
        }
        let p = e.places.get(i)?;
        if let Ok(f) = tokio::fs::File::open(&p.path).await
            && f.metadata().await.is_ok_and(|m| m.len() == p.len)
        {
            return Some(f);
        }
        let mut s = e.state();
        s.saved.done.remove(&i);
        s.dirty = true;
        None
    }

    /// Поток по файлу, который ещё качается.
    pub async fn stream(
        &self,
        e: &Entry,
        i: usize,
    ) -> anyhow::Result<impl tokio::io::AsyncRead + tokio::io::AsyncSeek + Unpin + Send + use<>> {
        self.reconcile(e).await?;
        if let Some(error) = e.state().error.clone() {
            anyhow::bail!(error);
        }
        let torrent = e.live.lock().await.as_ref().context("раздача закрыта")?.torrent.clone();
        torrent.stream(i).await
    }

    pub fn hold(&self, e: &Arc<Entry>, i: usize) -> Hold {
        let mut s = e.state();
        *s.streams.entry(i).or_default() += 1;
        s.saved.used.insert(i, now());
        s.seen = Some(Instant::now());
        s.dirty = true;
        Hold(e.clone(), i)
    }

    /// Убирает давно не смотренное, пока кэш больше лимита или на диске тесно. `limit` = 0 — убрать всё лишнее.
    pub async fn trim(&self, limit: u64) {
        let entries = self.all();
        let mut found = Vec::new();
        let mut total = 0;
        for e in &entries {
            let s = e.state();
            for (i, p) in e.places.iter().enumerate().filter(|(i, _)| !s.saved.keep.contains(i)) {
                let size = disk_size(&p.path);
                total += size;
                // Крайние куски остаются и после уборки
                let rest = p.head + p.len.saturating_sub(p.tail.max(p.head));
                // Чего не открывали, того на диске почти нет; убранное не открывали заново
                if let Some(used) = s.saved.used.get(&i)
                    && size > rest
                    && !s.watched(i)
                {
                    found.push((*used, size - rest, e.clone(), i));
                }
            }
        }
        found.sort_by_key(|f| f.0);
        let free = rustix::fs::statvfs(&self.options.root).map_or(u64::MAX, |v| v.f_bavail * v.f_frsize);
        let mut extra = total.saturating_sub(limit).max(RESERVE.saturating_sub(free));
        for (_, size, e, i) in found {
            if extra == 0 {
                break;
            }
            let live = e.live.lock().await;
            {
                // Пока ждали, файл могли открыть
                let mut s = e.state();
                if s.watched(i) {
                    continue;
                }
                s.saved.done.remove(&i);
                s.saved.used.remove(&i);
                s.dirty = true;
            }
            let result = match &*live {
                Some(l) => l.cache.evict(i),
                None => shrink(&e.places[i]),
            };
            match result {
                Ok(()) => {
                    extra = extra.saturating_sub(size);
                    total = total.saturating_sub(size);
                }
                Err(error) => tracing::warn!(error = format!("{error:#}"), "cannot evict a cached file"),
            }
        }
        self.cache_used.store(total, Ordering::Relaxed);
    }

    pub async fn run(self: Arc<Self>) {
        let mut tick = tokio::time::interval(TICK);
        let mut trimmed: Option<Instant> = None;
        loop {
            tick.tick().await;
            for e in self.all() {
                if let Err(error) = self.reconcile(&e).await {
                    tracing::warn!(hash = e.info.hash, error = format!("{error:#}"), "torrent failed");
                    e.state().error = Some(format!("{error:#}"));
                }
                self.save(&e);
            }
            if trimmed.is_none_or(|t| t.elapsed() > TICK * 5) {
                trimmed = Some(Instant::now());
                self.see_off().await;
                let limit = self.limits.read().unwrap_or_else(|e| e.into_inner()).cache_bytes;
                self.trim(limit).await;
            }
        }
    }

    pub async fn stop(&self) {
        for e in self.all() {
            self.save(&e);
        }
        if let Some(s) = self.session.get() {
            // Сам клиент дописывает память в фоне и до выхода может не успеть
            for e in self.all() {
                if let Ok(live) = e.live.try_lock()
                    && let Some(bits) = live.as_ref().and_then(|l| haves(s, l))
                {
                    let _ = known::save(&self.known(&e.info.hash), &bits);
                }
            }
            let _ = tokio::time::timeout(Duration::from_secs(10), s.stop()).await;
        }
    }
}

/// Пока жив, файл считается открытым.
pub struct Hold(Arc<Entry>, usize);
impl Drop for Hold {
    fn drop(&mut self) {
        let mut s = self.0.state();
        s.seen = Some(Instant::now());
        if let Some(n) = s.streams.get_mut(&self.1) {
            *n -= 1;
            if *n == 0 {
                s.streams.remove(&self.1);
            }
        }
    }
}
