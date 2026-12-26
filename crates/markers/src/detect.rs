//! Общие отрезки звука между сериями сезона.
//!
//! 1. Для каждой пары серий инвертированный индекс значений отпечатка даёт вероятные сдвиги.
//! 2. На каждом сдвиге считаются несовпавшие биты и выделяются длинные отрезки, где их мало.
//! 3. Отрезки одной серии, найденные через разных соседей, сводятся в узлы, узлы — в группы:
//!    группа и есть «этот опенинг».

use std::collections::HashMap;

use crate::{
    Found, Kind, Source,
    print::{ITEM_MS, WINDOW_MS},
};

/// Звук серии: начало, где бывает опенинг (обычно первые 10 минут), и конец, где бывает эндинг.
#[derive(Debug, Clone, Default)]
pub struct EpisodeAudio {
    pub id: usize,
    pub duration_ms: i64,
    pub head: Vec<u32>,
    /// С какого места серии начинается `head`
    pub head_offset_ms: i64,
    pub tail: Vec<u32>,
    pub tail_offset_ms: i64,
}

#[derive(Debug, Clone)]
pub struct Config {
    /// Короче — заставка студии или случайность
    pub min_len_ms: i64,
    /// Длиннее — одинаковые серии или общий пересказ, а не опенинг
    pub max_len_ms: i64,
    /// Опенинг не начинается позже
    pub max_opening_start_ms: i64,
    /// Ниже этой уверенности находка отбрасывается
    pub min_confidence: f32,
}

impl Default for Config {
    fn default() -> Self {
        Self { min_len_ms: 15_000, max_len_ms: 210_000, max_opening_start_ms: 600_000, min_confidence: 0.45 }
    }
}

/// Эталон: отпечаток уже найденного опенинга или эндинга.
#[derive(Debug, Clone)]
pub struct Reference {
    pub kind: Kind,
    pub group: u32,
    pub print: Vec<u32>,
    /// Подтверждён человеком: совпадению можно верить сильнее
    pub verified: bool,
}

impl Reference {
    /// Вырезает эталон из серии, где отметка найдена.
    pub fn cut(ep: &EpisodeAudio, found: &Found, group: u32, verified: bool) -> Option<Self> {
        let (print, offset) = match found.kind {
            Kind::Opening | Kind::Recap => (&ep.head, ep.head_offset_ms),
            _ => (&ep.tail, ep.tail_offset_ms),
        };
        let from = ((found.start_ms - offset).max(0) as f64 / ITEM_MS).ceil() as usize;
        // Последний элемент целиком внутри отрезка
        let to = (((found.end_ms - offset) as f64 - WINDOW_MS).max(0.0) / ITEM_MS) as usize;
        let print = print.get(from..to.min(print.len()))?.to_vec();
        (print.len() as f64 * ITEM_MS > 8_000.0).then_some(Self { kind: found.kind, group, print, verified })
    }
}

/// Биты, которые ещё считаем шумом. У случайных отрезков расходится 16 из 32.
const MAX_ERROR: f32 = 9.0;
/// Окно сглаживания ошибки, элементов (~1 с)
const SMOOTH: usize = 8;
/// Разрыв, который не рвёт отрезок (~3 с): голос поверх музыки
const GAP: usize = 24;
/// На сколько найденные края заходят за настоящие: элементы описывают 2,6 с звука и у границы совпадают
/// лишь частично. Значения подобраны по синтетическому звуку; погрешность — около трети секунды
const START_EDGE_MS: f64 = 750.0;
const END_EDGE_MS: f64 = 1500.0;

/// Совпавший отрезок двух отпечатков, в элементах.
#[derive(Debug, Clone, Copy)]
struct Common {
    a: usize,
    b: usize,
    len: usize,
    /// 1 — совпало всё, 0 — как случайное
    quality: f32,
}

/// Отпечаток с индексом значений; однотонные места (тишина, гул) помечены.
struct Indexed<'a> {
    print: &'a [u32],
    flat: Vec<bool>,
    at: HashMap<u32, Vec<u32>>,
}

