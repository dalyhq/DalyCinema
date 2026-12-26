//! Плагин DalyCinema — один файл `.wasm`. Сервер запускает его в песочнице: ни диска, ни среды, ни прямой сети,
//! только обращения из этого набора. Как написать и собрать — в `docs/plugins.md`.
//!
//! ```
//! use dalycinema_plugin::*;
//!
//! struct Films;
//! impl Plugin for Films {
//!     fn about() -> About {
//!         About::new("films", "Свободные фильмы", "1.0.0").provides(&[Can::Indexer]).hosts(&["films.example"])
//!     }
//!     fn search(q: Query) -> Result<Vec<Release>> {
//!         let page = fetch("https://films.example/search").query("q", q.words.join(" ")).send()?;
//!         let rows = page.select("tr.film", &[("title", "a.name"), ("link", "a.torrent@href"), ("size", "td.size")])?;
//!         Ok(rows
//!             .into_iter()
//!             .map(|r| Release { title: r.text("title"), link: r.get("link"), size_bytes: size(&r.text("size")), ..Release::default() })
//!             .collect())
//!     }
//! }
//! export_plugin!(Films);
//! ```

mod forum;
#[doc(hidden)]
pub mod glue;
mod host;
mod login;
#[cfg(not(target_arch = "wasm32"))]
mod select;
#[cfg(not(target_arch = "wasm32"))]
pub mod testing;
mod types;
#[doc(hidden)]
pub mod wire;

pub use forum::*;
pub use host::*;
pub use login::*;
#[cfg(not(target_arch = "wasm32"))]
#[doc(hidden)]
pub use select::select as select_here;
pub use serde_json::{self, Value, json};
pub use types::*;
pub use wire::ABI;

/// Что умеет плагин. Обязательно только описание, остальное — по тому, что перечислено в `provides`.
///
/// Каждый вызов начинается с чистой памяти: запомнить что-то между ними может только [`store_set`].
pub trait Plugin {
    fn about() -> About;

    /// Поиск раздач.
    fn search(_q: Query) -> Result<Vec<Release>> {
        Err(Error::unsupported())
    }
    /// Свежее, страницы с первой. Если нет `search`, сервер ищет в этой ленте сам.
    fn latest(_page: u32) -> Result<Vec<Release>> {
        Err(Error::unsupported())
    }
    /// Ссылка на раздачу, у которой её не было в выдаче.
    fn resolve(_r: Release) -> Result<Link> {
        Err(Error::unsupported())
    }
    /// Страница раздачи: какие там озвучки, качество и файлы. Сервер спрашивает её у немногих лучших, чтобы выбрать
    /// точнее, чем по названию; сам торрент скачивать не нужно.
    fn inspect(_r: Release) -> Result<Contents> {
        Err(Error::unsupported())
    }
    /// Вход на сайт: сервер зовёт его, когда другой вызов ответил [`Error::login`], и повторяет тот вызов.
    /// Имя и пароль — в [`account`]; просит сайт второй фактор — ответьте [`Error::code`].
    fn login() -> Result<()> {
        Err(Error::unsupported())
    }

    fn find_subtitles(_q: SubQuery) -> Result<Vec<SubFound>> {
        Err(Error::unsupported())
    }
    fn get_subtitles(_id: String) -> Result<SubFile> {
        Err(Error::unsupported())
    }

    fn shelves() -> Result<Vec<Shelf>> {
        Err(Error::unsupported())
    }

    /// Полки для человека, от имени которого идёт вызов: с его настройками и входом. Без `my_shelves` полки одни на всех.
    fn my_shelves() -> Result<Vec<Shelf>> {
        Err(Error::unsupported())
    }

    fn event(_e: Event) -> Result<()> {
        Err(Error::unsupported())
    }

    /// Годятся ли настройки: сервер зовёт это, прежде чем их сохранить. Ошибка у поля — [`Error::at`].
    fn check_settings() -> Result<()> {
        Err(Error::unsupported())
    }

    // ─── Описания: Can::Metadata ───

    fn find(_q: MetaQuery) -> Result<Vec<MetaHit>> {
        Err(Error::unsupported())
    }
    fn details(_id: String, _lang: String) -> Result<Meta> {
        Err(Error::unsupported())
    }
    fn images(_id: String, _kind: ImageKind) -> Result<Vec<Image>> {
        Err(Error::unsupported())
    }
    fn ratings(_ids: Ids) -> Result<Vec<Rating>> {
        Err(Error::unsupported())
    }
    fn person(_id: String, _lang: String) -> Result<PersonMeta> {
        Err(Error::unsupported())
    }
    /// Похожее на тайтл с этими номерами.
    fn recommend(_ids: Ids) -> Result<Vec<MetaHit>> {
        Err(Error::unsupported())
    }

    // ─── Меню тайтла: Can::Actions ───

    /// Что предложить для этого тайтла. Спрашивается при каждом открытии меню: без сети и долгой работы.
    fn actions(_t: TitleCtx) -> Result<Vec<Action>> {
        Err(Error::unsupported())
    }
    fn run(_c: ActionCall) -> Result<ActionResult> {
        Err(Error::unsupported())
    }

    /// Can::Schedule: пришло время дела `key` из описания.
    fn tick(_key: String) -> Result<()> {
        Err(Error::unsupported())
    }
    /// Can::Markers: где в этой серии опенинг и титры.
    fn markers(_e: EpisodeCtx) -> Result<Vec<Marker>> {
        Err(Error::unsupported())
    }
    /// Can::Pages: своя страница.
    fn page(_v: Visit) -> Result<Page> {
        Err(Error::unsupported())
    }
    /// Can::Watching: что сделал человек. Ошибка — сервер повторит позже с тем же `id`.
    fn watched(_w: Watched) -> Result<()> {
        Err(Error::unsupported())
    }
    /// Can::Section: раздел на странице тайтла из тех же блоков. Нечего сказать — пустые `blocks`, и раздела не будет.
    fn section(_t: TitleCtx) -> Result<Page> {
        Err(Error::unsupported())
    }
}
