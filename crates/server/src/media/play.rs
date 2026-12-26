//! Сеансы воспроизведения и HLS.
//!
//! Видео и каждая озвучка — отдельные «ленты» ([`Rendition`]). Границы сегментов известны заранее,
//! поэтому плейлист сразу полный, а ffmpeg запускается с того сегмента, который попросили. Он
//! пишет в трубу; когда плеер отстаёт, мы перестаём читать, и ffmpeg сам встаёт на паузу.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fmt::Write as _,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering},
    },
    time::Duration,
};

use anyhow::{Context, bail};
use bytes::{BufMut, Bytes, BytesMut};
use tokio::{io::AsyncReadExt, sync::Notify, task::AbortHandle};
use uuid::Uuid;

use super::{
    decide::{self, Decision},
    dovi,
    fmp4::{self, Event, Splitter},
    hw::{self, Encoder, Tune},
    probe::{command, input},
};
use crate::{
    auth::User,
    error::{AppError, AppResult},
    flow::Trace,
    library::streaming::Open,
    routes::tracks::Subtitle,
};

const VIDEO_SEG_MS: i64 = 6000;
/// 300 кадров AAC по 1024 отсчёта при 48 кГц — ровно, без остатка: сегменты разных запусков стыкуются
const AUDIO_SEG_MS: i64 = 6400;
const RATE: u64 = 48_000;
const AAC_FRAME: u64 = 1024;
/// На сколько сегментов ffmpeg забегает вперёд
pub const AHEAD: usize = 6;
/// Сколько прошлых сегментов хранить на диске
const BEHIND: usize = 10;
const WAIT: Duration = Duration::from_secs(40);
/// Из раздачи данные идут от чужих людей: ждём дольше
const WAIT_TORRENT: Duration = Duration::from_secs(90);
/// Длина куска субтитров у файла, который ещё качается. Ради текста скачивается и видео за это время:
/// у плотного файла минута — это сотня мегабайт
pub const SUB_PART_MS: i64 = 20_000;
/// Без запросов дольше — ffmpeg останавливается; сеанс живёт и продолжит с того же места
const IDLE_MS: i64 = 90_000;
const FORGET_MS: i64 = 12 * 3600 * 1000;
/// Столько прежний сеанс устройства дослуживает, пока плеер переходит на новый
const GRACE_MS: i64 = 15_000;
/// Столько помним, почему просмотр закончили за человека
const EPITAPH_MS: i64 = 30 * 60_000;
/// Дыру в копируемом звуке длиннее этой заполняем тишиной
const HOLE_MS: i64 = 100;
/// Видео кончилось раньше места, с которого просят: отступаем и тянем последний кадр
const TAIL_BACK_MS: [i64; 3] = [0, 15_000, 120_000];

/// Сколько перекодирований видео идёт прямо сейчас.
static TRANSCODING: AtomicUsize = AtomicUsize::new(0);
/// Место под одно перекодирование: держится, пока ffmpeg нужен зрителю.
struct Slot;
impl Slot {
    fn take(limit: usize) -> Option<Self> {
        TRANSCODING.try_update(Ordering::AcqRel, Ordering::Acquire, |n| (n < limit).then_some(n + 1)).ok().map(|_| Self)
    }
}
impl Drop for Slot {
    fn drop(&mut self) {
        TRANSCODING.fetch_sub(1, Ordering::AcqRel);
    }
}
pub const BUSY: &str = "сервер уже перекодирует видео для других зрителей, попробуйте позже";

pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Clone, Debug)]
pub enum VideoPlan {
    Copy { hevc: bool, keyframes: Vec<i32> },
    Transcode { height: i32, source_height: i32, tone: Option<String>, burn: Option<i32>, encoder: Encoder, kbps: u32, tune: Tune },
}
#[derive(Clone, Debug)]
pub struct AudioPlan {
    pub track_id: Uuid,
    pub path: PathBuf,
    pub stream: i32,
    pub start_ms: i64,
    pub offset_ms: i64,
    pub copy: bool,
    pub codec: String,
    pub channels: i32,
    pub lang: Option<String>,
    /// Во сколько раз громче при сведении в стерео
    pub boost: f64,
    /// Подпись для системного меню Safari
    pub name: String,
}
/// Текстовые субтитры для системного плеера: полный экран iPhone, AirPlay, картинка в картинке.
#[derive(Clone, Debug)]
pub struct Caption {
    pub track_id: Uuid,
    pub name: String,
    pub lang: Option<String>,
}
#[derive(Clone, Debug)]
pub struct Plan {
    pub path: PathBuf,
    pub start_ms: i64,
    pub duration_ms: i64,
    pub width: i32,
    pub height: i32,
    pub fps: Option<f32>,
    pub hdr: Option<String>,
    pub bitrate: Option<i64>,
    pub video: VideoPlan,
    pub audio: Vec<AudioPlan>,
    pub selected_audio: Option<Uuid>,
    /// Сколько видео сервер перекодирует одновременно
    pub max_transcodes: usize,
    /// На сколько отрезков готовить вперёд
    pub ahead: usize,
}

pub struct Session {
    pub id: Uuid,
    /// Запись в журнале просмотров: вернулись к той же серии вскоре — это тот же просмотр
    pub log_id: Option<Uuid>,
    /// Вход, с которого смотрят: одно устройство — одно перекодирование
    pub login: Uuid,
    pub user_id: Uuid,
    pub user_name: String,
    pub title_id: Uuid,
    pub title: String,
    pub episode_id: Option<Uuid>,
    pub episode: Option<String>,
    /// Играет бонус: ни места, ни отметок он не оставляет
    pub extra: bool,
    pub file_id: Uuid,
    pub platform: String,
    pub decision: Decision,
    pub plan: Plan,
    /// Озвучка и субтитры, которые уже запомнены для тайтла: меняются вместе с выбором в плеере
    pub chosen: Mutex<(Option<Uuid>, Option<Uuid>)>,
    /// Шрифты и субтитры, которые разрешено отдавать по ключу сеанса: дорожка → файл
    pub texts: HashMap<Uuid, Uuid>,
    /// Субтитры, которые нашлись уже во время просмотра
    found: Mutex<Vec<Subtitle>>,
    /// Раздача, из которой идёт видео
    pub torrent: Option<Open>,
    /// Вопросы о кадрах для перемотки
    pub asked: crate::library::frames::Asked,
    pub captions: Vec<Caption>,
    /// Видео ещё качается: субтитры отдаются кусками
    pub partial: AtomicBool,
    /// Шёл ли просмотр по прошлому отчёту
    pub playing: AtomicBool,
    /// Начало титров или эндинга: отсюда серия считается досмотренной
    pub credits_ms: Option<i64>,
    pub position_ms: AtomicI64,
    /// Время последнего отчёта: из разницы считается честно просмотренное
    pub reported_at: AtomicI64,
    pub last_seen: AtomicI64,
    /// Предел одновременных просмотров человека; -1 — без предела
    streams: AtomicI64,
    /// До какого времени открыт доступ
    until: AtomicI64,
    /// Когда устройство включило другое; 0 — это и есть его просмотр
    released_at: AtomicI64,
    closed: AtomicBool,
    /// Слова администратора, которые зритель ещё не видел
    pub message: Mutex<Option<String>>,
    /// Журнал передачи
    pub trace: Arc<Trace>,
    dir: PathBuf,
    video: Arc<Rendition>,
    audio: Vec<Arc<Rendition>>,
}