impl<'a> Indexed<'a> {
    fn new(print: &'a [u32]) -> Self {
        // Место однотонно, если соседние элементы почти не меняются
        let n = print.len();
        let mut flat = vec![false; n];
        let mut from = 0;
        for i in 1..=n {
            if i == n || (print[i] ^ print[i - 1]).count_ones() > 1 {
                if i - from >= SMOOTH {
                    flat[from..i].fill(true);
                }
                from = i;
            }
        }
        let mut at: HashMap<u32, Vec<u32>> = HashMap::new();
        for (i, v) in print.iter().enumerate().filter(|(i, _)| !flat[*i]) {
            at.entry(*v).or_default().push(i as u32);
        }
        // Слишком частое значение ничего не говорит о сдвиге
        at.retain(|_, p| p.len() <= 12);
        Self { print, flat, at }
    }

    /// Сдвиги `a - b`, за которые голосует больше всего одинаковых значений.
    fn shifts(&self, other: &Self) -> Vec<isize> {
        let mut votes: HashMap<isize, u32> = HashMap::new();
        for (j, v) in other.print.iter().enumerate().filter(|(j, _)| !other.flat[*j]) {
            for i in self.at.get(v).into_iter().flatten() {
                *votes.entry(*i as isize - j as isize).or_default() += 1;
            }
        }
        // Соседние сдвиги — одно место: серии почти никогда не выровнены по сетке
        let near = |s: isize| -> u32 { (-1..=1).filter_map(|d| votes.get(&(s + d))).sum() };
        let mut list: Vec<(u32, u32, isize)> = votes.iter().map(|(s, n)| (near(*s), *n, *s)).filter(|(n, ..)| *n >= 4).collect();
        list.sort_unstable_by(|x, y| y.cmp(x));
        let mut out: Vec<isize> = Vec::new();
        for (_, _, s) in list {
            if out.iter().all(|o| (o - s).abs() > 2) {
                out.push(s);
                if out.len() == 8 {
                    break;
                }
            }
        }
        out
    }

    /// Все общие отрезки не короче `min` элементов.
    fn common(&self, other: &Self, min: usize) -> Vec<Common> {
        let mut out: Vec<Common> = Vec::new();
        for shift in self.shifts(other) {
            // Голос мог достаться соседнему сдвигу: берём лучший из трёх
            let best = (shift - 1..=shift + 1).flat_map(|s| self.runs(other, s, min)).fold(None::<Common>, |best, c| match best {
                Some(b) if weight(&b) >= weight(&c) => Some(b),
                _ => Some(c),
            });
            let Some(best) = best else { continue };
            for c in self.runs(other, best.a as isize - best.b as isize, min) {
                // Один и тот же кусок на близких сдвигах (ритмичная музыка) — оставляем лучший
                let clash = out.iter_mut().find(|o| {
                    let common = (o.a + o.len).min(c.a + c.len).saturating_sub(o.a.max(c.a));
                    let common_b = (o.b + o.len).min(c.b + c.len).saturating_sub(o.b.max(c.b));
                    common.min(common_b) * 2 > o.len.min(c.len)
                });
                match clash {
                    Some(o) if weight(&c) > weight(o) => *o = c,
                    Some(_) => {}
                    None => out.push(c),
                }
            }
        }
        out
    }

