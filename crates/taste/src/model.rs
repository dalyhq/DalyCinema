//! Признаки тайтлов и поиск похожих.

use std::collections::HashMap;

use uuid::Uuid;

use crate::{Fit, Item, MediaKind, Profile, Role, Why};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Field {
    Genre,
    Keyword,
    Person,
    Studio,
    Country,
    Decade,
    Length,
    Form,
}

pub(crate) struct Feature {
    pub field: Field,
    /// Как написано в каталоге — для объяснений
    pub name: String,
}

/// Вектор признаков: пары «признак, вес» по возрастанию признака, длина 1.
pub(crate) type Sparse = Vec<(u32, f32)>;

/// Каталог в виде признаков.
pub struct Model {
    pub(crate) items: Vec<Item>,
    pub(crate) index: HashMap<Uuid, u32>,
    pub(crate) features: Vec<Feature>,
    pub(crate) vectors: Vec<Sparse>,
    /// Признак → у кого он есть
    postings: Vec<Vec<(u32, f32)>>,
    /// Оценка с поправкой на число голосов, 0…1
    pub(crate) quality: Vec<f32>,
}

/// Признаки одного тайтла с весами до IDF.
fn raw(item: &Item) -> Vec<(Field, String, f32)> {
    let mut out = Vec::with_capacity(32);
    let mut add = |field, name: &str, w: f32| {
        let name = name.trim();
        if !name.is_empty() {
            out.push((field, name.to_string(), w));
        }
    };
    item.genres.iter().for_each(|g| add(Field::Genre, g, 1.0));
    item.keywords.iter().take(30).for_each(|k| add(Field::Keyword, k, 0.8));
    let mut actors = 0;
    for (name, role) in &item.people {
        let w = match role {
            Role::Director => 0.9,
            Role::Writer => 0.6,
            Role::Other => 0.3,
            Role::Actor => {
                actors += 1;
                match actors {
                    1..=3 => 0.5,
                    4..=8 => 0.3,
                    _ => continue,
                }
            }
        };
        add(Field::Person, name, w);
    }
    item.studios.iter().for_each(|s| add(Field::Studio, s, 0.45));
    item.countries.iter().for_each(|c| add(Field::Country, c, 0.3));
    if let Some(y) = item.year.filter(|y| (1800..=2200).contains(y)) {
        add(Field::Decade, &(y.div_euclid(10) * 10).to_string(), 0.3);
    }
    if item.kind == MediaKind::Movie
        && let Some(ms) = item.runtime_ms
    {
        let len = match ms / 60_000 {
            ..=60 => "short",
            61..=100 => "medium",
            101..=140 => "long",
            _ => "epic",
        };
        add(Field::Length, len, 0.15);
    }
    let form = match (item.anime, item.kind) {
        (true, MediaKind::Movie) => "anime movie",
        (true, MediaKind::Series) => "anime",
        (false, MediaKind::Movie) => "movie",
        (false, MediaKind::Series) => "series",
    };
    add(Field::Form, form, 0.5);
    out
}

