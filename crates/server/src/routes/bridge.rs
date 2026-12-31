//! Мост DalyHub: что Хаб спрашивает у сервера. Договор — `dalyhub_protocol::bridge`, что сервер сообщает сам — [`crate::hub::outbox`].
//!
//! Токен моста открывает только эти маршруты. Человека Хаб называет его `sub`: незнакомый — пустой список, а знакомому
//! отдаём ровно то, что он увидел бы здесь сам.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};

use axum::{
    Json, Router,
    extract::{FromRequestParts, Query, State},
    http::{StatusCode, header, request::Parts},
    routing::{get, post},
};
use dalyhub_protocol::{
    Kind,
    bridge::{self, Build, CardKind, Disk, FEED, Feed, Health, Hit, Items, Load, Manifest, Room, State as Is, Work},
};
use serde::Deserialize;
use sqlx::types::Json as Db;
use uuid::Uuid;

use super::{
    apps,
    catalog::{Card, cards, episodes_by_ids, lookup},
    home::going,
    overview, rooms, safety,
};
use crate::{
    AppState,
    auth::{ClientIp, Settings, User},
    error::{AppError, AppResult, Body},
    hub::{self, Link, links},
    media::play::now_ms,
    notices::Data,
    say::Lang,
};

/// Обход дисков и сборок — не дело запроса: чаще незачем, а Хаб ждёт недолго
const FRESH: Duration = Duration::from_secs(60);
/// Занятое сервером место меняется медленно, а сумма по всем файлам стоит дорого
const OWN: Duration = Duration::from_secs(10 * 60);
/// Первый вопрос приходит раньше, чем мы осмотрелись
const PATIENCE: Duration = Duration::from_millis(300);
const FOUND: usize = 6;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/hub/v1/manifest", get(manifest))
        .route("/api/hub/v1/feed", get(feed))
        .route("/api/hub/v1/rooms", get(open_rooms))
        .route("/api/hub/v1/search", get(search))
        .route("/api/hub/v1/people", post(person))
}

/// Хаб, к которому сервер подключён. Нет подключения или токен чужой — 401.
struct Caller(Arc<Link>);
impl FromRequestParts<AppState> for Caller {
    type Rejection = AppError;
    async fn from_request_parts(parts: &mut Parts, st: &AppState) -> Result<Self, AppError> {
        let token = parts.headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Bearer "));
        if let (Some(link), Some(token)) = (st.hub.link(), token)
            && link.recognizes(token)
        {
            return Ok(Self(link));
        }
        let Ok(ClientIp(ip)) = ClientIp::from_request_parts(parts, st).await;
        st.limiter.check(ip, "hub", 60)?;
        Err(AppError::Unauthorized)
    }
}

#[derive(Deserialize)]
struct Ask {
    sub: Option<Uuid>,
    lang: Option<String>,
    #[serde(default)]
    q: String,
    limit: Option<usize>,
}
impl Ask {
    async fn lang(&self, st: &AppState) -> AppResult<Lang> {
        match self.lang.as_deref().and_then(Lang::find) {
            Some(l) => Ok(l),
            None => Ok(Lang::find(&st.settings().await?.metadata_lang).unwrap_or(Lang::EN)),
        }
    }
    /// Человек, если сервер его знает и доступ у него открыт.
    async fn person(&self, st: &AppState, link: &Link) -> AppResult<Option<User>> {
        let Some(sub) = self.sub else { return Ok(None) };
        let Some(id) = hub::user_of(st, link, sub).await? else { return Ok(None) };
        let u = User::load(&st.db, &[id]).await?.pop();
        Ok(u.filter(|u| u.barred().is_ok() && (u.is_admin() || !u.roles.is_empty())))
    }
}

/// Картинка нужной ширины: полный размер Хабу ни к чему.
fn picture(url: Option<&String>, width: u32) -> Option<String> {
    url.map(|u| format!("{u}?w={width}"))
}
const COVER: u32 = 640;
const STILL: u32 = 1280;

