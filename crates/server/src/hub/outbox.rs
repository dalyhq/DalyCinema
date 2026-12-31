//! О чём сервер сообщает Хабу сам: кто что смотрит, у кого поменялась полка, какие комнаты открыты, что нового.
//!
//! Письма лежат в одной очереди в памяти, и уносит их один исполнитель: человек Хаба не ждёт никогда. Одинаковое
//! склеивается, старое уходит первым, а о том, что играет, рассказывает [`observe`]: он сам сверяет, что изменилось.

use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    sync::{Arc, Mutex, MutexGuard, atomic::Ordering},
    time::{Duration, Instant},
};

use dalyhub_protocol::bridge::{Activity, Changed, Notify, PRESENCE_TTL_SECS, Part, Presence, Private};
use serde_json::{Value, json};
use sqlx::types::Json;
use tokio::task::JoinHandle;
use uuid::Uuid;

use super::{Link, State, Trouble, links, subs_of};
use crate::{
    AppState,
    auth::Settings,
    images,
    notices::{self, Event, Kind},
    say::Lang,
};

/// Больше писем при молчащем Хабе не копится
const MOST: usize = 500;
/// Письмо, на котором Хаб спотыкается, не должно держать остальные
const TRIES: u32 = 5;
const SLOWEST: Duration = Duration::from_secs(60);
/// Как часто сверяем, что играет
const TICK: Duration = Duration::from_secs(2);
/// Повтор «всё ещё смотрит»: без него Хаб забудет через полторы сотни секунд
const REPEAT: Duration = Duration::from_secs(50);
/// Полка одного человека меняется не чаще
const FEED: Duration = Duration::from_secs(10);
const MANIFEST: Duration = Duration::from_secs(60);

const PRESENCE: &str = "/api/bridge/presence";
const CHANGED: &str = "/api/bridge/changed";

struct Letter {
    /// Одинаковые письма узнают по нему: новое встаёт на место прежнего
    key: String,
    path: &'static str,
    body: Value,
    born: Instant,
    tries: u32,
}
impl Letter {
    fn new(key: String, path: &'static str, body: Value) -> Self {
        Self { key, path, body, born: Instant::now(), tries: 0 }
    }
    /// «Смотрит» давно закончившееся хуже, чем ничего.
    fn stale(&self) -> bool {
        self.path == PRESENCE && self.born.elapsed().as_secs() > PRESENCE_TTL_SECS
    }
}

#[derive(Default)]
struct Shelf {
    dirty: bool,
    told: Option<Instant>,
}

