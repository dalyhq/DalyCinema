//! Одинаковая работа, которую просят сразу несколько человек, делается один раз, а её итог недолго живёт в памяти.
//!
//! Свежий итог отдаётся сразу. Ошибка помнится меньше: сломанное не спрашивают на каждый чих. Устаревший — тоже сразу, а в фоне готовится новый. Работа, которой больше никто не ждёт,
//! прерывается — если её не попросили доделать.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};

use futures_util::future::BoxFuture;
use tokio::{sync::watch, task::AbortHandle};

pub type Outcome<T, E = String> = Result<Arc<T>, E>;

/// Чем кончается неудачная работа.
pub trait Mishap: Clone + Send + Sync + From<&'static str> + 'static {
    /// Дело не в самой работе, и помнить о такой неудаче незачем: следующий пробует сразу
    fn passing(&self) -> bool {
        false
    }
}
impl Mishap for String {}

pub struct Shared<T, E = String> {
    all: Mutex<HashMap<String, Entry<T, E>>>,
    fresh: Duration,
    stale: Duration,
    failed: Duration,
    limit: usize,
}
struct Entry<T, E> {
    failed: Option<(Instant, E)>,
    done: Option<(Instant, Arc<T>)>,
    run: Option<Run<T, E>>,
}
struct Run<T, E> {
    since: Instant,
    result: watch::Receiver<Option<Outcome<T, E>>>,
    /// Сделанное к этой минуте
    part: watch::Receiver<Option<Arc<T>>>,
    task: AbortHandle,
    waiting: usize,
    /// Доделать, даже если никто не ждёт: итог нужен следующему
    keep: bool,
}

/// Сюда работа кладёт то, что уже готово, не дожидаясь конца.
pub struct Parts<T>(watch::Sender<Option<Arc<T>>>);
impl<T> Parts<T> {
    /// Всё готовое целиком: прежнее новое заменяет.
    pub fn tell(&self, so_far: T) {
        self.0.send_replace(Some(Arc::new(so_far)));
    }
}

impl<T: Send + Sync + 'static, E: Mishap> Shared<T, E> {
    /// Итог свеж столько-то, а до `stale` ещё годится, чтобы показать сразу. `failed` — сколько помнится ошибка.
    pub fn new(fresh: Duration, stale: Duration, failed: Duration, limit: usize) -> Arc<Self> {
        Arc::new(Self { all: Mutex::default(), fresh, stale, failed, limit })
    }
    fn all(&self) -> MutexGuard<'_, HashMap<String, Entry<T, E>>> {
        self.all.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Есть ли что показать сразу.
    pub fn has(&self, key: &str) -> bool {
        self.all().get(key).and_then(|e| e.done.as_ref()).is_some_and(|(at, _)| at.elapsed() < self.stale)
    }

    /// Забывает ошибки: их причину, похоже, устранили.
    pub fn forgive(&self, prefix: &str) {
        self.all().iter_mut().filter(|(k, _)| k.starts_with(prefix)).for_each(|(_, e)| e.failed = None);
    }

    /// `work` начнётся, только если ответа нет и никто его уже не готовит.
    pub fn ask(self: &Arc<Self>, key: String, work: impl FnOnce() -> BoxFuture<'static, Result<T, E>>) -> Ticket<T, E> {
        self.ask_for(key, false, |_| work())
    }
    /// То же для работы, которая показывает сделанное по ходу. `now` — запомненное не годится: нужен ответ, полученный сейчас.
    pub fn ask_for(
        self: &Arc<Self>,
        key: String,
        now: bool,
        work: impl FnOnce(Parts<T>) -> BoxFuture<'static, Result<T, E>>,
    ) -> Ticket<T, E> {
        let mut all = self.all();
        self.tidy(&mut all, &key);
        let entry = all.entry(key.clone()).or_insert(Entry { failed: None, done: None, run: None });
        let ready = entry.done.as_ref().filter(|(at, _)| !now && at.elapsed() < self.stale);
        let fresh = ready.is_some_and(|(at, _)| at.elapsed() < self.fresh);
        let failed = entry.failed.as_ref().filter(|(at, _)| !now && at.elapsed() < self.failed);
        let ready = ready.map(|(_, v)| Ok(v.clone())).or_else(|| failed.map(|(_, e)| Err(e.clone())));
        if entry.run.is_none() && !fresh && failed.is_none() {
            let (parts, part) = watch::channel(None);
            entry.run = Some(self.start(key.clone(), work(Parts(parts)), part));
        }
        if let (Some(run), Some(_)) = (&mut entry.run, &ready) {
            run.keep = true;
        }
        let wait = entry.run.as_mut().filter(|_| ready.is_none()).map(|run| {
            run.waiting += 1;
            (run.result.clone(), run.part.clone())
        });
        let (wait, part) = wait.unzip();
        let since = entry.run.as_ref().map_or_else(Instant::now, |run| run.since);
        Ticket { shared: self.clone(), key, ready, wait, part, since }
    }

    fn start(self: &Arc<Self>, key: String, work: BoxFuture<'static, Result<T, E>>, part: watch::Receiver<Option<Arc<T>>>) -> Run<T, E> {
        let (tell, result) = watch::channel(None);
        let shared = self.clone();
        let task = tokio::spawn(async move {
            let done = work.await.map(Arc::new);
            if let Some(entry) = shared.all().get_mut(&key) {
                entry.run = None;
                match &done {
                    Ok(v) => (entry.done, entry.failed) = (Some((Instant::now(), v.clone())), None),
                    Err(e) if e.passing() => {}
                    Err(e) => entry.failed = Some((Instant::now(), e.clone())),
                }
            }
            let _ = tell.send(Some(done));
        });
        Run { since: Instant::now(), result, part, task: task.abort_handle(), waiting: 0, keep: false }
    }

    /// Просроченное уходит, а если места всё равно нет — самое старое.
    fn tidy(&self, all: &mut HashMap<String, Entry<T, E>>, key: &str) {
        all.retain(|_, e| {
            let failed = e.failed.as_ref().is_some_and(|(at, _)| at.elapsed() < self.failed);
            e.run.is_some() || failed || e.done.as_ref().is_some_and(|(at, _)| at.elapsed() < self.stale)
        });
        while all.len() >= self.limit && !all.contains_key(key) {
            let idle = all.iter().filter(|(_, e)| e.run.is_none());
            let Some(oldest) = idle.min_by_key(|(_, e)| e.done.as_ref().map(|d| d.0)).map(|(k, _)| k.clone()) else { return };
            all.remove(&oldest);
        }
    }
}

