//! Слежение за папками: новый файл попадает в каталог сам. Сетевые диски о переменах не сообщают — их папки
//! перечитываются. Полный обход — в [`crate::schedule`].

use std::{
    collections::HashMap,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    time::Duration,
};

use notify::{Config, PollWatcher, RecommendedWatcher, RecursiveMode, Watcher};
use sqlx::types::Json;
use tokio::{sync::mpsc, task::JoinHandle, time::Instant};
use uuid::Uuid;

use super::options::Options;
use crate::AppState;

/// Копирование фильма идёт минуты: обход начинается, когда папка затихла
pub const QUIET: Duration = Duration::from_secs(15);
/// Как часто перечитываются сетевые папки
const POLL: Duration = Duration::from_secs(5 * 60);

type Events = mpsc::UnboundedSender<Vec<PathBuf>>;
struct Root {
    library: Uuid,
    /// Номер папки на диске: подключили другой диск — путь тот же, а папка другая
    inode: (u64, u64),
    polled: bool,
}
struct Eyes {
    tx: Events,
    native: Option<RecommendedWatcher>,
    poll: Option<PollWatcher>,
    every: Duration,
    roots: HashMap<PathBuf, Root>,
}

fn report(tx: Events) -> impl Fn(notify::Result<notify::Event>) + Send + 'static {
    move |e| {
        if let Ok(e) = e
            && !e.kind.is_access()
        {
            let _ = tx.send(e.paths);
        }
    }
}

impl Eyes {
    fn new(tx: Events, every: Duration) -> Self {
        let native = notify::recommended_watcher(report(tx.clone()))
            .inspect_err(|e| tracing::warn!(error = %e, "folder watching is unavailable, folders will be polled"))
            .ok();
        Self { tx, native, poll: None, every, roots: HashMap::new() }
    }

    fn drop_root(&mut self, p: &Path) {
        match self.roots.remove(p) {
            Some(Root { polled: true, .. }) => drop(self.poll.as_mut().map(|w| w.unwatch(p))),
            Some(_) => drop(self.native.as_mut().map(|w| w.unwatch(p))),
            None => {}
        }
    }
    /// Приводит слежение к списку: путь, его медиатека и сетевой ли он. Возвращает медиатеки, у которых появилась папка.
    fn sync(&mut self, now: Vec<(PathBuf, Uuid, (u64, u64), bool)>) -> Vec<Uuid> {
        let gone: Vec<PathBuf> = self
            .roots
            .iter()
            .filter(|(p, r)| !now.iter().any(|n| (&n.0, n.1, n.2) == (*p, r.library, r.inode)))
            .map(|r| r.0.clone())
            .collect();
        for p in gone {
            self.drop_root(&p);
        }
        let mut new = Vec::new();
        for (p, library, inode, network) in now {
            if self.roots.contains_key(&p) {
                continue;
            }
            // Может не хватить и самих наблюдателей: у Linux на них предел
            let native = !network
                && self.native.as_mut().is_some_and(|w| {
                    w.watch(&p, RecursiveMode::Recursive)
                        .inspect_err(|e| tracing::warn!(path = %p.display(), error = %e, "cannot watch folder, polling"))
                        .is_ok()
                });
            if !native {
                if self.poll.is_none() {
                    self.poll = PollWatcher::new(report(self.tx.clone()), Config::default().with_poll_interval(self.every)).ok();
                }
                if !self.poll.as_mut().is_some_and(|w| w.watch(&p, RecursiveMode::Recursive).is_ok()) {
                    continue;
                }
            }
            new.push(library);
            self.roots.insert(p, Root { library, inode, polled: !native });
        }
        new
    }
    fn owner(&self, p: &Path) -> Option<Uuid> {
        self.roots.iter().find(|(root, _)| p.starts_with(root)).map(|(_, r)| r.library)
    }
}

/// Файловая система, которая живёт на другой машине.
fn is_network(fs: &str) -> bool {
    let fs = fs.to_lowercase();
    ["nfs", "cifs", "smb", "afp", "webdav", "sshfs", "fuse.", "9p", "ceph", "gluster", "virtiofs", "fakeowner", "grpcfuse"]
        .iter()
        .any(|n| fs.starts_with(n))
}

