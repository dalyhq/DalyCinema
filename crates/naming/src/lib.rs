//! Разбор пути медиафайла: что это за фильм или серия, из какого релиза и чья озвучка.
//!
//! Библиотека только угадывает по тексту: ни диска, ни сети. Окончательное решение принимает сервер,
//! который сверяет догадку с каталогом через [`similarity`].
//!
//! ```
//! use dalycinema_naming::{Hint, parse, track_info, similarity, DubType, StudioDict};
//!
//! let p = parse("Станция Сайто/Сезон 2/07. Туннель без света.mkv", Hint::Anime);
//! assert_eq!((p.title.as_str(), p.season, p.episodes.as_slice()), ("Станция Сайто", Some(2), &[7][..]));
//!
//! let t = track_info(Some("Русский [MVO | Jaskier]"), Some("rus"), StudioDict::builtin());
//! assert_eq!((t.lang.as_deref(), t.studio.as_deref(), t.dub_type), (Some("ru"), Some("Jaskier"), DubType::Multi));
//!
//! assert!(similarity("Рокки IV", "Rokki 4") > 0.85);
//! ```
//!
//! Как читать [`Parsed`]:
//! - `season` — только если назван явно (в файле или папке); `Some(0)` — спецвыпуски;
//! - `absolute` — номер без сезона (`Title - 27`): это может быть и серия первого сезона, и сквозной номер.
//!   В `episodes` при этом лежит то же число;
//! - `special` — OVA, SP или фильм; номер, если он есть, — в `episodes`;
//! - `confidence` — насколько имя однозначно; ниже 0,5 лучше спросить человека.

mod lang;
mod normalize;
mod parse;
mod release;
mod studios;
mod track;
mod volume;

pub use lang::lang_code;
pub use normalize::{latin_key, name_key, name_words, normalize, ordinal, similarity, tidy};
pub use parse::{Extra, FileKind, Hint, Ids, Parsed, Special, file_kind, is_season_dir, parse, parse_with, split_scripts};
pub use release::{Release, release};
pub use studios::StudioDict;
pub use track::{DubType, TrackInfo, is_telling, track_info};
pub use volume::{Stereo, Volume, volume};