#[derive(Default)]
pub struct Outbox {
    queue: Mutex<VecDeque<Letter>>,
    wake: tokio::sync::Notify,
    look: tokio::sync::Notify,
    shelves: Mutex<HashMap<Uuid, Shelf>>,
}
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Outbox {
    pub fn clear(&self) {
        lock(&self.queue).clear();
        lock(&self.shelves).clear();
    }
    /// `newest` — письмо только что написано; иначе оно не ушло и возвращается, уступая тому, что новее.
    fn put(&self, l: Letter, newest: bool) {
        {
            let mut q = lock(&self.queue);
            match q.iter_mut().find(|x| x.key == l.key) {
                // Перемены складываются: у кого-то полка поменялась раньше, у кого-то сейчас
                Some(same) if l.path == CHANGED => same.body["subs"] = union(&same.body["subs"], &l.body["subs"]),
                Some(same) if newest => *same = l,
                Some(_) => {}
                None if newest => q.push_back(l),
                None => q.push_front(l),
            }
            if q.len() > MOST {
                q.pop_front();
            }
        }
        self.wake.notify_one();
    }
    pub fn address(&self, public_url: &str) {
        self.put(Letter::new("address".into(), "/api/bridge/address", json!({"publicUrl": public_url})), true);
    }
    pub fn private(&self, p: &Private) {
        self.put(Letter::new(format!("private:{}", p.sub), "/api/bridge/private", json!(p)), true);
    }
    fn presence(&self, p: &Presence) {
        self.put(Letter::new(format!("presence:{}", p.sub), PRESENCE, json!(p)), true);
    }
    fn notify(&self, n: &Notify) {
        let key = n.key.clone().unwrap_or_default();
        self.put(Letter::new(format!("notify:{key}"), "/api/bridge/notify", json!(n)), true);
    }
    /// Пора спросить заново. Пустой список людей — у всех.
    pub fn changed(&self, what: &[Part], subs: &[Uuid]) {
        for part in what {
            let body = json!(Changed { what: vec![*part], subs: subs.to_vec() });
            self.put(Letter::new(format!("changed:{part:?}"), CHANGED, body), true);
        }
    }
    /// У человека поменялось, что он смотрит дальше.
    pub(super) fn shelf(&self, user: Uuid) {
        lock(&self.shelves).entry(user).or_default().dirty = true;
    }
    /// Что-то поменялось сейчас: ждать следующего круга незачем.
    pub fn look(&self) {
        self.look.notify_one();
    }
    /// Чьи полки пора обновить.
    fn ripe(&self) -> Vec<Uuid> {
        let mut all = lock(&self.shelves);
        all.retain(|_, s| s.dirty || s.told.is_some_and(|t| t.elapsed() < FEED));
        let ready = all.iter_mut().filter(|(_, s)| s.dirty && s.told.is_none_or(|t| t.elapsed() >= FEED));
        ready
            .map(|(id, s)| {
                *s = Shelf { dirty: false, told: Some(Instant::now()) };
                *id
            })
            .collect()
    }
    #[cfg(test)]
    pub fn waiting(&self) -> Vec<(String, Value)> {
        lock(&self.queue).iter().map(|l| (l.key.clone(), l.body.clone())).collect()
    }
}
/// Пусто значит «у всех»: добавлять к этому некого.
fn union(a: &Value, b: &Value) -> Value {
    match (a.as_array(), b.as_array()) {
        (Some(a), Some(b)) if !a.is_empty() && !b.is_empty() => {
            json!(a.iter().chain(b.iter().filter(|x| !a.contains(x))).collect::<Vec<_>>())
        }
        _ => json!([]),
    }
}

pub fn spawn(st: &AppState) -> Vec<JoinHandle<()>> {
    vec![tokio::spawn(deliver(st.clone())), tokio::spawn(observe(st.clone()))]
}

async fn deliver(st: AppState) {
    let out = &st.hub.outbox;
    let mut wait = Duration::ZERO;
    loop {
        let Some(link) = st.hub.link() else {
            out.clear();
            out.wake.notified().await;
            continue;
        };
        // Нас там не узнают: письма подождут, пока Хаб не заговорит сам или пока его не подключат заново
        if link.state() == State::Denied {
            tokio::time::sleep(TICK).await;
            continue;
        }
        let next = lock(&out.queue).pop_front();
        let Some(mut letter) = next else {
            out.wake.notified().await;
            continue;
        };
        if letter.stale() {
            continue;
        }
        let sent = link.tell(letter.path, &letter.body).await;
        // Пока отправляли, подключение могли сменить: чужому Хабу наши письма не нужны
        if st.hub.link().is_none_or(|now| !Arc::ptr_eq(&now, &link)) {
            continue;
        }
        letter.tries += 1;
        wait = match sent {
            Ok(()) => Duration::ZERO,
            Err(Trouble::Answered(s, code)) if s.is_client_error() && s.as_u16() != 429 || letter.tries >= TRIES => {
                tracing::debug!(path = letter.path, status = s.as_u16(), code, "the hub did not take a letter");
                Duration::ZERO
            }
            Err(e) => {
                tracing::debug!(path = letter.path, error = %e, "a letter to the hub waits");
                out.put(letter, false);
                (wait * 2).clamp(TICK, SLOWEST)
            }
        };
        if !wait.is_zero() {
            tokio::time::sleep(wait).await;
        }
    }
}

