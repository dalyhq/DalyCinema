//! Признаки пары «человек — тайтл» на один момент времени: одни и те же при обучении и при показе.
//!
//! Номеров людей и тайтлов среди признаков нет: сеть учит привычки, а не список фильмов.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use uuid::Uuid;

use crate::{
    MediaKind, Model, Past, Signal, SignalKind,
    history::DAY,
    model::{Field, Sparse, dot, rating},
};

/// Имена признаков по порядку. Сеть, обученная на другом наборе, не загрузится.
pub(crate) const NAMES: [&str; WIDTH] = [
    // Сходство со вкусом: всё вместе и по граням
    "fit",
    "fit_genre",
    "fit_theme",
    "fit_person",
    "fit_studio",
    "fit_country",
    "fit_decade",
    "fit_length",
    "fit_form",
    // Самое похожее из понравившегося, из отвергнутого и насколько это то же, что смотрел только что
    "near_good",
    "near_bad",
    "same_again",
    "new_genres",
    // Близость смысла описаний
    "sense_known",
    "sense_good",
    "sense_bad",
    "sense_near",
    // Сам тайтл
    "quality",
    "rating",
    "votes",
    "age",
    "fresh",
    "year_off",
    "length",
    "length_off",
    "movie",
    "anime",
    "just_added",
    "listed",
    // Привычки человека
    "form_share",
    "form_finish",
    "finish_rate",
    "like_rate",
    "drop_rate",
    "signals",
    "pause",
    // Когда
    "hour_sin",
    "hour_cos",
    "weekend",
];
pub(crate) const WIDTH: usize = 39;

/// Признаки одной пары.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Features(pub(crate) [f32; WIDTH]);

impl Features {
    pub fn iter(&self) -> impl Iterator<Item = (&'static str, f32)> {
        NAMES.into_iter().zip(self.0)
    }
}

/// Векторы описаний (`crates/meaning`), готовые к сравнению.
///
/// У модели смысла все описания похожи друг на друга на 0,7–0,85, поэтому вычитается среднее: остаётся то, чем тайтл
/// отличается от прочих.
#[derive(Default)]
pub struct Meanings(HashMap<Uuid, Arc<[f32]>>);

impl Meanings {
    pub fn new(vectors: HashMap<Uuid, Vec<f32>>) -> Self {
        let long = vectors.values().map(Vec::len).max().unwrap_or(0);
        let whole = |v: &Vec<f32>| v.len() == long && v.iter().all(|x| x.is_finite());
        // Складываем по порядку номеров: от порядка зависит последний знак
        let mut list: Vec<(Uuid, Vec<f32>)> = vectors.into_iter().filter(|(_, v)| whole(v)).collect();
        list.sort_unstable_by_key(|x| x.0);
        let mut mean = vec![0f64; long];
        list.iter().for_each(|(_, v)| mean.iter_mut().zip(v).for_each(|(m, x)| *m += f64::from(*x)));
        mean.iter_mut().for_each(|m| *m /= list.len().max(1) as f64);
        let ready = list.into_iter().filter_map(|(id, mut v)| {
            v.iter_mut().zip(&mean).for_each(|(x, m)| *x -= *m as f32);
            let len = inner(&v, &v).sqrt();
            v.iter_mut().for_each(|x| *x /= len);
            (len > 1e-4).then(|| (id, v.into()))
        });
        Self(ready.collect())
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Близость двух описаний, −1…1. Нет вектора — `None`.
    pub fn closeness(&self, a: Uuid, b: Uuid) -> Option<f32> {
        Some(inner(self.0.get(&a)?, self.0.get(&b)?))
    }
}

/// Что известно о тайтлах. Без векторов описаний ([`Meanings`]) всё тоже работает.
#[derive(Clone)]
pub struct World {
    pub model: Arc<Model>,
    pub meanings: Arc<Meanings>,
}

/// Столько самых весомых тайтлов сравниваем с кандидатом поштучно
const NEAR: usize = 200;
/// Столько последних просмотренных считаются «только что»
const RECENT: usize = 5;
const FORMS: usize = 3;

/// Тайтл, на который человек как-то ответил.
struct Known {
    item: u32,
    weight: f32,
    sense: Option<Arc<[f32]>>,
}

/// Сумма векторов описаний с весами.
#[derive(Default)]
struct Pile(Vec<f32>);

impl Pile {
    fn add(&mut self, v: &[f32], w: f32) {
        self.0.resize(v.len(), 0.0);
        self.0.iter_mut().zip(v).for_each(|(s, x)| *s += w * x);
    }

