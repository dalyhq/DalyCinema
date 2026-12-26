//! Поправка для одного человека поверх общей сети.
//!
//! Общая сеть знает, что верно для большинства. Если один бросает длинное, а другой — короткое, в среднем выходит ничего.
//! Поправка учится на ответах самого человека — насколько общая сеть ошибается именно с ним. Пока ответов мало, она почти ноль.

use crate::{
    Net, Past, World,
    features::WIDTH,
    history::Row,
    net::{HEADS, sigmoid},
    study::{cases, freshness},
    train::Lesson,
};

/// Насколько неохотно поправка отходит от общей сети. При 3 она заучивала случайное, при 40 узнавала привычки вдвое позже (сводка
/// `own_table` в тестах)
const HOLD: f32 = 12.0;
const STEPS: usize = 60;
/// Старше последних стольких ответов не смотрим: дело идёт на каждое действие человека
const MOST: usize = 300;

/// Сдвиг логитов: по весу на признак и общий, для каждого предсказания.
#[derive(Debug, Clone, PartialEq)]
pub struct Own([[f32; WIDTH + 1]; HEADS.len()]);

impl Own {
    /// Учит на исходах, известных к моменту `now_unix`. Учиться не на чем — `None`.
    pub fn of(net: &Net, world: &World, past: &Past, now_unix: i64) -> Option<Self> {
        let mut rows: Vec<(usize, Row)> = past.rows(now_unix).into_iter().filter(|r| !r.weak).map(|r| (0, r)).collect();
        rows.drain(..rows.len().saturating_sub(MOST));
        let lessons: Vec<Lesson> = cases(world, std::slice::from_ref(past), rows)
            .iter()
            .map(|c| Lesson { features: c.features, labels: c.row.labels, weight: freshness(now_unix - c.row.at_unix) })
            .collect();
        (!lessons.is_empty()).then(|| Self::fit(net, &lessons))
    }

    /// Логистическая регрессия поверх ответов сети. Метод Ньютона по одной координате: признаков мало, и шаг подбирать не нужно.
    pub(crate) fn fit(net: &Net, lessons: &[Lesson]) -> Self {
        let mut x = Vec::new();
        let rows: Vec<[f32; WIDTH + 1]> = lessons
            .iter()
            .map(|l| {
                net.input(&l.features, &mut x);
                line(&x)
            })
            .collect();
        let base = net.logits(&lessons.iter().map(|l| l.features).collect::<Vec<_>>());
        let mut out = Self([[0.0; WIDTH + 1]; HEADS.len()]);
        for h in 0..HEADS.len() {
            if net.silent(h) {
                continue;
            }
            let known: Vec<usize> = (0..lessons.len()).filter(|i| lessons[*i].labels[h].is_some()).collect();
            let mut z: Vec<f32> = known.iter().map(|i| base[*i][h]).collect();
            for _ in 0..STEPS {
                let mut moved = 0f32;
                for j in 0..=WIDTH {
                    let (mut g, mut c) = (HOLD * out.0[h][j], HOLD);
                    for (i, z) in known.iter().zip(&z) {
                        let (v, w, y) = (rows[*i][j], lessons[*i].weight, lessons[*i].labels[h] == Some(true));
                        let p = sigmoid(*z);
                        g += w * (p - f32::from(u8::from(y))) * v;
                        c += w * 0.25 * v * v;
                    }
                    let step = g / c;
                    out.0[h][j] -= step;
                    known.iter().zip(&mut z).for_each(|(i, z)| *z -= step * rows[*i][j]);
                    moved = moved.max(step.abs());
                }
                if moved < 1e-3 {
                    break;
                }
            }
        }
        out
    }

    pub(crate) fn shift(&self, input: &[f32]) -> [f32; HEADS.len()] {
        let x = line(input);
        self.0.map(|w| w.iter().zip(&x).map(|(w, x)| w * x).sum())
    }
}

fn line(input: &[f32]) -> [f32; WIDTH + 1] {
    std::array::from_fn(|j| input.get(j).copied().unwrap_or(1.0))
}