// ─── Что играет и какие комнаты открыты ───

/// Что Хабу уже сказано.
#[derive(Default)]
struct Told {
    link: Option<Arc<Link>>,
    doing: HashMap<Uuid, (Activity, Instant)>,
    /// Комната — кто в ней, что идёт и играет ли
    rooms: BTreeMap<Uuid, (Vec<Uuid>, Option<Uuid>, bool)>,
    manifest: Option<(Instant, Value)>,
    /// Сеанс и чей он: закрытая вкладка сама ничего не скажет
    playing: HashMap<Uuid, Uuid>,
}

async fn observe(st: AppState) {
    let mut told = Told::default();
    let mut tick = tokio::time::interval(TICK);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            _ = tick.tick() => {}
            () = st.hub.outbox.look.notified() => {}
        }
        let link = st.hub.link();
        let same = match (&link, &told.link) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if !same {
            told = Told { link: link.clone(), ..Told::default() };
        }
        let Some(link) = link else { continue };
        if let Err(e) = round(&st, &link, &mut told).await {
            tracing::error!(error = %e, "cannot tell the hub what is playing");
        }
    }
}
async fn round(st: &AppState, link: &Link, told: &mut Told) -> crate::error::AppResult<()> {
    let playing: HashMap<Uuid, Uuid> = st.sessions.live().iter().filter(|s| !s.extra).map(|s| (s.id, s.user_id)).collect();
    told.playing.iter().filter(|(id, _)| !playing.contains_key(*id)).for_each(|(_, user)| st.hub.outbox.shelf(*user));
    told.playing = playing;
    let now = watching(st, link).await?;
    for (sub, doing) in &now {
        let fresh = told.doing.get(sub).is_some_and(|(before, at)| before == doing && at.elapsed() < REPEAT);
        if !fresh {
            st.hub.outbox.presence(&Presence { sub: *sub, activity: Some(doing.clone()) });
            told.doing.insert(*sub, (doing.clone(), Instant::now()));
        }
    }
    told.doing.retain(|sub, _| {
        let still = now.contains_key(sub);
        if !still {
            st.hub.outbox.presence(&Presence { sub: *sub, activity: None });
        }
        still
    });

    let rooms: BTreeMap<Uuid, (Vec<Uuid>, Option<Uuid>, bool)> = st
        .rooms
        .all()
        .iter()
        .filter(|r| !r.guest)
        .map(|r| {
            let v = r.view();
            let mut people: Vec<Uuid> = v.people.iter().map(|p| p.id).collect();
            people.sort_unstable();
            people.dedup();
            (r.id, (people, v.episode_id, v.playing))
        })
        .collect();
    if rooms != told.rooms {
        // Касается тех, кто был или есть в поменявшихся комнатах, и их друзей
        let touched = |a: &BTreeMap<_, _>, b: &BTreeMap<Uuid, (Vec<Uuid>, Option<Uuid>, bool)>| {
            b.iter().filter(|(id, r)| a.get(*id) != Some(*r)).flat_map(|(_, r)| r.0.clone()).collect::<Vec<Uuid>>()
        };
        let people = [touched(&told.rooms, &rooms), touched(&rooms, &told.rooms)].concat();
        let near: Vec<Uuid> =
            sqlx::query_scalar("SELECT unnest($1::uuid[]) UNION SELECT friend_id FROM friendships WHERE user_id = ANY($1)")
                .bind(people)
                .fetch_all(&st.db)
                .await?;
        let subs = subs_of(&st.db, link, &near).await?;
        if !subs.is_empty() {
            st.hub.outbox.changed(&[Part::Rooms], &subs);
        }
        told.rooms = rooms;
    }

    let shelves = st.hub.outbox.ripe();
    if !shelves.is_empty() {
        let subs = subs_of(&st.db, link, &shelves).await?;
        if !subs.is_empty() {
            st.hub.outbox.changed(&[Part::Feed], &subs);
        }
    }

    if told.manifest.as_ref().is_none_or(|(at, _)| at.elapsed() >= MANIFEST) {
        let new = json!(crate::routes::bridge::steady(st).await?);
        if told.manifest.as_ref().is_some_and(|(_, before)| *before != new) {
            st.hub.outbox.changed(&[Part::Manifest], &[]);
        }
        told.manifest = Some((Instant::now(), new));
    }
    Ok(())
}