impl Model {
    pub fn build(items: Vec<Item>) -> Self {
        let mut ids: HashMap<(Field, String), u32> = HashMap::new();
        let mut features: Vec<Feature> = Vec::new();
        let mut df: Vec<u32> = Vec::new();
        let mut vectors: Vec<Sparse> = Vec::with_capacity(items.len());
        for item in &items {
            let mut v: Sparse = Vec::new();
            for (field, name, w) in raw(item) {
                let id = *ids.entry((field, name.to_lowercase())).or_insert_with(|| {
                    features.push(Feature { field, name });
                    df.push(0);
                    features.len() as u32 - 1
                });
                // Режиссёр и сценарист в одном лице — один признак с большим весом
                match v.iter_mut().find(|(f, _)| *f == id) {
                    Some((_, old)) => *old = old.max(w),
                    None => {
                        v.push((id, w));
                        df[id as usize] += 1;
                    }
                }
            }
            vectors.push(v);
        }

        let n = items.len() as f32;
        let mut postings: Vec<Vec<(u32, f32)>> = df.iter().map(|d| Vec::with_capacity(*d as usize)).collect();
        for (i, v) in vectors.iter_mut().enumerate() {
            // Признак, который есть только здесь, ни с кем не сближает
            v.retain(|(f, _)| df[*f as usize] > 1);
            for (f, w) in v.iter_mut() {
                *w *= (1.0 + n / df[*f as usize] as f32).ln();
            }
            normalize(v);
            v.sort_unstable_by_key(|(f, _)| *f);
            for (f, w) in v.iter() {
                postings[*f as usize].push((i as u32, *w));
            }
        }
        let index = items.iter().enumerate().map(|(i, it)| (it.id, i as u32)).collect();
        let quality = quality(&items);
        Self { items, index, features, vectors, postings, quality }
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Похожие тайтлы, лучшие первыми.
    pub fn similar(&self, id: Uuid, n: usize) -> Vec<(Uuid, f32)> {
        let Some(&at) = self.index.get(&id) else {
            return Vec::new();
        };
        let scores = self.scores(&self.vectors[at as usize]);
        // Чуть поднимаем хорошее, но похожесть решает
        let list = scores
            .iter()
            .enumerate()
            .filter(|(i, s)| *i as u32 != at && **s > 0.05)
            .map(|(i, s)| (i as u32, s + 0.08 * self.quality[i]))
            .collect();
        top(list, n).into_iter().map(|(i, s)| (self.items[i as usize].id, s)).collect()
    }

    /// Слагаемые оценки для каждого тайтла — тому, кто складывает её сам. Порядок — как в [`Model::build`].
    pub fn fits(&self, profile: &Profile) -> Vec<Fit> {
        let fits = self.scores(&profile.taste);
        self.items.iter().zip(fits).zip(&self.quality).map(|((item, fit), quality)| Fit { id: item.id, fit, quality: *quality }).collect()
    }

    /// Почему этот тайтл подходит человеку. Незнакомый тайтл — `None`.
    pub fn why(&self, profile: &Profile, id: Uuid) -> Option<Why> {
        self.index.get(&id).map(|i| self.reason(profile, *i))
    }

    /// Насколько два тайтла близки по содержанию, 0…1. Незнакомый ни на что не похож — 0.
    pub fn closeness(&self, a: Uuid, b: Uuid) -> f32 {
        match (self.index.get(&a), self.index.get(&b)) {
            (Some(a), Some(b)) => self.sim(*a, *b),
            _ => 0.0,
        }
    }

    /// Скалярное произведение вектора со всеми тайтлами.
    pub(crate) fn scores(&self, v: &[(u32, f32)]) -> Vec<f32> {
        let mut out = vec![0.0; self.items.len()];
        for (f, w) in v {
            for (i, x) in &self.postings[*f as usize] {
                out[*i as usize] += w * x;
            }
        }
        out
    }

    pub(crate) fn sim(&self, a: u32, b: u32) -> f32 {
        dot(&self.vectors[a as usize], &self.vectors[b as usize])
    }
}

pub(crate) fn normalize(v: &mut [(u32, f32)]) {
    let len = v.iter().map(|(_, w)| w * w).sum::<f32>().sqrt();
    if len > 0.0 {
        v.iter_mut().for_each(|(_, w)| *w /= len);
    }
}

pub(crate) fn dot(a: &[(u32, f32)], b: &[(u32, f32)]) -> f32 {
    let (mut i, mut j, mut sum) = (0, 0, 0.0);
    while i < a.len() && j < b.len() {
        match a[i].0.cmp(&b[j].0) {
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
            std::cmp::Ordering::Equal => {
                sum += a[i].1 * b[j].1;
                i += 1;
                j += 1;
            }
        }
    }
    sum
}

/// Лучшие `n` по убыванию, при равенстве — по порядку в каталоге: выдача не должна прыгать.
pub(crate) fn top(mut list: Vec<(u32, f32)>, n: usize) -> Vec<(u32, f32)> {
    let order = |a: &(u32, f32), b: &(u32, f32)| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0));
    if n == 0 {
        return Vec::new();
    }
    if list.len() > n {
        list.select_nth_unstable_by(n - 1, order);
        list.truncate(n);
    }
    list.sort_unstable_by(order);
    list
}

/// Байесовская оценка: 9,5 по трём голосам не лучше 8,4 по десяти тысячам.
fn quality(items: &[Item]) -> Vec<f32> {
    let rated: Vec<f32> = items.iter().filter_map(rating).collect();
    let mean = if rated.is_empty() { 6.5 } else { rated.iter().sum::<f32>() / rated.len() as f32 };
    const TRUST: f32 = 60.0;
    items
        .iter()
        .map(|i| {
            let r = rating(i).unwrap_or(mean);
            let votes = i.votes as f32;
            let r = (r * votes + mean * TRUST) / (votes + TRUST);
            ((r - 4.0) / 5.0).clamp(0.0, 1.0)
        })
        .collect()
}

pub(crate) fn rating(i: &Item) -> Option<f32> {
    i.rating.filter(|r| r.is_finite() && *r > 0.0).map(|r| r.min(10.0))
}
