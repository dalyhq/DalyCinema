//! Учёба и экзамен: сеть учится на прошлом, проверяется на том, что было позже, и включается, только если точнее правил.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::{
    Net, Own, Past, Person, World,
    features::Features,
    history::{DAY, Row},
    net::sigmoid,
    rng::Rng,
    train::{Lesson, rate, train},
};

/// Столько исходов нужно, чтобы сеть могла включиться
pub const ENOUGH: usize = 300;
/// А с этого числа есть смысл хотя бы попробовать: в управлении видно, как она догоняет правила
const TRY: usize = 100;
/// Старше не берём: вкусы меняются, а время идёт на каждую строку
const MOST: usize = 20_000;
/// Последняя часть строк — для проверки
const HELD: f64 = 0.2;
/// Меньше стольких «да» или «нет» — предсказание не проверить
const EACH: usize = 8;
/// Договорились о 90 %, но экзамен повторяется каждую неделю: при 0,9 на чистом шуме за год хоть раз включались 8 сетей из
/// 20, при 0,95 — 3, а настоящие закономерности почти не страдают (сводка `year_of_nights` в тестах)
const SURE: f64 = 0.95;
const RESAMPLES: usize = 500;
/// Насколько слабее обычной строка «видел и не открыл»
const WEAK: f32 = 0.2;

/// Оценки на отложенной части. AUC — как часто из двух тайтлов одного человека выше стоит тот, что он досмотрел или
/// оценил: 0,5 — наугад, 1 — всегда. У непроверенного предсказания — `None`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Scores {
    /// Среднее по проверенным
    pub auc: f64,
    pub logloss: f64,
    pub finish: Option<f64>,
    pub like: Option<f64>,
    pub drop: Option<f64>,
}

/// Кто решает дальше.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Новая сеть
    New,
    /// Прежняя сеть: она всё ещё точнее правил, а новая — не точнее её
    Current,
    /// Одни правила
    Rules,
}

/// Чем кончилась учёба.
pub struct Study {
    /// Сколько исходов известно
    pub rows: usize,
    /// Сколько из них — для проверки
    pub held: usize,
    /// Строк так мало, что учить не стали, — `None`
    pub net: Option<Net>,
    pub network: Scores,
    pub rules: Scores,
    /// Уверенность, что сеть точнее правил, 0…1
    pub confidence: f64,
    /// Одна на всех и с поправкой для каждого ([`Own`]): что из этого точнее, то и включается
    pub common: Scores,
    pub own: Scores,
    pub verdict: Verdict,
    /// Почему новая сеть не включена
    pub note: Option<String>,
}

/// Сколько исходов известно к моменту `now_unix`: досмотрел, бросил, оценил.
pub fn count(people: &[Past], now_unix: i64) -> usize {
    people.iter().map(|p| p.rows(now_unix).iter().filter(|r| !r.weak).count()).sum()
}

/// Чего не хватает, пока исходов меньше [`ENOUGH`].
pub fn shortage(rows: usize) -> Option<String> {
    (rows < ENOUGH).then(|| {
        format!("Пока мало данных: известно исходов — {rows}, нужно {ENOUGH}. Исход — это досмотренный, брошенный или оценённый тайтл")
    })
}

pub(crate) struct Case {
    person: usize,
    pub row: Row,
    pub features: Features,
    rule: f32,
}

/// Признаки строк: каждая — по тому, что человек сделал до неё.
pub(crate) fn cases(world: &World, people: &[Past], rows: Vec<(usize, Row)>) -> Vec<Case> {
    let mut last: Option<(usize, i64, Person)> = None;
    let mut out = Vec::with_capacity(rows.len());
    for (person, row) in rows {
        let fresh = !matches!(&last, Some((p, at, _)) if (*p, *at) == (person, row.at_unix));
        if fresh {
            last = Some((person, row.at_unix, Person::new(world, &people[person], row.at_unix)));
        }
        if let Some((_, _, who)) = &last
            && let Some(features) = who.features(world, row.item)
        {
            let rule = who.rule_of(&features);
            out.push(Case { person, row, features, rule });
        }
    }
    out
}

