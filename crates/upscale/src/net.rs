//! Сеть из файла `.nn` и её исполнение на процессоре. Формат и эталон — в начале `tools/upscale/pack.py`.
//!
//! Кадр режется на плитки, плитки разбирают потоки. Внутри плитки строка идёт сразу через все слои, а от каждого слоя
//! помнятся только строки, которые ещё понадобятся: всё лежит в кеше ядра, а не гоняется через память.

use std::{
    collections::BTreeMap,
    ops::Range,
    sync::atomic::{AtomicUsize, Ordering},
};

use anyhow::{Context, ensure};
use serde::Deserialize;

use crate::kernel::{Cpu, Row};

/// Плитка исходного кадра: уже — больше лишнего счёта по краям, шире — строки слоёв не помещаются в кеш.
const TILE: (usize, usize) = (160, 180);

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Input {
    /// Сеть смотрит на яркость и отдаёт готовую яркость
    Luma,
    /// Сеть смотрит на цвет и отдаёт прибавку ко всем каналам
    Rgb,
}
#[derive(Clone, Copy, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
enum Act {
    None,
    Relu,
    Crelu,
}
#[derive(Deserialize)]
struct About {
    input: Input,
    layers: Vec<LayerAbout>,
}
#[derive(Deserialize)]
struct LayerAbout {
    #[serde(rename = "in")]
    inputs: Vec<i32>,
    act: Act,
    k: usize,
    out: usize,
    add: Option<usize>,
    at: usize,
}

/// Веса, разложенные по `N` выходов.
struct Block<const N: usize> {
    weights: Vec<[f32; N]>,
    bias: [f32; N],
}
struct Layer {
    k: usize,
    out: usize,
    add: Option<usize>,
    /// Из какого входа читает
    feed: usize,
    wide: Vec<Block<16>>,
    narrow: Vec<Block<4>>,
    /// Сколько точек вокруг плитки нужно посчитать, чтобы хватило следующим слоям
    margin: usize,
    /// Прибавят ли его к другому слою: тогда помнится и то, что было до активации
    kept: bool,
}
/// Вход слоя: склеенные выходы других уже после активации.
struct Feed {
    /// Слой (или кадр — `None`) и с какого канала он здесь начинается
    parts: Vec<(Option<usize>, usize)>,
    act: Act,
    deep: usize,
    margin: usize,
    /// Сколько строк помнить
    rows: usize,
}

pub struct Net {
    pub input: Input,
    layers: Vec<Layer>,
    feeds: Vec<Feed>,
    /// Строк слоя, которые помнятся ради прибавки
    kept_rows: Vec<usize>,
    margin: usize,
}

fn half(bits: u16) -> f32 {
    let (sign, exp, frac) = (if bits >> 15 == 1 { -1.0 } else { 1.0 }, i32::from(bits >> 10 & 31), f32::from(bits & 1023));
    sign * if exp == 0 { frac / 1024.0 * 2f32.powi(-14) } else { (1.0 + frac / 1024.0) * 2f32.powi(exp - 15) }
}

impl Net {
    pub fn parse(file: &[u8]) -> anyhow::Result<Self> {
        let body = file.strip_prefix(b"DCNN").context("not a .nn file")?;
        let (len, body) = body.split_first_chunk::<4>().context("the file is cut")?;
        let (about, raw) = body.split_at_checked(u32::from_le_bytes(*len) as usize).context("the file is cut")?;
        let about: About = serde_json::from_slice(about).context("bad description")?;
        let weights: Vec<f32> = raw.as_chunks::<2>().0.iter().map(|b| half(u16::from_le_bytes(*b))).collect();
        Self::build(&about, &weights)
    }

