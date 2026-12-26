//! Один вызов плагина: вход на сайт, места, журнал, счёт и отдых после сбоев.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, atomic::Ordering},
    time::Instant,
};

use chrono::{DateTime, TimeDelta, Utc};
use dalycinema_indexers::net::Offline;
use dalycinema_plugin::{
    Can, Code, Error, LoginKind, Result, Shelf, fail,
    wire::{Call, Level},
};
use serde::de::DeserializeOwned;
use serde_json::Value;
use tokio::{runtime::Handle, sync::Semaphore};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::{
    Plugin, SEATS, TIME,
    account::{self, Account, Eyes, Own, Ride},
    broken,
    desk::{Desk, Who},
    lock, oauth,
};
use crate::{AppState, agent::OWN_OFFLINE_TEXT, config::downloads_off};

const KEPT_LINES: i64 = 200;
/// После стольких сбоев подряд плагин отдыхает: минуту, потом пять, потом по полчаса
const STREAK: u32 = 5;
const REST: [i64; 3] = [1, 5, 30];

/// То, что живёт между вызовами одного плагина. Правка настроек и обновление заводят его заново.
pub struct Live {
    pub common: Arc<Account>,
    /// Свои аккаунты людей. `None` — своего нет: чтобы не спрашивать базу каждый раз
    own: Mutex<HashMap<Uuid, Option<Arc<Account>>>>,
    seats: Arc<Semaphore>,
    /// События идут по порядку
    pub queue: Arc<tokio::sync::Mutex<()>>,
    pub shelves: Mutex<Kept>,
    pub shelves_one: tokio::sync::Mutex<()>,
}
#[derive(Default)]
pub struct Kept {
    pub shelves: Option<Arc<Vec<Shelf>>>,
    pub good_until: Option<Instant>,
}
#[derive(Default)]
pub struct Rest {
    streak: u32,
    pub until: Option<DateTime<Utc>>,
}
impl Rest {
    /// Отдых переживает перезапуск: первый же вызов после него решит, продолжать ли.
    pub fn until(until: Option<DateTime<Utc>>) -> Self {
        Self { streak: if until.is_some() { STREAK } else { 0 }, until }
    }
}
impl Live {
    pub fn new(st: &AppState, p: &Plugin) -> Self {
        Self {
            common: Arc::new(Account::common(st, p)),
            own: Mutex::default(),
            seats: Arc::new(Semaphore::new(SEATS)),
            queue: Arc::default(),
            shelves: Mutex::default(),
            shelves_one: tokio::sync::Mutex::default(),
        }
    }
    /// Свой аккаунт человека, если он его подключал.
    async fn own(&self, st: &AppState, p: &Plugin, user: Uuid) -> Result<Option<Arc<Account>>> {
        if let Some(known) = lock(&self.own).get(&user) {
            return Ok(known.clone());
        }
        let row = Own::load(st, p.id, user).await.map_err(broken)?.filter(Own::connected);
        let account = row.map(|o| Arc::new(Account::of(st, p, &o)));
        Ok(lock(&self.own).entry(user).or_insert(account).clone())
    }
    /// Настройки или вход человека изменились: вместе с ними уходят и ответы сайта.
    pub fn forget(&self, user: Uuid) {
        lock(&self.own).remove(&user);
    }
    /// Под кем пойдёт вызов от имени `person`; без него — под общим аккаунтом.
    pub async fn ride(&self, st: &AppState, p: &Plugin, person: Option<Uuid>, strict: bool) -> Result<Ride> {
        // Плагинам без личного незачем и спрашивать
        let own = match person.filter(|_| account::personal(&p.about)) {
            Some(user) => self.own(st, p, user).await?,
            None => None,
        };
        account::choose(p, st, person, self.common.clone(), own, strict)
    }
    /// Этот ли аккаунт сейчас в деле: cookie прежнего записывать уже нельзя.
    fn holds(&self, a: &Arc<Account>) -> bool {
        match a.person {
            Some(user) => lock(&self.own).get(&user).and_then(Option::as_ref).is_some_and(|now| Arc::ptr_eq(now, a)),
            None => Arc::ptr_eq(&self.common, a),
        }
    }
}
pub fn who(st: &AppState, p: &Plugin, ride: &Ride) -> Who {
    let (values, secrets) = account::values(p, st, &ride.account);
    Who {
        id: p.id,
        about: p.about.0.clone(),
        home: p.home,
        via: account::road(st, p, &ride.account, &ride.signer),
        values,
        secrets,
        ride: ride.clone(),
    }
}

