//! Списки провайдеров в памяти: устаревший отдаётся сразу и обновляется в фоне, одинаковые запросы не повторяются.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use super::{Hit, anilist, in_tmdb, tmdb};
use crate::{AppState, state::ServerSettings};

const HOUR: Duration = Duration::from_secs(3600);
/// Провайдер не ответил: столько не спрашиваем снова
const RETRY: Duration = Duration::from_secs(60);
/// Столько ждём того, чего в памяти ещё нет
const WAIT: Duration = Duration::from_secs(8);
const LIMIT: usize = 600;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum List {
    /// `kind` пуст — в ответе и фильмы, и сериалы
    Tmdb {
        path: String,
        kind: &'static str,
        query: Vec<(&'static str, String)>,
    },
    Anime(anilist::Choice),
    /// Один тайтл по номеру: их называют плагины
    Title {
        anime: bool,
        kind: String,
        id: i64,
    },
    /// Логотип студии или телесети
    Logo {
        path: String,
    },
    /// Название тайтла картинкой
    TitleLogo {
        kind: String,
        id: i64,
    },
}
impl List {
    fn ttl(&self) -> Duration {
        match self {
            Self::Logo { .. } | Self::TitleLogo { .. } => HOUR * 24 * 7,
            Self::Tmdb { path, .. } if path.ends_with("/recommendations") => HOUR * 24,
            Self::Title { .. } => HOUR * 24,
            Self::Tmdb { path, .. } if path.starts_with("/trending") => HOUR,
            Self::Tmdb { path, .. } if path.starts_with("/collection") => HOUR * 24 * 7,
            _ => HOUR * 3,
        }
    }

    async fn load(&self, st: &AppState, s: &ServerSettings) -> anyhow::Result<Page> {
        let tmdb = s.tmdb();
        let key = || tmdb.ok_or_else(|| anyhow::anyhow!("no TMDB key"));
        Ok(match self {
            Self::Tmdb { path, kind, query } => {
                let (mut hits, pages, total) = tmdb::Tmdb::new(st, key()?, &s.metadata_lang).list(path, kind, query).await?;
                let certified = query.iter().any(|q| q.0 == "certification.lte");
                hits.iter_mut().for_each(|h| h.certified = certified);
                Page { hits, pages, total, logo: None }
            }
            Self::Anime(choice) => {
                let (hits, pages) = anilist::list(st, choice).await?;
                let hits = match tmdb {
                    Some(key) => in_tmdb(&tmdb::Tmdb::new(st, key, &s.metadata_lang), hits).await,
                    None => hits,
                };
                Page { hits, pages, ..Page::default() }
            }
            Self::Title { anime: true, id, .. } => Page { hits: anilist::one(st, *id).await?, pages: 1, ..Page::default() },
            Self::Title { kind, id, .. } => {
                Page { hits: tmdb::Tmdb::new(st, key()?, &s.metadata_lang).one(*id, kind).await?, pages: 1, ..Page::default() }
            }
            Self::Logo { path } => Page { logo: tmdb::Tmdb::new(st, key()?, &s.metadata_lang).logo(path).await?, ..Page::default() },
            Self::TitleLogo { kind, id } => {
                Page { logo: tmdb::Tmdb::new(st, key()?, &s.metadata_lang).title_logo(*id, kind).await?, ..Page::default() }
            }
        })
    }
}

#[derive(Default)]
pub struct Page {
    pub hits: Vec<Hit>,
    pub pages: i64,
    /// Сколько всего тайтлов, если провайдер это знает
    pub total: Option<i64>,
    pub logo: Option<String>,
}

#[derive(Default)]
struct Feed {
    kept: Mutex<Kept>,
    /// Обновляет кто-то один
    one: tokio::sync::Mutex<()>,
}
#[derive(Default)]
struct Kept {
    page: Option<Arc<Page>>,
    good_until: Option<Instant>,
}
impl Feed {
    fn page(&self) -> Option<Arc<Page>> {
        self.kept.lock().unwrap_or_else(|e| e.into_inner()).page.clone()
    }
    fn fresh(&self) -> bool {
        self.kept.lock().unwrap_or_else(|e| e.into_inner()).good_until.is_some_and(|t| t > Instant::now())
    }
    /// Неудача прежний список не стирает.
    fn put(&self, page: Option<Page>, ttl: Duration) {
        let mut kept = self.kept.lock().unwrap_or_else(|e| e.into_inner());
        kept.good_until = Some(Instant::now() + ttl);
        if let Some(p) = page {
            kept.page = Some(Arc::new(p));
        }
    }
}

/// Язык описаний и наличие ключа меняют ответ, поэтому они тоже часть адреса.
type Key = (String, bool, List);
#[derive(Default)]
pub struct Feeds(Mutex<HashMap<Key, (Instant, Arc<Feed>)>>);

impl Feeds {
    fn feed(&self, key: Key) -> Arc<Feed> {
        let mut all = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if all.len() >= LIMIT && !all.contains_key(&key) {
            let oldest = all.iter().min_by_key(|(_, (used, _))| *used).map(|(k, _)| k.clone());
            oldest.and_then(|k| all.remove(&k));
        }
        let entry = all.entry(key).or_insert_with(|| (Instant::now(), Arc::default()));
        entry.0 = Instant::now();
        entry.1.clone()
    }

    /// Пустая страница — провайдер не ответил, а прежнего ответа нет.
    pub async fn get(&self, st: &AppState, s: &ServerSettings, list: List) -> Arc<Page> {
        let feed = self.feed((s.metadata_lang.clone(), s.tmdb().is_some(), list.clone()));
        let have = feed.page();
        if !feed.fresh() && (have.is_none() || feed.one.try_lock().is_ok()) {
            let (st, s, feed) = (st.clone(), s.clone(), feed.clone());
            // Отдельной задачей: человек мог уйти со страницы, а ответ пригодится следующему
            let task = tokio::spawn(async move {
                let _one = feed.one.lock().await;
                if feed.fresh() {
                    return;
                }
                match list.load(&st, &s).await {
                    Ok(page) => feed.put(Some(page), list.ttl()),
                    Err(e) => {
                        tracing::warn!(?list, error = format!("{e:#}"), "cannot load a list");
                        feed.put(None, RETRY);
                    }
                }
            });
            if have.is_none() {
                let _ = tokio::time::timeout(WAIT, task).await;
            }
        }
        have.or_else(|| feed.page()).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failure_keeps_the_old_list() {
        let feed = Feed::default();
        assert!(!feed.fresh() && feed.page().is_none());
        feed.put(Some(Page { pages: 7, ..Page::default() }), Duration::ZERO);
        assert!(!feed.fresh());
        feed.put(None, RETRY);
        assert!(feed.fresh());
        assert_eq!(feed.page().map(|p| p.pages), Some(7));
    }

    #[test]
    fn memory_is_bounded() {
        let feeds = Feeds::default();
        for n in 0..LIMIT + 5 {
            feeds.feed(("ru".into(), true, List::Logo { path: n.to_string() }));
        }
        let all = feeds.0.lock().unwrap();
        assert_eq!(all.len(), LIMIT);
        assert!(!all.contains_key(&("ru".into(), true, List::Logo { path: "0".into() })));
    }
}