pub fn spawn(st: AppState) -> JoinHandle<()> {
    tokio::spawn(async move {
        let (tx, mut rx) = mpsc::unbounded_channel::<Vec<PathBuf>>();
        let mut eyes = Eyes::new(tx, POLL);
        let mut dirty: HashMap<Uuid, Instant> = HashMap::new();
        let mut tick = tokio::time::interval(Duration::from_secs(5));
        loop {
            tokio::select! {
                Some(paths) = rx.recv() => {
                    for id in paths.iter().filter_map(|p| eyes.owner(p)) { dirty.insert(id, Instant::now()); }
                }
                _ = tick.tick() => {
                    // Перечитывание большой сетевой папки небыстрое, поэтому не в общем потоке
                    let now = roots(&st).await;
                    match tokio::task::spawn_blocking(move || { let new = now.map(|n| eyes.sync(n)); (eyes, new) }).await {
                        Ok((back, new)) => {
                            eyes = back;
                            for id in new.into_iter().flatten() { dirty.insert(id, Instant::now()); }
                        }
                        Err(e) => { tracing::error!(error = %e, "folder watching stopped"); return; }
                    }
                    let ready: Vec<Uuid> = dirty.iter().filter(|(_, t)| t.elapsed() > QUIET).map(|(id, _)| *id).collect();
                    for id in ready {
                        dirty.remove(&id);
                        if let Err(e) = super::queue_scan(&st.db, id).await { tracing::warn!(error = %e, "cannot queue scan"); }
                    }
                }
            }
        }
    })
}

/// За чем следить сейчас. None — база не ответила: всё остаётся как было.
async fn roots(st: &AppState) -> Option<Vec<(PathBuf, Uuid, (u64, u64), bool)>> {
    let rows: Vec<(Uuid, Vec<String>, Json<Options>)> =
        sqlx::query_as("SELECT id, ARRAY[path] || extra_paths, options FROM libraries WHERE enabled").fetch_all(&st.db).await.ok()?;
    tokio::task::spawn_blocking(move || {
        let disks = sysinfo::Disks::new_with_refreshed_list().ok();
        let network = |p: &Path| {
            let own = disks
                .iter()
                .flat_map(|d| d.iter())
                .filter(|d| p.starts_with(d.mount_point()))
                .max_by_key(|d| d.mount_point().as_os_str().len());
            own.is_some_and(|d| is_network(&d.file_system().to_string_lossy()))
        };
        let watched = rows.into_iter().filter(|r| r.2.watch).flat_map(|(id, paths, _)| paths.into_iter().map(move |p| (id, p)));
        // macOS сообщает настоящие пути (/private/tmp), поэтому и следим за ними
        let real = |(id, p): (Uuid, String)| {
            let p = std::fs::canonicalize(p).ok()?;
            let m = std::fs::metadata(&p).ok()?;
            let network = network(&p);
            Some((p, id, (m.dev(), m.ino()), network))
        };
        watched.filter_map(real).collect()
    })
    .await
    .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn network_disks_are_known() {
        assert!(["nfs4", "cifs", "smbfs", "fuse.sshfs", "9p"].iter().all(|f| is_network(f)));
        assert!(["ext4", "apfs", "btrfs", "xfs", "zfs", "overlay", "exfat"].iter().all(|f| !is_network(f)));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn polled_folder_reports_new_files() {
        let d = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(d.path()).unwrap();
        let (tx, mut rx) = mpsc::unbounded_channel();
        let mut eyes = Eyes::new(tx, Duration::from_millis(200));
        let id = Uuid::new_v4();
        let here = |inode| vec![(root.clone(), id, inode, true)];
        assert_eq!(eyes.sync(here((1, 1))), [id]);
        assert!(eyes.sync(here((1, 1))).is_empty());
        std::fs::write(root.join("a.mkv"), b"x").unwrap();
        let paths = tokio::time::timeout(Duration::from_secs(10), rx.recv()).await.unwrap().unwrap();
        assert_eq!(eyes.owner(&paths[0]), Some(id));
        assert_eq!(eyes.sync(here((2, 1))), [id], "диск подключили заново");
        assert!(eyes.sync(vec![]).is_empty() && eyes.roots.is_empty());
    }
}