    /// Косинус с `v`; `own` — вес самого `v` в сумме: тайтл не должен быть похож на человека тем, что он уже в его списке.
    fn cos(&self, v: &[f32], own: f32) -> f32 {
        let along = inner(&self.0, v);
        let len = inner(&self.0, &self.0) - 2.0 * own * along + own * own;
        if len > 1e-6 { (along - own) / len.sqrt() } else { 0.0 }
    }
}

/// Человек в один момент времени: всё, что было позже, ему неизвестно.
pub struct Person {
    now: i64,
    taste: HashMap<u32, f32>,
    /// Квадрат длины вкуса
    len2: f32,
    weights: HashMap<u32, f32>,
    known: Vec<Known>,
    good: Pile,
    bad: Pile,
    recent: Vec<u32>,
    genres: HashSet<u32>,
    listed: HashSet<u32>,
    year: Option<f32>,
    lengths: [Option<f32>; FORMS],
    form_share: [f32; FORMS],
    form_finish: [f32; FORMS],
    finish_rate: f32,
    like_rate: f32,
    drop_rate: f32,
    signals: usize,
    pause: f32,
}

impl Person {
    /// Человек, каким он был к моменту `now_unix`. Для подбора «на вечер» сюда можно передать и вечер: от момента зависят
    /// признаки времени.
    pub fn new(world: &World, past: &Past, now_unix: i64) -> Self {
        let model = &*world.model;
        let signals = past.signals(now_unix);
        let weights = model.weights(&signals, now_unix);

        let mut taste: HashMap<u32, f32> = HashMap::new();
        let (mut good, mut bad) = (Pile::default(), Pile::default());
        let mut genres = HashSet::new();
        let mut known = Vec::with_capacity(weights.len());
        // Сумма, вес: год и длина по видам; доли видов
        let mut year = (0.0, 0.0);
        let mut lengths = [(0.0, 0.0); FORMS];
        let mut forms = [0.0f32; FORMS];
        for (i, w, _) in &weights {
            let it = &model.items[*i as usize];
            for (f, x) in &model.vectors[*i as usize] {
                *taste.entry(*f).or_default() += w * x;
                if *w > 0.0 && model.features[*f as usize].field == Field::Genre {
                    genres.insert(*f);
                }
            }
            let sense = world.meanings.0.get(&it.id).cloned();
            if let Some(v) = &sense {
                if *w > 0.0 { good.add(v, *w) } else { bad.add(v, -w) }
            }
            if *w > 0.0 {
                let f = form(it);
                forms[f] += w;
                if let Some(y) = it.year {
                    year = (year.0 + w * y as f32, year.1 + w);
                }
                if let Some(h) = hours(it) {
                    lengths[f] = (lengths[f].0 + w * h, lengths[f].1 + w);
                }
            }
            known.push(Known { item: *i, weight: *w, sense });
        }
        known.sort_by(|a, b| b.weight.abs().total_cmp(&a.weight.abs()).then(a.item.cmp(&b.item)));
        known.truncate(NEAR);
        let mean = |(sum, w): (f32, f32)| (w > 0.0).then(|| sum / w);

        let seen = past.seen(now_unix);
        let recent = seen.iter().rev().filter_map(|s| model.index.get(&s.item).copied()).take(RECENT).collect();
        // Доли сглажены: по двум фильмам о привычках судить рано
        let mut all = Rate::default();
        let mut by_form = [Rate::default(); FORMS];
        let mut drop = Rate::default();
        for s in &seen {
            if let Some(done) = s.outcome(now_unix) {
                all.add(done);
                drop.add(s.dropped(now_unix));
                if let Some(i) = model.index.get(&s.item) {
                    by_form[form(&model.items[*i as usize])].add(done);
                }
            }
        }
        let mut like = Rate::default();
        signals.iter().filter_map(|s| s.kind.opinion()).for_each(|yes| like.add(yes));
        let finish_rate = all.share(0.6);
        let forms_sum: f32 = forms.iter().sum::<f32>() + 1.0;
        let mut taste_sorted: Sparse = taste.iter().map(|(f, w)| (*f, *w)).collect();
        taste_sorted.sort_unstable_by_key(|x| x.0);
        let last = signals.iter().map(|s| s.at_unix).max();
        let listed = |s: &&Signal| s.kind == SignalKind::Listed;
        Self {
            now: now_unix,
            len2: dot(&taste_sorted, &taste_sorted),
            taste,
            weights: weights.iter().map(|x| (x.0, x.1)).collect(),
            known,
            good,
            bad,
            recent,
            genres,
            listed: signals.iter().filter(listed).filter_map(|s| model.index.get(&s.item).copied()).collect(),
            year: mean(year),
            lengths: lengths.map(mean),
            form_share: forms.map(|f| (f + 1.0 / FORMS as f32) / forms_sum),
            form_finish: by_form.map(|r| r.share(finish_rate)),
            finish_rate,
            like_rate: like.share(0.6),
            drop_rate: drop.share(0.2),
            signals: signals.len(),
            pause: last.map_or(0.0, |at| ln_days(now_unix - at)),
        }
    }

