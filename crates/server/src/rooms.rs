//! Комнаты совместного просмотра: одно состояние на всех, живёт в памяти.
//!
//! Каждая команда меняет состояние под замком, поэтому двое нажавших разом получают один и тот же итог. Участник
//! читает не очередь событий, а последнее состояние: медленный пропустит промежуточные и никого не задержит.

use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex, MutexGuard},
};

use serde::{Deserialize, Serialize};
use tokio::sync::{broadcast, watch};
use uuid::Uuid;

use crate::{
    auth::User,
    error::{AppError, AppResult, bad},
    media::play::now_ms,
};

/// Столько ждём того, у кого кончился буфер
const HOLD_MS: i64 = 15_000;
/// Столько пустая комната ждёт возвращения
const EMPTY_MS: i64 = 5 * 60_000;
const MAX_SEATS: usize = 50;
/// Столько сообщений увидит вошедший позже
const REMEMBER: usize = 100;
pub const MAX_TEXT: usize = 500;
/// Чем можно ответить на сцену, не отрываясь от фильма
pub const REACTIONS: [&str; 6] = ["😂", "😮", "😢", "❤️", "🔥", "👏"];

/// Скорости, до которых речь ещё разборчива
const RATES: (f64, f64) = (0.5, 2.0);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Command {
    Play(i64),
    Pause(i64),
    Seek(i64),
    Ready(bool),
    Rate(f64),
}

/// Озвучка, которую выбрали для всех. У другой серии и другой версии дорожки свои, поэтому названа и словами.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sound {
    pub id: Uuid,
    pub lang: Option<String>,
    pub studio: Option<String>,
    pub dub_type: String,
    /// Кто выбрал
    pub by: String,
}

/// Участник, как его видят остальные.
#[derive(Clone, Debug, PartialEq)]
pub struct Person {
    pub id: Uuid,
    pub name: String,
    pub avatar_url: Option<String>,
    pub ready: bool,
}

/// Сообщение чата. Живёт, пока открыта комната, и нигде не сохраняется.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Line {
    pub id: Uuid,
    pub by: Uuid,
    pub name: String,
    pub avatar_url: Option<String>,
    pub text: String,
    /// Время сервера, мс
    pub at: i64,
}
#[derive(Clone, Debug)]
pub enum Said {
    Line(Line),
    /// Кто и чем ответил
    Reaction(Uuid, &'static str),
    /// Брошенный на экран стикер; `mine` в нём не про слушателя
    Sticker(Arc<Throw>),
}

/// Куда и как приклеить: середина, ширина и поворот по часовой стрелке в градусах. Человек не повернул — поворота нет, и клиент наклонит чуть-чуть сам
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Spot {
    pub x: f64,
    pub y: f64,
    pub size: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub angle: Option<f64>,
}
impl Spot {
    /// В пределах кадра; что не число — отказ.
    fn tidy(self) -> Option<Self> {
        [self.x, self.y, self.size, self.angle.unwrap_or(0.0)].iter().all(|n| n.is_finite()).then(|| Self {
            x: self.x.clamp(0.0, 1.0),
            y: self.y.clamp(0.0, 1.0),
            size: self.size.clamp(SIZES.0, SIZES.1),
            angle: self.angle.map(|a| (a + 180.0).rem_euclid(360.0) - 180.0),
        })
    }
}
/// Стикер на кадре. Место и ширина — доли самой картинки фильма: у каждого свой экран, а лицо героя — одно.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Throw {
    /// Свой у каждого броска
    pub id: Uuid,
    pub by: Uuid,
    pub name: String,
    pub sticker: crate::routes::stickers::Sticker,
    #[serde(flatten)]
    pub at: Spot,
}
/// Меньше не разглядеть, больше закроет фильм
const SIZES: (f64, f64) = (0.05, 0.7);