/// До какого времени плагин отдыхает после сбоев.
pub fn resting(st: &AppState, p: &Plugin) -> Option<DateTime<Utc>> {
    st.plugins.live(st, p).common.resting()
}
/// Проверка и новые настройки снимают отдых.
pub async fn wake(st: &AppState, p: &Plugin) {
    let live = st.plugins.live(st, p);
    if std::mem::take(&mut *lock(&live.common.rest)).until.is_some() {
        rest(st, p.id, None).await;
    }
}
async fn rest(st: &AppState, id: Uuid, until: Option<DateTime<Utc>>) {
    let saved = sqlx::query("UPDATE plugins SET resting_until = $2 WHERE id = $1").bind(id).bind(until).execute(&st.db).await;
    if let Err(e) = saved {
        tracing::error!(error = %e, "cannot save plugin rest");
    }
}

/// Домашний агент пропадал, пока плагин работал: что бы тот ни ответил, вины его в этом нет, а ответ неполон.
pub fn offline(who: &Who) -> Option<Error> {
    let line = who.via.as_ref().filter(|l| l.lost())?;
    let text = if line.is_own() { OWN_OFFLINE_TEXT.into() } else { Offline.to_string() };
    Some(Error { code: Some(Code::Offline), ..Error::new(text) })
}

