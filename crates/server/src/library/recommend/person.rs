//! Человек в мире кино: насколько ему подходит каждый тайтл и почему.
//!
//! Оценка — сумма трёх слагаемых: близость по признакам, близость по смыслу описаний и качество. Причина на карточке берётся
//! из самого весомого из них, а проценты — только если на его же любимых тайтлах видно, что оценка умеет их узнавать.

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
};

use dalycinema_taste::{Net, Own, Past, Person as Habits, Profile, Role, Signal, SignalKind, Why, World as Known};
use uuid::Uuid;

use super::{Entry, Facet, Key, Said, Scope, World, shelves::Made};
use crate::{
    library::{taste, themes},
    metadata::Hit,
    say::Lang,
};

/// Столько весят качество и смысл рядом с близостью по признакам. Те же числа — в `Person::rule` сети вкуса.
const QUALITY: f32 = 0.12;
const SENSE: f32 = 0.3;
/// Пока о человеке ничего не известно, решает качество
const QUALITY_ALONE: f32 = 1.0;
/// Столько самых весомых тайтлов сравниваются с каждым кандидатом по смыслу
const SOURCES: usize = 40;
/// Столько лучших по правилам переоценивает сеть
const FOR_NETWORK: usize = 600;
/// Насколько слово сети весомо против правил
const NETWORK: f32 = 0.7;
/// Выключенная грань почти не сближает
const MUTED: f32 = 0.12;

pub struct Source {
    pub at: usize,
    pub weight: f32,
    /// Сказал сам, а не просто досмотрел
    pub said: bool,
}

/// Почему тайтл здесь. Числа — места в мире.
#[derive(Clone, Debug, PartialEq)]
pub enum Reason {
    Liked(usize),
    Watched(usize),
    /// Близок смысл описаний
    Sense(usize),
    Genre(String),
    Theme(String),
    Director(String),
    Person(String),
    Studio(String),
    Rating(f32),
    /// Не его обычные жанры, но оценка высокая
    Fresh(f32),
    /// Нравилось больше года назад
    Again,
    /// Слова запроса, которые нашлись
    Words(Vec<String>),
    /// Близко к запросу по смыслу
    Close,
}

pub struct Facts {
    pub signals: Vec<Signal>,
    /// Виденное и отвергнутое из своего
    pub seen: HashSet<Uuid>,
    pub(super) said: Said,
    /// Свои тайтлы, открытые человеку
    pub open: HashSet<Uuid>,
    pub age: Option<i32>,
    pub now: i64,
    pub net: Option<(Arc<Net>, Past)>,
}

pub struct Person {
    /// Оценка каждого тайтла мира, по порядку
    pub scores: Vec<f32>,
    fits: Vec<f32>,
    /// Самый близкий по смыслу из понравившегося и насколько
    near: Vec<(f32, usize)>,
    pub profile: Profile,
    pub signals: Vec<Signal>,
    /// Понравившееся, самое весомое первым
    pub good: Vec<Source>,
    /// Советовать не нужно: видел или отверг
    pub known: HashSet<usize>,
    /// Не показывать нигде, кроме поиска; и то, чего в мире нет
    refused: HashSet<usize>,
    refused_keys: HashSet<Key>,
    pub open: Vec<bool>,
    pub muted: HashSet<String>,
    /// Во скольких понравившихся есть человек и чем он там занят
    pub people: HashMap<String, (Role, usize)>,
    /// Вес грани среди понравившегося, 0…1
    pub shares: HashMap<String, f32>,
    /// Доли жанров, в сумме единица, без выключенных
    pub mix: HashMap<String, f32>,
    /// Оценка, с которой нравится каждый второй, и обычная
    sure: Option<(f32, f32)>,
    pub now: i64,
    pub(super) shelves: Mutex<HashMap<Scope, Arc<Vec<Made>>>>,
}

