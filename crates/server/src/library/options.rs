//! Настройки медиатеки: языки, поставщики описаний, `.nfo`, слежение. Чего нет в базе — по умолчанию, как было раньше.

use serde::{Deserialize, Serialize};
use sqlx::{PgPool, types::Json};
use uuid::Uuid;

use crate::{
    error::{AppResult, field},
    metadata::way::BUILT_IN,
};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Options {
    /// Пусто — как у сервера
    pub metadata_lang: Option<String>,
    pub image_lang: Option<String>,
    /// Чьи возрастные метки брать первыми
    pub country: Option<String>,
    /// По порядку: `tmdb`, `anilist`, `tvmaze`, `plugin:<ключ>`. `None` — порядок сервера, и новый плагин в нём есть сразу
    pub providers: Option<Vec<String>>,
    /// Пустой список — те же, кто описывает
    pub image_providers: Option<Vec<String>>,
    pub read_nfo: bool,
    pub write_nfo: bool,
    pub watch: bool,
    /// Как часто обновлять описания; пусто — только по просьбе
    pub refresh_days: Option<i32>,
    pub subtitle_langs: Vec<String>,
    pub chapter_images: bool,
    pub hide_from_home: bool,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            metadata_lang: None,
            image_lang: None,
            country: None,
            providers: None,
            image_providers: None,
            read_nfo: true,
            write_nfo: false,
            watch: true,
            refresh_days: None,
            subtitle_langs: vec![],
            chapter_images: false,
            hide_from_home: false,
        }
    }
}

fn lang(s: &str) -> bool {
    let (a, b) = s.split_once('-').map_or((s, None), |(a, b)| (a, Some(b)));
    (2..=3).contains(&a.len())
        && a.chars().all(|c| c.is_ascii_lowercase())
        && b.is_none_or(|b| b.len() == 2 && b.chars().all(|c| c.is_ascii_uppercase()))
}
fn provider(s: &str) -> bool {
    BUILT_IN.contains(&s)
        || s.strip_prefix("plugin:")
            .is_some_and(|k| (1..=64).contains(&k.len()) && k.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)))
}

impl Options {
    pub fn validate(&mut self) -> AppResult<()> {
        for (name, v) in [("metadataLang", &mut self.metadata_lang), ("imageLang", &mut self.image_lang), ("country", &mut self.country)] {
            *v = v.take().map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
            let fine = v
                .as_deref()
                .is_none_or(|s| if name == "country" { s.len() == 2 && s.chars().all(|c| c.is_ascii_uppercase()) } else { lang(s) });
            if !fine {
                return Err(field(format!("options.{name}"), "нужен код из двух букв: ru, en, US"));
            }
        }
        for (name, list) in [("providers", &mut self.providers), ("imageProviders", &mut self.image_providers)] {
            let Some(list) = list else { continue };
            if let Some(odd) = list.iter().find(|p| !provider(p)) {
                return Err(field(format!("options.{name}"), format!("неизвестный поставщик «{odd}»")));
            }
            let mut seen = std::collections::HashSet::new();
            list.retain(|p| seen.insert(p.clone()));
        }
        if self.subtitle_langs.len() > 10 || self.subtitle_langs.iter().any(|l| !lang(l)) {
            return Err(field("options.subtitleLangs", "нужны коды языков: ru, en"));
        }
        if self.refresh_days.is_some_and(|d| !(1..=365).contains(&d)) {
            return Err(field("options.refreshDays", "от 1 до 365 дней"));
        }
        Ok(())
    }
}

/// Настройки медиатеки, в которой лежит тайтл. Файлов нет — обычные.
pub async fn of_title(db: &PgPool, title: Uuid) -> sqlx::Result<Options> {
    let found: Option<Json<Options>> = sqlx::query_scalar(
        "SELECT l.options FROM files f JOIN libraries l ON l.id = f.library_id WHERE f.title_id = $1 ORDER BY f.kind = 'video' DESC, f.missing, l.created_at LIMIT 1",
    )
    .bind(title)
    .fetch_optional(db)
    .await?;
    Ok(found.map(|o| o.0).unwrap_or_default())
}
/// Все папки медиатеки, главная — первой.
pub async fn folders(db: &PgPool, library: Uuid) -> sqlx::Result<Vec<String>> {
    sqlx::query_scalar("SELECT ARRAY[path] || extra_paths FROM libraries WHERE id = $1").bind(library).fetch_one(db).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_are_checked() {
        let try_with = |f: &dyn Fn(&mut Options)| {
            let mut o = Options::default();
            f(&mut o);
            o.validate().map(|()| o)
        };
        assert!(try_with(&|o| o.providers = Some(vec!["plugin:kino-1".into(), "tmdb".into()])).is_ok());
        assert_eq!(try_with(&|o| o.providers = Some(vec!["tmdb".into(), "tmdb".into()])).unwrap().providers.unwrap(), ["tmdb"]);
        assert_eq!(try_with(&|o| o.country = Some(" ".into())).unwrap().country, None);
        for bad in [
            (&|o: &mut Options| o.providers = Some(vec!["plugin:../x".into()])) as &dyn Fn(&mut Options),
            &|o| o.metadata_lang = Some("русский".into()),
            &|o| o.country = Some("ru".into()),
            &|o| o.refresh_days = Some(0),
            &|o| o.subtitle_langs = vec!["ru;".into()],
        ] {
            assert!(try_with(bad).is_err());
        }
        let old: Options = serde_json::from_str("{}").unwrap();
        assert_eq!(old, Options::default());
    }
}