fn kind(c: &Card) -> CardKind {
    match c.kind.as_str() {
        _ if c.anime => CardKind::Anime,
        "movie" => CardKind::Movie,
        _ => CardKind::Series,
    }
}
/// «2 сезон, 7 серия».
fn episode(lang: Lang, season: i32, number: i32) -> String {
    if season == 0 { lang.fill("hub.special", &[("n", &number)]) } else { lang.fill("hub.episode", &[("season", &season), ("n", &number)]) }
}
/// «Фильм, 2024».
fn sort(lang: Lang, c: &Card) -> String {
    let name = match (c.anime, c.kind.as_str()) {
        (true, "movie") => lang.say("hub.kind.animeMovie"),
        (true, _) => lang.say("hub.kind.anime"),
        (false, "movie") => lang.say("hub.kind.movie"),
        _ => lang.say("hub.kind.series"),
    };
    c.year.map_or_else(|| name.into(), |y| format!("{name}, {y}"))
}

// ─── Полка ───

async fn feed(State(st): State<AppState>, Caller(link): Caller, Query(q): Query<Ask>) -> AppResult<Json<Feed>> {
    let Some(u) = q.person(&st, &link).await? else { return Ok(Json(Feed::default())) };
    let lang = q.lang(&st).await?;
    let (_, going) = going(&st, &u, "true", FEED).await?;
    let ids: Vec<Uuid> = going.iter().map(|g| g.0).collect();
    let (all, stills, news) = tokio::try_join!(
        async { Ok::<_, AppError>(cards(&st.db, &u, &ids).await?) },
        async { Ok(episodes_by_ids(&st.db, u.id, going.iter().filter_map(|g| g.2.episode_id).collect()).await?) },
        news(&st, &u, lang),
    )?;
    let mut all: HashMap<Uuid, Card> = all.into_iter().map(|c| (c.id, c)).collect();
    let items = going
        .into_iter()
        .filter_map(|(id, at, t)| {
            let c = all.remove(&id)?;
            let still = t.episode_id.and_then(|e| stills.get(&e)?.still.as_ref());
            let left = (t.duration_ms - t.position_ms).max(0);
            Some(bridge::Card {
                id: t.episode_id.unwrap_or(id).to_string(),
                kind: if t.episode_id.is_some() { CardKind::Episode } else { kind(&c) },
                line: Some(match t.season.zip(t.episode) {
                    Some((s, n)) => episode(lang, s, n),
                    None => sort(lang, &c),
                }),
                subtitle: t.episode_title,
                about: c.overview,
                cover_url: picture(c.poster.as_ref(), COVER),
                still_url: picture(still.or(c.backdrop.as_ref()), STILL),
                progress: (t.duration_ms > 0).then(|| (t.position_ms as f64 / t.duration_ms as f64).clamp(0.0, 1.0) as f32),
                remaining_ms: (t.duration_ms > 0).then_some(left as u64),
                remaining: None,
                updated_at: at,
                open: links::play(&st.config.public_url, id, t.episode_id),
                title_id: Some(id.to_string()),
                title: c.title,
            })
        })
        .collect();
    Ok(Json(Feed { items, news }))
}
/// Последняя непрочитанная новость о серии — строкой под названием сервиса.
async fn news(st: &AppState, u: &User, lang: Lang) -> AppResult<Option<String>> {
    let last: Option<(String, Db<Data>)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT t.title, n.data FROM notifications n JOIN titles t ON t.id = n.title_id
         WHERE n.user_id = $1 AND n.kind = 'episode' AND NOT n.read AND n.at > now() - interval '3 days' AND {} ORDER BY n.at DESC LIMIT 1",
        u.sees()
    )))
    .bind(u.id)
    .fetch_optional(&st.db)
    .await?;
    Ok(last.map(|(title, Db(d))| match d.episodes[..] {
        [(season, n)] => lang.fill("hub.news.one", &[("title", &title), ("episode", &episode(lang, season, n))]),
        _ => lang.fill("hub.news.many", &[("title", &title)]),
    }))
}