impl Person {
    pub(super) fn new(w: &World, f: Facts) -> Self {
        let mut signals = f.signals;
        let open: Vec<bool> = w
            .entries
            .iter()
            .map(|e| if e.own { f.open.contains(&e.id) } else { f.age.is_none_or(|limit| e.age.is_some_and(|a| a <= limit)) })
            .collect();
        let mut known: HashSet<usize> = f.seen.iter().filter_map(|id| w.by_id(*id)).collect();
        let (mut refused, mut refused_keys) = (HashSet::new(), HashSet::new());
        refused.extend(signals.iter().filter(|s| bad(s.kind)).filter_map(|s| w.by_id(s.item)));
        for (key, value, at) in f.said.answers {
            let kind = taste::answer(&value);
            let place = w.at(&key);
            if let Some(i) = place {
                // Ответы о своём уже среди сигналов
                if !w.entries[i].own {
                    signals.push(Signal { item: w.entries[i].id, kind, at_unix: at.timestamp() });
                }
                if value != "more" {
                    known.insert(i);
                }
                refused.extend(bad(kind).then_some(i));
            }
            if bad(kind) {
                refused_keys.insert(key);
            }
        }

        let weights = w.model.weights(&signals, f.now);
        let said: HashSet<Uuid> = signals.iter().filter(|s| s.kind.opinion() == Some(true)).map(|s| s.item).collect();
        let source =
            |x: &(u32, f32, bool)| Source { at: x.0 as usize, weight: x.1, said: x.2 && said.contains(&w.entries[x.0 as usize].id) };
        let sorted = |mut list: Vec<Source>| {
            list.sort_by(|a, b| b.weight.abs().total_cmp(&a.weight.abs()).then(a.at.cmp(&b.at)));
            list
        };
        let good = sorted(weights.iter().filter(|x| x.1 > 0.0).map(source).collect());
        let hated = sorted(weights.iter().filter(|x| x.1 < 0.0).map(source).collect());

        let total: f32 = good.iter().map(|s| s.weight).sum::<f32>().max(f32::EPSILON);
        let (mut people, mut shares) = (HashMap::new(), HashMap::new());
        for s in &good {
            let e = &w.entries[s.at];
            let own: HashSet<String> = e.facets().into_iter().map(|(f, n)| f.key(n)).collect();
            own.into_iter().for_each(|k| *shares.entry(k).or_default() += s.weight / total);
            let mut met = HashSet::new();
            for (name, role) in e.people.iter().filter(|p| p.1 != Role::Other) {
                if met.insert(name) {
                    people.entry(name.clone()).or_insert((*role, 0)).1 += 1;
                }
            }
        }

        let profile = w.model.profile(&signals, f.now);
        let muted: HashSet<String> = f.said.muted.into_iter().collect();
        let mut mix: HashMap<String, f32> = HashMap::new();
        for s in &good {
            let genres = &w.entries[s.at].hit.genres;
            let part = s.weight / total / genres.len().max(1) as f32;
            genres.iter().filter(|g| !muted.contains(&Facet::Genre.key(g))).for_each(|g| *mix.entry(g.to_lowercase()).or_default() += part);
        }
        let sense = Sense::new(w, &good, &hated);
        let rule = Rule::new(w, &profile, &muted);
        let (mut near, mut scores) = (Vec::with_capacity(w.entries.len()), Vec::with_capacity(w.entries.len()));
        for (i, fit) in rule.fits.iter().enumerate() {
            near.push(sense.nearest(i));
            scores.push(rule.score(i, *fit, sense.of(w, i, None)));
        }
        let mut p = Self {
            scores,
            fits: rule.fits.clone(),
            near,
            profile,
            good,
            known,
            refused,
            refused_keys,
            open,
            people,
            shares,
            mix,
            sure: None,
            now: f.now,
            shelves: Mutex::default(),
            signals,
            muted: HashSet::new(),
        };
        p.sure = p.calibrate(w, &sense, &rule);
        p.muted = muted.clone();
        // Кто ещё ничего не сделал, тому — общее хорошее, а не привычки остальных
        if let Some((net, past)) = f.net.filter(|_| !p.signals.is_empty()) {
            p.ask(w, &net, &past);
        }
        p
    }

