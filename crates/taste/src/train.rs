//! Обучение сети: Adam, L2, ранняя остановка по самым поздним строкам. Одно зерно и одни строки — одни и те же веса.

use crate::{
    features::{Features, WIDTH},
    net::{HEADS, Layer, Net, logit, sigmoid},
    rng::Rng,
};

/// Нейронов в скрытом слое: строк — сотни, сети побольше останется только заучить их
const HIDDEN: usize = 16;
const EPOCHS: usize = 200;
/// Столько эпох подряд без улучшения — хватит
const PATIENCE: usize = 15;
const BATCH: usize = 64;
const STEP: f32 = 2e-3;
const L2: f32 = 1e-2;
/// Доля самых поздних строк, по которым решается, когда остановиться
const WATCH: f32 = 0.15;

/// Строка обучения.
#[derive(Clone)]
pub(crate) struct Lesson {
    pub features: Features,
    pub labels: [Option<bool>; 3],
    pub weight: f32,
}

/// Учит на строках, упорядоченных по времени.
pub(crate) fn train(lessons: &[Lesson], seed: u64) -> Net {
    let split = ((lessons.len() as f32 * (1.0 - WATCH)) as usize).clamp(1, lessons.len());
    let (fit, watch) = lessons.split_at(split);
    let watch = if watch.is_empty() { fit } else { watch };

    let mut rng = Rng::new(seed);
    let mut net = start(fit, &mut rng);
    let mut adam = Adam::new(&net);
    let mut best = (loss(&net, watch), net.layers.clone());
    let mut stale = 0;
    let mut order: Vec<usize> = (0..fit.len()).collect();
    for _ in 0..EPOCHS {
        rng.shuffle(&mut order);
        for batch in order.chunks(BATCH) {
            let grads = gradients(&net, batch.iter().map(|i| &fit[*i]));
            adam.step(&mut net.layers, &grads);
        }
        let now = loss(&net, watch);
        if !now.is_finite() {
            break;
        }
        if now < best.0 - 1e-5 {
            best = (now, net.layers.clone());
            stale = 0;
        } else {
            stale += 1;
            if stale == PATIENCE {
                break;
            }
        }
    }
    net.layers = best.1;
    net
}

fn start(fit: &[Lesson], rng: &mut Rng) -> Net {
    let n = fit.len().max(1) as f64;
    let (mut mean, mut scale) = (vec![0f32; WIDTH], vec![0f32; WIDTH]);
    for j in 0..WIDTH {
        let x = || fit.iter().map(|l| f64::from(l.features.0[j]));
        let m = x().sum::<f64>() / n;
        let sd = (x().map(|v| (v - m) * (v - m)).sum::<f64>() / n).sqrt();
        mean[j] = m as f32;
        // Что при обучении не менялось, того сеть не видит: при показе оно может оказаться любым
        scale[j] = if sd < 0.01 { 0.0 } else { (1.0 / sd) as f32 };
    }
    let mut layer = |inputs: usize, outputs: usize| {
        let spread = (2.0 / inputs as f64).sqrt();
        Layer { inputs, outputs, w: (0..inputs * outputs).map(|_| (rng.normal() * spread) as f32).collect(), b: vec![0.0; outputs] }
    };
    let mut layers = vec![layer(WIDTH, HIDDEN), layer(HIDDEN, HEADS.len())];
    // Начинаем с обычной доли, а не с половины: иначе первые эпохи уйдут только на неё
    layers[1].b = (0..HEADS.len()).map(|h| logit(rate(fit, h))).collect();
    Net::new(mean, scale, layers)
}

/// Обычная доля «да» у предсказания `head`.
pub(crate) fn rate(lessons: &[Lesson], head: usize) -> f32 {
    let (mut yes, mut all) = (0.5, 1.0);
    for l in lessons {
        if let Some(y) = l.labels[head] {
            all += l.weight;
            yes += if y { l.weight } else { 0.0 };
        }
    }
    yes / all
}