/// Учит сеть на действиях людей и решает, включать ли её. `current` — та, что работает сейчас.
pub fn study(world: &World, people: &[Past], now_unix: i64, current: Option<&Net>, seed: u64) -> Study {
    let gather = |until: i64| {
        let mut rows: Vec<(usize, Row)> =
            people.iter().enumerate().flat_map(|(p, past)| past.rows(until).into_iter().map(move |r| (p, r))).collect();
        rows.retain(|(_, r)| world.model.index.contains_key(&r.item));
        rows.sort_by_key(|(p, r)| (r.at_unix, *p, r.item));
        rows.drain(..rows.len().saturating_sub(MOST));
        rows
    };
    let mut all = gather(now_unix);
    all.retain(|(_, r)| !r.weak);
    let rows = all.len();
    let mut out = Study {
        rows,
        held: 0,
        net: None,
        network: Scores::default(),
        rules: Scores::default(),
        confidence: 0.0,
        common: Scores::default(),
        own: Scores::default(),
        verdict: Verdict::Rules,
        note: shortage(rows),
    };
    if rows < TRY {
        return out;
    }

    // Учёба знает только то, что было известно к началу проверочной части: и признаки, и исходы
    let cut = all[(rows as f64 * (1.0 - HELD)) as usize].1.at_unix;
    let mut early = gather(cut);
    early.retain(|(_, r)| r.at_unix < cut);
    all.retain(|(_, r)| r.at_unix >= cut);
    let (early, held) = (cases(world, people, early), cases(world, people, all));
    out.held = held.len();
    let lesson = |c: &Case| Lesson {
        features: c.features,
        labels: c.row.labels,
        weight: freshness(cut - c.row.at_unix) * if c.row.weak { WEAK } else { 1.0 },
    };
    let lessons: Vec<Lesson> = early.iter().map(lesson).collect();
    if lessons.len() < TRY / 2 {
        out.note =
            out.note.or_else(|| Some("Почти все исходы — за последние недели, учиться пока не на чем: нужно ещё немного времени".into()));
        return out;
    }

    // Предсказание, которое не на чем выучить или проверить, молчит
    let both = |cases: &[Case], h: usize| {
        let of = |yes: bool| cases.iter().filter(|c| !c.row.weak && c.row.labels[h] == Some(yes)).count();
        of(true) >= EACH && of(false) >= EACH
    };
    let tested = [0, 1, 2].map(|h| both(&early, h) && both(&held, h));
    let exam = Exam::new(&held, tested);
    let mut net = train(&lessons, seed);
    for h in (0..3).filter(|h| !tested[*h]) {
        net.hush(h, rate(&lessons, h));
    }

    let rules = by_rules(&early, &lessons, &held);
    let features: Vec<Features> = held.iter().map(|c| c.features).collect();
    // Поправка для каждого — тоже только за дело: точнее общей сети с той же уверенностью
    let common = net.odds(&features);
    let own = each_own(&net, &early, &lessons, &held);
    (out.common, out.own) = (exam.scores(&common), exam.scores(&own));
    net.personal = exam.confidence(&own, &common, seed) >= SURE && out.own.auc > out.common.auc && out.own.logloss <= out.common.logloss;
    let odds = if net.personal { own } else { common };
    out.network = exam.scores(&odds);
    out.rules = exam.scores(&rules);
    out.confidence = exam.confidence(&odds, &rules, seed);
    let old = current.map(|c| exam.scores(&if c.personal { each_own(c, &early, &lessons, &held) } else { c.odds(&features) }));

    let sound = net.check().is_ok();
    out.net = sound.then_some(net);
    if out.note.is_none() {
        out.note = if !tested.contains(&true) {
            Some("Исходы слишком одинаковые: нужны и досмотренные, и брошенные тайтлы, и отметки «не понравилось»".into())
        } else if !sound {
            Some("Обучение не удалось: веса получились негодными".into())
        } else {
            verdict_note(&out.network, &out.rules, out.confidence)
        };
    }
    // Работающая сеть остаётся, пока сама точнее правил на свежих данных
    let old_good = rows >= ENOUGH && old.is_some_and(|s| s.auc > out.rules.auc && s.logloss <= out.rules.logloss);
    out.verdict = match (&out.note, old) {
        (None, Some(s)) if old_good && s.auc > out.network.auc => {
            out.note = Some(format!("Прежняя версия точнее: {} против {}", ru(s.auc), ru(out.network.auc)));
            Verdict::Current
        }
        (None, _) => Verdict::New,
        _ if old_good => Verdict::Current,
        _ => Verdict::Rules,
    };
    out
}

