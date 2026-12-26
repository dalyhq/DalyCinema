//! Что человек делал и когда. Отсюда и вкус на любой прошлый момент, и строки для обучения.

use std::collections::{HashMap, HashSet};

use uuid::Uuid;

use crate::{Signal, SignalKind};

pub(crate) const DAY: i64 = 86_400;
/// Не возвращался столько — уже не вернётся. То же правило, что и у вкуса
const GONE: i64 = 30 * DAY;
/// Досмотрел: титры и последняя серия не в счёт
const FINISHED: f32 = 0.9;
/// Не возвращался и не дошёл до середины — бросил
const DROPPED: f32 = 0.5;
/// Показывали в стольких разных днях, а он не открыл
const IGNORED: u32 = 3;

/// Один сеанс просмотра.
#[derive(Debug, Clone, Copy)]
pub struct Viewing {
    pub item: Uuid,
    /// У фильма — `None`
    pub episode: Option<Uuid>,
    pub from_unix: i64,
    pub to_unix: i64,
    /// Доля фильма или серии за этот сеанс, 0…1
    pub share: f32,
    pub done: bool,
    /// Отметил рукой или журнал стёрт: что смотрел — известно, когда начал — нет. Во вкусе учитывается, сеть на этом не учится
    pub by_hand: bool,
}

/// Тайтл показывали в рекомендациях, а человек его не открыл.
#[derive(Debug, Clone, Copy)]
pub struct Shown {
    pub item: Uuid,
    pub first_unix: i64,
    pub last_unix: i64,
    /// В скольких разных днях
    pub days: u32,
}

/// Всё, что известно о действиях одного человека. Порядок внутри списков не важен.
#[derive(Debug, Clone, Default)]
pub struct Past {
    /// Оценки, список, «больше такого», «не показывать»: [`SignalKind::Liked`], `Disliked`, `Scored`, `Listed`, `Hidden`
    pub marks: Vec<Signal>,
    /// Ответы из знакомства: тридцать сразу и без просмотра. Во вкусе учитываются, сеть на них не учится
    pub answers: Vec<Signal>,
    pub viewings: Vec<Viewing>,
    pub shown: Vec<Shown>,
    /// Сколько серий в сериале. Кого здесь нет — фильм
    pub episodes: HashMap<Uuid, u32>,
}

/// Чем кончилась одна встреча человека с тайтлом. По порядку [`HEADS`](crate::HEADS); `None` — ещё неизвестно.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Row {
    pub item: Uuid,
    /// Момент выбора: признаки считаются по тому, что было до него
    pub at_unix: i64,
    pub labels: [Option<bool>; 3],
    /// Слабый знак (видел и не открыл): учиться можно, проверять по нему нельзя
    pub weak: bool,
}

/// Что стало с тайтлом к какому-то моменту.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Seen {
    pub item: Uuid,
    /// Начало первого настоящего просмотра
    pub first: Option<i64>,
    pub last: i64,
    pub share: f32,
    pub again: bool,
}

impl Seen {
    pub fn finished(&self) -> bool {
        self.share > FINISHED
    }

    /// Досмотрел, бросил или ещё смотрит (`None`).
    pub fn outcome(&self, now: i64) -> Option<bool> {
        if self.finished() { Some(true) } else { (now - self.last >= GONE).then_some(false) }
    }

    pub fn dropped(&self, now: i64) -> bool {
        self.outcome(now) == Some(false) && self.share < DROPPED
    }
}