/// Почему просмотр закончили за человека.
#[derive(Clone, Debug)]
pub enum End {
    /// Доступ закрыт
    Closed(&'static str, String),
    /// Просмотр остановлен, но войти и смотреть дальше можно
    Stopped(&'static str, String),
}
impl From<End> for AppError {
    fn from(e: End) -> Self {
        match e {
            End::Closed(code, message) => Self::Closed { code, message },
            End::Stopped(code, message) => Self::Stopped { code, message },
        }
    }
}

#[derive(Default)]
struct Table {
    map: HashMap<Uuid, Arc<Session>>,
    /// Просмотры, которые вот-вот начнутся: человек и вход
    coming: Vec<(Uuid, Uuid)>,
    ended: HashMap<Uuid, (i64, End)>,
    /// Журналы законченных сеансов, которые ещё не записаны
    traces: Vec<Arc<Trace>>,
}
impl Table {
    /// Кто из просмотров человека занимает место, кроме того, что начинается со входа `login`.
    fn seated(&self, user: Uuid, now: i64) -> impl Iterator<Item = &Arc<Session>> {
        self.map.values().filter(move |s| s.user_id == user && s.seated(now))
    }
}

/// Место под просмотр, который готовится: пока он держится, второй запрос его не займёт.
pub struct Seat {
    of: Arc<Sessions>,
    who: (Uuid, Uuid),
}
impl Drop for Seat {
    fn drop(&mut self) {
        let mut t = lock(&self.of.table);
        if let Some(i) = t.coming.iter().position(|c| *c == self.who) {
            t.coming.swap_remove(i);
        }
    }
}

#[derive(Default)]
pub struct Sessions {
    table: Mutex<Table>,
}

impl Sessions {
    /// Сеанс, к которому обратился плеер. Простоявший или уступивший место занимает его снова, если оно есть.
    pub fn get(&self, id: Uuid) -> AppResult<Arc<Session>> {
        let now = now_ms();
        let t = lock(&self.table);
        let Some(s) = t.map.get(&id).cloned() else {
            return Err(t.ended.get(&id).map_or(AppError::NotFound, |e| e.1.clone().into()));
        };
        if now >= s.until.load(Ordering::Relaxed) {
            drop(t);
            let end = End::Closed("access_expired", "срок доступа вышел".into());
            self.end(id, end.clone());
            return Err(end.into());
        }
        let released = s.released_at.load(Ordering::Relaxed);
        if !s.seated(now) && now - released > GRACE_MS {
            let limit = s.streams.load(Ordering::Relaxed);
            if limit >= 0 && t.seated(s.user_id, now).count() as i64 >= limit {
                return Err(AppError::Conflict {
                    code: "streams_limit", message: "вы уже смотрите на другом устройстве".into()
                });
            }
            s.released_at.store(0, Ordering::Relaxed);
        }
        s.last_seen.store(now, Ordering::Relaxed);
        Ok(s)
    }
    /// То же без отметки «живой»: посмотреть на сеанс или закончить его.
    pub fn peek(&self, id: Uuid) -> AppResult<Arc<Session>> {
        let t = lock(&self.table);
        t.map.get(&id).cloned().ok_or_else(|| t.ended.get(&id).map_or(AppError::NotFound, |e| e.1.clone().into()))
    }
    /// Запрос ждал видео, а сеанс тем временем закончили: ответить надо причиной.
    pub fn explain(&self, id: Uuid, e: AppError) -> AppError {
        match e {
            AppError::NotFound => self.peek(id).err().unwrap_or(AppError::NotFound),
            e => e,
        }
    }
    /// Чьи журналы пора записать: живые и только что законченные.
    pub fn traces(&self) -> Vec<Arc<Trace>> {
        let mut t = lock(&self.table);
        let mut out = std::mem::take(&mut t.traces);
        out.extend(t.map.values().map(|s| s.trace.clone()));
        out
    }
    pub fn all(&self) -> Vec<Arc<Session>> {
        lock(&self.table).map.values().cloned().collect()
    }
    /// Живые сеансы: были запросы за последние полторы минуты, и устройство не включило другое.
    pub fn live(&self) -> Vec<Arc<Session>> {
        let now = now_ms();
        self.all().into_iter().filter(|s| s.seated(now)).collect()
    }
    pub fn transcodes(&self) -> usize {
        self.live().iter().filter(|s| s.decision.video == decide::How::Transcode).count()
    }
    /// Занимает место под новый просмотр. Одно устройство — один просмотр, поэтому перемотка, смена качества и
    /// переподключение второго места не просят. Нет места — отдаёт то, что его занимает.
    pub fn reserve(self: &Arc<Self>, u: &User) -> Result<Seat, Vec<Arc<Session>>> {
        let mut t = lock(&self.table);
        if let Some(limit) = u.limits().streams {
            let mut others: Vec<Uuid> = t.coming.iter().filter(|c| c.0 == u.id).map(|c| c.1).collect();
            let playing: Vec<Arc<Session>> = t.seated(u.id, now_ms()).filter(|s| s.login != u.session_id).cloned().collect();
            others.extend(playing.iter().map(|s| s.login));
            others.retain(|l| *l != u.session_id);
            others.sort_unstable();
            others.dedup();
            if others.len() >= limit as usize {
                return Err(playing);
            }
        }
        let who = (u.id, u.session_id);
        t.coming.push(who);
        Ok(Seat { of: self.clone(), who })
    }
    /// Устройство включило что-то новое: прошлый сеанс отпускает ffmpeg. Вернутся к нему — запустится снова.
    pub fn release(&self, login: Uuid) {
        Self::let_go(&lock(&self.table), login);
    }
    fn let_go(t: &Table, login: Uuid) {
        let now = now_ms();
        for s in t.map.values().filter(|s| s.login == login && s.released_at.load(Ordering::Relaxed) == 0) {
            s.stop();
            s.last_seen.fetch_min(now - IDLE_MS, Ordering::Relaxed);
            s.released_at.store(now, Ordering::Relaxed);
        }
    }
    pub fn insert(&self, s: Session) -> Arc<Session> {
        let s = Arc::new(s);
        let mut t = lock(&self.table);
        // Два запроса с одного устройства сразу: место займёт последний
        Self::let_go(&t, s.login);
        t.map.insert(s.id, s.clone());
        s
    }
    pub fn remove(&self, id: Uuid) -> Option<Arc<Session>> {
        let mut t = lock(&self.table);
        let s = t.map.remove(&id)?;
        s.trace.note("closed", s.position_ms.load(Ordering::Relaxed));
        t.traces.push(s.trace.clone());
        drop(t);
        s.close();
        let dir = s.dir.clone();
        tokio::spawn(async move {
            let _ = tokio::fs::remove_dir_all(dir).await;
        });
        Some(s)
    }
    /// Заканчивает просмотр за человека: дальше на любой запрос плеера ответом будет причина.
    pub fn end(&self, id: Uuid, why: End) {
        lock(&self.table).ended.insert(id, (now_ms(), why));
        self.remove(id);
    }
    /// Раз в минуту: гасит брошенные ffmpeg, забывает старые сеансы.
    pub fn sweep(&self) {
        let now = now_ms();
        lock(&self.table).ended.retain(|_, e| now - e.0 < EPITAPH_MS);
        for s in self.all() {
            let idle = now - s.last_seen.load(Ordering::Relaxed);
            if idle > FORGET_MS {
                self.remove(s.id);
            } else if idle > IDLE_MS {
                s.stop();
            }
        }
    }
}

pub struct NewSession {
    pub log_id: Option<Uuid>,
    pub login: Uuid,
    pub user_id: Uuid,
    pub user_name: String,
    pub title_id: Uuid,
    pub title: String,
    pub episode_id: Option<Uuid>,
    pub episode: Option<String>,
    /// Играет бонус: ни места, ни отметок он не оставляет
    pub extra: bool,
    pub file_id: Uuid,
    pub platform: String,
    pub decision: Decision,
    pub plan: Plan,
    pub subtitle: Option<Uuid>,
    pub texts: HashMap<Uuid, Uuid>,
    /// Раздача, из которой идёт видео
    pub torrent: Option<Open>,
    pub captions: Vec<Caption>,
    pub credits_ms: Option<i64>,
    pub position_ms: i64,
}

impl Session {
    pub fn new(n: NewSession, cache: &Path) -> Self {
        // v4: id входит в адрес видео и должен быть неугадываемым
        let id = Uuid::new_v4();
        let dir = cache.join(id.to_string());
        let video = Rendition::new(Source::Video, &n.plan, dir.join("v"), n.position_ms);
        let audio =
            (0..n.plan.audio.len()).map(|i| Rendition::new(Source::Audio(i), &n.plan, dir.join(format!("a{i}")), n.position_ms)).collect();
        let p = &n.plan;
        let way = serde_json::json!({
            "video": n.decision.video, "audio": n.decision.audio, "why": n.decision.reason, "width": p.width, "height": p.height,
            "toHeight": match p.video { VideoPlan::Transcode { height, .. } => Some(height), VideoPlan::Copy { .. } => None },
            "fps": p.fps, "bitrate": p.bitrate, "hdr": p.hdr, "torrent": n.torrent.is_some(),
        });
        let who = (id, n.user_id, n.title_id, n.login);
        let trace = Trace::new(who, n.episode.clone(), n.platform.clone(), way, p.fps, n.torrent.is_some());
        Self {
            id,
            trace: Arc::new(trace),
            log_id: n.log_id,
            login: n.login,
            user_id: n.user_id,
            user_name: n.user_name,
            title_id: n.title_id,
            title: n.title,
            episode_id: n.episode_id,
            episode: n.episode,
            extra: n.extra,
            file_id: n.file_id,
            platform: n.platform,
            decision: n.decision,
            chosen: Mutex::new((n.plan.selected_audio, n.subtitle)),
            plan: n.plan,
            texts: n.texts,
            found: Mutex::default(),
            asked: Default::default(),
            partial: n.torrent.as_ref().is_some_and(|t| t.partial).into(),
            torrent: n.torrent,
            captions: n.captions,
            credits_ms: n.credits_ms,
            playing: AtomicBool::new(false),
            position_ms: AtomicI64::new(n.position_ms),
            reported_at: AtomicI64::new(now_ms()),
            last_seen: AtomicI64::new(now_ms()),
            streams: AtomicI64::new(-1),
            until: AtomicI64::new(i64::MAX),
            released_at: AtomicI64::new(0),
            closed: AtomicBool::new(false),
            message: Mutex::default(),
            dir,
            video,
            audio,
        }
    }

    fn stop(&self) {
        self.video.stop();
        self.audio.iter().for_each(|a| a.stop());
    }

    /// Занимает ли просмотр место: оборвавшийся освобождает его сам.
    fn seated(&self, now: i64) -> bool {
        self.released_at.load(Ordering::Relaxed) == 0 && now - self.last_seen.load(Ordering::Relaxed) <= IDLE_MS
    }
    /// Права человека, которые проверяются на каждом запросе видео: вход у таких запросов не виден.
    pub fn obey(&self, u: &User) {
        self.streams.store(u.limits().streams.map_or(-1, i64::from), Ordering::Relaxed);
        self.until.store(u.until().map_or(i64::MAX, |t| t.timestamp_millis()), Ordering::Relaxed);
    }
    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Relaxed)
    }