fn verdict_note(network: &Scores, rules: &Scores, sure: f64) -> Option<String> {
    if network.auc <= rules.auc {
        Some(format!("Правила пока точнее: {} против {} у сети", ru(rules.auc), ru(network.auc)))
    } else if sure < SURE {
        Some(format!(
            "Сеть точнее правил ({} против {}), но это может быть случайностью: уверенность {} %, нужно {} %. Поможет больше просмотров и оценок",
            ru(network.auc),
            ru(rules.auc),
            (sure * 100.0).floor(),
            SURE * 100.0
        ))
    } else if network.logloss > rules.logloss {
        Some("Порядок сеть угадывает лучше правил, но ошибается в вероятностях. Поможет больше просмотров и оценок".into())
    } else {
        None
    }
}

fn ru(x: f64) -> String {
    format!("{x:.2}").replace('.', ",")
}

/// Вес строки вдвое меньше за каждый год, но не ниже десятой доли.
pub(crate) fn freshness(age: i64) -> f32 {
    0.5f32.powf(age.max(0) as f32 / (365 * DAY) as f32).max(0.1)
}

/// Вероятности с поправкой: у каждого она выучена на его же прошлом.
fn each_own(net: &Net, early: &[Case], lessons: &[Lesson], held: &[Case]) -> Vec<[f32; 3]> {
    let mut known: HashMap<usize, Vec<Lesson>> = HashMap::new();
    for (c, l) in early.iter().zip(lessons).filter(|(c, _)| !c.row.weak) {
        known.entry(c.person).or_default().push(l.clone());
    }
    let own: HashMap<usize, Own> = known.into_iter().map(|(p, l)| (p, Own::fit(net, &l))).collect();
    held.iter().map(|c| net.with(own.get(&c.person), &c.features)).collect()
}

/// Вероятности по одним правилам: их оценка, откалиброванная на обучающей части.
fn by_rules(early: &[Case], lessons: &[Lesson], held: &[Case]) -> Vec<[f32; 3]> {
    let lines = [0, 1, 2].map(|h| {
        let known: Vec<(f64, f64, f64)> = early
            .iter()
            .zip(lessons)
            .filter(|(c, _)| !c.row.weak)
            .filter_map(|(c, l)| Some((f64::from(c.rule), f64::from(u8::from(c.row.labels[h]?)), f64::from(l.weight))))
            .collect();
        Line::fit(&known)
    });
    held.iter().map(|c| lines.map(|l| l.at(c.rule))).collect()
}

/// Логистическая регрессия по одному числу.
#[derive(Clone, Copy)]
struct Line {
    a: f64,
    b: f64,
    mean: f64,
    spread: f64,
}

impl Line {
    /// Метод Ньютона по тройкам «оценка, исход, вес».
    fn fit(known: &[(f64, f64, f64)]) -> Self {
        let all = known.iter().map(|k| k.2).sum::<f64>().max(1e-9);
        let mean = known.iter().map(|k| k.0 * k.2).sum::<f64>() / all;
        let spread = (known.iter().map(|k| (k.0 - mean).powi(2) * k.2).sum::<f64>() / all).sqrt().max(1e-6);
        let yes = (known.iter().map(|k| k.1 * k.2).sum::<f64>() + 0.5) / (all + 1.0);
        let (mut a, mut b) = (0.0, (yes / (1.0 - yes)).ln());
        for _ in 0..30 {
            let (mut ga, mut gb, mut aa, mut ab, mut bb) = (0.01 * a, 0.0, 0.01, 0.0, 1e-6);
            for (x, y, w) in known {
                let x = (x - mean) / spread;
                let p = 1.0 / (1.0 + (-(a * x + b)).exp());
                ga += w * (p - y) * x;
                gb += w * (p - y);
                let c = w * p * (1.0 - p);
                aa += c * x * x;
                ab += c * x;
                bb += c;
            }
            let det = aa * bb - ab * ab;
            if det.abs() < 1e-12 {
                break;
            }
            a -= (bb * ga - ab * gb) / det;
            b -= (aa * gb - ab * ga) / det;
        }
        if a.is_finite() && b.is_finite() { Self { a, b, mean, spread } } else { Self { a: 0.0, b: 0.0, mean, spread } }
    }

    fn at(self, x: f32) -> f32 {
        sigmoid((self.a * (f64::from(x) - self.mean) / self.spread + self.b) as f32)
    }
}

/// Отложенная часть: сравнивает порядок внутри каждого человека.
///
/// Между людьми не сравниваем: один досматривает всё, другой — ничего, и угадать это легко, а выбрать фильм не поможет.
struct Exam<'a> {
    held: &'a [Case],
    tested: [bool; 3],
    /// Строка → её группа: человек и неделя. Просмотры одной недели зависят друг от друга
    group: Vec<usize>,
    groups: usize,
}