impl Past {
    /// Просмотры, которые к моменту `now` уже закончились. Идущий ещё ни о чём не говорит.
    pub(crate) fn seen(&self, now: i64) -> Vec<Seen> {
        #[derive(Default)]
        struct Sum {
            first: Option<i64>,
            last: i64,
            part: f32,
            /// Серия (у фильма — `None`) → сколько раз досмотрена
            done: HashMap<Option<Uuid>, u32>,
        }
        let mut by: HashMap<Uuid, Sum> = HashMap::new();
        for v in self.viewings.iter().filter(|v| v.to_unix < now) {
            let s = by.entry(v.item).or_default();
            if !v.by_hand {
                s.first = Some(s.first.map_or(v.from_unix, |f| f.min(v.from_unix)));
            }
            s.last = s.last.max(v.to_unix);
            if v.done {
                *s.done.entry(v.episode).or_default() += 1;
            } else if v.share.is_finite() {
                s.part += v.share.max(0.0);
            }
        }
        let mut out: Vec<Seen> = by
            .into_iter()
            .map(|(item, s)| {
                let share = match self.episodes.get(&item) {
                    Some(n) => s.done.len() as f32 / (*n).max(1) as f32,
                    None if s.done.is_empty() => s.part.min(FINISHED),
                    None => 1.0,
                };
                Seen { item, first: s.first, last: s.last, share: share.min(1.0), again: s.done.values().any(|n| *n > 1) }
            })
            .collect();
        out.sort_unstable_by_key(|s| (s.last, s.item));
        out
    }

    /// Реакции, известные к моменту `now`, — для [`Model::profile`](crate::Model::profile).
    pub fn signals(&self, now_unix: i64) -> Vec<Signal> {
        let mut out: Vec<Signal> = self.marks.iter().chain(&self.answers).filter(|s| s.at_unix < now_unix).copied().collect();
        out.extend(self.seen(now_unix).iter().map(|s| {
            let kind = match (s.finished(), s.again) {
                (true, true) => SignalKind::Rewatched,
                (true, false) => SignalKind::Completed,
                _ if s.share < 0.3 && now_unix - s.last > GONE => SignalKind::Abandoned,
                _ => SignalKind::Partial(s.share),
            };
            Signal { item: s.item, kind, at_unix: s.last }
        }));
        out
    }

    /// Строки обучения, исход которых известен к моменту `now`, по времени.
    ///
    /// Начатое меньше месяца назад не берём целиком: досмотренное видно сразу, а брошенное — нет, и сеть решила бы,
    /// что в последнее время досматривают всё.
    pub fn rows(&self, now_unix: i64) -> Vec<Row> {
        let seen = self.seen(now_unix);
        // Последнее слово о тайтле за промежуток
        let mark = |item: Uuid, from: i64, to: i64| {
            let of = self.marks.iter().filter(|m| m.item == item && (from..to).contains(&m.at_unix));
            of.filter_map(|m| Some((m.at_unix, m.kind.opinion()?))).max()
        };
        let mut out = Vec::new();
        for s in &seen {
            let Some(at) = s.first else { continue };
            let known = now_unix - at >= GONE;
            let finish = s.outcome(now_unix).filter(|_| known);
            let drop = known.then(|| s.dropped(now_unix));
            let like = match mark(s.item, at, now_unix) {
                Some((_, l)) => Some(l),
                None if s.finished() && s.again => Some(true),
                None => drop.filter(|d| *d).map(|_| false),
            };
            out.push(Row { item: s.item, at_unix: at, labels: [finish, like, drop], weak: false });
        }
        // Оценка без просмотра: видел раньше или решил по описанию
        let begun: HashMap<Uuid, i64> = seen.iter().map(|s| (s.item, s.first.unwrap_or(i64::MIN))).collect();
        let mut judged = HashSet::new();
        for item in self.marks.iter().map(|m| m.item) {
            if judged.insert(item)
                && let Some((at, like)) = mark(item, i64::MIN, begun.get(&item).map_or(now_unix, |b| *b))
            {
                out.push(Row { item, at_unix: at, labels: [None, Some(like), None], weak: false });
            }
        }
        for s in &self.shown {
            if s.days >= IGNORED && s.last_unix < now_unix && !begun.contains_key(&s.item) && !judged.contains(&s.item) {
                out.push(Row { item: s.item, at_unix: s.first_unix, labels: [None, Some(false), None], weak: true });
            }
        }
        out.retain(|r| r.labels.iter().any(Option::is_some));
        out.sort_unstable_by_key(|r| (r.at_unix, r.item, r.weak));
        out
    }
}
