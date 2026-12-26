//! Вкус человека по его реакциям.

use std::collections::{HashMap, HashSet};

use uuid::Uuid;

use crate::{
    Model, Signal, SignalKind,
    model::{Field, Sparse, normalize},
};

const DAY: f32 = 86_400.0;

/// Вес оценок от 1 до 10
const SCORES: [f32; 10] = [-1.2, -1.0, -0.8, -0.5, -0.15, 0.15, 0.45, 0.8, 1.05, 1.3];

/// Сколько весит реакция и за сколько дней её вес падает вдвое.
fn weight(kind: SignalKind) -> (f32, f32) {
    match kind {
        SignalKind::Liked => (1.0, 900.0),
        SignalKind::Rewatched => (0.8, 700.0),
        SignalKind::Completed => (0.4, 365.0),
        SignalKind::Listed => (0.25, 180.0),
        // Пара минут — это ещё не просмотр
        SignalKind::Partial(p) if p.is_finite() && p >= 0.15 => (0.25 * p.min(1.0), 180.0),
        SignalKind::Partial(_) => (0.0, 180.0),
        SignalKind::Abandoned => (-0.3, 180.0),
        SignalKind::Hidden => (-0.6, 700.0),
        SignalKind::Disliked => (-1.0, 900.0),
        // Семь — это «неплохо», чуть больше простого просмотра; десять сильнее «нравится», тройка отталкивает почти как «не нравится»
        SignalKind::Scored(n) => (SCORES[usize::from(n.clamp(1, 10)) - 1], 900.0),
    }
}

pub(crate) struct Source {
    pub item: u32,
    pub weight: f32,
    /// Сказал сам, а не просто досмотрел
    pub liked: bool,
}

/// Вкус: сумма признаков понравившегося минус признаки отвергнутого.
pub struct Profile {
    pub(crate) taste: Sparse,
    /// На что человек отреагировал хорошо
    pub(crate) sources: Vec<Source>,
    /// Доля каждого жанра среди понравившегося
    pub(crate) genres: HashMap<u32, f32>,
}

impl Profile {
    /// Реакций ещё нет: рекомендации пойдут по оценкам.
    pub fn is_empty(&self) -> bool {
        self.taste.is_empty()
    }
}

/// Больше признаков скорость съедят, а выдачу не изменят.
const MAX_FEATURES: usize = 600;

impl Model {
    /// Сколько весит каждый тайтл во вкусе: номер (порядок — как в [`Model::build`]), вес, сказал ли сам. Незнакомые пропускаются.
    pub fn weights(&self, signals: &[Signal], now_unix: i64) -> Vec<(u32, f32, bool)> {
        // Реакции на один тайтл складываются, но сериал из ста серий не должен перевесить остальное
        let mut by_item: HashMap<u32, (f32, bool)> = HashMap::new();
        let scored: HashSet<Uuid> = signals.iter().filter(|s| matches!(s.kind, SignalKind::Scored(_))).map(|s| s.item).collect();
        for s in signals {
            let Some(&item) = self.index.get(&s.item) else {
                continue;
            };
            if scored.contains(&s.item) && !matches!(s.kind, SignalKind::Scored(_)) {
                continue;
            }
            let (w, half) = weight(s.kind);
            let days = now_unix.saturating_sub(s.at_unix).max(0) as f32 / DAY;
            let w = w * 0.5f32.powf(days / half);
            let e = by_item.entry(item).or_default();
            e.0 += w;
            e.1 |= s.kind == SignalKind::Rewatched || s.kind.opinion() == Some(true);
        }
        let mut items: Vec<(u32, f32, bool)> =
            by_item.into_iter().map(|(i, (w, l))| (i, w.clamp(-1.2, 1.3), l)).filter(|x| x.1.abs() > 0.01).collect();
        // Порядок фиксируем: сложение дробных чисел от него зависит
        items.sort_unstable_by_key(|x| x.0);
        items
    }

    /// Собирает вкус. Незнакомые тайтлы пропускаются.
    pub fn profile(&self, signals: &[Signal], now_unix: i64) -> Profile {
        let items = self.weights(signals, now_unix);

        let mut sum: HashMap<u32, f32> = HashMap::new();
        let mut genres: HashMap<u32, f32> = HashMap::new();
        for (i, w, _) in &items {
            for (f, x) in &self.vectors[*i as usize] {
                *sum.entry(*f).or_default() += w * x;
                if *w > 0.0 && self.features[*f as usize].field == Field::Genre {
                    *genres.entry(*f).or_default() += w;
                }
            }
        }
        let total: f32 = genres.values().sum();
        genres.values_mut().for_each(|g| *g /= total.max(f32::EPSILON));

        let mut taste: Sparse = sum.into_iter().filter(|(_, w)| w.abs() > 1e-4).collect();
        taste.sort_unstable_by(|a, b| b.1.abs().total_cmp(&a.1.abs()).then(a.0.cmp(&b.0)));
        taste.truncate(MAX_FEATURES);
        taste.sort_unstable_by_key(|(f, _)| *f);
        normalize(&mut taste);

        let sources = items.into_iter().filter(|x| x.1 > 0.0).map(|(item, weight, liked)| Source { item, weight, liked }).collect();
        Profile { taste, sources, genres }
    }
}