// ─── Комнаты ───

async fn open_rooms(State(st): State<AppState>, Caller(link): Caller, Query(q): Query<Ask>) -> AppResult<Json<Items<Room>>> {
    let none = Json(Items { items: vec![] });
    let rooms: Vec<_> = st.rooms.all().into_iter().filter(|r| !r.guest).collect();
    let Some(u) = q.person(&st, &link).await?.filter(|_| !rooms.is_empty()) else { return Ok(none) };
    let lang = q.lang(&st).await?;
    let friends: Vec<Uuid> =
        sqlx::query_scalar("SELECT friend_id FROM friendships WHERE user_id = $1").bind(u.id).fetch_all(&st.db).await?;
    let apart = safety::strangers(&st.db, u.id).await?;
    let views: Vec<_> = rooms.iter().map(|r| r.view()).collect();
    let inside: Vec<Uuid> = views.iter().flat_map(|v| v.people.iter().map(|p| p.id)).collect();
    // Кто не показывает друзьям, что делает, не виден и по комнате
    let people: Vec<(Uuid, Option<String>, Db<Settings>)> =
        sqlx::query_as("SELECT id, CASE WHEN issuer = $2 THEN subject END, settings FROM users WHERE id = ANY($1)")
            .bind(inside)
            .bind(link.issuer())
            .fetch_all(&st.db)
            .await?;
    let shown: HashMap<Uuid, Option<Uuid>> = people
        .into_iter()
        .filter(|(id, _, Db(s))| *id == u.id || s.friends_see && !s.private_session)
        .map(|(id, sub, _)| (id, sub.and_then(|s| Uuid::parse_str(&s).ok())))
        .collect();
    let mut items = Vec::new();
    for (room, v) in rooms.iter().zip(&views) {
        let here: Vec<Uuid> = v.people.iter().map(|p| p.id).filter(|p| shown.contains_key(p)).collect();
        if apart.contains(&room.host.0) || !here.iter().any(|p| *p == u.id || friends.contains(p)) {
            continue;
        }
        match rooms::enter(&st, &u, room).await {
            Ok(()) => {}
            Err(AppError::NotFound) => continue,
            Err(e) => return Err(e),
        }
        let Some(c) = cards(&st.db, &u, &[room.title_id]).await?.pop() else { continue };
        let mut eps = episodes_by_ids(&st.db, u.id, v.episode_id.into_iter().collect()).await?;
        let e = v.episode_id.and_then(|e| eps.remove(&e));
        let passed = if v.playing { ((now_ms() - v.at) as f64 * v.rate) as i64 } else { 0 };
        let state = if v.playing {
            lang.fill("hub.minute", &[("n", &((v.position_ms + passed).max(0) / 60_000 + 1))])
        } else {
            lang.say("hub.pause").into()
        };
        let subs: Vec<Uuid> = here.iter().filter_map(|p| shown[p]).collect();
        items.push(Room {
            id: room.id.to_string(),
            title: c.title,
            state: Some(e.as_ref().map_or_else(|| state.clone(), |e| format!("{}, {state}", episode(lang, e.season, e.number)))),
            guests: (here.len() - subs.len()) as u32,
            people: subs,
            cover_url: picture(c.poster.as_ref(), COVER),
            still_url: picture(e.and_then(|e| e.still).as_ref().or(c.backdrop.as_ref()), STILL),
            open: links::room(&st.config.public_url, room.title_id, room.id),
        });
    }
    Ok(Json(Items { items }))
}

// ─── Поиск ───