    /// Сеанс закончен насовсем: ждущие запросы не должны запустить ffmpeg заново.
    fn close(&self) {
        self.closed.store(true, Ordering::Relaxed);
        for r in self.audio.iter().chain([&self.video]) {
            lock(&r.state).closed = true;
            r.stop();
        }
    }

    pub fn rendition(&self, name: &str) -> AppResult<&Arc<Rendition>> {
        if name == "v" {
            return Ok(&self.video);
        }
        let i = self.plan.audio.iter().position(|a| a.track_id.to_string() == name).ok_or(AppError::NotFound)?;
        Ok(&self.audio[i])
    }

    /// Мастер-плейлист. Кодек видео берётся из настоящего init, поэтому заодно прогревается начало.
    /// `native` — для системного плеера Safari: понятные подписи вместо id и субтитры внутри плейлиста.
    /// `captions` — для приложений Apple: субтитры внутри, а имена дорожек остаются id.
    pub async fn master(&self, native: bool, captions: bool) -> AppResult<String> {
        let at = self.position_ms.load(Ordering::Relaxed);
        let init = self.video.init(self.video.segment_at(at)).await?;
        let codec = fmp4::codec_string(&init).unwrap_or_else(|| "avc1.640028".into());
        let p = &self.plan;
        let mut m = String::from("#EXTM3U\n#EXT-X-VERSION:7\n#EXT-X-INDEPENDENT-SEGMENTS\n");
        let mut codecs = vec![codec];
        let mut names = Vec::new();
        for a in &p.audio {
            let selected = p.selected_audio == Some(a.track_id);
            let (codec, channels) = if a.copy {
                (
                    match a.codec.as_str() {
                        "ac3" => "ac-3",
                        "eac3" => "ec-3",
                        _ => "mp4a.40.2",
                    },
                    a.channels,
                )
            } else {
                ("mp4a.40.2", a.channels)
            };
            if !codecs.iter().any(|c| c == codec) {
                codecs.push(codec.into());
            }
            let _ = write!(
                m,
                "#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"a\",NAME=\"{}\",",
                if native { menu_name(&a.name, &mut names) } else { a.track_id.to_string() }
            );
            if let Some(l) = lang_tag(a.lang.as_deref()) {
                let _ = write!(m, "LANGUAGE=\"{l}\",");
            }
            let yes = if selected { "YES" } else { "NO" };
            // Safari иначе берёт озвучку по языку системы, а не выбранную
            let auto = if native { yes } else { "YES" };
            let _ = writeln!(m, "DEFAULT={yes},AUTOSELECT={auto},CHANNELS=\"{channels}\",URI=\"{}/index.m3u8\"", a.track_id);
        }
        let captions = if native || captions { self.captions.as_slice() } else { &[] };
        names.clear();
        for c in captions {
            let name = if native { menu_name(&c.name, &mut names) } else { c.track_id.to_string() };
            let _ = write!(m, "#EXT-X-MEDIA:TYPE=SUBTITLES,GROUP-ID=\"s\",NAME=\"{name}\",");
            if let Some(l) = lang_tag(c.lang.as_deref()) {
                let _ = write!(m, "LANGUAGE=\"{l}\",");
            }
            // FORCED=YES система прячет из меню, поэтому все дорожки обычные
            let _ = writeln!(m, "DEFAULT=NO,AUTOSELECT=NO,FORCED=NO,URI=\"{}/index.m3u8\"", c.track_id);
        }
        let (w, h, kbps) = match &p.video {
            VideoPlan::Copy { .. } => (p.width, p.height, p.bitrate.map_or(decide::kbps(p.height), |b| (b / 1000) as u32)),
            VideoPlan::Transcode { height, kbps, .. } => (scaled_width(p.width, p.height, *height), *height, *kbps),
        };
        let range = match (&p.video, p.hdr.as_deref()) {
            (VideoPlan::Copy { .. }, Some("hlg")) => "HLG",
            (VideoPlan::Copy { .. }, Some(_)) => "PQ",
            _ => "SDR",
        };
        // CLOSED-CAPTIONS=NONE: иначе плеер Apple добавляет пустую кнопку «Субтитры» для титров внутри видео
        let _ = write!(
            m,
            "#EXT-X-STREAM-INF:BANDWIDTH={},RESOLUTION={w}x{h},CODECS=\"{}\",VIDEO-RANGE={range},CLOSED-CAPTIONS=NONE",
            (u64::from(kbps) + 400) * 1500,
            codecs.join(",")
        );
        if let Some(f) = p.fps.filter(|f| *f > 1.0 && *f < 300.0) {
            let _ = write!(m, ",FRAME-RATE={f:.3}");
        }
        if !p.audio.is_empty() {
            m.push_str(",AUDIO=\"a\"");
        }
        if !captions.is_empty() {
            m.push_str(",SUBTITLES=\"s\"");
        }
        m.push_str("\nv/index.m3u8\n");
        Ok(m)
    }

    /// Субтитры — один отрезок на весь файл: WebVTT уже готов целиком.
    /// Субтитры внутри файла, который ещё качается, отдаются кусками.
    pub fn found(&self, s: Subtitle) {
        lock(&self.found).push(s);
    }
    pub fn all_found(&self) -> Vec<Subtitle> {
        lock(&self.found).clone()
    }
    /// Файл дорожки, которую разрешено отдавать по ключу сеанса.
    pub fn text(&self, track: Uuid) -> Option<Uuid> {
        let found = || lock(&self.found).iter().find(|s| s.id == track).map(|s| s.file_id);
        self.texts.get(&track).copied().or_else(found)
    }
    pub fn in_parts(&self, track: Uuid) -> bool {
        self.partial.load(Ordering::Relaxed) && self.texts.get(&track) == Some(&self.file_id)
    }

    pub fn caption_playlist(&self, name: &str) -> Option<String> {
        let c = self.captions.iter().find(|c| c.track_id.to_string() == name)?;
        // Файл ещё качается: весь текст сразу достать нельзя
        let step = if self.in_parts(c.track_id) { SUB_PART_MS } else { i64::MAX };
        let total = self.plan.duration_ms.max(1);
        let mut out = format!(
            "#EXTM3U\n#EXT-X-VERSION:7\n#EXT-X-TARGETDURATION:{}\n#EXT-X-MEDIA-SEQUENCE:0\n#EXT-X-PLAYLIST-TYPE:VOD\n",
            (total.min(step) + 999) / 1000
        );
        for (n, at) in (0..total).step_by(usize::try_from(step).unwrap_or(usize::MAX)).enumerate() {
            let part = if step < total { format!("?part={n}") } else { String::new() };
            let _ = write!(out, "#EXTINF:{},\n../../subs/{}.vtt{part}\n", secs((total - at).min(step)), c.track_id);
        }
        out.push_str("#EXT-X-ENDLIST\n");
        Some(out)
    }
}

