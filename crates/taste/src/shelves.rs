//! Полки: «Для вас», «Скрытые жемчужины», «Давно не виделись», «Неожиданное».

use std::collections::{HashMap, HashSet};

use uuid::Uuid;

use crate::{
    Model, Pick, Profile, Signal, SignalKind, Why,
    model::{Field, rating, top},
};

/// Насколько разнообразие важно против точности (MMR).
const DIVERSITY: f32 = 0.3;
/// Ближе этого — почти наверняка одна франшиза
const SAME: f32 = 0.55;
/// Столько тайтлов одной франшизы ещё уместно на полке
const MAX_SAME: usize = 2;

impl Model {
    /// Главная полка: по вкусу, с разнообразием и объяснением.
    pub fn recommend(&self, profile: &Profile, exclude: &HashSet<Uuid>, n: usize) -> Vec<Pick> {
        self.pick(profile, n, |i, fit| {
            if exclude.contains(&self.items[i].id) || (!profile.is_empty() && fit <= 0.0) {
                return None;
            }
            Some(fit + self.lift(profile) * self.quality[i])
        })
    }

    /// Высоко оценённое, но малоизвестное.
    pub fn hidden_gems(&self, profile: &Profile, exclude: &HashSet<Uuid>, n: usize) -> Vec<Pick> {
        let mut votes: Vec<u32> = self.items.iter().map(|i| i.votes).filter(|v| *v > 0).collect();
        if votes.is_empty() {
            return Vec::new();
        }
        votes.sort_unstable();
        // Малоизвестное — нижняя треть каталога по голосам
        let few = votes[votes.len() / 3];
        self.pick(profile, n, |i, fit| {
            let it = &self.items[i];
            // Совсем без голосов — не жемчужина, а неизвестность
            let known = it.votes >= 5 && it.votes <= few && rating(it).is_some_and(|r| r >= 7.0);
            if !known || exclude.contains(&it.id) || fit < 0.0 {
                return None;
            }
            Some(0.6 * fit + 0.4 * (rating(it)? - 6.0) / 4.0)
        })
    }

    /// Хорошее вне привычных жанров: сходится не жанр, а люди, темы или просто высокая оценка.
    pub fn unexpected(&self, profile: &Profile, exclude: &HashSet<Uuid>, n: usize) -> Vec<Pick> {
        if profile.is_empty() {
            return Vec::new();
        }
        let usual = |f: u32| profile.genres.get(&f).copied().unwrap_or(0.0) >= 0.08;
        self.pick(profile, n, |i, fit| {
            let mut genres =
                self.vectors[i].iter().map(|(f, _)| *f).filter(|f| self.features[*f as usize].field == Field::Genre).peekable();
            genres.peek()?;
            if exclude.contains(&self.items[i].id) || genres.any(usual) || fit < -0.05 || self.quality[i] < 0.5 {
                return None;
            }
            Some(0.6 * self.quality[i] + 0.4 * fit)
        })
    }

    /// Любимое, которое давно не включали: от года.
    pub fn forgotten(&self, signals: &[Signal], now_unix: i64, n: usize) -> Vec<Uuid> {
        const YEAR: i64 = 365 * 86_400;
        // Тайтл → когда трогали в последний раз, насколько нравится, отвергнут ли
        let mut seen: HashMap<u32, (i64, f32, bool)> = HashMap::new();
        for s in signals {
            let Some(&i) = self.index.get(&s.item) else {
                continue;
            };
            let e = seen.entry(i).or_insert((i64::MIN, 0.0, false));
            let love = match s.kind {
                SignalKind::Rewatched => 0.9,
                SignalKind::Completed => 0.3,
                k => f32::from(u8::from(k.opinion() == Some(true))),
            };
            e.2 |= s.kind.opinion() == Some(false);
            e.0 = e.0.max(s.at_unix);
            e.1 += love;
        }
        let list = seen
            .into_iter()
            // Просто досмотренное сюда не попадает
            .filter(|(_, (at, love, bad))| !bad && *love >= 0.6 && now_unix.saturating_sub(*at) >= YEAR)
            .map(|(i, (_, love, _))| (i, love.min(2.0) + self.quality[i as usize] * 0.3))
            .collect();
        top(list, n).into_iter().map(|(i, _)| self.items[i as usize].id).collect()
    }