/// По чему Хаб и DalyWave узнают то же кино.
pub(super) async fn works(st: &AppState, ids: &[Uuid]) -> sqlx::Result<HashMap<Uuid, Work>> {
    #[derive(sqlx::FromRow)]
    struct Row {
        id: Uuid,
        original_title: Option<String>,
        year: Option<i32>,
        composer: Option<String>,
        imdb_id: Option<String>,
        tmdb_id: Option<i64>,
        mal_id: Option<i64>,
    }
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT t.id, t.original_title, t.year, t.imdb_id, t.tmdb_id,
                (SELECT p.name FROM credits c JOIN people p ON p.id = c.person_id WHERE c.title_id = t.id AND c.job = 'Композитор' ORDER BY c.ord, p.name LIMIT 1) AS composer,
                -- На Shikimori номера те же, что на MyAnimeList
                (SELECT s.mal_id FROM anime_seasons s WHERE s.title_id = t.id ORDER BY s.ord LIMIT 1) AS mal_id
         FROM titles t WHERE t.id = ANY($1)",
    )
    .bind(ids)
    .fetch_all(&st.db)
    .await?;
    let one = |r: Row| {
        let work = Work {
            title_id: Some(r.id.to_string()),
            original_title: r.original_title,
            year: r.year,
            composer: r.composer,
            imdb_id: r.imdb_id,
            tmdb_id: r.tmdb_id.map(|n| n.to_string()),
            shikimori_id: r.mal_id.map(|n| n.to_string()),
        };
        (r.id, work)
    };
    Ok(rows.into_iter().map(one).collect())
}
async fn search(State(st): State<AppState>, Caller(link): Caller, Query(q): Query<Ask>) -> AppResult<Json<Items<Hit>>> {
    let Some(u) = q.person(&st, &link).await? else { return Ok(Json(Items { items: vec![] })) };
    let lang = q.lang(&st).await?;
    let (mut ids, ..) = lookup(&st, &u, q.q.trim()).await?;
    ids.truncate(q.limit.unwrap_or(FOUND).clamp(1, 20));
    let (found, mut works) = tokio::try_join!(cards(&st.db, &u, &ids), works(&st, &ids))?;
    let hit = |c: Card| Hit {
        id: c.id.to_string(),
        kind: kind(&c),
        subtitle: Some(sort(lang, &c)),
        cover_url: picture(c.poster.as_ref(), COVER),
        still_url: picture(c.backdrop.as_ref(), STILL),
        open: links::title(&st.config.public_url, c.id),
        about: works.remove(&c.id).unwrap_or_default(),
        duration_ms: c.runtime_ms.filter(|_| c.kind == "movie").and_then(|ms| u64::try_from(ms).ok()),
        title: c.title,
    };
    Ok(Json(Items { items: found.into_iter().map(hit).collect() }))
}

// ─── Люди ───

async fn person(State(st): State<AppState>, Caller(link): Caller, Body(p): Body<bridge::Person>) -> AppResult<StatusCode> {
    hub::person(&st, &link, &p).await?;
    Ok(StatusCode::NO_CONTENT)
}

// ─── Манифест ───

/// Часть сервера, о состоянии которой есть что сказать.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Database,
    Torrents,
    Sources,
    Jobs,
}
/// Что увидели, когда осматривались в последний раз.
#[derive(Clone, Default)]
struct Seen {
    name: Option<String>,
    builds: Vec<Build>,
    /// Состояние и сколько в нём неладного
    health: Vec<(Part, Is, i64)>,
    disks: Vec<overview::Disk>,
    own: Vec<Option<u64>>,
    load: Load,
}
#[derive(Default)]
struct Kept {
    seen: Option<(Instant, Arc<Seen>)>,
    own: Option<(Instant, Vec<Option<u64>>)>,
    cpu: Option<(Instant, f64)>,
}
/// Память манифеста: Хабу отвечаем из неё, а осматриваемся сами.
#[derive(Default)]
pub struct Shelf {
    kept: Mutex<Kept>,
    /// Осматриваемся по одному
    turn: tokio::sync::Mutex<()>,
}
impl Shelf {
    fn kept(&self) -> MutexGuard<'_, Kept> {
        self.kept.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn seen(&self) -> Option<(Instant, Arc<Seen>)> {
        self.kept().seen.clone()
    }
}