/// Вызов под общим аккаунтом: полки, события, расписание.
pub async fn call<T: DeserializeOwned>(st: &AppState, p: &Plugin, what: Call) -> Result<(T, Vec<u8>)> {
    call_as(st, p, None, what).await
}
/// Вызов от имени человека: с его настройками, входом, cookie и памятью. Своего у него нет — под общим, если
/// администратор это разрешил; иначе ошибка [`Code::Account`].
///
/// Бросили ждать — вызов прерывается, но журнал и cookie всё равно сохраняются.
pub async fn call_as<T: DeserializeOwned>(st: &AppState, p: &Plugin, person: Option<Uuid>, what: Call) -> Result<(T, Vec<u8>)> {
    call_seen(st, p, person, what, Eyes::default()).await
}
/// То же под присмотром: находки видны сразу, а обращения к сайтам записываются.
pub async fn call_seen<T: DeserializeOwned>(
    st: &AppState,
    p: &Plugin,
    person: Option<Uuid>,
    what: Call,
    eyes: Eyes,
) -> Result<(T, Vec<u8>)> {
    let live = st.plugins.live(st, p);
    let ride = Ride { eyes, ..live.ride(st, p, person, matches!(what, Call::Watched(_))).await? };
    // Событие второй раз не придёт, а кнопку нажал человек: их отдых не касается
    let rare = matches!(what, Call::Event(_) | Call::Run(_) | Call::Page(_) | Call::Resolve(_) | Call::GetSubtitles(_));
    if let Some(until) = ride.account.resting().filter(|_| !rare) {
        let left = (until - Utc::now()).num_minutes() + 1;
        return fail(format!("плагин сбоил {STREAK} раз подряд и отдыхает ещё {left} мин"));
    }
    with(st, p, live, ride, what).await
}
/// Вызов со своими, ещё не сохранёнными настройками: чужие cookie и отдых ему ни к чему.
pub async fn fresh<T: DeserializeOwned>(st: &AppState, p: &Plugin, what: Call) -> Result<T> {
    let bare = Plugin { cookies: None, resting_until: None, ..p.clone() };
    Ok(trying(st, p, Ride::alone(Arc::new(Account::common(st, &bare))), what).await?.0)
}
/// То же под аккаунтом, которого ещё нет в базе.
pub async fn trying<T: DeserializeOwned>(st: &AppState, p: &Plugin, ride: Ride, what: Call) -> Result<(T, Vec<u8>)> {
    with(st, p, st.plugins.live(st, p), ride, what).await
}
/// С каким договором появился вызов: собранный раньше плагин его не поймёт и ответит ошибкой.
fn since(what: &Call) -> i32 {
    match what {
        Call::MyShelves | Call::Watched(_) | Call::Section(_) | Call::Inspect(_) => 3,
        Call::CheckSettings => 2,
        _ => 1,
    }
}
/// К какой возможности относится вызов.
fn ability(what: &Call) -> Option<Can> {
    Some(match what {
        Call::Search(_) | Call::Latest(_) | Call::Resolve(_) | Call::Inspect(_) => Can::Indexer,
        Call::FindSubtitles(_) | Call::GetSubtitles(_) => Can::Subtitles,
        Call::Shelves | Call::MyShelves => Can::Shelves,
        Call::Event(_) => Can::Events,
        Call::Find(_) | Call::Details { .. } | Call::Images { .. } | Call::Ratings(_) | Call::Person { .. } | Call::Recommend(_) => {
            Can::Metadata
        }
        Call::Actions(_) | Call::Run(_) => Can::Actions,
        Call::Tick(_) => Can::Schedule,
        Call::Markers(_) => Can::Markers,
        Call::Page(_) => Can::Pages,
        Call::Watched(_) => Can::Watching,
        Call::Section(_) => Can::Section,
        Call::Login | Call::CheckSettings => return None,
    })
}
async fn with<T: DeserializeOwned>(st: &AppState, p: &Plugin, live: Arc<Live>, ride: Ride, what: Call) -> Result<(T, Vec<u8>)> {
    if downloads_off() && ability(&what) == Some(Can::Indexer) {
        return fail("загрузки на этом сервере выключены");
    }
    if p.abi < since(&what) {
        return Err(Error::unsupported());
    }
    let stop = st.plugins.closing.child_token();
    let _left = stop.clone().drop_guard();
    let (st, p) = (st.clone(), p.clone());
    let done = tokio::spawn(async move {
        let (started, part) = (Instant::now(), ability(&what));
        let who = Arc::new(who(&st, &p, &ride));
        let done = signed(&st, &p, &live, &who, what, &stop).await;
        let done = offline(&who).map_or(done, Err);
        let done = done.map_err(|e| Error { text: who.hide(&e.text).chars().take(1000).collect(), ..e });
        // «Не умею», отказ настройке, просьба подключить аккаунт и брошенный вызов — не поломка
        let fault = match &done {
            Ok(_) => Some(None),
            Err(
                Error { code: Some(Code::Unsupported | Code::Offline | Code::Account | Code::Code), .. } | Error { field: Some(_), .. },
            ) => None,
            Err(_) if stop.is_cancelled() => None,
            Err(e) => Some(Some(e)),
        };
        if let Some(fault) = fault {
            note(&st, &p, &live, &ride, part, fault.cloned(), started).await;
        }
        done
    });
    let (v, tail) = done.await.map_err(broken)??;
    Ok((serde_json::from_value(v).map_err(|e| Error::new(format!("ответ плагина не по договору: {e}")))?, tail))
}