    /// Признаки пары на этот момент. Незнакомый тайтл — `None`.
    pub fn features(&self, world: &World, id: Uuid) -> Option<Features> {
        let model = &*world.model;
        let i = *model.index.get(&id)?;
        let it = &model.items[i as usize];
        let own = self.weights.get(&i).copied().unwrap_or(0.0);
        let (fit, fields) = self.fit(model, i);

        let (mut near_good, mut near_bad, mut sense_near) = (0f32, 0f32, 0f32);
        let sense = world.meanings.0.get(&id);
        for k in self.known.iter().filter(|k| k.item != i) {
            let trust = k.weight.abs().min(1.0).mul_add(0.5, 0.5);
            let sim = model.sim(i, k.item) * trust;
            if k.weight > 0.0 {
                near_good = near_good.max(sim);
                if let (Some(a), Some(b)) = (sense, &k.sense) {
                    sense_near = sense_near.max(inner(a, b) * trust);
                }
            } else {
                near_bad = near_bad.max(sim);
            }
        }
        let recent: f32 = self.recent.iter().filter(|k| **k != i).map(|k| model.sim(i, *k)).sum();
        let mut genres = (0.0, 0.0);
        for (f, _) in model.vectors[i as usize].iter().filter(|(f, _)| model.features[*f as usize].field == Field::Genre) {
            genres = (genres.0 + f32::from(u8::from(!self.genres.contains(f))), genres.1 + 1.0);
        }

        let kind = form(it);
        let year_now = 1970.0 + self.now as f32 / (365.25 * DAY as f32);
        let age = it.year.map(|y| (year_now - y as f32).clamp(0.0, 100.0));
        let hour = (self.now.rem_euclid(DAY)) as f32 / 3600.0 * std::f32::consts::TAU / 24.0;
        // 1 января 1970 года — четверг
        let weekday = (self.now.div_euclid(DAY) + 3).rem_euclid(7);
        let flag = |b: bool| f32::from(u8::from(b));
        let own_of = |good: bool| if (own > 0.0) == good { own.abs() } else { 0.0 };
        let known_rating = rating(it);
        let out: [f32; WIDTH] = [
            fit,
            fields[0],
            fields[1],
            fields[2],
            fields[3],
            fields[4],
            fields[5],
            fields[6],
            fields[7],
            near_good,
            near_bad,
            recent / self.recent.len().max(1) as f32,
            if genres.1 > 0.0 { genres.0 / genres.1 } else { 0.0 },
            flag(sense.is_some()),
            sense.map_or(0.0, |v| self.good.cos(v, own_of(true))),
            sense.map_or(0.0, |v| self.bad.cos(v, own_of(false))),
            sense_near,
            model.quality[i as usize],
            known_rating.map_or(0.0, |r| (r - 6.5) / 2.0),
            (it.votes as f32).ln_1p() / 8.0,
            age.map_or(0.0, |a| a / 10.0),
            flag(age.is_some_and(|a| a < 1.5)),
            it.year.zip(self.year).map_or(0.0, |(y, m)| (y as f32 - m) / 10.0),
            hours(it).unwrap_or(1.5),
            hours(it).zip(self.lengths[kind]).map_or(0.0, |(h, m)| h - m),
            flag(it.kind == MediaKind::Movie),
            flag(it.anime),
            flag(it.added_at_unix > 0 && (0..30 * DAY).contains(&(self.now - it.added_at_unix))),
            flag(self.listed.contains(&i)),
            self.form_share[kind],
            self.form_finish[kind],
            self.finish_rate,
            self.like_rate,
            self.drop_rate,
            (self.signals as f32).ln_1p(),
            self.pause,
            hour.sin(),
            hour.cos(),
            flag(weekday >= 5),
        ];
        Some(Features(out.map(|x| if x.is_finite() { x } else { 0.0 })))
    }