fn loss(net: &Net, lessons: &[Lesson]) -> f64 {
    let (mut sum, mut all) = (0f64, 0f64);
    let mut acts = vec![Vec::new(); net.layers.len() + 1];
    for l in lessons {
        net.input(&l.features, &mut acts[0]);
        net.forward(&mut acts);
        for (x, y) in acts[net.layers.len()].iter().zip(l.labels) {
            if let Some(y) = y {
                let y = f32::from(u8::from(y));
                // −ln вероятности исхода, без переполнения
                sum += f64::from(l.weight * (x.max(0.0) - x * y + (-x.abs()).exp().ln_1p()));
                all += f64::from(l.weight);
            }
        }
    }
    sum / all.max(1e-9)
}

/// Производные по весам и сдвигам каждого слоя.
type Grads = Vec<(Vec<f32>, Vec<f32>)>;

fn zeros(layers: &[Layer]) -> Grads {
    layers.iter().map(|l| (vec![0.0; l.w.len()], vec![0.0; l.b.len()])).collect()
}

fn gradients<'a>(net: &Net, batch: impl Iterator<Item = &'a Lesson>) -> Grads {
    let mut out = zeros(&net.layers);
    let mut acts = vec![Vec::new(); net.layers.len() + 1];
    let mut all = 0.0;
    for l in batch {
        net.input(&l.features, &mut acts[0]);
        net.forward(&mut acts);
        let mut err: Vec<f32> = acts[net.layers.len()]
            .iter()
            .zip(l.labels)
            .map(|(x, y)| {
                y.map_or(0.0, |y| {
                    all += l.weight;
                    (sigmoid(*x) - f32::from(u8::from(y))) * l.weight
                })
            })
            .collect();
        for (n, layer) in net.layers.iter().enumerate().rev() {
            let (dw, db) = &mut out[n];
            db.iter_mut().zip(&err).for_each(|(d, e)| *d += e);
            let mut back = vec![0.0; layer.inputs];
            let rows = dw.chunks_exact_mut(layer.outputs).zip(layer.w.chunks_exact(layer.outputs));
            // У молчащего нейрона (0 после ReLU) учить нечего, и назад через него ничего не идёт
            for ((x, back), (dw, w)) in acts[n].iter().zip(&mut back).zip(rows).filter(|((x, _), _)| **x != 0.0) {
                dw.iter_mut().zip(&err).for_each(|(d, e)| *d += x * e);
                *back = w.iter().zip(&err).map(|(w, e)| w * e).sum();
            }
            err = back;
        }
    }
    for ((dw, db), l) in out.iter_mut().zip(&net.layers) {
        dw.iter_mut().zip(&l.w).for_each(|(d, w)| *d = *d / all.max(1e-6) + L2 * w);
        db.iter_mut().for_each(|d| *d /= all.max(1e-6));
    }
    out
}

struct Adam {
    turn: i32,
    mean: Grads,
    square: Grads,
}

impl Adam {
    fn new(net: &Net) -> Self {
        Self { turn: 0, mean: zeros(&net.layers), square: zeros(&net.layers) }
    }

    fn step(&mut self, layers: &mut [Layer], grads: &Grads) {
        const A: f32 = 0.9;
        const B: f32 = 0.999;
        self.turn += 1;
        let (a, b) = (1.0 - A.powi(self.turn), 1.0 - B.powi(self.turn));
        let go = |p: &mut [f32], g: &[f32], m: &mut [f32], v: &mut [f32]| {
            for j in 0..p.len() {
                m[j] = A * m[j] + (1.0 - A) * g[j];
                v[j] = B * v[j] + (1.0 - B) * g[j] * g[j];
                p[j] -= STEP * (m[j] / a) / ((v[j] / b).sqrt() + 1e-8);
            }
        };
        for (n, l) in layers.iter_mut().enumerate() {
            go(&mut l.w, &grads[n].0, &mut self.mean[n].0, &mut self.square[n].0);
            go(&mut l.b, &grads[n].1, &mut self.mean[n].1, &mut self.square[n].1);
        }
    }
}