    fn build(about: &About, all: &[f32]) -> anyhow::Result<Self> {
        // Яркость — одно число на точку: до четырёх его дополняет только файл
        let frame = if about.input == Input::Luma { 1 } else { 4 };
        let mut feeds: Vec<Feed> = Vec::new();
        let mut same: BTreeMap<(Vec<i32>, Act), usize> = BTreeMap::new();
        let mut layers: Vec<Layer> = Vec::new();
        for (n, l) in about.layers.iter().enumerate() {
            ensure!(matches!(l.k, 1 | 3) && l.out > 0 && l.out.is_multiple_of(4) && !l.inputs.is_empty(), "unknown layer {n}");
            ensure!(l.inputs.iter().all(|i| *i >= -1 && *i < n as i32) && l.add.is_none_or(|a| a < n), "layer {n} looks forward");
            let twice = if l.act == Act::Crelu { 2 } else { 1 };
            let feed = *same.entry((l.inputs.clone(), l.act)).or_insert_with(|| {
                let (mut parts, mut deep) = (Vec::new(), 0);
                for i in &l.inputs {
                    let from = usize::try_from(*i).ok();
                    parts.push((from, deep));
                    deep += from.map_or(frame, |i| layers[i].out) * twice;
                }
                feeds.push(Feed { parts, act: l.act, deep, margin: 0, rows: 0 });
                feeds.len() - 1
            });
            if let Some(a) = l.add {
                ensure!(layers[a].out == l.out, "layer {n} adds another size");
                layers[a].kept = true;
            }
            let deep = feeds[feed].deep;
            // В файле вход дополнен до четвёрок
            let filed = deep.div_ceil(4) * 4;
            let own = all.get(l.at..l.at + l.out * (filed * l.k * l.k + 1)).context("not enough weights")?;
            let (matrices, bias) = own.split_at(l.out * filed * l.k * l.k);
            // Файл: четвёрка выходов → четвёрка входов → точка ядра → вход → выход
            let weight =
                |o: usize, at: usize, i: usize| matrices[((o / 4 * (filed / 4) + i / 4) * l.k * l.k + at) * 16 + i % 4 * 4 + o % 4];
            fn block<const N: usize>(
                from: usize,
                k: usize,
                deep: usize,
                bias: &[f32],
                weight: impl Fn(usize, usize, usize) -> f32,
            ) -> Block<N> {
                let cells = (0..k * k).flat_map(|at| (0..deep).map(move |i| (at, i)));
                Block {
                    weights: cells.map(|(at, i)| std::array::from_fn(|n| weight(from + n, at, i))).collect(),
                    bias: std::array::from_fn(|n| bias[from + n]),
                }
            }
            let full = l.out / 16 * 16;
            layers.push(Layer {
                k: l.k,
                out: l.out,
                add: l.add,
                feed,
                wide: (0..full).step_by(16).map(|o| block(o, l.k, deep, bias, weight)).collect(),
                narrow: (full..l.out).step_by(4).map(|o| block(o, l.k, deep, bias, weight)).collect(),
                margin: 0,
                kept: false,
            });
        }
        ensure!(layers.last().is_some_and(|l| l.out == 4), "the last layer must give four dots");

        for n in (0..layers.len()).rev() {
            let (m, feed) = (layers[n].margin, layers[n].feed);
            let f = &mut feeds[feed];
            f.margin = f.margin.max(m + layers[n].k / 2);
            for from in f.parts.iter().filter_map(|p| p.0) {
                layers[from].margin = layers[from].margin.max(f.margin);
            }
            if let Some(a) = layers[n].add {
                layers[a].margin = layers[a].margin.max(m);
            }
        }
        let margin = feeds.iter().map(|f| f.margin).max().unwrap_or(0);
        let mut kept_rows = vec![0; layers.len()];
        for l in &layers {
            // Источник ушёл вперёд на разницу запасов: столько строк и ждут
            let ahead = |from: Option<usize>| from.map_or(margin, |i| layers[i].margin);
            let f = &mut feeds[l.feed];
            let first = f.parts.iter().map(|p| ahead(p.0)).max().unwrap_or(0);
            f.rows = f.rows.max(first - l.margin + l.k / 2 + 1);
            if let Some(a) = l.add {
                kept_rows[a] = kept_rows[a].max(layers[a].margin - l.margin + 1);
            }
        }
        Ok(Self { input: about.input, layers, feeds, kept_rows, margin })
    }