/// Кто из людей Хаба что смотрит. Кто не хочет, чтобы его видели, в список не попадает.
async fn watching(st: &AppState, link: &Link) -> crate::error::AppResult<HashMap<Uuid, Activity>> {
    let mut sessions: Vec<_> = st.sessions.live().into_iter().filter(|s| !s.extra).collect();
    if sessions.is_empty() {
        return Ok(HashMap::new());
    }
    // Играющее важнее того, что стоит на паузе на другом устройстве
    sessions.sort_by_key(|s| (!s.playing.load(Ordering::Relaxed), std::cmp::Reverse(s.id)));
    let ids: Vec<Uuid> = sessions.iter().map(|s| s.user_id).collect();
    let people: Vec<(Uuid, String, Json<Settings>)> =
        sqlx::query_as("SELECT id, subject, settings FROM users WHERE issuer = $1 AND id = ANY($2) AND NOT guest")
            .bind(link.issuer())
            .bind(ids)
            .fetch_all(&st.db)
            .await?;
    if people.is_empty() {
        return Ok(HashMap::new());
    }
    let lang = language(st).await?;
    let rooms: Vec<_> = st.rooms.all().into_iter().filter(|r| !r.guest).map(|r| (r.id, r.title_id, r.view().people.clone())).collect();
    let mut out = HashMap::new();
    for (id, subject, Json(settings)) in people {
        let (Some(s), Ok(sub)) = (sessions.iter().find(|s| s.user_id == id), Uuid::parse_str(&subject)) else { continue };
        if settings.private_session || !settings.friends_see {
            continue;
        }
        let words = if s.playing.load(Ordering::Relaxed) { "hub.watching" } else { "hub.paused" };
        let mut label = lang.fill(words, &[("title", &s.title)]);
        if let Some(e) = &s.episode {
            label = format!("{label} · {}", short(e));
        }
        let room = rooms
            .iter()
            .find(|r| r.1 == s.title_id && r.2.iter().any(|p| p.id == id))
            .map(|r| links::room(&st.config.public_url, r.1, r.0));
        let app_url = room.as_ref().map_or_else(|| links::title(&st.config.public_url, s.title_id).app_url, |r| r.app_url.clone());
        out.insert(sub, Activity { label, room_url: room.map(|r| r.web_url), app_url });
    }
    Ok(out)
}
/// «S2E7» → «2×07».
fn short(episode: &str) -> String {
    let parts =
        episode.strip_prefix('S').and_then(|e| e.split_once('E')).and_then(|(s, n)| Some((s.parse::<i32>().ok()?, n.parse::<i32>().ok()?)));
    parts.map_or_else(|| episode.into(), |(s, n)| format!("{s}×{n:02}"))
}
/// Друзьям и уведомлениям язык каждого не известен: говорим на языке сервера.
async fn language(st: &AppState) -> crate::error::AppResult<Lang> {
    Ok(Lang::find(&st.settings().await?.metadata_lang).unwrap_or(Lang::EN))
}

// ─── Уведомления ───