fn lang_tag(l: Option<&str>) -> Option<&str> {
    l.filter(|l| !l.is_empty() && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
}

/// Подпись внутри группы HLS обязана быть одна такая и без кавычек.
fn menu_name(raw: &str, taken: &mut Vec<String>) -> String {
    let base: String = raw.chars().map(|c| if c == '"' || c.is_control() { ' ' } else { c }).collect();
    let base = if base.trim().is_empty() { "—" } else { base.trim() };
    let name =
        (1..).map(|n| if n == 1 { base.to_string() } else { format!("{base} {n}") }).find(|n| !taken.contains(n)).unwrap_or_default();
    taken.push(name.clone());
    name
}

#[cfg(test)]
mod menu_tests {
    use super::menu_name;

    #[test]
    fn names_are_unique_and_unquoted() {
        let mut t = Vec::new();
        assert_eq!(menu_name("Русский", &mut t), "Русский");
        assert_eq!(menu_name("Русский", &mut t), "Русский 2");
        assert_eq!(menu_name("\"Кино\"\n", &mut t), "Кино");
        assert_eq!(menu_name(" ", &mut t), "—");
    }
}

fn scaled_width(w: i32, h: i32, to: i32) -> i32 {
    if h <= 0 {
        return to * 16 / 9;
    }
    (i64::from(w) * i64::from(to) / i64::from(h) / 2 * 2) as i32
}

#[derive(Clone, Copy, Debug)]
enum Source {
    Video,
    Audio(usize),
}

pub struct Rendition {
    source: Source,
    plan: Plan,
    /// Начала сегментов в мс; последний тянется до конца
    starts: Vec<i64>,
    dir: PathBuf,
    state: Mutex<RunState>,
    changed: Notify,
}

#[derive(Default)]
struct RunState {
    init: Option<Bytes>,
    ready: BTreeSet<usize>,
    run: Option<Run>,
    generation: u64,
    slot: Option<Slot>,
    closed: bool,
    /// Последний запрошенный сегмент: от него считается, сколько можно забегать вперёд
    wanted: usize,
    ticket: u64,
    /// Самый свежий запрос сегмента, который ещё ждёт
    asking: Option<u64>,
    error: Option<String>,
}
struct Run {
    first: usize,
    next: usize,
    done: bool,
    task: AbortHandle,
}

/// Начала сегментов видео: при копировании — только по ключевым кадрам.
fn video_starts(plan: &Plan) -> Vec<i64> {
    let grid = (0..).map(|i| i * VIDEO_SEG_MS).take_while(|t| *t == 0 || *t < plan.duration_ms - 100);
    match &plan.video {
        VideoPlan::Transcode { .. } => grid.collect(),
        VideoPlan::Copy { keyframes, .. } => {
            let mut out: Vec<i64> = Vec::new();
            for k in keyframes.iter().map(|k| i64::from(*k)) {
                match out.last() {
                    None => out.push(k),
                    Some(last) if k - last >= VIDEO_SEG_MS && k < plan.duration_ms - 100 => out.push(k),
                    Some(_) => {}
                }
            }
            out
        }
    }
}

#[derive(Debug, Clone, Copy)]
enum Need {
    /// Заголовок: годится любой запуск, а если его нет — с этого сегмента
    Init(usize),
    Segment(usize),
}

/// Пока жив — запрос ещё ждёт свой сегмент. Зритель ушёл или дождался — очередь переходит дальше.
struct Asking {
    of: Arc<Rendition>,
    ticket: u64,
}
impl Drop for Asking {
    fn drop(&mut self) {
        let mut st = lock(&self.of.state);
        if st.asking == Some(self.ticket) {
            st.asking = None;
            drop(st);
            self.of.changed.notify_waiters();
        }
    }
}

impl Rendition {
    fn new(source: Source, plan: &Plan, dir: PathBuf, at: i64) -> Arc<Self> {
        let starts = match source {
            Source::Video => video_starts(plan),
            Source::Audio(_) => (0..).map(|i| i * AUDIO_SEG_MS).take_while(|t| *t == 0 || *t < plan.duration_ms - 50).collect(),
        };
        let r = Self { source, plan: plan.clone(), starts, dir, state: Mutex::default(), changed: Notify::new() };
        // Продолжают с середины: и заголовок готовим сразу оттуда
        lock(&r.state).wanted = r.segment_at(at);
        Arc::new(r)
    }

    fn segment_at(&self, ms: i64) -> usize {
        self.starts.partition_point(|s| *s <= ms).saturating_sub(1)
    }

    pub fn playlist(&self) -> String {
        let end = self.plan.duration_ms;
        let dur = |i: usize| (self.starts.get(i + 1).copied().unwrap_or(end) - self.starts[i]).max(1) as f64 / 1000.0;
        let max = (0..self.starts.len()).map(dur).fold(1.0, f64::max).ceil();
        let mut m = format!(
            "#EXTM3U\n#EXT-X-VERSION:7\n#EXT-X-TARGETDURATION:{max}\n#EXT-X-MEDIA-SEQUENCE:0\n#EXT-X-PLAYLIST-TYPE:VOD\n#EXT-X-MAP:URI=\"init.mp4\"\n"
        );
        for i in 0..self.starts.len() {
            let _ = write!(m, "#EXTINF:{:.3},\n{i}.m4s\n", dur(i));
        }
        m.push_str("#EXT-X-ENDLIST\n");
        m
    }

    fn stop(&self) {
        let mut st = lock(&self.state);
        if let Some(run) = st.run.take() {
            run.task.abort();
        }
        st.generation += 1;
        st.slot = None;
        drop(st);
        self.changed.notify_waiters();
    }

    /// Заголовок потока. Если его ещё нет, ffmpeg запускается с нужного места.
    pub async fn init(self: &Arc<Self>, near: usize) -> AppResult<Bytes> {
        self.wait(|st| st.init.clone(), Need::Init(near)).await
    }

    pub async fn init_any(self: &Arc<Self>) -> AppResult<Bytes> {
        let near = lock(&self.state).wanted;
        self.init(near).await
    }

    pub async fn segment(self: &Arc<Self>, i: usize) -> AppResult<Bytes> {
        if i >= self.starts.len() {
            return Err(AppError::NotFound);
        }
        for _ in 0..2 {
            self.wait(|st| st.ready.contains(&i).then_some(()), Need::Segment(i)).await?;
            match tokio::fs::read(self.dir.join(format!("{i}.m4s"))).await {
                Ok(b) => return Ok(b.into()),
                // Сегмент успели вычистить между ожиданием и чтением: готовим заново
                Err(_) => {
                    lock(&self.state).ready.remove(&i);
                }
            }
        }
        Err(AppError::Unavailable("сегмент не готов".into()))
    }

    /// Ждёт, пока `check` не найдёт своё. ffmpeg на дорожку один, поэтому переставлять его может только
    /// самый свежий запрос сегмента: иначе заголовок с начала и сегмент с середины отбирали бы его друг у друга.
    async fn wait<T>(self: &Arc<Self>, check: impl Fn(&RunState) -> Option<T>, need: Need) -> AppResult<T> {
        let limit = if crate::torrents::is_torrent(&self.plan.path) { WAIT_TORRENT } else { WAIT };
        let deadline = tokio::time::Instant::now() + limit;
        let _asking = match need {
            Need::Segment(i) => {
                let mut st = lock(&self.state);
                st.ticket += 1;
                st.asking = Some(st.ticket);
                st.wanted = i;
                let ticket = st.ticket;
                drop(st);
                self.changed.notify_waiters();
                Some(Asking { of: self.clone(), ticket })
            }
            Need::Init(_) => None,
        };
        let mine = _asking.as_ref().map(|a| a.ticket);
        let mut started = false;
        loop {
            let notified = self.changed.notified();
            tokio::pin!(notified);
            // Подписка до проверки: иначе событие между проверкой и ожиданием потерялось бы
            notified.as_mut().enable();
            {
                let mut st = lock(&self.state);
                if st.closed {
                    return Err(AppError::NotFound);
                }
                if let Some(v) = check(&st) {
                    return Ok(v);
                }
                // Наш же запуск прошёл мимо: такого сегмента в файле нет
                if started
                    && let Need::Segment(i) = need
                    && st.run.as_ref().is_some_and(|r| r.first == i && r.next > i)
                {
                    return Err(AppError::NotFound);
                }
                let covered = st.run.as_ref().is_some_and(|r| {
                    !r.done
                        && match need {
                            // Пройденного и уже вычищенного ffmpeg второй раз не сделает
                            Need::Segment(i) => r.next <= i && i <= r.next + AHEAD,
                            Need::Init(_) => true,
                        }
                });
                let turn = st.asking.is_none() || st.asking == mine;
                if !covered && turn {
                    if started && let Some(e) = st.error.take() {
                        tracing::warn!(error = %e, ?need, source = ?self.source, "ffmpeg failed");
                        return Err(AppError::Unavailable("не получилось подготовить видео".into()));
                    }
                    if started && st.run.as_ref().is_some_and(|r| r.done) {
                        return Err(AppError::NotFound);
                    }
                    let (Need::Segment(i) | Need::Init(i)) = need;
                    st.wanted = i;
                    st.asking = mine;
                    self.start(&mut st, i)?;
                    started = true;
                }
            }
            if tokio::time::timeout_at(deadline, notified).await.is_err() {
                return Err(AppError::Unavailable("видео готовится слишком долго".into()));
            }
        }
    }

    fn start(self: &Arc<Self>, st: &mut RunState, first: usize) -> AppResult<()> {
        let heavy = matches!((self.source, &self.plan.video), (Source::Video, VideoPlan::Transcode { .. }));
        if heavy && st.slot.is_none() {
            st.slot = Some(Slot::take(self.plan.max_transcodes).ok_or_else(|| AppError::Unavailable(BUSY.into()))?);
        }
        if let Some(old) = st.run.take() {
            old.task.abort();
        }
        st.generation += 1;
        st.error = None;
        let generation = st.generation;
        let me = self.clone();
        let task = tokio::spawn(async move {
            let result = me.produce(first, generation).await;
            let mut st = lock(&me.state);
            if st.generation == generation {
                if let Err(e) = result {
                    st.error = Some(format!("{e:#}"));
                }
                if let Some(r) = &mut st.run {
                    r.done = true;
                }
                st.slot = None;
            }
            drop(st);
            me.changed.notify_waiters();
        });
        st.run = Some(Run { first, next: first, done: false, task: task.abort_handle() });
        Ok(())
    }

    async fn produce(&self, first: usize, generation: u64) -> anyhow::Result<()> {
        tokio::fs::create_dir_all(&self.dir).await?;
        for back in TAIL_BACK_MS {
            let cmd = match self.source {
                Source::Video => self.video_command(first, back).await?,
                Source::Audio(i) => audio_command(&self.plan, &self.plan.audio[i], self.starts[first]),
            };
            let from_start = back >= self.starts[first];
            if self.produce_with(cmd, first, generation).await? || matches!(self.source, Source::Audio(_)) || from_start {
                break;
            }
        }
        Ok(())
    }

    /// Один запуск ffmpeg. `false` — он отработал, но нужных кадров не нашёл.
    async fn produce_with(&self, mut cmd: tokio::process::Command, first: usize, generation: u64) -> anyhow::Result<bool> {
        cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
        tracing::debug!(command = ?cmd.as_std(), "ffmpeg");
        let mut child = cmd.spawn().context("cannot start ffmpeg")?;
        let mut out = child.stdout.take().context("no stdout")?;
        let mut err = child.stderr.take().context("no stderr")?;
        // stderr читается отдельно: иначе переполненная труба остановила бы ffmpeg
        let log = tokio::spawn(async move {
            let mut tail = Vec::new();
            let mut buf = [0u8; 2048];
            while let Ok(n) = err.read(&mut buf).await {
                if n == 0 {
                    break;
                }
                tail.extend_from_slice(&buf[..n]);
                if tail.len() > 8192 {
                    tail.drain(..tail.len() - 4096);
                }
            }
            String::from_utf8_lossy(&tail).trim().to_string()
        });

        let mut splitter = Splitter::default();
        let mut asm = Assembler::new(self, first);
        let mut buf = vec![0u8; 256 * 1024];
        loop {
            self.throttle(asm.current, generation).await;
            let n = out.read(&mut buf).await?;
            if n == 0 {
                break;
            }
            for event in splitter.push(&buf[..n])? {
                match event {
                    Event::Init { data, timescale } => {
                        asm.start(u64::from(timescale), self.silence(timescale).await);
                        let mut st = lock(&self.state);
                        if st.generation != generation {
                            return Ok(true);
                        }
                        // Первый init остаётся навсегда: параметры потока у всех запусков одинаковы
                        st.init.get_or_insert(data);
                        drop(st);
                        self.changed.notify_waiters();
                    }
                    Event::Fragment { data, time, duration, cts } => {
                        asm.push(data, time, duration, cts)?;
                        self.store_all(&mut asm, generation).await?;
                    }
                }
            }
        }
        let status = child.wait().await?;
        let log = log.await.unwrap_or_default();
        if status.success() && asm.timescale == 0 && matches!(self.source, Source::Audio(_)) {
            // Звук кончился раньше этого места, и ffmpeg не написал даже заголовка
            if let Some((data, timescale)) = self.header().await? {
                asm.start(u64::from(timescale), self.silence(timescale).await);
                lock(&self.state).init.get_or_insert(data);
            }
        }
        asm.finish(status.success());
        let some = asm.any;
        self.store_all(&mut asm, generation).await?;
        if !some && !status.success() {
            bail!("{status}: {log}");
        }
        Ok(some)
    }

    async fn store_all(&self, asm: &mut Assembler<'_>, generation: u64) -> anyhow::Result<()> {
        for (i, body) in std::mem::take(&mut asm.out) {
            self.throttle(i, generation).await;
            self.store(i, body, generation).await?;
        }
        Ok(())
    }

    /// Кадр тишины для копируемой озвучки: им закрываются дыры, позднее начало и ранний конец.
    async fn silence(&self, rate: u32) -> Option<(u64, Bytes)> {
        match self.source {
            Source::Audio(i) if self.plan.audio[i].copy => {
                let a = &self.plan.audio[i];
                silent_frame(&a.codec, rate, a.channels).await
            }
            _ => None,
        }
    }

    /// Заголовок дорожки, прочитанный с начала файла.
    async fn header(&self) -> anyhow::Result<Option<(Bytes, u32)>> {
        let Source::Audio(i) = self.source else { return Ok(None) };
        read_header(audio_command(&self.plan, &self.plan.audio[i], 0)).await
    }

    async fn throttle(&self, current: usize, generation: u64) {
        loop {
            let notified = self.changed.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            {
                let st = lock(&self.state);
                if st.generation != generation || current <= st.wanted.saturating_add(self.plan.ahead) || st.init.is_none() {
                    return;
                }
            }
            notified.await;
        }
    }

    async fn store(&self, i: usize, body: Bytes, generation: u64) -> anyhow::Result<()> {
        let path = self.dir.join(format!("{i}.m4s"));
        let tmp = self.dir.join(format!("{i}.{generation}.tmp"));
        tokio::fs::write(&tmp, &body).await?;
        tokio::fs::rename(&tmp, &path).await?;
        let stale: Vec<usize> = {
            let mut st = lock(&self.state);
            if st.generation != generation {
                return Ok(());
            }
            st.ready.insert(i);
            if let Some(r) = &mut st.run {
                r.next = i + 1;
            }
            let w = st.wanted;
            let stale: Vec<usize> =
                st.ready.iter().copied().filter(|s| s + BEHIND < w || *s > w.saturating_add(self.plan.ahead + BEHIND)).collect();
            for s in &stale {
                st.ready.remove(s);
            }
            stale
        };
        self.changed.notify_waiters();
        for s in stale {
            let _ = tokio::fs::remove_file(self.dir.join(format!("{s}.m4s"))).await;
        }
        Ok(())
    }

    async fn video_command(&self, first: usize, back: i64) -> anyhow::Result<tokio::process::Command> {
        let p = &self.plan;
        let at = self.starts[first];
        let mut c = command("ffmpeg");
        c.args(["-v", "error", "-nostdin"]);
        match &p.video {
            VideoPlan::Copy { hevc, .. } => {
                // +2 мс: округление времени не должно увести поиск на предыдущий ключевой кадр.
                // Если всё же увело — лишние кадры отбросит Assembler
                if first > 0 {
                    c.args(["-ss", &secs(at + 2)]);
                }
                c.arg("-copyts").arg("-i").arg(input(&p.path)).args(["-map", "0:V:0", "-c:v", "copy"]);
                if *hevc {
                    c.args(hevc_tag(p.hdr.as_deref()));
                }
            }
            VideoPlan::Transcode { height, source_height, tone, burn, encoder, kbps, tune } => {
                c.args(encoder.pre());
                if *encoder == Encoder::VideoToolbox {
                    c.args(["-hwaccel", "videotoolbox"]);
                }
                // Время в mkv округлено до миллисекунды: кадр «90,000» бывает записан как 89,999, и точный поиск его бы выбросил
                let seek = if first > 0 { (at - 5 - back).max(0) } else { 0 };
                if first > 0 {
                    c.args(["-ss", &secs(seek)]);
                }
                c.arg("-copyts").arg("-i").arg(input(&p.path));
                let (base, mut f) = colors(&mut c, 1, p, seek, tone.as_deref(), (*height, *source_height), burn.is_some()).await?;
                // Видео бывает короче звука: последний кадр держится до конца файла
                f.push(format!("tpad=stop=-1:stop_mode=clone,trim=end={}", secs(p.start_ms + p.duration_ms)));
                f.push(encoder.filter().into());
                match burn {
                    Some(sub) => {
                        let graph = format!(
                            "{base}[0:{sub}]scale={}:{}[s];{}[s]overlay=eof_action=pass[o];[o]{}[v]",
                            p.width,
                            p.height,
                            if base.is_empty() { "[0:V:0]" } else { "[base]" },
                            f.join(",")
                        );
                        c.args(["-filter_complex", &graph, "-map", "[v]"]);
                    }
                    None => {
                        dovi::picture(&mut c, &f.join(","));
                    }
                }
                c.args(encoder.args(*kbps, tune));
                let start = secs(p.start_ms);
                let grid = VIDEO_SEG_MS / 1000;
                // Ключевой кадр — на каждой границе сетки, где бы ни начался запуск
                c.args([
                    "-g",
                    "9999",
                    "-force_key_frames",
                    &format!("expr:if(isnan(prev_forced_t),1,gt(floor((t-{start})/{grid}),floor((prev_forced_t-{start})/{grid})))"),
                ]);
            }
        }
        c.args(["-an", "-sn", "-dn", "-map_metadata", "-1", "-map_chapters", "-1", "-max_muxing_queue_size", "4096"]);
        c.args(["-movflags", "+frag_keyframe+empty_moov+default_base_moof+negative_cts_offsets+frag_discont", "-f", "mp4", "pipe:1"]);
        Ok(c)
    }
}

/// Начало цепочки фильтров: цвета и размер. Первое — что сделать с кадром до того, как на него лягут субтитры.
pub(super) async fn colors(
    c: &mut tokio::process::Command,
    nth: usize,
    p: &Plan,
    at_ms: i64,
    tone: Option<&str>,
    (height, source): (i32, i32),
    burn: bool,
) -> anyhow::Result<(String, Vec<String>)> {
    let mut f = Vec::new();
    let mut base = String::new();
    let smaller = (height < source).then(|| format!("scale=-2:{height}"));
    match tone {
        // Цвета Dolby Vision — задолго до экрана: субтитры в них впечатывать нельзя, а уменьшать кадр выгоднее заранее
        Some(t) if p.hdr.as_deref() == Some("dv") => {
            let turn = dovi::attach(c, nth, &p.path, at_ms, p.start_ms, t.into(), dovi::Take::Scenes { fps: p.fps })?;
            if burn {
                base = format!("[0:V:0]{turn}[base];");
                f.extend(smaller);
            } else {
                f.extend(smaller);
                f.push(turn);
            }
        }
        _ => {
            if let Some(t) = tone {
                f.push(hw::tone(t).await);
            }
            f.extend(smaller);
        }
    }
    Ok((base, f))
}

/// Как подписать HEVC, который отдаётся без перекодирования. Dolby Vision без HDR10-слоя — своей меткой: под обычной
/// плеер принял бы его цвета за YCbCr и показал зелёно-фиолетовую картинку.
pub(super) fn hevc_tag(hdr: Option<&str>) -> &'static [&'static str] {
    // Запись о профиле в файл ffmpeg кладёт только с -strict unofficial
    if hdr == Some("dv") { &["-tag:v", "dvh1", "-strict", "unofficial"] } else { &["-tag:v", "hvc1"] }
}

