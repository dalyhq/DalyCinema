//! Рекомендации по содержанию тайтлов: без внешних сервисов и без данных о других людях.
//!
//! Тайтл — разреженный вектор признаков (жанры, темы, люди, студии, страна, десятилетие), веса — TF-IDF:
//! общий редкий признак значит больше, чем «драма». Вкус человека — сумма векторов того, на что он
//! отреагировал. Просмотр сам по себе — слабый знак: досмотрел ещё не значит понравилось.
//!
//! ```
//! use std::collections::HashSet;
//! use dalycinema_taste::{Item, Model, Role, Signal, SignalKind, Why};
//! use uuid::Uuid;
//!
//! let film = |genre: &str, director: &str| Item {
//!     id: Uuid::new_v4(),
//!     genres: vec![genre.into()],
//!     people: vec![(director.into(), Role::Director)],
//!     ..Item::default()
//! };
//! let items = vec![film("Нуар", "Ана"), film("Нуар", "Ана"), film("Комедия", "Борис"), film("Комедия", "Борис")];
//! let (seen, close) = (items[0].id, items[1].id);
//!
//! let model = Model::build(items);
//! let now = 1_800_000_000;
//! let profile = model.profile(&[Signal { item: seen, kind: SignalKind::Liked, at_unix: now }], now);
//! let picks = model.recommend(&profile, &HashSet::from([seen]), 1);
//! assert_eq!((picks[0].id, &picks[0].why), (close, &Why::BecauseLiked(seen)));
//! ```
//!
//! [`Model`] собирается заново при изменении каталога: на 50 000 тайтлов это доли секунды.

//!
//! # Сеть вкуса
//!
//! Правила знают, что похоже на любимое, но не знают привычек: кто бросает длинное, кому старое кино нравится, а кому нет.
//! Этому учится маленькая сеть — на том, что люди этого сервера досмотрели, оценили и бросили. По признакам пары
//! «человек — тайтл» она даёт три вероятности ([`Odds`]) и дополняет правила, а не заменяет их.
//!
//! [`Past`] — что человек делал, [`World`] — что известно о тайтлах, [`Person`] — человек в один момент времени. Признаки
//! и при обучении, и при показе считает [`Person::features`], поэтому расходиться им негде. Учит и проверяет [`study`]:
//! сеть включается, только если на отложенной, самой свежей части она точнее правил.

mod features;
mod history;
mod model;
mod net;
mod own;
mod profile;
mod rng;
mod shelves;
mod study;
mod train;

use uuid::Uuid;

pub use features::{Features, Meanings, Person, World};
pub use history::{Past, Row, Shown, Viewing};
pub use model::Model;
pub use net::{HEADS, Net, Odds};
pub use own::Own;
pub use profile::Profile;
pub use study::{ENOUGH, Scores, Study, Verdict, count, shortage, study};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MediaKind {
    #[default]
    Movie,
    Series,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Director,
    Writer,
    Actor,
    /// Композитор, оператор и остальные
    Other,
}

/// Тайтл каталога. Чего нет — оставить пустым.
#[derive(Debug, Clone, Default)]
pub struct Item {
    pub id: Uuid,
    pub kind: MediaKind,
    pub anime: bool,
    pub year: Option<i32>,
    pub genres: Vec<String>,
    pub keywords: Vec<String>,
    /// Актёры — по порядку важности: первые весят больше
    pub people: Vec<(String, Role)>,
    pub studios: Vec<String>,
    pub countries: Vec<String>,
    pub runtime_ms: Option<i64>,
    /// 0…10
    pub rating: Option<f32>,
    pub votes: u32,
    pub added_at_unix: i64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SignalKind {
    Liked,
    Disliked,
    Completed,
    /// Просмотренная доля, 0…1
    Partial(f32),
    /// Начал и бросил
    Abandoned,
    Listed,
    Rewatched,
    /// «Не интересно» на карточке рекомендации
    Hidden,
    /// Оценка 1…10. Точнее всего остального: что ещё человек делал с этим тайтлом, к ней ничего не добавляет
    Scored(u8),
}

impl SignalKind {
    /// Понравилось или нет. Середина шкалы (5–7) — ни то ни другое.
    pub fn opinion(self) -> Option<bool> {
        match self {
            Self::Liked | Self::Scored(8..) => Some(true),
            Self::Disliked | Self::Hidden | Self::Scored(..=4) => Some(false),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Signal {
    pub item: Uuid,
    pub kind: SignalKind,
    pub at_unix: i64,
}

/// Почему показано.
#[derive(Debug, Clone, PartialEq)]
pub enum Why {
    BecauseLiked(Uuid),
    BecauseWatched(Uuid),
    Genre(String),
    Person(String),
    Studio(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Pick {
    pub id: Uuid,
    /// Для сортировки внутри одной выдачи; между выдачами не сравнивается
    pub score: f32,
    pub why: Why,
}

/// Слагаемые оценки тайтла.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fit {
    pub id: Uuid,
    /// Близость ко вкусу: меньше нуля — похоже на отвергнутое
    pub fit: f32,
    /// Оценка с поправкой на число голосов, 0…1
    pub quality: f32,
}