/// Вызов со входом: если сайт просит войти, вход обновляется один раз и вызов повторяется.
async fn signed(
    st: &AppState,
    p: &Plugin,
    live: &Arc<Live>,
    who: &Arc<Who>,
    what: Call,
    stop: &CancellationToken,
) -> Result<(Value, Vec<u8>)> {
    // Вход уже начал сам человек: повторять здесь нечего
    if matches!(what, Call::Login) {
        return run(st, p, live, who, what, stop).await;
    }
    let signer = &who.ride.signer;
    oauth::ready(st, p, who).await?;
    let (seen, token) = (signer.turn.round(), signer.token());
    let first = run(st, p, live, who, what.clone(), stop).await;
    let Err(Error { code: Some(Code::Login), text, .. }) = &first else { return first };
    let way = p.about.sign_in.as_ref().map(|_| lock(&signer.creds).as_ref().map(|c| c.way).unwrap_or_default());
    let gone = |text: &str| Error { code: Some(Code::Login), ..Error::new(text) };
    match way {
        None | Some(LoginKind::Password) => enter(st, p, live, who, seen, way.is_some()).await?,
        Some(LoginKind::OAuth) => oauth::renew(st, p, who, &token).await?,
        Some(LoginKind::Cookie) => return Err(gone("сайт больше не принимает cookie: возьмите в браузере новые")),
        Some(LoginKind::Token) => return Err(gone("сайт не принял ключ: проверьте его или возьмите новый")),
        // Ещё никто не входил: плагин в этом не виноват
        Some(LoginKind::None) => return Err(account::refuse(format!("{text}: подключите аккаунт"))),
    }
    run(st, p, live, who, what, stop).await.map_err(|e| match e.code {
        Some(Code::Login) if way.is_some() => gone("вход выполнен, но сайт всё равно не пускает"),
        Some(Code::Login) => Error::new("вход выполнен, но сайт всё равно не пускает"),
        _ => e,
    })
}
/// Плагин входит с именем и паролем. `own` — вход описан в плагине, а не собран из настроек.
async fn enter(st: &AppState, p: &Plugin, live: &Arc<Live>, who: &Arc<Who>, seen: u64, own: bool) -> Result<()> {
    let signer = &who.ride.signer;
    let again = |text: String| Error { code: Some(Code::Login), ..Error::new(text) };
    if signer.locked.load(Ordering::Relaxed) {
        return Err(again("сайт просит код: войдите ещё раз".into()));
    }
    let failed = |text: String| if own { again(text) } else { Error::new(text) };
    let Some(attempt) = signer.turn.begin(seen).await.map_err(|e| failed(e.to_string()))? else { return Ok(()) };
    // Вход общий для всех вызовов: он не бросается, даже если этот уже никому не нужен
    let done = run(st, p, live, who, Call::Login, &st.plugins.closing).await;
    // Эта попытка не в счёт: до сайта она, скорее всего, и не дошла
    if let Some(e) = offline(who) {
        return Err(e);
    }
    match done {
        // Код остаётся: по нему сайт предложит войти человеку
        Err(Error { code: Some(Code::Unsupported), .. }) => Err(again("сайт просит войти, а входить плагин не умеет".into())),
        Err(Error { code: Some(Code::Code), .. }) => {
            signer.locked.store(true, Ordering::Relaxed);
            attempt.done(false);
            Err(again("сайт просит код: войдите ещё раз".into()))
        }
        done => {
            attempt.done(done.is_ok());
            done.map(drop).map_err(|e| failed(format!("вход не удался: {}", e.text)))
        }
    }
}

async fn run(
    st: &AppState,
    p: &Plugin,
    live: &Arc<Live>,
    who: &Arc<Who>,
    what: Call,
    stop: &CancellationToken,
) -> Result<(Value, Vec<u8>)> {
    let ready = st.plugins.module(st, p).await?;
    let seats = async {
        // Сначала место у самого плагина: ждущий своей очереди не должен занимать общее
        (live.seats.clone().acquire_owned().await, st.plugins.seats.clone().acquire_owned().await)
    };
    let seats = tokio::select! {
        () = stop.cancelled() => return fail("вызов отменён"),
        (own, common) = seats => (own.map_err(broken)?, common.map_err(broken)?),
    };
    let desk = Desk {
        db: st.db.clone(),
        who: who.clone(),
        net: Handle::current(),
        deadline: Instant::now() + TIME,
        stop: stop.clone(),
        fetches: 0,
        entering: matches!(what, Call::Login),
        log: vec![],
    };
    let (sandbox, stop) = (st.plugins.sandbox.clone(), stop.clone());
    // Повторится само, когда агент вернётся, — и журнал этим не забивается. Событие не повторится
    let once = matches!(what, Call::Event(_) | Call::Markers(_));
    let ran = tokio::task::spawn_blocking(move || {
        let _seats = seats;
        sandbox.call(&ready, &what, desk, TIME, stop)
    });
    let (mut done, desk) = ran.await.map_err(broken)?;
    let mut lines = desk.map(|d| d.log).unwrap_or_default();
    if let Err(e) = &mut done
        && e.code.is_none()
        && e.field.is_none()
        && (once || offline(who).is_none())
    {
        // О панике набор пишет в журнал сам: место в коде нужнее слов «сломался»
        match lines.last() {
            Some((Level::Error, last)) if e.text.contains("в его журнале") => {
                e.text = format!("плагин остановился из-за своей ошибки: {}", last.split_whitespace().collect::<Vec<_>>().join(" "));
            }
            _ => lines.push((Level::Error, e.text.clone())),
        }
    }
    if let Err(e) = keep(st, live, who, lines).await {
        tracing::error!(error = %e, "cannot save plugin log");
    }
    done
}