    /// Сколько тайтлов человек так или иначе оценил.
    pub fn count(&self) -> usize {
        self.signals.iter().map(|s| s.item).collect::<HashSet<_>>().len()
    }

    /// Сеть вкуса поправляет порядок лучших: она знает привычки, которых в правилах нет.
    fn ask(&mut self, w: &World, net: &Net, past: &Past) {
        let mut best: Vec<usize> = (0..self.scores.len()).filter(|i| self.may(*i)).collect();
        best.sort_by(|a, b| self.scores[*b].total_cmp(&self.scores[*a]).then(a.cmp(b)));
        best.truncate(FOR_NETWORK);
        let world = Known { model: w.model.clone(), meanings: w.meanings.clone() };
        let habits = Habits::new(&world, past, self.now);
        let (at, features): (Vec<usize>, Vec<_>) =
            best.into_iter().filter_map(|i| Some((i, habits.features(&world, w.entries[i].id)?))).unzip();
        // Сеть одна на всех, поправка — своя: учится на его же ответах, если на экзамене с ней точнее
        let own = net.personal().then(|| Own::of(net, &world, past, self.now)).flatten();
        let odds: Vec<f32> = net.score(&features, own.as_ref()).iter().map(dalycinema_taste::Odds::value).collect();
        let rules: Vec<f32> = at.iter().map(|i| self.scores[*i]).collect();
        let ((mean, spread), (_, wide)) = (normal(&odds), normal(&rules));
        if spread > 1e-4 {
            at.iter().zip(&odds).for_each(|(i, v)| self.scores[*i] += NETWORK * wide * (v - mean) / spread);
        }
    }

    /// Умеет ли оценка узнавать то, что человеку нравится: каждый любимый тайтл оценивается так, будто о нём ещё не знают.
    fn calibrate(&self, w: &World, sense: &Sense, rule: &Rule) -> Option<(f32, f32)> {
        const TRIES: usize = 16;
        const ENOUGH: usize = 6;
        /// Доля пар «любимое — случайное», где любимое оценено выше
        const SURE: f32 = 0.72;
        let tried: Vec<&Source> = self.good.iter().filter(|s| s.weight >= 0.3).take(TRIES).collect();
        if tried.len() < ENOUGH {
            return None;
        }
        let mut loved: Vec<f32> = tried
            .iter()
            .map(|s| {
                let id = w.entries[s.at].id;
                let rest: Vec<Signal> = self.signals.iter().filter(|x| x.item != id).copied().collect();
                let fit = w.model.fits(&w.model.profile(&rest, self.now))[s.at].fit;
                rule.score(s.at, fit, sense.of(w, s.at, Some(s)))
            })
            .collect();
        let all: Vec<usize> = (0..self.scores.len()).filter(|i| self.may(*i)).collect();
        let step = all.len() / 500 + 1;
        let mut usual: Vec<f32> = all.iter().step_by(step).map(|i| self.scores[*i]).collect();
        if usual.len() < 30 {
            return None;
        }
        let wins: usize = loved.iter().map(|l| usual.iter().filter(|u| l > u).count()).sum();
        if (wins as f32) < SURE * (loved.len() * usual.len()) as f32 {
            return None;
        }
        loved.sort_by(f32::total_cmp);
        usual.sort_by(f32::total_cmp);
        let (loved, usual) = (loved[loved.len() / 2], usual[usual.len() / 2]);
        (loved > usual).then_some((loved, usual))
    }

    /// 0…100: обычный тайтл — около сорока, каким бывает любимое — около восьмидесяти пяти.
    pub fn matches(&self, i: usize) -> Option<u8> {
        let (loved, usual) = self.sure?;
        let share = (self.scores[i] - usual) / (loved - usual);
        Some((40.0 + 45.0 * share).clamp(1.0, 99.0) as u8)
    }

