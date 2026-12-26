//! Живая связь с открытыми клиентами: какие устройства сейчас на связи и как им что-то сказать.
//! Память сервера: после перезапуска клиенты подключаются сами.

use std::sync::{
    Arc, Mutex, MutexGuard,
    atomic::{AtomicU64, Ordering},
};

use serde_json::Value;
use tokio::sync::{mpsc, watch};
use uuid::Uuid;

/// Вкладок одного браузера; лишняя вытесняет самую давнюю
const TABS: usize = 12;
/// Непрочитанных сообщений: больше — клиент завис
const WAITING: usize = 32;

struct Link {
    id: u64,
    login: Uuid,
    user: Uuid,
    /// Чем больше, тем позже этим окном пользовались
    used: u64,
    /// Только слушает перемены в аккаунте: пультом им не управлять
    quiet: bool,
    tx: mpsc::Sender<String>,
}

#[derive(Default)]
pub struct Live {
    links: Mutex<Vec<Link>>,
    count: AtomicU64,
    pulse: watch::Sender<u64>,
}

/// Место одного подключения; освобождается само.
pub struct Seat {
    live: Arc<Live>,
    id: u64,
    pub inbox: mpsc::Receiver<String>,
    /// Появились уведомления или поменялись права
    pub pulse: watch::Receiver<u64>,
}
impl Drop for Seat {
    fn drop(&mut self) {
        self.live.links().retain(|l| l.id != self.id);
    }
}
impl Seat {
    /// Этим окном пользуются сейчас.
    pub fn touch(&self) {
        let used = self.live.count.fetch_add(1, Ordering::Relaxed);
        if let Some(l) = self.live.links().iter_mut().find(|l| l.id == self.id) {
            l.used = used;
        }
    }
}

impl Live {
    fn links(&self) -> MutexGuard<'_, Vec<Link>> {
        self.links.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn join(self: &Arc<Self>, user: Uuid, login: Uuid) -> Seat {
        self.sit(user, login, false)
    }
    /// Приложение открыто, но команд с пульта не понимает.
    pub fn listen(self: &Arc<Self>, user: Uuid, login: Uuid) -> Seat {
        self.sit(user, login, true)
    }
    fn sit(self: &Arc<Self>, user: Uuid, login: Uuid, quiet: bool) -> Seat {
        let id = self.count.fetch_add(1, Ordering::Relaxed);
        let (tx, inbox) = mpsc::channel(WAITING);
        let mut links = self.links();
        if links.iter().filter(|l| l.login == login).count() >= TABS
            && let Some(oldest) = links.iter().filter(|l| l.login == login).min_by_key(|l| l.used).map(|l| l.id)
        {
            links.retain(|l| l.id != oldest);
        }
        links.push(Link { id, login, user, used: id, quiet, tx });
        Seat { live: self.clone(), id, inbox, pulse: self.pulse.subscribe() }
    }
    /// Люди, которые сейчас на связи.
    pub fn people(&self) -> Vec<Uuid> {
        let mut ids: Vec<Uuid> = self.links().iter().map(|l| l.user).collect();
        ids.sort_unstable();
        ids.dedup();
        ids
    }
    pub fn here(&self, user: Uuid) -> bool {
        self.links().iter().any(|l| l.user == user)
    }
    /// Входы человека, которыми можно управлять с пульта.
    pub fn devices(&self, user: Uuid) -> Vec<Uuid> {
        let mut ids: Vec<Uuid> = self.links().iter().filter(|l| l.user == user && !l.quiet).map(|l| l.login).collect();
        ids.sort_unstable();
        ids.dedup();
        ids
    }
    /// Всем окнам устройства. `false` — устройство не на связи.
    pub fn send(&self, login: Uuid, m: &Value) -> bool {
        self.deliver(|l| l.login == login && !l.quiet, m)
    }
    /// Только тому окну, которым пользовались последним: фильм не должен открыться сразу в трёх вкладках.
    pub fn send_one(&self, login: Uuid, m: &Value) -> bool {
        let last = self.links().iter().filter(|l| l.login == login && !l.quiet).max_by_key(|l| l.used).map(|l| l.id);
        last.is_some_and(|id| self.deliver(|l| l.id == id, m))
    }
    /// Всем открытым устройствам человека: у него что-то поменялось.
    pub fn tell(&self, user: Uuid, m: &Value) {
        self.deliver(|l| l.user == user, m);
    }
    fn deliver(&self, to: impl Fn(&Link) -> bool, m: &Value) -> bool {
        let text = m.to_string();
        let mut any = false;
        // Кто не читает, тот отключён: его клиент подключится заново
        self.links().retain(|l| {
            if !to(l) {
                return true;
            }
            let ok = l.tx.try_send(text.clone()).is_ok();
            any |= ok;
            ok
        });
        any
    }
    /// Дрогнет, когда появятся уведомления.
    pub fn pulse(&self) -> watch::Receiver<u64> {
        self.pulse.subscribe()
    }
    /// Каждое подключение проверит себя и свои уведомления.
    pub fn poke(&self) {
        self.pulse.send_modify(|n| *n += 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_find_their_window() {
        let live = Arc::new(Live::default());
        let (user, login) = (Uuid::new_v4(), Uuid::new_v4());
        let (mut a, mut b) = (live.join(user, login), live.join(user, login));
        let mut other = live.join(Uuid::new_v4(), Uuid::new_v4());
        assert_eq!(live.devices(user), [login]);
        assert!(live.send_one(login, &Value::from(1)));
        assert!(a.inbox.try_recv().is_err() && b.inbox.try_recv().is_ok(), "последнее открытое");
        a.touch();
        assert!(live.send_one(login, &Value::from(2)));
        assert!(a.inbox.try_recv().is_ok() && b.inbox.try_recv().is_err(), "последнее, которым пользовались");
        assert!(live.send(login, &Value::from(3)));
        assert!(a.inbox.try_recv().is_ok() && b.inbox.try_recv().is_ok() && other.inbox.try_recv().is_err());
        drop((a, b));
        assert!(live.devices(user).is_empty() && !live.send(login, &Value::from(4)));
    }

    #[test]
    fn quiet_ones_hear_only_their_own_news() {
        let live = Arc::new(Live::default());
        let (user, tv, site) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let (mut a, mut b, mut other) = (live.listen(user, tv), live.join(user, site), live.listen(Uuid::new_v4(), Uuid::new_v4()));
        assert_eq!(live.devices(user), [site], "телевизора в списке пульта нет");
        assert!(!live.send(tv, &Value::from(1)) && !live.send_one(tv, &Value::from(1)));
        live.tell(user, &Value::from(2));
        assert!(a.inbox.try_recv().is_ok() && b.inbox.try_recv().is_ok() && other.inbox.try_recv().is_err());
        drop(b);
        assert!(live.here(user), "приложение открыто — человек в сети");
    }

    #[test]
    fn windows_are_limited_and_stuck_ones_leave() {
        let live = Arc::new(Live::default());
        let (user, login) = (Uuid::new_v4(), Uuid::new_v4());
        let mut seats: Vec<Seat> = (0..=TABS).map(|_| live.join(user, login)).collect();
        assert_eq!(live.links().len(), TABS);
        assert!(matches!(seats[0].inbox.try_recv(), Err(mpsc::error::TryRecvError::Disconnected)));
        for _ in 0..WAITING {
            live.send(login, &Value::Null);
        }
        assert!(!live.send(login, &Value::Null) && live.devices(user).is_empty());
    }
}