/// Одно подключение не заваливает чат: столько сказанного за столько миллисекунд.
pub struct Breath {
    limit: usize,
    span: i64,
    said: VecDeque<i64>,
}
impl Breath {
    pub fn new(limit: usize, span: i64) -> Self {
        Self { limit, span, said: VecDeque::new() }
    }
    pub fn take(&mut self, now: i64) -> bool {
        while self.said.front().is_some_and(|t| now - t >= self.span) {
            self.said.pop_front();
        }
        let free = self.said.len() < self.limit;
        if free {
            self.said.push_back(now);
        }
        free
    }
}

/// Состояние для рассылки. Позиция верна на время `at`.
#[derive(Clone, Debug)]
pub struct View {
    pub episode_id: Option<Uuid>,
    pub people: Vec<Person>,
    pub playing: bool,
    pub sound: Option<Sound>,
    /// Скорость на всех и кто её выбрал
    pub rate: f64,
    pub rate_by: Option<Uuid>,
    pub position_ms: i64,
    pub at: i64,
    /// До какого времени ждём неготовых
    pub hold: Option<i64>,
    pub closed: bool,
    /// Растёт, когда права людей могли поменяться
    pub checks: u32,
}

/// Одно подключение: у человека их бывает несколько.
struct Seat {
    id: Uuid,
    person: Person,
    /// Его больше не ждём: подключился посреди просмотра или не успел за [`HOLD_MS`]
    skipped: bool,
}

struct State {
    episode_id: Option<Uuid>,
    duration_ms: i64,
    seats: Vec<Seat>,
    /// Люди хотят, чтобы играло; играет ли на самом деле — зависит ещё и от готовности
    wanted: bool,
    hold: Option<i64>,
    sound: Option<Sound>,
    rate: f64,
    rate_by: Option<Uuid>,
    position_ms: i64,
    at: i64,
    empty_since: Option<i64>,
    closed: bool,
    checks: u32,
}
impl State {
    fn playing(&self) -> bool {
        self.wanted && self.hold.is_none() && !self.seats.is_empty()
    }
    fn clamp(&self, ms: i64) -> i64 {
        // Длина неизвестна — не больше суток
        ms.clamp(0, if self.duration_ms > 0 { self.duration_ms } else { 86_400_000 })
    }
    /// Переносит точку отсчёта на `now`: дальше состояние можно менять.
    fn rebase(&mut self, now: i64) {
        let passed = if self.playing() { ((now - self.at) as f64 * self.rate).round() as i64 } else { 0 };
        self.position_ms = self.clamp(self.position_ms + passed);
        self.at = now;
    }
    /// Решает, ждём ли кого-то.
    fn settle(&mut self, now: i64) {
        let waiting = self.wanted && self.seats.iter().any(|s| !s.person.ready && !s.skipped);
        match self.hold {
            _ if !waiting => self.hold = None,
            None => self.hold = Some(now + HOLD_MS),
            Some(until) if now >= until => {
                self.seats.iter_mut().for_each(|s| s.skipped |= !s.person.ready);
                self.hold = None;
            }
            Some(_) => {}
        }
    }

    fn command(&mut self, seat: Uuid, command: Command) {
        match command {
            Command::Play(at) => {
                if !self.wanted {
                    self.seats.iter_mut().for_each(|s| s.skipped = false);
                }
                self.wanted = true;
                self.position_ms = self.clamp(at);
            }
            Command::Pause(at) => {
                self.wanted = false;
                self.position_ms = self.clamp(at);
            }
            Command::Seek(at) => self.position_ms = self.clamp(at),
            Command::Ready(ready) => {
                if let Some(s) = self.seats.iter_mut().find(|s| s.id == seat) {
                    s.person.ready = ready;
                    s.skipped &= !ready;
                }
            }
            // Место уже перенесено на «сейчас» с прежней скоростью: дальше считаем с новой
            Command::Rate(rate) if rate.is_finite() => {
                self.rate = rate.clamp(RATES.0, RATES.1);
                self.rate_by = self.seats.iter().find(|s| s.id == seat).map(|s| s.person.id);
            }
            Command::Rate(_) => {}
        }
    }
    /// false — эта серия уже включена: в конце прежней «дальше» нажимают плееры всех участников.
    fn episode(&mut self, id: Uuid, duration_ms: i64) -> bool {
        if self.episode_id == Some(id) {
            return false;
        }
        (self.episode_id, self.duration_ms, self.position_ms) = (Some(id), duration_ms, 0);
        self.wanted = true;
        self.hold = None;
        for s in &mut self.seats {
            (s.person.ready, s.skipped) = (false, false);
        }
        true
    }
    fn join(&mut self, id: Uuid, person: Person) {
        // Опоздавший догоняет сам, остальные из-за него не останавливаются
        let skipped = self.wanted && !self.seats.is_empty();
        self.seats.push(Seat { id, person, skipped });
        self.empty_since = None;
    }
    fn leave(&mut self, id: Uuid, now: i64) {
        self.seats.retain(|s| s.id != id);
        if self.seats.is_empty() {
            self.hold = None;
            self.empty_since = Some(now);
        }
    }
    fn expired(&self, now: i64) -> bool {
        self.empty_since.is_some_and(|t| now - t >= EMPTY_MS)
    }