    /// Можно ли советовать: открыто, не видел и не отвергал.
    pub fn may(&self, i: usize) -> bool {
        self.open[i] && !self.known.contains(&i)
    }
    /// Человек просил этого не показывать.
    pub fn refuses(&self, w: &World, h: &Hit) -> bool {
        self.refused_keys.contains(&Key::of(h)) || w.find(h).is_some_and(|i| self.refused.contains(&i))
    }
    /// Доля жанра среди понравившегося.
    pub fn share(&self, f: Facet, name: &str) -> f32 {
        self.shares.get(&f.key(name)).copied().unwrap_or(0.0)
    }
    /// Ни одного из привычных жанров.
    pub fn unusual(&self, e: &Entry) -> bool {
        !e.hit.genres.is_empty() && e.hit.genres.iter().all(|g| self.share(Facet::Genre, g) < 0.12)
    }

    /// Самое весомое слагаемое словами. Скрытое от человека не называем и здесь.
    pub fn reason(&self, w: &World, i: usize) -> Option<Reason> {
        let e = &w.entries[i];
        let (near, by) = self.near[i];
        let named = |at: usize| self.open[at] && at != i;
        if SENSE * near > self.fits[i] && near >= 0.35 && named(by) {
            return Some(Reason::Sense(by));
        }
        if self.fits[i] > 0.02 {
            // Общий режиссёр — самый редкий и потому самый весомый признак
            let director = e.people.iter().filter(|p| p.1 == Role::Director).find(|p| self.people.get(&p.0).is_some_and(|c| c.1 > 1));
            if let Some((name, _)) = director {
                return Some(Reason::Director(name.clone()));
            }
            let why = w.model.why(&self.profile, e.id);
            let said = |id: &Uuid| w.by_id(*id).filter(|at| named(*at));
            match why {
                Some(Why::BecauseLiked(id)) => {
                    if let Some(at) = said(&id) {
                        // Пересмотренное — ещё не «понравилось»
                        let liked = self.good.iter().any(|s| s.at == at && s.said);
                        return Some(if liked { Reason::Liked(at) } else { Reason::Watched(at) });
                    }
                }
                Some(Why::BecauseWatched(id)) => {
                    if let Some(at) = said(&id) {
                        return Some(Reason::Watched(at));
                    }
                }
                Some(Why::Person(name)) if self.people.contains_key(&name) => return Some(Reason::Person(name)),
                Some(Why::Studio(name)) if self.share(Facet::Studio, &name) > 0.0 && !self.is_muted(Facet::Studio, &name) => {
                    return Some(Reason::Studio(name));
                }
                _ => {}
            }
            if let Some(r) = self.shared(w, e) {
                return Some(r);
            }
        }
        e.hit.rating.filter(|r| *r >= 7.0 && e.hit.votes >= 50).map(Reason::Rating)
    }
    fn is_muted(&self, f: Facet, name: &str) -> bool {
        !self.muted.is_empty() && self.muted.contains(&f.key(name))
    }
    /// Жанр или тема, которые сближают сильнее остальных.
    fn shared(&self, w: &World, e: &Entry) -> Option<Reason> {
        let gain = |f: Facet, n: &str, own: f32| own * self.share(f, n) * w.rare(w.facets.get(&f.key(n)).copied().unwrap_or(1));
        let genres = e.hit.genres.iter().map(|n| (gain(Facet::Genre, n, 1.0), Reason::Genre(n.clone())));
        let themes = e.keywords.iter().filter(|n| themes::theme(n, Lang::RU).is_some());
        let themes = themes.map(|n| (gain(Facet::Theme, n, 0.8), Reason::Theme(n.clone())));
        genres
            .chain(themes)
            .filter(|(g, r)| {
                *g > 0.05
                    && match r {
                        Reason::Genre(n) => !self.is_muted(Facet::Genre, n),
                        Reason::Theme(n) => !self.is_muted(Facet::Theme, n),
                        _ => true,
                    }
            })
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .map(|x| x.1)
    }
}

fn bad(kind: SignalKind) -> bool {
    kind.opinion() == Some(false)
}

/// Среднее и разброс.
fn normal(v: &[f32]) -> (f32, f32) {
    let n = v.len().max(1) as f32;
    let mean = v.iter().sum::<f32>() / n;
    (mean, (v.iter().map(|x| (x - mean).powi(2)).sum::<f32>() / n).sqrt())
}

