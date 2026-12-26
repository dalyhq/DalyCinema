//! Кого и на каком языке спрашивать о тайтле. Кто из поставщиков участвует и кто главнее, решается только здесь.

use uuid::Uuid;

use super::tmdb::Tmdb;
use crate::{
    AppState,
    library::options::{self, Options},
    plugins::info,
    state::ServerSettings,
};

pub const BUILT_IN: [&str; 3] = ["tmdb", "anilist", "tvmaze"];

#[derive(Clone, Debug)]
pub struct Way {
    /// По порядку: первый главнее
    pub providers: Vec<String>,
    pub pictures: Vec<String>,
    pub lang: String,
    /// Пусто — тот же язык, что у описаний
    pub image_lang: Option<String>,
    pub country: Option<String>,
    key: Option<String>,
}
impl Way {
    async fn new(st: &AppState, s: &ServerSettings, o: Options) -> Self {
        let order = info::order(st, s).await;
        let mut providers = o.providers.unwrap_or_else(|| order.clone());
        let mut pictures = o.image_providers.unwrap_or(order);
        if !st.config.catalogs {
            // Остаются плагины: их администратор поставил сам
            for list in [&mut providers, &mut pictures] {
                list.retain(|p| !BUILT_IN.contains(&p.as_str()));
            }
        }
        Self {
            pictures: if pictures.is_empty() { providers.clone() } else { pictures },
            providers,
            lang: o.metadata_lang.unwrap_or_else(|| s.metadata_lang.clone()),
            image_lang: o.image_lang,
            country: o.country,
            key: s.tmdb().map(str::to_string),
        }
    }
    /// Когда медиатека ещё неизвестна.
    pub async fn of_server(st: &AppState, s: &ServerSettings) -> Self {
        Self::new(st, s, Options::default()).await
    }
    /// Настройки сервера, поверх них — медиатеки, где лежит тайтл.
    pub async fn of_title(st: &AppState, title: Uuid) -> anyhow::Result<Self> {
        let options = options::of_title(&st.db, title).await?;
        Ok(Self::new(st, &st.settings().await?, options).await)
    }

    pub fn asks(&self, provider: &str) -> bool {
        self.providers.iter().any(|p| p == provider) && (provider != "tmdb" || self.key.is_some())
    }
    /// `a` стоит в списке раньше `b`.
    pub fn before(&self, a: &str, b: &str) -> bool {
        let at = |x| self.providers.iter().position(|p| p == x).unwrap_or(usize::MAX);
        at(a) < at(b)
    }
    /// TMDB с настройками медиатеки; `None` — нет ключа.
    pub fn tmdb<'a>(&'a self, st: &'a AppState) -> Option<Tmdb<'a>> {
        let mut t = Tmdb::new(st, self.key.as_deref()?, &self.lang);
        t.image_lang = self.image_lang.clone();
        t.country = self.country.clone();
        Some(t)
    }
    /// Языки картинок по порядку; `None` — картинка без надписей.
    pub fn picture_langs(&self, kind: &str) -> Vec<Option<&str>> {
        let own = Some(self.image_lang.as_deref().unwrap_or(&self.lang)).map(|l| l.split('-').next().unwrap_or(l));
        match kind {
            // На фоне надписи мешают
            "backdrop" => vec![None, own],
            _ => vec![own, Some("en"), None],
        }
    }
}