    fn view(&self) -> View {
        let mut people: Vec<Person> = Vec::new();
        for s in &self.seats {
            match people.iter_mut().find(|p| p.id == s.person.id) {
                Some(p) => p.ready &= s.person.ready,
                None => people.push(s.person.clone()),
            }
        }
        View {
            episode_id: self.episode_id,
            people,
            playing: self.playing(),
            sound: self.sound.clone(),
            rate: self.rate,
            rate_by: self.rate_by,
            position_ms: self.position_ms,
            at: self.at,
            hold: self.hold,
            closed: self.closed,
            checks: self.checks,
        }
    }
}

pub struct Room {
    pub id: Uuid,
    pub title_id: Uuid,
    pub host: (Uuid, String),
    /// Комнату открыл временный гость: настоящим людям сервера её не видно
    pub guest: bool,
    state: Mutex<State>,
    latest: watch::Sender<Arc<View>>,
    lines: Mutex<VecDeque<Line>>,
    said: broadcast::Sender<Said>,
}
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
impl Room {
    fn change<T>(&self, act: impl FnOnce(&mut State, i64) -> T) -> T {
        let mut s = lock(&self.state);
        let now = now_ms();
        s.rebase(now);
        let out = act(&mut s, now);
        s.settle(now);
        // Рассылка под тем же замком: порядок состояний у всех один
        self.latest.send_replace(Arc::new(s.view()));
        out
    }
    pub fn view(&self) -> Arc<View> {
        self.latest.borrow().clone()
    }
    pub fn watch(&self) -> watch::Receiver<Arc<View>> {
        self.latest.subscribe()
    }
    pub fn command(&self, seat: Uuid, command: Command) {
        self.change(|s, _| s.command(seat, command));
    }
    pub fn episode(&self, id: Uuid, duration_ms: i64) {
        if self.view().episode_id != Some(id) {
            self.change(|s, _| s.episode(id, duration_ms));
        }
    }
    pub fn sound(&self, sound: Sound) {
        self.change(|s, _| s.sound = Some(sound));
    }
    /// Всё сказанное до сих пор и то, что скажут дальше. Повторы на стыке различаются по id.
    pub fn listen(&self) -> (Vec<Line>, broadcast::Receiver<Said>) {
        let next = self.said.subscribe();
        (lock(&self.lines).iter().cloned().collect(), next)
    }
    pub fn write(&self, u: &User, text: &str) {
        // Перенос строки остаётся, пустота по краям и управляющие знаки — нет
        let text: String = text.trim().chars().filter(|c| *c == '\n' || !c.is_control()).take(MAX_TEXT).collect();
        if text.is_empty() {
            return;
        }
        let line = Line { id: Uuid::now_v7(), by: u.id, name: u.name.clone(), avatar_url: u.avatar_url.clone(), text, at: now_ms() };
        let mut lines = lock(&self.lines);
        if lines.len() == REMEMBER {
            lines.pop_front();
        }
        lines.push_back(line.clone());
        // Под тем же замком: порядок у всех один. Ошибка значит, что слушать некому
        let _ = self.said.send(Said::Line(line));
    }
    pub fn react(&self, by: Uuid, emoji: &str) {
        if let Some(known) = REACTIONS.iter().find(|r| **r == emoji) {
            let _ = self.said.send(Said::Reaction(by, known));
        }
    }
    pub fn throw(&self, u: &User, sticker: crate::routes::stickers::Sticker, at: Spot) {
        let Some(at) = at.tidy() else { return };
        let throw = Throw { id: Uuid::now_v7(), by: u.id, name: u.name.clone(), sticker, at };
        let _ = self.said.send(Said::Sticker(Arc::new(throw)));
    }
    /// Время ожидания вышло. Зовут все участники сразу, срабатывает первый.
    pub fn tick(&self) {
        if self.view().hold.is_some_and(|t| t <= now_ms()) {
            self.change(|_, _| {});
        }
    }
    pub fn close(&self) {
        self.change(|s, _| s.closed = true);
    }
    pub fn join(self: &Arc<Self>, u: &User) -> AppResult<Joined> {
        let id = Uuid::new_v4();
        let person = Person { id: u.id, name: u.name.clone(), avatar_url: u.avatar_url.clone(), ready: false };
        self.change(|s, now| {
            if s.closed || s.expired(now) {
                return Err(AppError::NotFound);
            }
            if s.seats.len() >= MAX_SEATS {
                return Err(bad("в комнате нет мест"));
            }
            s.join(id, person);
            Ok(())
        })?;
        Ok(Joined { room: self.clone(), id })
    }
}