impl<'a> Exam<'a> {
    fn new(held: &'a [Case], tested: [bool; 3]) -> Self {
        let mut ids = HashMap::new();
        let group = held
            .iter()
            .map(|c| {
                let next = ids.len();
                *ids.entry((c.person, c.row.at_unix.div_euclid(7 * DAY))).or_insert(next)
            })
            .collect();
        Self { held, tested, group, groups: ids.len() }
    }

    /// Строки с известным исходом: по людям, внутри — по возрастанию оценки.
    fn ranked(&self, odds: &[[f32; 3]], head: usize) -> Vec<usize> {
        let mut order: Vec<usize> = (0..self.held.len()).filter(|i| self.held[*i].row.labels[head].is_some()).collect();
        order.sort_by(|a, b| (self.held[*a].person.cmp(&self.held[*b].person)).then(odds[*a][head].total_cmp(&odds[*b][head])));
        order
    }

    /// Доля верно расставленных пар; `times` — сколько раз каждая группа попала в выборку.
    fn auc(&self, odds: &[[f32; 3]], head: usize, order: &[usize], times: &[f64]) -> Option<f64> {
        let (mut right, mut pairs) = (0.0, 0.0);
        for one in order.chunk_by(|a, b| self.held[*a].person == self.held[*b].person) {
            let (mut no, mut yes) = (0.0, 0.0);
            for same in one.chunk_by(|a, b| odds[*a][head] == odds[*b][head]) {
                let (mut n, mut y) = (0.0, 0.0);
                for i in same {
                    let w = times[self.group[*i]];
                    if self.held[*i].row.labels[head] == Some(true) { y += w } else { n += w }
                }
                right += y * (no + n / 2.0);
                no += n;
                yes += y;
            }
            pairs += no * yes;
        }
        (pairs > 0.0).then(|| right / pairs)
    }

    fn logloss(&self, odds: &[[f32; 3]], head: usize) -> f64 {
        let known = self.held.iter().zip(odds).filter_map(|(c, o)| Some((c.row.labels[head]?, f64::from(o[head]))));
        let (sum, n) = known.fold((0.0, 0.0), |(sum, n), (yes, p)| (sum - (if yes { p } else { 1.0 - p }).max(1e-6).ln(), n + 1.0));
        sum / f64::max(n, 1.0)
    }

    fn scores(&self, odds: &[[f32; 3]]) -> Scores {
        let whole = vec![1.0; self.groups];
        let aucs = [0, 1, 2].map(|h| self.tested[h].then(|| self.auc(odds, h, &self.ranked(odds, h), &whole)).flatten());
        let losses: Vec<f64> = (0..3).filter(|h| self.tested[*h]).map(|h| self.logloss(odds, h)).collect();
        Scores {
            auc: average(&aucs).unwrap_or(0.5),
            logloss: losses.iter().sum::<f64>() / losses.len().max(1) as f64,
            finish: aucs[0],
            like: aucs[1],
            drop: aucs[2],
        }
    }

    /// Бутстреп по группам: в какой доле случайных выборок `a` точнее `b`.
    fn confidence(&self, a: &[[f32; 3]], b: &[[f32; 3]], seed: u64) -> f64 {
        if self.groups < 2 {
            return 0.0;
        }
        let order = [a, b].map(|o| [0, 1, 2].map(|h| self.ranked(o, h)));
        let mut rng = Rng::new(seed ^ 0xb007);
        let mut wins = 0.0;
        for _ in 0..RESAMPLES {
            let mut times = vec![0.0; self.groups];
            (0..self.groups).for_each(|_| times[rng.below(self.groups)] += 1.0);
            let mean = |odds: &[[f32; 3]], order: &[Vec<usize>; 3]| {
                average(&[0, 1, 2].map(|h| self.tested[h].then(|| self.auc(odds, h, &order[h], &times)).flatten()))
            };
            // Выборка, где сравнивать нечего, — не победа
            if let (Some(x), Some(y)) = (mean(a, &order[0]), mean(b, &order[1])) {
                wins += if x > y { 1.0 } else { 0.0 };
            }
        }
        wins / RESAMPLES as f64
    }
}

fn average(list: &[Option<f64>]) -> Option<f64> {
    let known: Vec<f64> = list.iter().flatten().copied().collect();
    (!known.is_empty()).then(|| known.iter().sum::<f64>() / known.len() as f64)
}