    /// Чисел на точку во входном кадре.
    pub fn deep(&self) -> usize {
        if self.input == Input::Luma { 1 } else { 4 }
    }

    /// Считает кадр `w`×`h` и кладёт в `out` вдвое больший: по точке, прошедшей через `to`.
    pub fn run<T: Copy + Default + Send>(
        &self,
        frame: &[f32],
        (w, h): (usize, usize),
        threads: usize,
        to: impl Fn(f32) -> T + Sync,
        out: &mut [T],
    ) {
        assert_eq!((frame.len(), out.len()), (w * h * self.deep(), w * h * 4));
        let cpu = Cpu::best();
        let cut = |all: usize, by: usize| {
            let n = all.div_ceil(by);
            (0..n).map(move |i| all * i / n..all * (i + 1) / n)
        };
        let tiles: Vec<(Range<usize>, Range<usize>)> = cut(h, TILE.1).flat_map(|y| cut(w, TILE.0).map(move |x| (x, y.clone()))).collect();
        let next = AtomicUsize::new(0);
        let work = || {
            let mut mind = Mind::new(self);
            let mut done = Vec::new();
            while let Some((x, y)) = tiles.get(next.fetch_add(1, Ordering::Relaxed)) {
                let mut dots = vec![T::default(); x.len() * y.len() * 4];
                self.tile(cpu, &mut mind, frame, (w, h), (x, y), &to, &mut dots);
                done.push((x, y, dots));
            }
            done
        };
        let mut place = |done: Vec<(&Range<usize>, &Range<usize>, Vec<T>)>| {
            for (x, y, dots) in done {
                for (i, line) in dots.chunks_exact(x.len() * 2).enumerate() {
                    out[(y.start * 2 + i) * w * 2 + x.start * 2..][..line.len()].copy_from_slice(line);
                }
            }
        };
        std::thread::scope(|s| {
            let others: Vec<_> = (1..threads.min(tiles.len())).map(|_| s.spawn(work)).collect();
            place(work());
            for o in others {
                place(o.join().unwrap_or_else(|e| std::panic::resume_unwind(e)));
            }
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn tile<T: Copy>(
        &self,
        cpu: Cpu,
        mind: &mut Mind,
        frame: &[f32],
        (w, h): (usize, usize),
        (x, y): (&Range<usize>, &Range<usize>),
        to: impl Fn(f32) -> T,
        out: &mut [T],
    ) {
        // Плитка с запасом, но не за край кадра
        let wider = |r: &Range<usize>, m: usize, all: usize| r.start.saturating_sub(m)..(r.end + m).min(all);
        let deep = self.deep();
        let mut line = std::mem::take(&mut mind.line);
        for t in y.start as isize - 2 * self.margin as isize..y.end as isize {
            // Кадр идёт впереди всех слоёв
            let own = |m: usize| usize::try_from(t + m as isize).ok().filter(|r| wider(y, m, h).contains(r));
            if let Some(r) = own(self.margin) {
                let cols = wider(x, self.margin, w);
                let from = &frame[(r * w + cols.start) * deep..(r * w + cols.end) * deep];
                self.pour(mind, None, r, &cols, from, deep, |f| (wider(x, f, w), wider(y, f, h)));
            }
            for (n, l) in self.layers.iter().enumerate() {
                let Some(r) = own(l.margin) else { continue };
                let (cols, f) = (wider(x, l.margin, w), &self.feeds[l.feed]);
                line.resize(cols.len() * l.out, 0.0);
                let start = wider(x, f.margin, w).start;
                let half = l.k / 2;
                // У входа слева лежит ещё одна точка — кайма
                let skip = (cols.start + 1 - start - half) * f.deep;
                let rows: [&[f32]; 3] = std::array::from_fn(|i| {
                    let r = (r + i.min(l.k - 1)).saturating_sub(half).min(h - 1);
                    &mind.feeds[l.feed][r % f.rows][skip..skip + (cols.len() + l.k - 1) * f.deep]
                });
                let rows = &rows[..l.k];
                for (i, b) in l.wide.iter().enumerate() {
                    cpu.row(&Row { rows, deep: f.deep, weights: &b.weights, bias: &b.bias }, &mut line, l.out, i * 16);
                }
                for (i, b) in l.narrow.iter().enumerate() {
                    cpu.row(&Row { rows, deep: f.deep, weights: &b.weights, bias: &b.bias }, &mut line, l.out, l.wide.len() * 16 + i * 4);
                }
                if let Some(a) = l.add {
                    let shift = (cols.start - wider(x, self.layers[a].margin, w).start) * l.out;
                    for (v, a) in line.iter_mut().zip(&mind.kept[a][r % self.kept_rows[a]][shift..]) {
                        *v += a;
                    }
                }
                if l.kept {
                    let keep = &mut mind.kept[n][r % self.kept_rows[n]];
                    keep.clear();
                    keep.extend_from_slice(&line);
                }
                if n + 1 == self.layers.len() {
                    let wide = cols.len() * 2;
                    let (top, bottom) = out[(r - y.start) * 2 * wide..][..2 * wide].split_at_mut(wide);
                    for ((v, a), b) in line.as_chunks::<4>().0.iter().zip(top.as_chunks_mut::<2>().0).zip(bottom.as_chunks_mut::<2>().0) {
                        *a = [to(v[0]), to(v[1])];
                        *b = [to(v[2]), to(v[3])];
                    }
                } else {
                    self.pour(mind, Some(n), r, &cols, &line, l.out, |f| (wider(x, f, w), wider(y, f, h)));
                }
            }
        }
        mind.line = line;
    }

    /// Раскладывает готовую строку слоя по входам тех, кто его ждёт: сразу после активации и с каймой по бокам.
    #[allow(clippy::too_many_arguments)]
    fn pour(
        &self,
        mind: &mut Mind,
        from: Option<usize>,
        r: usize,
        cols: &Range<usize>,
        line: &[f32],
        out: usize,
        area: impl Fn(usize) -> (Range<usize>, Range<usize>),
    ) {
        for (n, f) in self.feeds.iter().enumerate() {
            for at in f.parts.iter().filter(|p| p.0 == from).map(|p| p.1) {
                let (x, y) = area(f.margin);
                if !y.contains(&r) {
                    continue;
                }
                let row = &mut mind.feeds[n][r % f.rows];
                row.resize((x.len() + 2) * f.deep, 0.0);
                let line = &line[(x.start - cols.start) * out..][..x.len() * out];
                for (to, v) in row[f.deep..].chunks_exact_mut(f.deep).zip(line.chunks_exact(out)) {
                    let to = &mut to[at..];
                    match f.act {
                        Act::None => to[..out].copy_from_slice(v),
                        Act::Relu => to.iter_mut().zip(v).for_each(|(t, v)| *t = v.max(0.0)),
                        Act::Crelu => {
                            let (more, less) = to.split_at_mut(out);
                            more.iter_mut().zip(v).for_each(|(t, v)| *t = v.max(0.0));
                            less.iter_mut().zip(v).for_each(|(t, v)| *t = (-v).max(0.0));
                        }
                    }
                }
                // Края повторяют крайнюю точку
                row.copy_within(f.deep..2 * f.deep, 0);
                let last = x.len() * f.deep;
                row.copy_within(last..last + f.deep, last + f.deep);
            }
        }
    }
}

/// Память одного потока: последние строки каждого входа и слоёв, которые прибавляются позже.
struct Mind {
    feeds: Vec<Vec<Vec<f32>>>,
    kept: Vec<Vec<Vec<f32>>>,
    line: Vec<f32>,
}
impl Mind {
    fn new(net: &Net) -> Self {
        Self {
            feeds: net.feeds.iter().map(|f| vec![Vec::new(); f.rows]).collect(),
            kept: net.kept_rows.iter().map(|n| vec![Vec::new(); *n]).collect(),
            line: Vec::new(),
        }
    }
}