    /// Пока о человеке ничего не известно, решает оценка; потом — вкус.
    fn lift(&self, profile: &Profile) -> f32 {
        if profile.is_empty() { 1.0 } else { 0.12 }
    }

    /// Отбор с разнообразием: каждый следующий не должен повторять уже взятые.
    fn pick(&self, profile: &Profile, n: usize, score: impl Fn(usize, f32) -> Option<f32>) -> Vec<Pick> {
        if n == 0 {
            return Vec::new();
        }
        let fits = self.scores(&profile.taste);
        let list = fits.iter().enumerate().filter_map(|(i, fit)| Some((i as u32, score(i, *fit)?))).collect();
        let mut pool = top(list, (n * 6).clamp(60, 400));
        // Оценки — в 0…1, чтобы разнообразие весило одинаково у любого профиля
        let best = pool.first().map_or(1.0, |p| p.1.abs().max(1e-6));
        pool.iter_mut().for_each(|p| p.1 /= best);

        // Для каждого кандидата: близость к ближайшему взятому и сколько взято почти таких же
        let mut near = vec![(0.0f32, 0usize); pool.len()];
        let mut used = vec![false; pool.len()];
        let mut out = Vec::with_capacity(n.min(pool.len()));
        while out.len() < n {
            let value = |k: usize| (1.0 - DIVERSITY) * pool[k].1 - DIVERSITY * near[k].0;
            let next = (0..pool.len())
                .filter(|k| !used[*k] && near[*k].1 < MAX_SAME)
                .max_by(|a, b| value(*a).total_cmp(&value(*b)).then(b.cmp(a)));
            let Some(k) = next else { break };
            used[k] = true;
            let (i, s) = pool[k];
            for (m, other) in pool.iter().enumerate().filter(|(m, _)| !used[*m]) {
                let sim = self.sim(i, other.0);
                near[m].0 = near[m].0.max(sim);
                near[m].1 += usize::from(sim >= SAME);
            }
            out.push(Pick { id: self.items[i as usize].id, score: s, why: self.reason(profile, i) });
        }
        out
    }

    /// Объяснение: конкретный тайтл, если он действительно близок, иначе главный общий признак.
    pub(crate) fn reason(&self, profile: &Profile, i: u32) -> Why {
        let source = profile
            .sources
            .iter()
            .filter(|s| s.item != i)
            .map(|s| (self.sim(i, s.item), s))
            .filter(|(sim, _)| *sim >= 0.3)
            .max_by(|a, b| (a.0 * a.1.weight).total_cmp(&(b.0 * b.1.weight)));
        if let Some((_, s)) = source {
            let id = self.items[s.item as usize].id;
            return if s.liked { Why::BecauseLiked(id) } else { Why::BecauseWatched(id) };
        }
        let v = &self.vectors[i as usize];
        let gain = |f: u32, w: f32| profile.taste.binary_search_by_key(&f, |t| t.0).map_or(0.0, |at| profile.taste[at].1 * w);
        let named = |f: u32| matches!(self.features[f as usize].field, Field::Genre | Field::Person | Field::Studio);
        let best =
            v.iter().filter(|(f, _)| named(*f)).map(|(f, w)| (*f, gain(*f, *w))).max_by(|a, b| a.1.total_cmp(&b.1).then(b.0.cmp(&a.0)));
        match best {
            Some((f, _)) => {
                let f = &self.features[f as usize];
                match f.field {
                    Field::Person => Why::Person(f.name.clone()),
                    Field::Studio => Why::Studio(f.name.clone()),
                    _ => Why::Genre(f.name.clone()),
                }
            }
            None => Why::Genre(self.items[i as usize].genres.first().cloned().unwrap_or_default()),
        }
    }
}
