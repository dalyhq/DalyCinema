//! Векторы целого каталога вместе.
//!
//! Модель кладёт все тексты в узкий пучок: у любых двух сходство 0,72…0,85, а некоторые близки ко всему сразу. Поэтому из каждого
//! вектора вычитается средний по каталогу — остаётся то, чем описание отличается от остальных.

use crate::{DIM, close};

/// Меньше тайтлов — средний вектор описывал бы их самих, а не общий фон
const ENOUGH: usize = 12;

pub struct Space {
    mean: Vec<f32>,
    /// Подряд по `DIM` чисел; у тайтла без описания — нули
    all: Vec<f32>,
    known: usize,
}

impl Space {
    /// По вектору на тайтл, в его порядке. `None` — описания нет или оно ещё не посчитано.
    pub fn new(rows: &[Option<Vec<f32>>]) -> Self {
        let mut mean = vec![0f32; DIM];
        let known = rows.iter().flatten().filter(|v| v.len() == DIM).count();
        if known >= ENOUGH {
            for v in rows.iter().flatten().filter(|v| v.len() == DIM) {
                mean.iter_mut().zip(v).for_each(|(m, v)| *m += v / known as f32);
            }
        }
        let mut all = vec![0f32; rows.len() * DIM];
        for (to, v) in all.as_chunks_mut::<DIM>().0.iter_mut().zip(rows) {
            if let Some(v) = v.as_ref().filter(|v| v.len() == DIM) {
                centre(to, v, &mean);
            }
        }
        Self { mean, all, known }
    }

    /// У скольких тайтлов есть вектор.
    pub fn known(&self) -> usize {
        self.known
    }

    fn row(&self, i: usize) -> &[f32] {
        self.all.get(i * DIM..(i + 1) * DIM).unwrap_or(&[])
    }

    pub fn has(&self, i: usize) -> bool {
        self.row(i).iter().any(|v| *v != 0.0)
    }

    /// Сходство двух тайтлов, −1…1; 0 — и когда вектора нет.
    pub fn pair(&self, a: usize, b: usize) -> f32 {
        close(self.row(a), self.row(b))
    }

    /// Сходство тайтла со всеми.
    pub fn near(&self, i: usize) -> Vec<f32> {
        self.to(self.row(i))
    }

    /// Сходство запроса со всеми. Запросы лежат своим пучком, но отличие от фона каталога у них то же.
    pub fn query(&self, v: &[f32]) -> Vec<f32> {
        let mut own = vec![0f32; DIM];
        if v.len() == DIM {
            centre(&mut own, v, &self.mean);
        }
        self.to(&own)
    }

    fn to(&self, v: &[f32]) -> Vec<f32> {
        self.all.as_chunks::<DIM>().0.iter().map(|row| if v.is_empty() { 0.0 } else { close(v, row) }).collect()
    }
}

fn centre(to: &mut [f32], v: &[f32], mean: &[f32]) {
    to.iter_mut().zip(v.iter().zip(mean)).for_each(|(t, (v, m))| *t = v - m);
    let long = to.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-9);
    to.iter_mut().for_each(|v| *v /= long);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Общий фон и своя примета: `at` — в каком числе.
    fn text(at: usize, noise: usize) -> Option<Vec<f32>> {
        let mut v = vec![0.05; DIM];
        v[at] += 0.3;
        v[noise] += 0.05;
        let long = v.iter().map(|x| x * x).sum::<f32>().sqrt();
        Some(v.into_iter().map(|x| x / long).collect())
    }

    #[test]
    fn background_does_not_make_texts_close() {
        let mut rows: Vec<_> = (0..30).map(|i| text(i % 3, 10 + i)).collect();
        rows.push(None);
        let raw = close(rows[0].as_ref().unwrap(), rows[1].as_ref().unwrap());
        let s = Space::new(&rows);
        assert!(raw > 0.8, "до вычитания похоже всё: {raw}");
        assert!(s.pair(0, 3) > 0.7 && s.pair(0, 1) < 0.0, "{} {}", s.pair(0, 3), s.pair(0, 1));
        assert_eq!((s.known(), s.has(0), s.has(30), s.pair(0, 30)), (30, true, false, 0.0));
        let near = s.query(rows[4].as_ref().unwrap());
        assert!(near[1] > 0.7 && near[0] < 0.1 && near.len() == 31, "{near:?}");
        assert!(s.near(99).iter().all(|v| *v == 0.0), "незнакомый тайтл ни на что не похож");
    }

    #[test]
    fn small_catalog_keeps_its_vectors() {
        let s = Space::new(&[text(0, 9), text(1, 9)]);
        assert!(s.pair(0, 1) > 0.0 && (s.pair(0, 0) - 1.0).abs() < 1e-4);
    }
}
