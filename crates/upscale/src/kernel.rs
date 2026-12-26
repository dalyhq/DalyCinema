//! Свёртка одной строки. Веса лежат так, что на каждое число входа приходится сразу `N` выходов: это и есть вектор.

/// Из чего считается строка: `rows` — строки входа вместе с каймой, у каждой точки `span / rows.len()` чисел.
pub struct Row<'a, const N: usize> {
    pub rows: &'a [&'a [f32]],
    /// Чисел входа на точку
    pub deep: usize,
    /// По `N` весов на каждое число окна: строка ядра, потом точка, потом канал
    pub weights: &'a [[f32; N]],
    pub bias: &'a [f32; N],
}

/// `P` точек разом: столько сумм помещается в регистры, и веса читаются из памяти один раз на всех.
#[inline(always)]
fn group<const N: usize, const P: usize, const FMA: bool>(r: &Row<N>, x: usize) -> [[f32; N]; P] {
    let span = r.weights.len() / r.rows.len();
    let mut sum = [*r.bias; P];
    for (row, weights) in r.rows.iter().zip(r.weights.chunks_exact(span)) {
        let window = &row[x * r.deep..(x + P - 1) * r.deep + span];
        for (j, w) in weights.iter().enumerate() {
            for (p, sum) in sum.iter_mut().enumerate() {
                // SAFETY: p < P и j < span, а длина окна — (P - 1) * deep + span
                let v = unsafe { *window.get_unchecked(p * r.deep + j) };
                for (s, w) in sum.iter_mut().zip(w) {
                    *s = if FMA { v.mul_add(*w, *s) } else { v * *w + *s };
                }
            }
        }
    }
    sum
}

/// Пишет `N` чисел каждой точки в `out`, начиная с канала `at`; у точки в `out` всего `wide` каналов.
#[inline(always)]
fn row<const N: usize, const P: usize, const FMA: bool>(r: &Row<N>, out: &mut [f32], wide: usize, at: usize) {
    let n = out.len() / wide;
    let mut put = |x: usize, sums: &[[f32; N]]| {
        for (i, s) in sums.iter().enumerate() {
            out[(x + i) * wide + at..][..N].copy_from_slice(s);
        }
    };
    let mut x = 0;
    while x + P <= n {
        put(x, &group::<N, P, FMA>(r, x));
        x += P;
    }
    while x < n {
        put(x, &group::<N, 1, FMA>(r, x));
        x += 1;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cpu {
    #[cfg(target_arch = "x86_64")]
    Avx512,
    #[cfg(target_arch = "x86_64")]
    Avx2,
    Plain,
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx512f,avx512vl,avx2,fma")]
fn avx512<const N: usize>(r: &Row<N>, out: &mut [f32], wide: usize, at: usize) {
    row::<N, 12, true>(r, out, wide, at);
}
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
fn avx2<const N: usize>(r: &Row<N>, out: &mut [f32], wide: usize, at: usize) {
    row::<N, 6, true>(r, out, wide, at);
}

impl Cpu {
    /// Лучшее, что умеет этот процессор.
    pub fn best() -> Self {
        #[cfg(target_arch = "x86_64")]
        {
            if is_x86_feature_detected!("avx512f") && is_x86_feature_detected!("avx512vl") && is_x86_feature_detected!("fma") {
                return Self::Avx512;
            }
            if is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma") {
                return Self::Avx2;
            }
        }
        Self::Plain
    }

    pub fn row<const N: usize>(self, r: &Row<N>, out: &mut [f32], wide: usize, at: usize) {
        match self {
            // SAFETY: эти варианты выдаёт только `best`, и только если процессор их умеет
            #[cfg(target_arch = "x86_64")]
            Self::Avx512 => unsafe { avx512(r, out, wide, at) },
            #[cfg(target_arch = "x86_64")]
            Self::Avx2 => unsafe { avx2(r, out, wide, at) },
            // У ARM сложение с умножением есть всегда, у старого x86 оно было бы вызовом функции
            Self::Plain => row::<N, 4, { cfg!(target_arch = "aarch64") }>(r, out, wide, at),
        }
    }
}