    /// Отрезки на одном сдвиге.
    fn runs(&self, other: &Self, shift: isize, min: usize) -> Vec<Common> {
        let a0 = shift.max(0) as usize;
        let b0 = (-shift).max(0) as usize;
        let n = self.print.len().saturating_sub(a0).min(other.print.len().saturating_sub(b0));
        if n < min.max(SMOOTH) {
            return Vec::new();
        }
        let err: Vec<f32> = (0..n).map(|i| (self.print[a0 + i] ^ other.print[b0 + i]).count_ones() as f32).collect();
        let flat = |i: usize| self.flat[a0 + i] || other.flat[b0 + i];
        // Среднее в окне вокруг элемента
        let mut sum = vec![0.0f32; n + 1];
        for i in 0..n {
            sum[i + 1] = sum[i] + err[i];
        }
        let good = |i: usize| {
            let (l, r) = (i.saturating_sub(SMOOTH / 2), (i + SMOOTH / 2).min(n));
            (sum[r] - sum[l]) / (r - l) as f32 <= MAX_ERROR
        };
        let mut out = Vec::new();
        let mut start = None;
        let mut last = 0;
        for i in 0..=n {
            if i < n && good(i) {
                start.get_or_insert(i);
                last = i;
            } else if let Some(s) = start
                && (i == n || i - last > GAP)
            {
                start = None;
                let len = last + 1 - s;
                if len < min {
                    continue;
                }
                // Совпавшая тишина — не доказательство
                let real = (s..=last).filter(|k| !flat(*k)).count();
                let good_items = (s..=last).filter(|k| good(*k)).count();
                if real * 3 < len * 2 || good_items * 4 < len * 3 {
                    continue;
                }
                let mean = (sum[last + 1] - sum[s]) / len as f32;
                out.push(Common { a: a0 + s, b: b0 + s, len, quality: (1.0 - mean / 16.0).clamp(0.0, 1.0) });
            }
        }
        out
    }
}

fn weight(c: &Common) -> f32 {
    c.len as f32 * c.quality
}

/// Границы отрезка в миллисекундах внутри серии.
fn bounds(from: usize, len: usize, offset: i64) -> (i64, i64) {
    let start = from as f64 * ITEM_MS + if from == 0 { 0.0 } else { START_EDGE_MS };
    let end = (from + len) as f64 * ITEM_MS + WINDOW_MS - END_EDGE_MS;
    (offset + start as i64, offset + end.max(start) as i64)
}

/// Отрезок, найденный в серии `ep` через соседа `by`.
struct Hit {
    ep: usize,
    by: usize,
    start: i64,
    end: i64,
    quality: f32,
}

/// Место в серии, которое подтвердили один или несколько соседей.
struct Node {
    ep: usize,
    hits: Vec<usize>,
    start: i64,
    end: i64,
}

/// Опенинги и эндинги сезона. На серию — не больше одного каждого вида.
pub fn detect(season: &[EpisodeAudio], config: &Config) -> Vec<Found> {
    let mut out = side(season, config, Kind::Opening);
    out.extend(side(season, config, Kind::Ending));
    out.sort_by_key(|f| (f.id, f.start_ms));
    out
}

fn side(season: &[EpisodeAudio], config: &Config, kind: Kind) -> Vec<Found> {
    let part = |e: &EpisodeAudio| match kind {
        Kind::Opening => (e.head_offset_ms, e.head.len()),
        _ => (e.tail_offset_ms, e.tail.len()),
    };
    let prints: Vec<Indexed> = season.iter().map(|e| Indexed::new(if kind == Kind::Opening { &e.head } else { &e.tail })).collect();
    // Элементы отрезка короче самого звука на окно; берём с запасом, точную длину проверим в мс
    let min = (((config.min_len_ms as f64 - WINDOW_MS) / ITEM_MS) * 0.9).max(SMOOTH as f64) as usize;

    let mut hits: Vec<Hit> = Vec::new();
    for i in 0..prints.len() {
        for j in i + 1..prints.len() {
            for c in prints[i].common(&prints[j], min) {
                for (ep, by, from) in [(i, j, c.a), (j, i, c.b)] {
                    let (offset, total) = part(&season[ep]);
                    let (start, mut end) = bounds(from, c.len, offset);
                    // Отпечаток кончился раньше отрезка: край — это конец файла
                    if from + c.len >= total {
                        end = end.max(offset + (total as f64 * ITEM_MS + WINDOW_MS) as i64);
                    }
                    let end = end.min(season[ep].duration_ms.max(start));
                    hits.push(Hit { ep, by, start, end, quality: c.quality });
                }
            }
        }
    }

    let nodes = nodes(&hits);
    let groups = groups(&hits, &nodes);
    let mut best: HashMap<usize, Found> = HashMap::new();
    for (n, group) in nodes.iter().zip(&groups) {
        let ep = &season[n.ep];
        let Some(confidence) = score(n, &hits, ep, config, kind) else {
            continue;
        };
        let found = Found { id: ep.id, kind, start_ms: n.start, end_ms: n.end, confidence, group: Some(*group), source: Source::Audio };
        let better = match best.get(&n.ep) {
            None => true,
            // При равной уверенности опенинг раньше, эндинг позже: песня могла звучать и в середине
            Some(b) if (b.confidence - confidence).abs() < 0.02 => match kind {
                Kind::Opening => found.start_ms < b.start_ms,
                _ => found.start_ms > b.start_ms,
            },
            Some(b) => confidence > b.confidence,
        };
        if better {
            best.insert(n.ep, found);
        }
    }
    let mut out: Vec<Found> = best.into_values().collect();
    renumber(&mut out);
    out
}