fn secs(ms: i64) -> String {
    format!("{:.3}", ms as f64 / 1000.0)
}

fn audio_command(plan: &Plan, a: &AudioPlan, at: i64) -> tokio::process::Command {
    let mut c = command("ffmpeg");
    c.args(["-v", "error", "-nostdin"]);
    let seek = (at - a.offset_ms).max(0);
    if seek > 0 {
        c.args(["-ss", &secs(seek)]);
    }
    c.arg("-copyts").arg("-i").arg(input(&a.path)).args(["-map", &format!("0:{}", a.stream)]);
    if a.copy {
        c.args(["-c:a", "copy", "-movflags", "+delay_moov+default_base_moof+frag_discont+frag_every_frame"]);
    } else {
        // Время — по часам видео; дыры и начало заполняются тишиной, конец тянется до конца видео
        let shift = secs(a.start_ms - a.offset_ms);
        let left = secs((plan.duration_ms - at).max(0));
        let first = at as u64 * RATE / 1000;
        let louder = if a.boost > 1.0 { format!("{},", hw::boost(a.boost)) } else { String::new() };
        c.args([
            "-af",
            &format!("asetpts=PTS-({shift})/TB,{louder}aresample={RATE}:async=1:min_hard_comp=0.1:first_pts={first},apad=whole_dur={left}"),
        ]);
        let bitrate = if a.channels > 2 { "448k" } else { "192k" };
        c.args(["-c:a", "aac", "-b:a", bitrate, "-ar", "48000", "-ac", &a.channels.to_string()]);
        c.args(["-movflags", "+empty_moov+default_base_moof+frag_discont+negative_cts_offsets+frag_every_frame"]);
    }
    c.args(["-vn", "-sn", "-dn", "-map_metadata", "-1", "-map_chapters", "-1", "-f", "mp4", "pipe:1"]);
    c
}

