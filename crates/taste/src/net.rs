//! Сеть вкуса: веса, подсчёт, запись в базу.

use serde::{Deserialize, Serialize};

use crate::{
    Own,
    features::{Features, NAMES, WIDTH},
};

/// Что сеть предсказывает, по порядку: досмотрит, понравится, бросит.
pub const HEADS: [&str; 3] = ["finish", "like", "drop"];

/// Вход дальше стольких отклонений от среднего обрезается: небывалый тайтл не должен уводить сеть в крайность
const CLIP: f32 = 5.0;
/// Таких весов у нормально обученной сети не бывает
const MAX_WEIGHT: f32 = 1e4;
const MAX_LAYER: usize = 256;
/// Меняется вместе со смыслом признаков, даже если имена прежние
const FORMAT: u32 = 1;

/// Полносвязный слой: `w` — `inputs × outputs` по строкам.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Layer {
    pub inputs: usize,
    pub outputs: usize,
    pub w: Vec<f32>,
    pub b: Vec<f32>,
}

/// Обученная сеть.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Net {
    format: u32,
    names: Vec<String>,
    pub(crate) mean: Vec<f32>,
    /// Единица на отклонение; 0 — признак при обучении не менялся, и сеть его не видит
    pub(crate) scale: Vec<f32>,
    pub(crate) layers: Vec<Layer>,
    /// Точнее ли она с поправкой для каждого человека ([`Own`](crate::Own)): решает экзамен
    #[serde(default)]
    pub(crate) personal: bool,
}

/// Вероятности, 0…1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Odds {
    pub finish: f32,
    pub like: f32,
    pub drop: f32,
}

impl Odds {
    /// Одно число для порядка, примерно −1…1,5. Смешивать с правилами — относительно среднего по кандидатам.
    pub fn value(&self) -> f32 {
        0.5 * self.finish + self.like - 0.8 * self.drop
    }
}

impl Net {
    pub(crate) fn new(mean: Vec<f32>, scale: Vec<f32>, layers: Vec<Layer>) -> Self {
        Self { format: FORMAT, names: NAMES.map(String::from).to_vec(), mean, scale, layers, personal: false }
    }

    /// Вероятности для каждой пары, в том же порядке.
    pub fn score(&self, rows: &[Features], own: Option<&Own>) -> Vec<Odds> {
        rows.iter().map(|r| self.with(own, r)).map(|[finish, like, drop]| Odds { finish, like, drop }).collect()
    }

    /// Нужна ли этой сети поправка.
    pub fn personal(&self) -> bool {
        self.personal
    }

    pub(crate) fn with(&self, own: Option<&Own>, row: &Features) -> [f32; 3] {
        let mut acts = vec![Vec::new(); self.layers.len() + 1];
        self.input(row, &mut acts[0]);
        let shift = own.map_or([0.0; 3], |o| o.shift(&acts[0]));
        self.forward(&mut acts);
        let last = &acts[self.layers.len()];
        [0, 1, 2].map(|h| sigmoid(last[h] + shift[h]))
    }

    pub(crate) fn odds(&self, rows: &[Features]) -> Vec<[f32; 3]> {
        self.logits(rows).into_iter().map(|z| z.map(sigmoid)).collect()
    }

    /// Молчит ли предсказание: см. [`Net::hush`].
    pub(crate) fn silent(&self, head: usize) -> bool {
        self.layers.last().is_none_or(|l| l.w.iter().skip(head).step_by(HEADS.len()).all(|w| *w == 0.0))
    }

    pub(crate) fn logits(&self, rows: &[Features]) -> Vec<[f32; 3]> {
        let mut out = Vec::with_capacity(rows.len());
        let mut acts = vec![Vec::new(); self.layers.len() + 1];
        for r in rows {
            self.input(r, &mut acts[0]);
            self.forward(&mut acts);
            let last = &acts[self.layers.len()];
            out.push([0, 1, 2].map(|h| last[h]));
        }
        out
    }

    /// Вход первого слоя.
    pub(crate) fn input(&self, row: &Features, out: &mut Vec<f32>) {
        out.clear();
        out.extend(row.0.iter().zip(&self.mean).zip(&self.scale).map(|((x, m), s)| ((x - m) * s).clamp(-CLIP, CLIP)));
    }

    /// Проходит слои: `acts[0]` — вход, `acts[i]` — выход слоя `i`, у последнего — логиты.
    pub(crate) fn forward(&self, acts: &mut [Vec<f32>]) {
        for (n, l) in self.layers.iter().enumerate() {
            let (before, after) = acts.split_at_mut(n + 1);
            let out = &mut after[0];
            out.clear();
            out.extend_from_slice(&l.b);
            for (x, w) in before[n].iter().zip(l.w.chunks_exact(l.outputs)).filter(|(x, _)| **x != 0.0) {
                out.iter_mut().zip(w).for_each(|(o, w)| *o += x * w);
            }
            if n + 1 < self.layers.len() {
                out.iter_mut().for_each(|x| *x = x.max(0.0));
            }
        }
    }

    /// Заставляет выход `head` отвечать одинаково всем: учить или проверить его было не на чем.
    pub(crate) fn hush(&mut self, head: usize, rate: f32) {
        if let Some(l) = self.layers.last_mut() {
            l.w.iter_mut().skip(head).step_by(HEADS.len()).for_each(|w| *w = 0.0);
            l.b[head] = logit(rate);
        }
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        serde_json::to_vec(self).unwrap_or_default()
    }

    /// Читает веса из базы. Другой набор признаков, неверные размеры или не числа — ошибка: такой сетью считать нельзя.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        let net: Self = serde_json::from_slice(bytes).map_err(|e| format!("веса не читаются: {e}"))?;
        net.check()?;
        Ok(net)
    }

    pub(crate) fn check(&self) -> Result<(), String> {
        if self.format != FORMAT || !self.names.iter().eq(NAMES.iter()) {
            return Err("сеть обучена на других признаках".into());
        }
        let good = |v: &[f32], n: usize| v.len() == n && v.iter().all(|x| x.is_finite() && x.abs() < MAX_WEIGHT);
        if !good(&self.mean, WIDTH) || !good(&self.scale, WIDTH) {
            return Err("нормировка испорчена".into());
        }
        let mut width = WIDTH;
        for l in &self.layers {
            let fits = l.inputs == width && (1..=MAX_LAYER).contains(&l.outputs);
            if !fits || !good(&l.w, l.inputs * l.outputs) || !good(&l.b, l.outputs) {
                return Err("слои испорчены".into());
            }
            width = l.outputs;
        }
        if self.layers.is_empty() || width != HEADS.len() {
            return Err("у сети не те выходы".into());
        }
        Ok(())
    }
}

pub(crate) fn sigmoid(x: f32) -> f32 {
    1.0 / (1.0 + (-x.clamp(-30.0, 30.0)).exp())
}

pub(crate) fn logit(p: f32) -> f32 {
    let p = p.clamp(0.01, 0.99);
    (p / (1.0 - p)).ln()
}