/// Сводит отрезки одной серии, найденные через разных соседей.
fn nodes(hits: &[Hit]) -> Vec<Node> {
    let mut order: Vec<usize> = (0..hits.len()).collect();
    // Длинные первыми: укороченный вариант ложится внутрь полного
    order.sort_by_key(|i| (hits[*i].ep, -(hits[*i].end - hits[*i].start), hits[*i].start));
    let mut nodes: Vec<Node> = Vec::new();
    for i in order {
        let h = &hits[i];
        let len = h.end - h.start;
        let home = nodes.iter_mut().find(|n| n.ep == h.ep && (n.end.min(h.end) - n.start.max(h.start)) * 10 > len * 6);
        match home {
            Some(n) => n.hits.push(i),
            None => nodes.push(Node { ep: h.ep, hits: vec![i], start: h.start, end: h.end }),
        }
    }
    for n in &mut nodes {
        n.start = agreed(n.hits.iter().map(|i| hits[*i].start), false);
        n.end = agreed(n.hits.iter().map(|i| hits[*i].end), true).max(n.start);
    }
    nodes
}

/// Край, за который больше всего соседей; при равенстве — тот, что даёт отрезок длиннее.
fn agreed(values: impl Iterator<Item = i64>, latest: bool) -> i64 {
    const NEAR_MS: i64 = 1500;
    let mut v: Vec<i64> = values.collect();
    v.sort_unstable();
    if latest {
        v.reverse();
    }
    let mut best = (0, 0);
    for x in &v {
        let near: Vec<i64> = v.iter().copied().filter(|y| (y - x).abs() <= NEAR_MS).collect();
        if near.len() > best.0 {
            best = (near.len(), near[near.len() / 2]);
        }
    }
    best.1
}

/// Номер группы для каждого узла: узлы, совпавшие друг с другом, — один опенинг.
fn groups(hits: &[Hit], nodes: &[Node]) -> Vec<u32> {
    let mut owner = vec![0usize; hits.len()];
    for (n, node) in nodes.iter().enumerate() {
        for h in &node.hits {
            owner[*h] = n;
        }
    }
    let mut parent: Vec<usize> = (0..nodes.len()).collect();
    fn root(parent: &mut [usize], mut x: usize) -> usize {
        while parent[x] != x {
            parent[x] = parent[parent[x]];
            x = parent[x];
        }
        x
    }
    // Отрезки пары лежат рядом: чётный — в одной серии, нечётный — в другой
    for pair in 0..hits.len() / 2 {
        let (a, b) = (root(&mut parent, owner[pair * 2]), root(&mut parent, owner[pair * 2 + 1]));
        parent[a] = b;
    }
    (0..nodes.len()).map(|n| root(&mut parent, n) as u32).collect()
}

/// Группы по порядку появления в сезоне: первый опенинг — 0.
fn renumber(found: &mut [Found]) {
    found.sort_by_key(|f| (f.id, f.start_ms));
    let mut seen: Vec<Option<u32>> = Vec::new();
    for f in found {
        let at = seen.iter().position(|g| *g == f.group).unwrap_or_else(|| {
            seen.push(f.group);
            seen.len() - 1
        });
        f.group = Some(at as u32);
    }
}