async fn look(st: &AppState) -> AppResult<Arc<Seen>> {
    let shelf = &st.hub.disks;
    let _turn = shelf.turn.lock().await;
    if let Some((at, seen)) = shelf.seen()
        && at.elapsed() < FRESH / 2
    {
        return Ok(seen);
    }
    let (builds, disks) = tokio::join!(apps::builds(st), overview::disks(st));
    let disks = disks?;
    let counts: Result<(Option<String>, i64, i64), _> = sqlx::query_as(
        "SELECT (SELECT data->>'serverName' FROM server_settings),
                (SELECT count(*) FROM indexers WHERE enabled AND streak >= 5 AND (plugin_id IS NULL OR plugin_id IN (SELECT id FROM plugins WHERE owner_id IS NULL))),
                (SELECT count(*) FROM jobs WHERE state = 'failed')",
    )
    .fetch_one(&st.db)
    .await;
    let mut health = Vec::new();
    let before = shelf.seen().map(|s| s.1);
    let mut name = before.as_ref().and_then(|b| b.name.clone());
    let warn = |n: i64| if n > 0 { Is::Warn } else { Is::Ok };
    match counts {
        Ok((called, sources, jobs)) => {
            name = called.filter(|n| !n.trim().is_empty());
            health.push((Part::Database, Is::Ok, 0));
            if st.config.downloads {
                health.extend([(Part::Torrents, Is::Ok, 0), (Part::Sources, warn(sources), sources)]);
            } else {
                health.push((Part::Torrents, Is::Off, 0));
            }
            health.push((Part::Jobs, warn(jobs), jobs));
        }
        Err(e) => {
            tracing::error!(error = %e, "cannot look around for the hub");
            health.push((Part::Database, Is::Down, 0));
        }
    }
    let kept = shelf.kept().own.clone().filter(|(at, own)| at.elapsed() < OWN && own.len() == disks.len());
    let own = match kept {
        Some((_, own)) => own,
        None => {
            let mut own = Vec::new();
            for d in &disks {
                own.push(occupied(st, &d.roots).await);
            }
            shelf.kept().own = Some((Instant::now(), own.clone()));
            own
        }
    };
    let load = load(st, &mut shelf.kept());
    let seen = Arc::new(Seen { name, builds, health, disks, own, load });
    shelf.kept().seen = Some((Instant::now(), seen.clone()));
    Ok(seen)
}
async fn occupied(st: &AppState, roots: &[String]) -> Option<u64> {
    let sum = sqlx::query_scalar::<_, i64>(
        "SELECT coalesce(sum(size_bytes), 0)::bigint FROM files WHERE NOT missing AND EXISTS (SELECT 1 FROM unnest($1::text[]) r WHERE starts_with(path, r || '/'))",
    );
    let sum = sum.bind(roots).fetch_one(&st.db).await;
    sum.ok().and_then(|n| u64::try_from(n).ok()).filter(|n| *n > 0)
}
/// Сколько занимает сам сервер. Считается только в Linux: там он и живёт.
fn load(st: &AppState, kept: &mut Kept) -> Load {
    let uptime_ms = Some(st.started.elapsed().as_millis() as u64);
    #[cfg(not(target_os = "linux"))]
    let (cpu, memory_bytes) = {
        kept.cpu = None;
        (None, None)
    };
    #[cfg(target_os = "linux")]
    let (cpu, memory_bytes) = {
        let spent = || {
            let stat = std::fs::read_to_string("/proc/self/stat").ok()?;
            // В имени процесса бывают пробелы: поля считаются после него
            let fields: Vec<&str> = stat.rsplit_once(')')?.1.split_whitespace().collect();
            let ticks = fields.get(11)?.parse::<f64>().ok()? + fields.get(12)?.parse::<f64>().ok()?;
            Some(ticks / rustix::param::clock_ticks_per_second() as f64)
        };
        let now = spent();
        let before = std::mem::replace(&mut kept.cpu, now.map(|s| (Instant::now(), s)));
        let cores = std::thread::available_parallelism().map_or(1, usize::from) as f64;
        let share = before.zip(now).and_then(|((at, was), now)| {
            let wall = at.elapsed().as_secs_f64();
            (wall > 0.5).then(|| ((now - was) / wall / cores).clamp(0.0, 1.0) as f32)
        });
        let pages = std::fs::read_to_string("/proc/self/statm").ok().and_then(|s| s.split_whitespace().nth(1)?.parse::<u64>().ok());
        (share, pages.map(|p| p * rustix::param::page_size() as u64))
    };
    Load { cpu, memory_bytes, uptime_ms }
}