/// Раскладывает фрагменты по сегментам.
struct Assembler<'a> {
    r: &'a Rendition,
    /// 0 — заголовка ещё не было
    timescale: u64,
    first: usize,
    current: usize,
    body: BytesMut,
    /// Кадры звука текущего сегмента: (длительность, данные)
    samples: Vec<(u32, Bytes)>,
    sample_time: u64,
    /// Сколько пакетов звука пришло: из номера считается время при перекодировании
    packets: u64,
    /// Где должен начаться следующий пакет копируемого звука, в тиках
    expected: i64,
    silence: Option<(u64, Bytes)>,
    /// Готовые сегменты
    out: Vec<(usize, Bytes)>,
    any: bool,
}

impl<'a> Assembler<'a> {
    fn new(r: &'a Rendition, first: usize) -> Self {
        Self {
            r,
            timescale: 0,
            first,
            current: first,
            body: BytesMut::new(),
            samples: vec![],
            sample_time: 0,
            packets: 0,
            expected: 0,
            silence: None,
            out: vec![],
            any: false,
        }
    }

    fn start(&mut self, timescale: u64, silence: Option<(u64, Bytes)>) {
        self.timescale = timescale;
        self.silence = silence;
        self.expected = self.r.starts[self.first] * timescale as i64 / 1000;
    }

    fn push(&mut self, data: Bytes, time: u64, duration: u64, cts: i64) -> anyhow::Result<()> {
        match self.r.source {
            Source::Video => self.video(&data, time, cts),
            Source::Audio(i) => self.audio(&self.r.plan.audio[i], &data, time, duration),
        }
    }

    fn video(&mut self, data: &[u8], time: u64, cts: i64) -> anyhow::Result<()> {
        let shift = self.r.plan.start_ms * self.timescale as i64 / 1000;
        let t = (time as i64 - shift).max(0);
        // Сегмент выбирается по времени показа ключевого кадра: из него же составлен плейлист
        let ms = (time as i64 + cts - shift).max(0) * 1000 / self.timescale as i64;
        // Полкадра запаса: время в плейлисте округлено до миллисекунд
        let seg = self.r.segment_at(ms + 20);
        if seg < self.first {
            return Ok(());
        }
        self.turn(seg);
        let at = self.body.len();
        self.body.extend_from_slice(data);
        fmp4::set_time(&mut self.body[at..], t as u64)
    }

    fn audio(&mut self, a: &AudioPlan, data: &Bytes, time: u64, duration: u64) -> anyhow::Result<()> {
        let n = self.packets;
        self.packets += 1;
        let payload = mdat(data).context("no mdat")?;
        if a.copy {
            let t = time as i64 + (a.offset_ms - a.start_ms) * self.timescale as i64 / 1000;
            self.fill(t);
            self.sample(t, duration, payload);
            self.expected = self.expected.max(t + duration as i64);
        } else if n > 0 {
            // Первый пакет AAC — разгон кодировщика, звук начинается со второго
            self.sample((self.r.starts[self.first] as u64 * RATE / 1000 + (n - 1) * AAC_FRAME) as i64, duration, payload);
        }
        Ok(())
    }