/// Место в комнате: освобождается само, как бы ни закончилась связь.
pub struct Joined {
    pub room: Arc<Room>,
    pub id: Uuid,
}
impl Drop for Joined {
    fn drop(&mut self) {
        self.room.change(|s, now| s.leave(self.id, now));
    }
}

#[derive(Default)]
pub struct Rooms(Mutex<HashMap<Uuid, Arc<Room>>>);
impl Rooms {
    pub fn open(&self, host: &User, title_id: Uuid, episode_id: Option<Uuid>, duration_ms: i64, position_ms: i64) -> Arc<Room> {
        let now = now_ms();
        let state = State {
            episode_id,
            duration_ms,
            seats: vec![],
            wanted: false,
            hold: None,
            sound: None,
            rate: 1.0,
            rate_by: None,
            position_ms,
            at: now,
            empty_since: Some(now),
            closed: false,
            checks: 0,
        };
        let latest = watch::Sender::new(Arc::new(state.view()));
        let room = Arc::new(Room {
            id: Uuid::now_v7(),
            title_id,
            host: (host.id, host.name.clone()),
            guest: host.guest,
            state: Mutex::new(state),
            latest,
            lines: Mutex::default(),
            said: broadcast::Sender::new(64),
        });
        let mut all = lock(&self.0);
        // Прежние пустые комнаты того же человека никому не нужны
        all.retain(|_, r| {
            let keep = r.host.0 != host.id || !r.view().people.is_empty();
            if !keep {
                r.close();
            }
            keep
        });
        all.insert(room.id, room.clone());
        room
    }
    pub fn all(&self) -> Vec<Arc<Room>> {
        let now = now_ms();
        let mut all: Vec<_> = lock(&self.0).values().filter(|r| !lock(&r.state).expired(now)).cloned().collect();
        all.sort_by_key(|r| r.id);
        all
    }
    /// Кто сейчас смотрит этот тайтл вместе с человеком.
    pub fn beside(&self, user: Uuid, title: Uuid) -> Vec<Uuid> {
        let rooms: Vec<_> = lock(&self.0).values().filter(|r| r.title_id == title).cloned().collect();
        let mut near: Vec<Uuid> = rooms
            .iter()
            .map(|r| r.view())
            .filter(|v| v.people.iter().any(|p| p.id == user))
            .flat_map(|v| v.people.iter().map(|p| p.id).filter(|id| *id != user).collect::<Vec<_>>())
            .collect();
        near.sort_unstable();
        near.dedup();
        near
    }
    pub fn get(&self, id: Uuid) -> AppResult<Arc<Room>> {
        let room = lock(&self.0).get(&id).cloned().ok_or(AppError::NotFound)?;
        if lock(&room.state).expired(now_ms()) { Err(AppError::NotFound) } else { Ok(room) }
    }
    pub fn close(&self, id: Uuid) {
        let room = lock(&self.0).remove(&id);
        if let Some(r) = room {
            r.close();
        }
    }
    pub fn sweep(&self) {
        let now = now_ms();
        lock(&self.0).retain(|_, r| !lock(&r.state).expired(now));
    }
    /// Этих людей больше нет: их комнаты закрываются, а сказанное ими исчезает.
    pub fn forget(&self, people: &[Uuid]) {
        lock(&self.0).retain(|_, r| {
            let keep = !people.contains(&r.host.0);
            if !keep {
                r.close();
            }
            lock(&r.lines).retain(|l| !people.contains(&l.by));
            keep
        });
    }
    /// Права людей поменялись: каждый участник проверит себя заново.
    pub fn recheck(&self) {
        for r in self.all() {
            r.change(|s, _| s.checks += 1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: i64 = 3_600_000;

    struct Demo {
        s: State,
        seats: Vec<Uuid>,
    }
    impl Demo {
        /// Комната, где все готовы.
        fn new(people: u128) -> Self {
            let s = State {
                episode_id: None,
                duration_ms: HOUR,
                seats: vec![],
                wanted: false,
                hold: None,
                sound: None,
                rate: 1.0,
                rate_by: None,
                position_ms: 0,
                at: 0,
                empty_since: Some(0),
                closed: false,
                checks: 0,
            };
            let mut d = Self { s, seats: vec![] };
            for n in 0..people {
                d.join(n, 0);
                d.act(0, n as usize, Command::Ready(true));
            }
            d
        }
        fn change(&mut self, now: i64, act: impl FnOnce(&mut State)) {
            self.s.rebase(now);
            act(&mut self.s);
            self.s.settle(now);
        }
        fn join(&mut self, person: u128, now: i64) {
            let id = Uuid::new_v4();
            self.seats.push(id);
            self.change(now, |s| s.join(id, Person { id: Uuid::from_u128(person), name: String::new(), avatar_url: None, ready: false }));
        }
        fn act(&mut self, now: i64, seat: usize, c: Command) {
            let id = self.seats[seat];
            self.change(now, |s| s.command(id, c));
        }
        fn at(&mut self, now: i64) -> (bool, i64) {
            self.change(now, |_| {});
            (self.s.playing(), self.s.position_ms)
        }
    }

    #[test]
    fn everyone_waits_for_the_buffer() {
        let mut d = Demo::new(2);
        d.act(1000, 0, Command::Play(5000));
        assert_eq!(d.at(3000), (true, 7000));
        d.act(4000, 1, Command::Ready(false));
        assert_eq!(d.at(9000), (false, 8000), "ждём на месте");
        d.act(10_000, 1, Command::Ready(true));
        assert_eq!(d.at(11_000), (true, 9000), "продолжили оттуда же");
    }

    #[test]
    fn but_not_longer_than_fifteen_seconds() {
        let mut d = Demo::new(2);
        d.act(0, 0, Command::Play(0));
        d.act(1000, 1, Command::Ready(false));
        // Второй раз «не готов» срока не продлевает
        d.act(9000, 1, Command::Ready(false));
        assert!(!d.at(15_999).0);
        assert_eq!(d.at(16_000), (true, 1000));
        assert_eq!(d.at(17_000), (true, 2000));
        d.act(18_000, 0, Command::Ready(false));
        assert!(!d.at(18_000).0, "остальных ждём по-прежнему");
        d.act(19_000, 0, Command::Ready(true));
        assert!(d.at(19_000).0, "а отставшего — уже нет");
    }

    #[test]
    fn speed_is_shared_and_keeps_the_place() {
        let mut d = Demo::new(2);
        d.act(0, 0, Command::Play(0));
        d.act(10_000, 1, Command::Rate(1.5));
        assert_eq!(d.at(10_000), (true, 10_000), "смена скорости места не двигает");
        assert_eq!(d.at(14_000), (true, 16_000));
        d.act(14_000, 0, Command::Pause(16_000));
        assert_eq!(d.at(20_000), (false, 16_000), "на паузе стоим при любой скорости");
        d.act(20_000, 0, Command::Play(16_000));
        d.act(22_000, 0, Command::Rate(1.0));
        assert_eq!(d.at(24_000), (true, 21_000));
        d.act(24_000, 0, Command::Rate(90.0));
        d.act(24_000, 0, Command::Rate(f64::NAN));
        assert_eq!((d.s.rate, d.s.view().rate_by), (2.0, Some(Uuid::from_u128(0))));
        d.change(25_000, |s| assert!(s.episode(Uuid::from_u128(7), HOUR)));
        assert_eq!(d.s.rate, 2.0, "у следующей серии скорость та же");
    }

    #[test]
    fn pause_beats_waiting() {
        let mut d = Demo::new(2);
        d.act(0, 0, Command::Play(0));
        d.act(1000, 1, Command::Ready(false));
        d.act(2000, 0, Command::Pause(1000));
        d.act(3000, 1, Command::Ready(true));
        assert_eq!(d.at(60_000), (false, 1000));
    }

    #[test]
    fn latecomer_does_not_stop_the_film() {
        let mut d = Demo::new(1);
        d.act(0, 0, Command::Play(0));
        d.join(1, 5000);
        assert_eq!(d.at(6000), (true, 6000));
        d.act(6000, 1, Command::Ready(true));
        d.act(7000, 1, Command::Ready(false));
        assert!(!d.at(8000).0, "догнал — и его теперь ждут");
    }

    #[test]
    fn empty_room_waits_and_continues() {
        let mut d = Demo::new(1);
        d.act(0, 0, Command::Play(0));
        let gone = d.seats[0];
        d.change(10_000, |s| s.leave(gone, 10_000));
        assert_eq!(d.at(60_000), (false, 10_000), "без людей кино стоит");
        d.join(0, 60_000);
        d.act(61_000, 1, Command::Ready(true));
        assert_eq!(d.at(62_000), (true, 11_000));
        let gone = d.seats[1];
        d.change(70_000, |s| s.leave(gone, 70_000));
        assert!(!d.s.expired(70_000 + EMPTY_MS - 1) && d.s.expired(70_000 + EMPTY_MS));
    }

    #[test]
    fn next_episode_is_chosen_once() {
        let mut d = Demo::new(2);
        let next = Uuid::from_u128(7);
        d.act(0, 0, Command::Play(HOUR - 1000));
        assert_eq!(d.at(5000).1, HOUR, "дальше конца не идём");
        d.change(5000, |s| assert!(s.episode(next, HOUR)));
        for seat in [0, 1] {
            d.act(6000, seat, Command::Ready(true));
        }
        assert_eq!(d.at(8000), (true, 2000));
        d.change(8000, |s| assert!(!s.episode(next, HOUR), "второй нажал то же самое"));
        assert_eq!(d.at(8000), (true, 2000));
    }

    #[test]
    fn talking_too_fast_is_held_back() {
        let mut b = Breath::new(3, 1000);
        assert!((0..3).all(|t| b.take(t)));
        assert!(!b.take(999));
        assert!(b.take(1000), "первое уже забыто");
        assert!(!b.take(1000));
    }

    #[test]
    fn two_devices_are_one_person() {
        let mut d = Demo::new(1);
        d.join(0, 0);
        let v = d.s.view();
        assert_eq!((v.people.len(), v.people[0].ready), (1, false));
        d.act(0, 1, Command::Seek(-5));
        assert_eq!(d.at(0).1, 0);
    }
}