/// Правила: близость по признакам, качество и выключенные грани.
struct Rule {
    fits: Vec<f32>,
    quality: Vec<f32>,
    quiet: Vec<bool>,
    lift: f32,
}
impl Rule {
    fn new(w: &World, profile: &Profile, muted: &HashSet<String>) -> Self {
        let quiet = |e: &Entry| !muted.is_empty() && e.facets().into_iter().any(|(f, n)| muted.contains(&f.key(n)));
        let quiet: Vec<bool> = w.entries.iter().map(quiet).collect();
        let (fits, quality): (Vec<f32>, Vec<f32>) = w.model.fits(profile).into_iter().map(|f| (f.fit, f.quality)).unzip();
        let fits = fits.into_iter().zip(&quiet).map(|(f, q)| if *q && f > 0.0 { f * MUTED } else { f }).collect();
        Self { fits, quality, quiet, lift: if profile.is_empty() { QUALITY_ALONE } else { QUALITY } }
    }
    fn score(&self, i: usize, fit: f32, sense: f32) -> f32 {
        let sense = if self.quiet[i] && sense > 0.0 { sense * MUTED } else { sense };
        fit + self.lift * self.quality[i] + SENSE * sense
    }
}

/// Близость по смыслу к понравившемуся и отвергнутому.
struct Sense {
    /// Для каждого источника — сходство со всем миром
    good: Vec<(usize, f32, Vec<f32>)>,
    bad: Vec<(f32, Vec<f32>)>,
    /// Длина взвешенной суммы векторов
    good_long: f32,
    bad_long: f32,
}
impl Sense {
    fn new(w: &World, good: &[Source], bad: &[Source]) -> Self {
        let rows = |list: &[Source]| -> Vec<(usize, f32, Vec<f32>)> {
            list.iter().filter(|s| w.space.has(s.at)).take(SOURCES).map(|s| (s.at, s.weight.abs(), w.space.near(s.at))).collect()
        };
        let long = |rows: &[(usize, f32, Vec<f32>)]| {
            rows.iter().map(|(_, a, near)| rows.iter().map(|(at, b, _)| a * b * near[*at]).sum::<f32>()).sum::<f32>().max(0.0).sqrt()
        };
        let (good, bad) = (rows(good), rows(bad));
        Self { good_long: long(&good), bad_long: long(&bad), good, bad: bad.into_iter().map(|b| (b.1, b.2)).collect() }
    }
    /// Самый близкий из понравившегося.
    fn nearest(&self, i: usize) -> (f32, usize) {
        let trust = |weight: f32| 0.5 + 0.5 * weight.min(1.0);
        let list = self.good.iter().filter(|s| s.0 != i).map(|(at, weight, near)| (near[i] * trust(*weight), *at));
        list.max_by(|a, b| a.0.total_cmp(&b.0)).filter(|x| x.0 > 0.0).unwrap_or((0.0, 0))
    }
    /// `own` — сам тайтл среди понравившегося: себе он не советчик.
    fn of(&self, w: &World, i: usize, own: Option<&Source>) -> f32 {
        if !w.space.has(i) {
            return 0.0;
        }
        let mine = own.map_or(0.0, |s| s.weight);
        let along: f32 = self.good.iter().map(|(_, weight, near)| weight * near[i]).sum();
        let long = (self.good_long.powi(2) - 2.0 * mine * along + mine * mine).max(0.0).sqrt();
        let good = if long > 1e-3 { (along - mine) / long } else { 0.0 };
        let against: f32 = self.bad.iter().map(|(weight, near)| weight * near[i]).sum();
        let bad = if self.bad_long > 1e-3 { against / self.bad_long } else { 0.0 };
        0.5 * self.nearest(i).0 + 0.5 * good - 0.5 * bad.max(0.0)
    }
}

impl Person {
    /// Карточка тайтла. Возраст того, чего на сервере нет, проверен здесь: дальше об этом говорит метка.
    pub fn hit(&self, w: &World, i: usize) -> Hit {
        Hit { certified: self.open[i], ..w.entries[i].hit.clone() }
    }
}
