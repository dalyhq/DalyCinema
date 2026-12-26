//! Файлы раздачи на диске.
//!
//! Отличие от хранилища librqbit: файл появляется, только когда в него пришёл первый кусок, и любой файл
//! можно убрать, не останавливая раздачу. Дыры места не занимают.

use std::{
    any::TypeId,
    fs::{File, OpenOptions},
    os::unix::fs::{FileExt, MetadataExt},
    path::{Path, PathBuf},
    sync::{
        Arc, RwLock,
        atomic::{AtomicBool, Ordering},
    },
};

use anyhow::{Context, bail};
use librqbit::{
    ManagedTorrentShared, TorrentMetadata,
    storage::{BoxStorageFactory, StorageFactory, StorageFactoryExt, TorrentStorage, filesystem::FilesystemStorageFactory},
};

/// Файл в раздаче. Крайние куски бывают общими с соседними файлами, поэтому их границы нужны отдельно.
#[derive(Clone, Debug)]
pub struct Place {
    pub path: PathBuf,
    /// Где файл начинается в раздаче
    pub from: u64,
    pub len: u64,
    /// Конец первого куска внутри файла
    pub head: u64,
    /// Начало последнего куска внутри файла
    pub tail: u64,
}

struct Slot {
    place: Place,
    file: RwLock<Option<File>>,
    /// Середины для librqbit нет: файл убран с диска или скачан раньше и читается мимо него
    hidden: AtomicBool,
}

#[derive(Clone)]
pub struct Cache {
    slots: Arc<Vec<Slot>>,
}

impl Cache {
    pub fn new(places: Vec<Place>, hidden: impl Fn(usize) -> bool) -> Self {
        let slots = places.into_iter().enumerate().map(|(i, place)| Slot { place, file: RwLock::new(None), hidden: hidden(i).into() });
        Self { slots: Arc::new(slots.collect()) }
    }

    fn slot(&self, i: usize) -> anyhow::Result<&Slot> {
        self.slots.get(i).context("no such file")
    }

    fn with<T>(&self, s: &Slot, write: bool, act: impl FnOnce(&File) -> std::io::Result<T>) -> anyhow::Result<T> {
        if let Some(f) = &*s.file.read().unwrap_or_else(|e| e.into_inner()) {
            return Ok(act(f)?);
        }
        let mut slot = s.file.write().unwrap_or_else(|e| e.into_inner());
        if slot.is_none() {
            if write {
                std::fs::create_dir_all(s.place.path.parent().context("no parent")?)?;
            }
            *slot = Some(OpenOptions::new().read(true).write(true).create(write).truncate(false).open(&s.place.path)?);
        }
        Ok(act(slot.as_ref().context("no file")?)?)
    }

    pub fn is_hidden(&self, i: usize) -> bool {
        self.slot(i).is_ok_and(|s| s.hidden.load(Ordering::Acquire))
    }

    /// Освобождает место. Понадобится снова — раздачу придётся открыть заново.
    pub fn evict(&self, i: usize) -> anyhow::Result<()> {
        let s = self.slot(i)?;
        let mut f = s.file.write().unwrap_or_else(|e| e.into_inner());
        s.hidden.store(true, Ordering::Release);
        *f = None;
        shrink(&s.place)
    }
}

/// Оставляет от файла крайние куски: по ним проверяются соседние файлы, а начало и конец пригодятся при новом просмотре.
pub fn shrink(p: &Place) -> anyhow::Result<()> {
    let old = File::open(&p.path)?;
    let len = old.metadata()?.len();
    let part = p.path.with_extension("shrink");
    let new = File::create(&part)?;
    for (from, to) in [(0, p.head.min(len)), (p.tail.max(p.head).min(len), len)] {
        let mut at = from;
        let mut buf = vec![0; 1 << 20];
        while at < to {
            let n = buf.len().min((to - at) as usize);
            old.read_exact_at(&mut buf[..n], at)?;
            new.write_all_at(&buf[..n], at)?;
            at += n as u64;
        }
    }
    std::fs::rename(&part, &p.path)?;
    Ok(())
}

/// Сколько файл занимает на диске на самом деле.
pub fn disk_size(path: &Path) -> u64 {
    std::fs::metadata(path).map_or(0, |m| m.blocks() * 512)
}

pub struct Factory(pub Cache);

impl StorageFactory for Factory {
    type Storage = Cache;

    fn create(&self, _: &ManagedTorrentShared, _: &TorrentMetadata) -> anyhow::Result<Cache> {
        Ok(self.0.clone())
    }
    /// librqbit помнит проверенные куски только у своего хранилища. Файлы лежат так же, как у него, поэтому назваться им можно.
    fn is_type_id(&self, t: TypeId) -> bool {
        t == TypeId::of::<FilesystemStorageFactory>()
    }
    fn clone_box(&self) -> BoxStorageFactory {
        Factory(self.0.clone()).boxed()
    }
}

impl TorrentStorage for Cache {
    fn init(&mut self, _: &ManagedTorrentShared, _: &TorrentMetadata) -> anyhow::Result<()> {
        Ok(())
    }
    fn pread_exact(&self, i: usize, offset: u64, buf: &mut [u8]) -> anyhow::Result<()> {
        let s = self.slot(i)?;
        // Дыру нельзя выдать за содержимое: другой участник получил бы нули
        if s.hidden.load(Ordering::Acquire) && offset + buf.len() as u64 > s.place.head && offset < s.place.tail {
            bail!("file is evicted");
        }
        self.with(s, false, |f| f.read_exact_at(buf, offset))
    }
    fn pwrite_all(&self, i: usize, offset: u64, buf: &[u8]) -> anyhow::Result<()> {
        self.with(self.slot(i)?, true, |f| f.write_all_at(buf, offset))
    }
    /// Файлы убирает только кэш: librqbit про место не знает.
    fn remove_file(&self, _: usize, _: &Path) -> anyhow::Result<()> {
        Ok(())
    }
    fn remove_directory_if_empty(&self, _: &Path) -> anyhow::Result<()> {
        Ok(())
    }
    /// Пустых файлов заранее не заводим, а длину дадут сами записи.
    fn ensure_file_length(&self, _: usize, _: u64) -> anyhow::Result<()> {
        Ok(())
    }
    fn take(&self) -> anyhow::Result<Box<dyn TorrentStorage>> {
        Ok(Box::new(self.clone()))
    }
}