/// Журнал и cookie после вызова.
pub async fn keep(st: &AppState, live: &Arc<Live>, who: &Who, lines: Vec<(Level, String)>) -> anyhow::Result<()> {
    let id = who.id;
    if !lines.is_empty() {
        let (levels, texts): (Vec<&str>, Vec<String>) = lines
            .iter()
            .map(|(level, text)| {
                let level = match level {
                    Level::Info => "info",
                    Level::Warn => "warn",
                    Level::Error => "error",
                };
                (level, who.hide(text))
            })
            .unzip();
        // Плагин могли удалить, пока он работал
        let add = "INSERT INTO plugin_log (plugin_id, level, text)
            SELECT $1, * FROM unnest($2::text[], $3::text[]) WHERE EXISTS (SELECT 1 FROM plugins WHERE id = $1)";
        sqlx::query(add).bind(id).bind(levels).bind(texts).execute(&st.db).await?;
        sqlx::query(
            "DELETE FROM plugin_log WHERE plugin_id = $1 AND id <= (SELECT id FROM plugin_log WHERE plugin_id = $1 ORDER BY id DESC OFFSET $2 LIMIT 1)",
        )
        .bind(id)
        .bind(KEPT_LINES)
        .execute(&st.db)
        .await?;
    }
    // Настройки успели поменять: cookie прежней записи уже не нужны
    let signer = &who.ride.signer;
    if st.plugins.is_live(id, live) && live.holds(signer) {
        account::save_cookies(st, id, signer).await?;
    }
    Ok(())
}

// ─── Счёт ───