    /// Тишина до `to`, если дыра заметная.
    fn fill(&mut self, to: i64) {
        let Some((frame, data)) = self.silence.clone() else { return };
        if to - self.expected <= HOLE_MS * self.timescale as i64 / 1000 {
            return;
        }
        while self.expected + frame as i64 <= to {
            self.sample(self.expected, frame, data.clone());
            self.expected += frame as i64;
        }
    }

    fn sample(&mut self, t: i64, duration: u64, payload: Bytes) {
        // Середина пакета решает, чей он: граница сегмента может попасть внутрь
        let mid = t + duration as i64 / 2;
        if mid < 0 {
            return;
        }
        let seg = (mid * 1000 / self.timescale as i64 / AUDIO_SEG_MS) as usize;
        if seg < self.first || seg >= self.r.starts.len() {
            return;
        }
        self.turn(seg);
        if self.samples.is_empty() {
            self.sample_time = t.max(0) as u64;
        }
        self.samples.push((duration as u32, payload));
    }

    fn turn(&mut self, seg: usize) {
        self.any = true;
        if seg > self.current {
            self.flush();
            self.current = seg;
        }
    }

    fn flush(&mut self) {
        if !self.samples.is_empty() {
            self.body = audio_fragment(self.current as u32 + 1, self.sample_time, &self.samples);
            self.samples.clear();
        }
        if !self.body.is_empty() {
            self.out.push((self.current, self.body.split().freeze()));
        }
    }

    /// `whole` — файл прочитан до конца, и короткую дорожку надо дотянуть тишиной.
    fn finish(&mut self, whole: bool) {
        if whole && self.timescale > 0 {
            self.fill(self.r.plan.duration_ms * self.timescale as i64 / 1000);
        }
        self.flush();
    }
}

async fn read_header(mut cmd: tokio::process::Command) -> anyhow::Result<Option<(Bytes, u32)>> {
    let mut child = cmd.stdout(Stdio::piped()).stderr(Stdio::null()).spawn().context("cannot start ffmpeg")?;
    let mut out = child.stdout.take().context("no stdout")?;
    let mut splitter = Splitter::default();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = out.read(&mut buf).await?;
        if n == 0 {
            return Ok(None);
        }
        for e in splitter.push(&buf[..n])? {
            if let Event::Init { data, timescale } = e {
                return Ok(Some((data, timescale)));
            }
        }
    }
}

type Silence = (u64, Bytes);
/// Один закодированный кадр тишины: длительность в отсчётах и данные.
async fn silent_frame(codec: &str, rate: u32, channels: i32) -> Option<Silence> {
    static MADE: Mutex<BTreeMap<(String, u32, i32), Option<Silence>>> = Mutex::new(BTreeMap::new());
    let key = (codec.to_string(), rate, channels);
    if let Some(s) = lock(&MADE).get(&key) {
        return s.clone();
    }
    let made = make_silence(codec, rate, channels).await;
    if made.is_none() {
        tracing::warn!(codec, rate, channels, "cannot make a silent frame");
    }
    lock(&MADE).insert(key, made.clone());
    made
}
async fn make_silence(codec: &str, rate: u32, channels: i32) -> Option<Silence> {
    let layout = match channels {
        1 => "mono",
        2 => "stereo",
        3 => "3.0",
        4 => "4.0",
        5 => "5.0(side)",
        6 if codec == "aac" => "5.1",
        6 => "5.1(side)",
        8 => "7.1",
        _ => return None,
    };
    let mut c = command("ffmpeg");
    c.args(["-v", "error", "-nostdin", "-f", "lavfi", "-i", &format!("anullsrc=r={rate}:cl={layout}"), "-frames:a", "4", "-c:a", codec]);
    c.args(["-movflags", "+delay_moov+default_base_moof+frag_every_frame", "-f", "mp4", "pipe:1"]);
    let out = super::probe::run(c, Duration::from_secs(10)).await.ok()?;
    let events = Splitter::default().push(&out).ok()?;
    // Первые кадры — разгон кодировщика, берём из середины
    let frame = events
        .into_iter()
        .filter_map(|e| if let Event::Fragment { data, duration, .. } = e { Some((duration, data)) } else { None })
        .nth(2)?;
    Some((frame.0, mdat(&frame.1)?))
}

fn mdat(fragment: &Bytes) -> Option<Bytes> {
    let moof = u32::from_be_bytes(fragment.get(..4)?.try_into().ok()?) as usize;
    fragment.get(moof + 8..)?;
    Some(fragment.slice(moof + 8..))
}