/// Место в очереди за ответом. Бросили — и если ждать больше некому, работа прерывается.
pub struct Ticket<T: Send + Sync + 'static, E: Mishap = String> {
    shared: Arc<Shared<T, E>>,
    key: String,
    ready: Option<Outcome<T, E>>,
    wait: Option<watch::Receiver<Option<Outcome<T, E>>>>,
    part: Option<watch::Receiver<Option<Arc<T>>>>,
    /// Когда началась работа: второму ждать меньше, чем первому
    pub since: Instant,
}
impl<T: Send + Sync + 'static, E: Mishap> Ticket<T, E> {
    pub async fn get(&mut self) -> Outcome<T, E> {
        if let Some(v) = &self.ready {
            return v.clone();
        }
        let lost = || Err(E::from("внутренняя ошибка сервера"));
        let Some(wait) = &mut self.wait else { return lost() };
        match wait.wait_for(Option::is_some).await {
            Ok(done) => done.clone().unwrap_or_else(lost),
            Err(_) => lost(),
        }
    }
    /// То же, но по дороге показывает сделанное.
    pub async fn get_with(&mut self, mut tell: impl FnMut(Arc<T>)) -> Outcome<T, E> {
        let mut part = self.part.take();
        let watching = async {
            while let Some(p) = &mut part {
                let now = p.borrow_and_update().clone();
                now.into_iter().for_each(&mut tell);
                if p.changed().await.is_err() {
                    break;
                }
            }
            std::future::pending::<std::convert::Infallible>().await
        };
        tokio::select! {
            done = self.get() => done,
            never = watching => match never {},
        }
    }
    /// Ждать больше не будем, но пусть доделает: пригодится следующему.
    pub fn leave(self) {
        if let Some(run) = self.shared.all().get_mut(&self.key).and_then(|e| e.run.as_mut()) {
            run.keep = true;
        }
    }
}
impl<T: Send + Sync + 'static, E: Mishap> Drop for Ticket<T, E> {
    fn drop(&mut self) {
        let Some(mine) = self.wait.take() else { return };
        let mut all = self.shared.all();
        let Some(entry) = all.get_mut(&self.key) else { return };
        let Some(run) = entry.run.as_mut().filter(|r| r.result.same_channel(&mine)) else { return };
        run.waiting -= 1;
        if run.waiting == 0 && !run.keep {
            run.task.abort();
            entry.run = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use futures_util::FutureExt;

    use super::*;

    const MS: fn(u64) -> Duration = Duration::from_millis;

    struct Bell(Arc<AtomicUsize>);
    impl Drop for Bell {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }
    fn slow(started: &Arc<AtomicUsize>, ended: &Arc<AtomicUsize>, wait: u64) -> BoxFuture<'static, Result<usize, String>> {
        let (n, bell) = (started.fetch_add(1, Ordering::SeqCst) + 1, Bell(ended.clone()));
        async move {
            let _bell = bell;
            tokio::time::sleep(MS(wait)).await;
            Ok(n)
        }
        .boxed()
    }

    #[tokio::test]
    async fn one_work_for_all() {
        let shared: Arc<Shared<_>> = Shared::new(MS(100), MS(10_000), MS(40), 10);
        let (started, ended) = (Arc::default(), Arc::default());
        let ask = || shared.ask("a".into(), || slow(&started, &ended, 30));
        let (mut a, mut b) = (ask(), ask());
        let (x, y) = tokio::join!(a.get(), b.get());
        assert_eq!((*x.unwrap(), *y.unwrap(), started.load(Ordering::SeqCst)), (1, 1, 1));
        assert!(ask().ready.is_some() && started.load(Ordering::SeqCst) == 1);
        // Устаревший отдаётся сразу, а новый готовится без того, кто спросил
        tokio::time::sleep(MS(120)).await;
        assert_eq!(*ask().get().await.unwrap(), 1);
        tokio::time::sleep(MS(60)).await;
        assert_eq!((*ask().get().await.unwrap(), started.load(Ordering::SeqCst)), (2, 2));
        let failed = shared.ask("b".into(), || async { Err("нет".to_string()) }.boxed()).get().await;
        assert_eq!(failed.unwrap_err(), "нет");
        let again = || shared.ask("b".into(), || async { Ok(7) }.boxed());
        assert_eq!(again().get().await.unwrap_err(), "нет");
        shared.forgive("b");
        assert_eq!(*again().get().await.unwrap(), 7);
    }

    #[tokio::test]
    async fn parts_are_seen_on_the_way() {
        let shared: Arc<Shared<Vec<u8>>> = Shared::new(MS(1000), MS(1000), MS(0), 10);
        let ask = || {
            shared.ask_for("a".into(), false, |parts| {
                async move {
                    for n in 1..=3 {
                        tokio::time::sleep(MS(20)).await;
                        parts.tell((1..=n).collect());
                    }
                    tokio::time::sleep(MS(20)).await;
                    Ok(vec![1, 2, 3, 4])
                }
                .boxed()
            })
        };
        let mut seen = vec![];
        let mut first = ask();
        assert_eq!(*first.get_with(|p| seen.push(p.len())).await.unwrap(), [1, 2, 3, 4]);
        assert_eq!(seen, [1, 2, 3]);
        // Готовое по частям не приходит
        assert_eq!(ask().get_with(|_| panic!()).await.unwrap().len(), 4);
    }

    #[derive(Clone, Debug)]
    struct Away;
    impl From<&str> for Away {
        fn from(_: &str) -> Self {
            Self
        }
    }
    impl Mishap for Away {
        fn passing(&self) -> bool {
            true
        }
    }
    #[tokio::test]
    async fn passing_troubles_are_not_remembered() {
        let shared: Arc<Shared<u8, Away>> = Shared::new(MS(0), MS(10_000), MS(10_000), 10);
        let ask = |done: Result<u8, Away>| shared.ask("a".into(), move || async move { done }.boxed());
        assert!(ask(Err(Away)).get().await.is_err());
        assert_eq!(*ask(Ok(1)).get().await.unwrap(), 1);
        // Прежнее остаётся, даже если обновить его не вышло
        for _ in 0..2 {
            assert_eq!(*ask(Err(Away)).get().await.unwrap(), 1);
            tokio::time::sleep(MS(5)).await;
        }
    }

    #[tokio::test]
    async fn abandoned_work_stops() {
        let shared: Arc<Shared<_>> = Shared::new(MS(1000), MS(1000), MS(0), 10);
        let (started, ended) = (Arc::default(), Arc::<AtomicUsize>::default());
        let ask = |key: &str| shared.ask(key.into(), || slow(&started, &ended, 50));
        let (a, b) = (ask("a"), ask("a"));
        drop(a);
        tokio::time::sleep(MS(5)).await;
        assert_eq!(ended.load(Ordering::SeqCst), 0, "второй ещё ждёт");
        drop(b);
        tokio::time::sleep(MS(10)).await;
        assert_eq!(ended.load(Ordering::SeqCst), 1);
        assert!(shared.all().get("a").is_some_and(|e| e.run.is_none() && e.done.is_none()));
        // Терпение кончилось, но ответ всё равно запомнится
        ask("b").leave();
        tokio::time::sleep(MS(80)).await;
        assert!(ask("b").ready.is_some());
    }

    #[tokio::test]
    async fn memory_is_bounded() {
        let shared: Arc<Shared<_>> = Shared::new(MS(1000), MS(1000), MS(0), 3);
        for n in 0..9 {
            shared.ask(n.to_string(), || async move { Ok(n) }.boxed()).get().await.unwrap();
        }
        assert_eq!(shared.all().len(), 3);
        assert!(shared.ask("8".into(), || async { Ok(0) }.boxed()).ready.is_some());
    }
}