/// Копится в памяти: запись в базу после каждого вызова стоила бы дороже самого вызова.
#[derive(Default)]
pub struct Tally {
    calls: i64,
    failures: i64,
    total_ms: i64,
    last_ms: i32,
    error: Option<Error>,
    ok_at: Option<DateTime<Utc>>,
    /// Был ли хоть один вызов под общим аккаунтом: чужие ошибки о самом плагине не говорят
    common: bool,
    parts: HashMap<&'static str, Part>,
}
/// Счёт одной возможности.
#[derive(Default)]
struct Part {
    calls: i64,
    failures: i64,
    last_ms: i32,
    error: Option<String>,
    at: DateTime<Utc>,
}
pub fn named(c: Can) -> &'static str {
    match c {
        Can::Indexer => "indexer",
        Can::Subtitles => "subtitles",
        Can::Shelves => "shelves",
        Can::Events => "events",
        Can::Metadata => "metadata",
        Can::Actions => "actions",
        Can::Schedule => "schedule",
        Can::Markers => "markers",
        Can::Pages => "pages",
        Can::Watching => "watching",
        Can::Section => "section",
    }
}
async fn note(st: &AppState, p: &Plugin, live: &Arc<Live>, ride: &Ride, part: Option<Can>, fault: Option<Error>, started: Instant) {
    let ms = started.elapsed().as_millis() as i32;
    let failed = fault.is_some();
    if ride.own() {
        tell_owner(st, p, ride, fault.as_ref()).await;
    }
    if !(ride.own() && failed) {
        let mut all = lock(&st.plugins.tally);
        let t = all.entry(p.id).or_default();
        t.calls += 1;
        t.last_ms = ms;
        if failed {
            t.failures += 1;
        } else {
            t.total_ms += i64::from(ms);
            t.ok_at = Some(Utc::now());
        }
        if let Some(part) = part {
            let x = t.parts.entry(named(part)).or_default();
            x.calls += 1;
            x.failures += i64::from(failed);
            (x.last_ms, x.at) = (ms, Utc::now());
            x.error = fault.as_ref().map(|e| e.text.clone());
        }
        if !ride.own() {
            (t.error, t.common) = (fault, true);
        }
    }
    let changed = {
        let mut r = lock(&ride.account.rest);
        let was = r.until;
        if failed {
            r.streak += 1;
            if r.streak >= STREAK {
                let minutes = REST[((r.streak - STREAK) as usize).min(REST.len() - 1)];
                r.until = Some(Utc::now() + TimeDelta::minutes(minutes));
            }
        } else {
            *r = Rest::default();
        }
        (r.until != was).then_some(r.until)
    };
    if let Some(until) = changed.filter(|_| !ride.own() && st.plugins.is_live(p.id, live)) {
        rest(st, p.id, until).await;
    }
}
/// Итог вызова под своим аккаунтом видит его хозяин. Удачи пишутся не чаще раза в минуту.
async fn tell_owner(st: &AppState, p: &Plugin, ride: &Ride, fault: Option<&Error>) {
    let saved = sqlx::query(
        "UPDATE plugin_people SET last_error = $3, needs_login = $4, last_ok_at = CASE WHEN $3::text IS NULL THEN now() ELSE last_ok_at END
         WHERE plugin_id = $1 AND user_id = $2 AND ($3::text IS NOT NULL OR last_error IS NOT NULL OR last_ok_at IS NULL OR last_ok_at < now() - interval '1 minute')",
    )
    .bind(p.id)
    .bind(ride.account.person)
    .bind(fault.map(|e| &e.text))
    .bind(fault.is_some_and(|e| e.code == Some(Code::Login)));
    if let Err(e) = saved.execute(&st.db).await {
        tracing::error!(error = %e, "cannot save a plugin account state");
    }
}
/// Записывает накопленный счёт в базу.
pub async fn flush(st: &AppState) {
    let all: HashMap<Uuid, Tally> = std::mem::take(&mut *lock(&st.plugins.tally));
    for (id, t) in all {
        if let Err(e) = save(st, id, t).await {
            tracing::error!(error = %e, "cannot save plugin stats");
        }
    }
}
async fn save(st: &AppState, id: Uuid, t: Tally) -> sqlx::Result<()> {
    sqlx::query(
        "UPDATE plugins SET calls = calls + $2, failures = failures + $3, total_ms = total_ms + $4, last_ms = $5,
            last_error = CASE WHEN $9 THEN $6 ELSE last_error END, needs_login = CASE WHEN $9 THEN $8 ELSE needs_login END,
            last_ok_at = coalesce($7, last_ok_at) WHERE id = $1",
    )
    .bind(id)
    .bind(t.calls)
    .bind(t.failures)
    .bind(t.total_ms)
    .bind(t.last_ms)
    .bind(t.error.as_ref().map(|e| &e.text))
    .bind(t.ok_at)
    .bind(t.error.as_ref().is_some_and(|e| e.code == Some(Code::Login)))
    .bind(t.common)
    .execute(&st.db)
    .await?;
    for (name, x) in t.parts {
        sqlx::query(
            "INSERT INTO plugin_abilities (plugin_id, ability, calls, failures, last_at, last_ms, error)
             SELECT id, $2, $3, $4, $5, $6, $7 FROM plugins WHERE id = $1
             ON CONFLICT (plugin_id, ability) DO UPDATE SET calls = plugin_abilities.calls + $3, failures = plugin_abilities.failures + $4,
                last_at = $5, last_ms = $6, error = $7",
        )
        .bind(id)
        .bind(name)
        .bind(x.calls)
        .bind(x.failures)
        .bind(x.at)
        .bind(x.last_ms)
        .bind(x.error)
        .execute(&st.db)
        .await?;
    }
    Ok(())
}