/// Один `moof` на сегмент звука вместо сотен по одному кадру.
fn audio_fragment(seq: u32, time: u64, samples: &[(u32, Bytes)]) -> BytesMut {
    let n = samples.len();
    let trun = 8 + 12 + 8 * n;
    let traf = 8 + 20 + 20 + trun;
    let moof = 8 + 16 + traf;
    let data: usize = samples.iter().map(|s| s.1.len()).sum();
    let mut b = BytesMut::with_capacity(moof + 8 + data);
    b.put_u32(moof as u32);
    b.put_slice(b"moof");
    b.put_u32(16);
    b.put_slice(b"mfhd");
    b.put_u32(0);
    b.put_u32(seq);
    b.put_u32(traf as u32);
    b.put_slice(b"traf");
    // default-base-is-moof и флаги «кадр ни от кого не зависит»
    b.put_u32(20);
    b.put_slice(b"tfhd");
    b.put_u32(0x02_0020);
    b.put_u32(1);
    b.put_u32(0x0200_0000);
    b.put_u32(20);
    b.put_slice(b"tfdt");
    b.put_u32(0x0100_0000);
    b.put_u64(time);
    b.put_u32(trun as u32);
    b.put_slice(b"trun");
    b.put_u32(0x00_0301);
    b.put_u32(n as u32);
    b.put_u32(moof as u32 + 8);
    for (d, s) in samples {
        b.put_u32(*d);
        b.put_u32(s.len() as u32);
    }
    b.put_u32(data as u32 + 8);
    b.put_slice(b"mdat");
    for (_, s) in samples {
        b.put_slice(s);
    }
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(video: VideoPlan) -> Plan {
        Plan {
            path: "x.mkv".into(),
            start_ms: 0,
            duration_ms: 20_000,
            width: 1920,
            height: 1080,
            fps: None,
            hdr: None,
            bitrate: None,
            video,
            audio: vec![],
            selected_audio: None,
            max_transcodes: usize::MAX,
            ahead: AHEAD,
        }
    }

    fn viewer(streams: u32) -> User {
        let own_limits = crate::limits::Limits { streams: Some(streams), ..Default::default() };
        User { id: Uuid::new_v4(), roles: vec!["viewer".into()], session_id: Uuid::new_v4(), own_limits, ..User::default() }
    }
    fn watch(u: &User) -> Session {
        let new = NewSession {
            log_id: None,
            login: u.session_id,
            user_id: u.id,
            user_name: String::new(),
            title_id: Uuid::new_v4(),
            title: String::new(),
            episode_id: None,
            episode: None,
            extra: false,
            file_id: Uuid::new_v4(),
            platform: "web".into(),
            decision: Decision { video: decide::How::Copy, audio: decide::How::Copy, reason: None },
            plan: plan(VideoPlan::Copy { hevc: false, keyframes: vec![0] }),
            subtitle: None,
            texts: HashMap::new(),
            torrent: None,
            captions: vec![],
            credits_ms: None,
            position_ms: 0,
        };
        let s = Session::new(new, Path::new("/tmp/dc-seats"));
        s.obey(u);
        s
    }

    #[tokio::test]
    async fn seats_are_limited_and_free_themselves() {
        let all = Arc::new(Sessions::default());
        let phone = viewer(1);
        let tv = User { session_id: Uuid::new_v4(), ..phone.clone() };
        let code = |r: AppResult<Arc<Session>>| match r {
            Err(AppError::Conflict { code, .. } | AppError::Stopped { code, .. } | AppError::Closed { code, .. }) => code,
            Err(_) => "?",
            Ok(_) => "",
        };
        let seat = all.reserve(&phone).unwrap_or_else(|_| panic!("место свободно"));
        assert!(all.reserve(&tv).is_err(), "просмотр ещё готовится, а место уже занято");
        assert!(all.reserve(&phone).is_ok(), "повторный запрос того же устройства");
        let a = all.insert(watch(&phone));
        drop(seat);
        assert_eq!(all.reserve(&tv).err().map(|b| b[0].id), Some(a.id));
        // Перемотка и смена качества: новый сеанс того же устройства сменяет прежний
        let b = all.insert(watch(&phone));
        assert_eq!((all.live().len(), code(all.get(a.id))), (1, ""), "прежний сеанс ещё дослуживает");
        // Связь оборвалась: место освобождается само
        b.last_seen.store(now_ms() - IDLE_MS - 1, Ordering::Relaxed);
        assert!(all.reserve(&tv).is_ok());
        let c = all.insert(watch(&tv));
        assert_eq!(code(all.get(b.id)), "streams_limit", "вернуться можно, только пока место свободно");
        all.end(c.id, End::Stopped("playback_stopped", String::new()));
        assert_eq!((code(all.get(c.id)), code(all.get(b.id))), ("playback_stopped", ""));
        // Срок вышел между обходами
        b.obey(&User { access_until: Some(chrono::Utc::now()), ..phone });
        assert_eq!((code(all.get(b.id)), code(all.get(b.id))), ("access_expired", "access_expired"));
        assert!(b.is_closed() && all.live().is_empty());
    }

    #[test]
    fn copy_segments_follow_keyframes() {
        let p = plan(VideoPlan::Copy { hevc: false, keyframes: vec![0, 4171, 8342, 12513, 16683, 19950] });
        assert_eq!(video_starts(&p), [0, 8342, 16683], "короткий хвост не становится сегментом");
        let r = Rendition::new(Source::Video, &p, "/tmp/x".into(), 0);
        assert_eq!((r.segment_at(0), r.segment_at(8341), r.segment_at(8342), r.segment_at(99_999)), (0, 0, 1, 2));
        let m = r.playlist();
        assert!(m.contains("#EXTINF:8.342,\n0.m4s") && m.contains("#EXTINF:3.317,\n2.m4s") && m.contains("TARGETDURATION:9"));
    }

    #[test]
    fn audio_fragment_is_readable() {
        let f = audio_fragment(1, 307_200, &[(1024, Bytes::from_static(b"abc")), (1024, Bytes::from_static(b"de"))]);
        let mut s = Splitter::default();
        let e = s.push(&f).unwrap();
        assert!(matches!(&e[0], Event::Fragment { time: 307_200, duration: 2048, .. }));
        assert_eq!(&mdat(&f.freeze()).unwrap()[..], b"abcde");
    }

    #[test]
    fn audio_grid_has_no_remainder() {
        assert_eq!(AUDIO_SEG_MS as u64 * RATE / 1000 % AAC_FRAME, 0);
    }

    /// Настоящие файлы и настоящий ffmpeg: здесь ломалось то, чего не видно на ровных файлах.
    async fn media(name: &str, args: &[&str]) -> (PathBuf, PathBuf) {
        let dir = std::env::temp_dir().join(format!("dc-play-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(name);
        let mut c = command("ffmpeg");
        c.args(["-v", "error", "-y"]).args(args).arg(&file);
        assert!(c.status().await.unwrap().success());
        (dir, file)
    }
    fn track(path: &Path, copy: bool) -> AudioPlan {
        AudioPlan {
            track_id: Uuid::new_v4(),
            path: path.into(),
            stream: 1,
            start_ms: 0,
            offset_ms: 0,
            copy,
            codec: "aac".into(),
            channels: 2,
            lang: None,
            boost: 1.0,
            name: String::new(),
        }
    }
    fn x264(max_transcodes: usize, path: &Path, duration_ms: i64) -> Plan {
        let video = VideoPlan::Transcode {
            height: 90,
            source_height: 90,
            tone: None,
            burn: None,
            encoder: Encoder::X264,
            kbps: 1500,
            tune: Tune::default(),
        };
        Plan { path: path.into(), duration_ms, width: 160, height: 90, max_transcodes, ..plan(video) }
    }
    /// Начало первого и конец последнего кадра сегмента звука, мс
    fn span(timescale: u64, seg: &[u8]) -> (u64, u64) {
        let mut out = (u64::MAX, 0);
        for e in Splitter::default().push(seg).unwrap() {
            if let Event::Fragment { time, duration, .. } = e {
                out = (out.0.min(time * 1000 / timescale), (time + duration) * 1000 / timescale);
            }
        }
        out
    }
    const VIDEO: &str = "testsrc2=s=160x90:r=10";
    const FAST: [&str; 8] = ["-c:v", "libx264", "-preset", "ultrafast", "-g", "20", "-c:a", "aac"];

    #[tokio::test]
    async fn seek_back_past_the_cleaned_tail() {
        let sound = format!("sine=d={}", 60 * 6);
        let args = ["-f", "lavfi", "-i", "color=s=16x16:r=1:d=360", "-f", "lavfi", "-i", &sound];
        let (dir, file) = media("a.mkv", &[&args[..], &FAST].concat()).await;
        let p = Plan {
            path: file.clone(),
            duration_ms: 360_000,
            audio: vec![track(&file, false)],
            ..plan(VideoPlan::Copy { hevc: false, keyframes: vec![0] })
        };
        let r = Rendition::new(Source::Audio(0), &p, dir.join("a"), 0);
        for i in 0..=20 {
            r.segment(i).await.unwrap();
        }
        let t = std::time::Instant::now();
        let s = r.segment(5).await.unwrap();
        assert!(t.elapsed() < Duration::from_secs(10), "{:?}", t.elapsed());
        assert_eq!(span(RATE, &s).0, 32_000);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn copied_sound_is_padded_with_silence() {
        // Звук с 15-й по 25-ю секунду в файле на 40 секунд
        let args =
            ["-f", "lavfi", "-i", "testsrc2=s=160x90:r=10:d=40", "-itsoffset", "15", "-f", "lavfi", "-i", "sine=d=10:r=48000", "-ac", "2"];
        let (dir, file) = media("a.mkv", &[&args[..], &FAST].concat()).await;
        let p = Plan {
            path: file.clone(),
            duration_ms: 40_000,
            audio: vec![track(&file, true)],
            ..plan(VideoPlan::Copy { hevc: false, keyframes: vec![0] })
        };
        // Каждый раз с нуля: и подряд, и сразу с хвоста, где звука уже нет
        for order in [vec![0, 1, 2, 3, 4, 5, 6], vec![6, 0], vec![5, 6, 2]] {
            let r = Rendition::new(Source::Audio(0), &p, dir.join(Uuid::new_v4().to_string()), 0);
            for i in order {
                let (a, b) = span(RATE, &r.segment(i).await.unwrap_or_else(|e| panic!("{i}: {e:?}")));
                let end = ((i as u64 + 1) * 6400).min(40_000);
                assert!(a.abs_diff(i as u64 * 6400) <= 25 && b.abs_diff(end) <= 45, "{i}: {a}–{b}");
            }
            assert!(!r.init_any().await.unwrap().is_empty());
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn short_streams_reach_the_end() {
        // Видео 13 секунд, звук 9 секунд, контейнер обещает 40
        let src = format!("{VIDEO}:d=13");
        let (dir, file) = media("a.mkv", &[&["-f", "lavfi", "-i", &src, "-f", "lavfi", "-i", "sine=d=9"][..], &FAST].concat()).await;
        let p = Plan { audio: vec![track(&file, false)], ..x264(usize::MAX, &file, 40_000) };
        for order in [vec![0, 1, 2, 3, 6], vec![6], vec![3]] {
            let r = Rendition::new(Source::Video, &p, dir.join(Uuid::new_v4().to_string()), 0);
            for i in order {
                assert!(r.segment(i).await.unwrap_or_else(|e| panic!("видео {i}: {e:?}")).len() > 100);
            }
        }
        for order in [vec![0, 1, 2, 6], vec![6], vec![3]] {
            let r = Rendition::new(Source::Audio(0), &p, dir.join(Uuid::new_v4().to_string()), 0);
            for i in order {
                let (a, _) = span(RATE, &r.segment(i).await.unwrap_or_else(|e| panic!("звук {i}: {e:?}")));
                assert!(a.abs_diff(i as u64 * 6400) <= 25, "{i}: {a}");
            }
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn closed_and_busy() {
        let src = format!("{VIDEO}:d=30");
        let (dir, file) = media("a.mkv", &["-f", "lavfi", "-i", &src, "-c:v", "libx264", "-preset", "ultrafast"]).await;
        let r = Rendition::new(Source::Video, &x264(0, &file, 30_000), dir.join("busy"), 0);
        assert!(matches!(r.segment(0).await, Err(AppError::Unavailable(m)) if m == BUSY));
        let r = Rendition::new(Source::Video, &x264(usize::MAX, &file, 30_000), dir.join("v"), 0);
        r.segment(0).await.unwrap();
        lock(&r.state).closed = true;
        r.stop();
        assert!(matches!(r.segment(3).await, Err(AppError::NotFound)));
        assert!(lock(&r.state).run.is_none() && lock(&r.state).slot.is_none());
        let _ = std::fs::remove_dir_all(dir);
    }
}