/// То же, что легло в колокольчик, — тем, кого знает Хаб. Дружбу он ведёт сам, а жалобы и беды сервера — здешнее дело.
pub async fn notice(st: &AppState, to: &[Uuid], e: &Event) {
    let topic = match e.kind {
        Kind::Episode => "episode",
        Kind::Available | Kind::Released | Kind::Advice => "film",
        Kind::Request | Kind::Approved | Kind::Declined => "request",
        Kind::Invite => "room",
        Kind::Friend | Kind::Report | Kind::Problem => return,
    };
    let Some(link) = st.hub.link().filter(|_| !to.is_empty()) else { return };
    let letter = async {
        let to = subs_of(&st.db, &link, to).await?;
        if to.is_empty() {
            return crate::error::AppResult::Ok(None);
        }
        let about: Option<(String, Option<Uuid>)> = match e.title {
            Some(id) => {
                sqlx::query_as("SELECT title, coalesce(backdrop_id, poster_id) FROM titles WHERE id = $1")
                    .bind(id)
                    .fetch_optional(&st.db)
                    .await?
            }
            None => None,
        };
        let (name, image) = about.unzip();
        let (title, text) = notices::words(e.kind, name, &e.data, language(st).await?);
        let public = &st.config.public_url;
        let app = match (e.title, e.data.room) {
            (Some(t), Some(room)) => links::room(public, t, room).app_url,
            (Some(t), None) if e.data.request.is_none() => links::title(public, t).app_url,
            _ => None,
        };
        Ok(Some(Notify {
            to,
            topic: topic.into(),
            title,
            text,
            image_url: images::url(image.flatten()).map(|u| format!("{public}{u}")),
            app_url: app,
            web_url: Some(format!("{public}{}", notices::href(e.title, &e.data))),
            urgent: e.kind == Kind::Invite,
            key: Some(key(e)),
        }))
    };
    match letter.await {
        Ok(Some(n)) => st.hub.outbox.notify(&n),
        Ok(None) => {}
        Err(error) => tracing::error!(%error, "cannot notify through the hub"),
    }
}
/// Об одном и том же дважды не говорим: ключ складывается из самого события.
fn key(e: &Event) -> String {
    let kind = json!(e.kind).as_str().unwrap_or_default().to_string();
    let title = e.title.unwrap_or_default();
    let d = &e.data;
    match e.kind {
        Kind::Episode => {
            let list = d.episodes.iter().map(|(s, n)| format!("{s}x{n}")).collect::<Vec<_>>().join(",");
            format!("{kind}:{title}:{list}:{}:{}", d.studio.as_deref().unwrap_or_default(), d.release)
        }
        Kind::Request | Kind::Approved | Kind::Declined if d.request.is_some() => format!("{kind}:{}", d.request.unwrap_or_default()),
        // Позвать или посоветовать можно и ещё раз
        _ => format!("{kind}:{}", Uuid::now_v7()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn episodes_are_named_shortly() {
        assert_eq!((short("S2E7").as_str(), short("S1E12").as_str(), short("Трейлер").as_str()), ("2×07", "1×12", "Трейлер"));
    }

    #[test]
    fn same_letters_become_one() {
        let out = Outbox::default();
        let (a, b) = (Uuid::from_u128(1), Uuid::from_u128(2));
        for on in [true, false] {
            out.private(&Private { sub: a, on });
        }
        out.changed(&[Part::Feed], &[a]);
        out.changed(&[Part::Feed, Part::Rooms], &[b, a]);
        let all = out.waiting();
        assert_eq!(all.len(), 3, "{all:?}");
        assert_eq!((&all[0].1["on"], &all[1].1["subs"]), (&json!(false), &json!([a, b])));
        // «У всех» уже включает каждого
        out.changed(&[Part::Feed], &[]);
        out.changed(&[Part::Feed], &[a]);
        assert_eq!(out.waiting()[1].1["subs"], json!([]));
        for n in 0..2000 {
            out.private(&Private { sub: Uuid::from_u128(n + 10), on: true });
        }
        assert_eq!(out.waiting().len(), MOST, "молчащий Хаб не съест память");
    }

    #[test]
    fn shelf_is_not_told_too_often() {
        let out = Outbox::default();
        let user = Uuid::from_u128(1);
        out.shelf(user);
        assert_eq!(out.ripe(), [user]);
        out.shelf(user);
        assert!(out.ripe().is_empty(), "только что говорили");
    }
}
