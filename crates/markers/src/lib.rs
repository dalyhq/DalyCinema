//! Где в серии опенинг, эндинг, пересказ и титры.
//!
//! Источников три, по убыванию доверия: главы файла ([`from_chapters`]), одинаковый звук в разных сериях
//! сезона ([`detect`], [`match_references`]) и чёрный кадр перед титрами фильма ([`credits_from_black`]).
//! [`merge`] сводит их вместе с ручными правками. Точность важнее охвата: сомнительное получает низкую
//! уверенность, и плеер не пропускает его сам.
//!
//! Файлы читает сервер: он отдаёт сюда моно PCM 11025 Гц (`ffmpeg -ac 1 -ar 11025 -f s16le`).
//!
//! ```
//! use dalycinema_markers::{Config, EpisodeAudio, Fingerprinter, detect};
//!
//! let mut f = Fingerprinter::new();
//! f.push(&[0i16; 11025]); // куски любого размера
//! let head = f.finish();
//!
//! let season = vec![EpisodeAudio { id: 1, duration_ms: 1_440_000, head, ..Default::default() }];
//! // Одной серии сравнивать не с чем
//! assert!(detect(&season, &Config::default()).is_empty());
//! ```
//!
//! Новая серия уже разобранного сезона не требует пересчёта всех пар: эталон, вырезанный через
//! [`Reference::cut`], ищется в ней функцией [`match_references`].

mod chapters;
mod detect;
mod merge;
mod print;

pub use chapters::{BlackRange, Chapter, credits_from_black, from_chapters};
pub use detect::{Config, EpisodeAudio, Reference, detect, match_references};
pub use merge::merge;
pub use print::{Fingerprinter, ITEM_MS, SAMPLE_RATE};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    Recap,
    Opening,
    Ending,
    Credits,
    Preview,
}

impl Kind {
    /// Значение в API и базе.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Recap => "recap",
            Self::Opening => "opening",
            Self::Ending => "ending",
            Self::Credits => "credits",
            Self::Preview => "preview",
        }
    }
}

/// Откуда взята отметка. Порядок — по возрастанию доверия.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Source {
    Black,
    Audio,
    Chapters,
    Manual,
}

impl Source {
    /// Значение в API и базе.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Black => "black",
            Self::Audio => "audio",
            Self::Chapters => "chapters",
            Self::Manual => "manual",
        }
    }
}

/// Найденная отметка.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    /// `EpisodeAudio::id`; у глав и чёрного кадра — 0, файл там один
    pub id: usize,
    pub kind: Kind,
    pub start_ms: i64,
    pub end_ms: i64,
    /// 0…1. Пропускать само — от 0,8
    pub confidence: f32,
    /// Одинаковый опенинг у серий — одна группа; у глав и чёрного кадра её нет
    pub group: Option<u32>,
    pub source: Source,
}

impl Found {
    pub fn len_ms(&self) -> i64 {
        self.end_ms - self.start_ms
    }

    /// Доля меньшего отрезка, которую накрывает другой.
    pub(crate) fn overlap(&self, other: &Self) -> f32 {
        let common = self.end_ms.min(other.end_ms) - self.start_ms.max(other.start_ms);
        common.max(0) as f32 / self.len_ms().min(other.len_ms()).max(1) as f32
    }
}