fn tell(st: &AppState, seen: &Seen, lang: Lang) -> Manifest {
    let part = |(part, state, n): &(Part, Is, i64)| {
        let (id, name) = match part {
            Part::Database => ("db", lang.say("hub.part.db")),
            Part::Torrents => ("torrents", lang.say("hub.part.torrents")),
            Part::Sources => ("sources", lang.say("hub.part.sources")),
            Part::Jobs => ("jobs", lang.say("hub.part.jobs")),
        };
        let note = match (part, state) {
            (Part::Sources, Is::Warn) => Some(lang.count("hub.note.sources", *n)),
            (Part::Jobs, Is::Warn) => Some(lang.count("hub.note.jobs", *n)),
            (Part::Database, Is::Down) => Some(lang.say("hub.note.silent").into()),
            _ => None,
        };
        Health { id: id.into(), name: name.into(), state: *state, note }
    };
    let data = st.config.data_dir.canonicalize().ok();
    let disk = |(d, own): (&overview::Disk, &Option<u64>)| Disk {
        // На диске с одними данными сервера медиатеки нет
        name: if data.as_ref().is_some_and(|p| d.roots.iter().all(|r| p.as_os_str() == r.as_str())) {
            lang.say("hub.disk.data").into()
        } else {
            lang.say("hub.disk.media").into()
        },
        path: Some(d.path.clone()),
        volume: d.volume.clone(),
        total_bytes: d.total_bytes,
        free_bytes: d.free_bytes,
        own_bytes: *own,
    };
    Manifest {
        protocol: bridge::VERSION,
        kind: Kind::Cinema,
        name: seen.name.clone(),
        version: env!("CARGO_PKG_VERSION").into(),
        public_url: st.config.public_url.clone(),
        builds: seen.builds.clone(),
        health: seen.health.iter().map(part).collect(),
        disks: seen.disks.iter().zip(&seen.own).map(disk).collect(),
        load: Some(Load { uptime_ms: Some(st.started.elapsed().as_millis() as u64), ..seen.load }),
        abilities: vec![],
    }
}
/// То же без цифр, которые меняются каждую минуту: по нему видно, что Хабу пора спросить заново.
pub async fn steady(st: &AppState) -> AppResult<Manifest> {
    let mut m = tell(st, &*look(st).await?, Lang::RU);
    m.load = None;
    for d in &mut m.disks {
        (d.free_bytes, d.own_bytes) = (0, None);
    }
    Ok(m)
}
async fn manifest(State(st): State<AppState>, Caller(_): Caller, Query(q): Query<Ask>) -> AppResult<Json<Manifest>> {
    let known = st.hub.disks.seen();
    let fresh = known.as_ref().is_some_and(|(at, _)| at.elapsed() < FRESH);
    let mut seen = known.map(|k| k.1);
    if !fresh {
        let again = tokio::spawn({
            let st = st.clone();
            async move { look(&st).await }
        });
        if seen.is_none() {
            seen = tokio::time::timeout(PATIENCE, again).await.ok().and_then(Result::ok).and_then(Result::ok);
        }
    }
    let lang = q.lang(&st).await?;
    Ok(Json(match seen {
        Some(seen) => tell(&st, &seen, lang),
        None => hub::introduce(&st.db, &st.config).await?,
    }))
}