/// Насколько длина похожа на настоящий опенинг: у аниме 90 с, у сериалов 20–60 с.
fn length_score(len_ms: i64) -> f32 {
    match len_ms / 1000 {
        80..=100 => 1.0,
        55..=125 => 0.75,
        30..=54 => 0.5,
        20..=29 => 0.35,
        ..=19 => 0.2,
        _ => 0.3,
    }
}

fn score(n: &Node, hits: &[Hit], ep: &EpisodeAudio, config: &Config, kind: Kind) -> Option<f32> {
    let len = n.end - n.start;
    if len < config.min_len_ms || len > config.max_len_ms {
        return None;
    }
    let mut by: Vec<usize> = n.hits.iter().map(|h| hits[*h].by).collect();
    by.sort_unstable();
    by.dedup();
    let quality = n.hits.iter().map(|h| hits[*h].quality).fold(0.0, f32::max);
    // Один сосед — ещё не закономерность: такая находка до автопропуска (0,8) не дотягивает
    let support = match by.len() {
        1 => 0.0,
        2 => 0.6,
        _ => 1.0,
    };
    let mut c = 0.35 + 0.25 * support + 0.2 * length_score(len) + 0.2 * ((quality - 0.45) / 0.4).clamp(0.0, 1.0);

    match kind {
        Kind::Opening => {
            if n.start > config.max_opening_start_ms || n.start * 2 > ep.duration_ms {
                return None;
            }
            // Далеко от начала опенинг возможен, но похожий по длине; иначе это музыка внутри серии
            if n.start > 240_000 && !(70_000..=110_000).contains(&len) {
                c -= 0.35;
            }
        }
        _ => {
            if n.start * 10 < ep.duration_ms * 6 {
                return None;
            }
            // После эндинга бывает анонс, но не десять минут серии
            if ep.duration_ms - n.end > 240_000 {
                c -= 0.35;
            }
        }
    }
    (c >= config.min_confidence).then_some(c.min(0.97))
}

/// Ищет в серии уже известные опенинги и эндинги.
pub fn match_references(refs: &[Reference], ep: &EpisodeAudio, config: &Config) -> Vec<Found> {
    let mut out: Vec<Found> = Vec::new();
    for kind in [Kind::Opening, Kind::Ending] {
        let (print, offset) = match kind {
            Kind::Opening => (&ep.head, ep.head_offset_ms),
            _ => (&ep.tail, ep.tail_offset_ms),
        };
        let target = Indexed::new(print);
        let mut best: Option<Found> = None;
        for r in refs.iter().filter(|r| r.kind == kind && !r.print.is_empty()) {
            let min =
                (((config.min_len_ms as f64 - WINDOW_MS) / ITEM_MS) * 0.9).min(r.print.len() as f64 * 0.8).max(SMOOTH as f64) as usize;
            for c in target.common(&Indexed::new(&r.print), min) {
                // Эталон вырезан ровно по краям, поэтому за край он не заходит
                let start = offset + (c.a as f64 * ITEM_MS) as i64;
                let end = offset + ((c.a + c.len) as f64 * ITEM_MS + WINDOW_MS) as i64;
                let end = end.min(ep.duration_ms.max(start));
                let covered = c.len as f32 / r.print.len() as f32;
                let mut confidence = 0.35 + 0.35 * covered.min(1.0) + 0.25 * ((c.quality - 0.45) / 0.4).clamp(0.0, 1.0);
                if r.verified {
                    confidence += 0.05;
                }
                let place = match kind {
                    Kind::Opening => start <= config.max_opening_start_ms && start * 2 <= ep.duration_ms,
                    _ => start * 10 >= ep.duration_ms * 6,
                };
                if place
                    && end - start >= config.min_len_ms.min(10_000)
                    && confidence >= config.min_confidence
                    && best.as_ref().is_none_or(|b| confidence > b.confidence)
                {
                    best = Some(Found {
                        id: ep.id,
                        kind,
                        start_ms: start,
                        end_ms: end,
                        confidence: confidence.min(0.98),
                        group: Some(r.group),
                        source: Source::Audio,
                    });
                }
            }
        }
        out.extend(best);
    }
    out
}