    /// Оценка по правилам — то, с чем сеть сравнивается: близость ко вкусу, немного качества и смысл описаний. Меняется
    /// формула подбора — меняется и эта, иначе «точнее правил» будет не о тех правилах.
    pub fn rule(&self, world: &World, id: Uuid) -> Option<f32> {
        self.features(world, id).map(|f| self.rule_of(&f))
    }

    pub(crate) fn rule_of(&self, Features(f): &Features) -> f32 {
        let at = |name: &str| NAMES.iter().position(|n| *n == name).map_or(0.0, |i| f[i]);
        let sense = 0.5 * at("sense_near") + 0.5 * at("sense_good") - 0.5 * at("sense_bad").max(0.0);
        // Пока о человеке ничего не известно, решает качество
        let lift = if self.weights.is_empty() { 1.0 } else { 0.12 };
        at("fit") + lift * at("quality") + 0.3 * sense
    }

    /// Близость ко вкусу, целиком и по граням. Сам тайтл из вкуса вычтен.
    fn fit(&self, model: &Model, i: u32) -> (f32, [f32; 8]) {
        let v = &model.vectors[i as usize];
        let own = self.weights.get(&i).copied().unwrap_or(0.0);
        let mut fields = [0f32; 8];
        let mut along = 0.0;
        for (f, x) in v {
            let t = self.taste.get(f).copied().unwrap_or(0.0);
            along += t * x;
            fields[model.features[*f as usize].field as usize] += (t - own * x) * x;
        }
        let len = (self.len2 - 2.0 * own * along + own * own * dot(v, v)).max(0.0).sqrt();
        if len < 1e-3 {
            return (0.0, [0.0; 8]);
        }
        fields.iter_mut().for_each(|x| *x /= len);
        (fields.iter().sum(), fields)
    }
}

#[derive(Default, Clone, Copy)]
struct Rate {
    yes: f32,
    all: f32,
}

impl Rate {
    fn add(&mut self, yes: bool) {
        self.yes += f32::from(u8::from(yes));
        self.all += 1.0;
    }

    /// Доля; пока примеров мало — ближе к `usual`.
    fn share(self, usual: f32) -> f32 {
        (self.yes + 4.0 * usual) / (self.all + 4.0)
    }
}

/// Фильм, сериал, аниме: привычки к ним у людей разные.
fn form(it: &crate::Item) -> usize {
    match (it.anime, it.kind) {
        (true, _) => 2,
        (false, MediaKind::Series) => 1,
        (false, MediaKind::Movie) => 0,
    }
}

fn hours(it: &crate::Item) -> Option<f32> {
    it.runtime_ms.filter(|ms| *ms > 0).map(|ms| (ms as f32 / 3_600_000.0).min(6.0))
}

fn ln_days(sec: i64) -> f32 {
    (sec.max(0) as f32 / DAY as f32).ln_1p()
}

/// Скалярное произведение восьмёрками: так компилятор считает его векторными командами.
fn inner(a: &[f32], b: &[f32]) -> f32 {
    let (a8, a1) = a.as_chunks::<8>();
    let (b8, b1) = b.as_chunks::<8>();
    let mut sum = [0f32; 8];
    for (x, y) in a8.iter().zip(b8) {
        for k in 0..8 {
            sum[k] += x[k] * y[k];
        }
    }
    sum.iter().sum::<f32>() + a1.iter().zip(b1).map(|(x, y)| x * y).sum::<f32>()
}
