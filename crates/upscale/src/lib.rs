//! Улучшение картинки на процессоре: сеть дорисовывает яркость вдвое, цвет растягивается вместе с ней.

mod kernel;
pub mod net;
pub mod work;

pub use net::{Input, Net};

/// Файл сети по имени: те же, что у сайта и приложений.
pub fn file(name: &str) -> Option<&'static [u8]> {
    macro_rules! nets {
        ($($n:literal)+) => { match name { $($n => Some(include_bytes!(concat!("../../../apps/web/public/upscale/", $n, ".nn")).as_slice()),)+ _ => None } };
    }
    nets!("light" "fine" "fine-clean" "max" "max-clean")
}

#[cfg(test)]
mod tests {
    use super::*;

    const LUMA: [f32; 3] = [0.2126, 0.7152, 0.0722];

    fn sample(name: &str) -> Vec<u8> {
        std::fs::read(format!("{}/../../tools/upscale/samples/{name}.rgb", env!("CARGO_MANIFEST_DIR"))).unwrap()
    }
    /// Билинейно вдвое, как текстура с прижатыми краями.
    fn twice(a: &[[f32; 3]], (w, h): (usize, usize)) -> Vec<[f32; 3]> {
        let spot = |i: usize, n: usize| {
            let at = (i as f32 + 0.5) / 2.0 - 0.5;
            let (lo, f) = (at.floor(), at - at.floor());
            ((lo.max(0.0) as usize).min(n - 1), ((lo + 1.0) as usize).min(n - 1), f)
        };
        (0..4 * w * h)
            .map(|i| {
                let ((x0, x1, fx), (y0, y1, fy)) = (spot(i % (2 * w), w), spot(i / (2 * w), h));
                std::array::from_fn(|c| {
                    let at = |x: usize, y: usize| a[y * w + x][c];
                    (at(x0, y0) * (1.0 - fx) + at(x1, y0) * fx) * (1.0 - fy) + (at(x0, y1) * (1.0 - fx) + at(x1, y1) * fx) * fy
                })
            })
            .collect()
    }

    #[test]
    fn nets_agree_with_the_reference() {
        let size = (64, 48);
        let rgb: Vec<[f32; 3]> = sample("in").as_chunks::<3>().0.iter().map(|p| p.map(|v| f32::from(v) / 255.0)).collect();
        let luma = |p: &[f32; 3]| p.iter().zip(LUMA).map(|(v, k)| v * k).sum::<f32>();
        let base = twice(&rgb, size);
        for name in ["light", "fine", "fine-clean", "max", "max-clean"] {
            let net = Net::parse(file(name).unwrap()).unwrap();
            let frame: Vec<f32> = match net.input {
                Input::Luma => rgb.iter().map(luma).collect(),
                Input::Rgb => rgb.iter().flat_map(|p| [p[0], p[1], p[2], 0.0]).collect(),
            };
            let mut out = vec![0.0; 4 * size.0 * size.1];
            net.run(&frame, size, 3, |v| v, &mut out);
            let made = base.iter().zip(&out).flat_map(|(b, v)| {
                let delta = if net.input == Input::Luma { v.clamp(0.0, 1.0) - luma(b) } else { *v };
                b.map(|c| ((c + delta).clamp(0.0, 1.0) * 255.0).round() as i32)
            });
            let worst = made.zip(sample(name)).map(|(a, b)| (a - i32::from(b)).abs()).max().unwrap();
            println!("{name}: расхождение {worst} из 255");
            assert!(worst <= 3, "{name}: {worst}");
        }
    }

    /// Плитки не видны: большой кадр, порезанный на части, и он же, посчитанный кусками с запасом, совпадают.
    #[test]
    fn tiles_leave_no_seams() {
        let net = Net::parse(file("fine").unwrap()).unwrap();
        let (w, h) = (391, 407);
        let dot = |x: usize, y: usize| ((x * 7 + y * 13) % 97) as f32 / 97.0 * if (x / 9 + y / 11).is_multiple_of(2) { 1.0 } else { 0.4 };
        let frame: Vec<f32> = (0..w * h).map(|i| dot(i % w, i / w)).collect();
        let mut all = vec![0.0; 4 * w * h];
        net.run(&frame, (w, h), 4, |v| v, &mut all);
        // Кусок вокруг стыка плиток: своих стыков у него здесь нет
        let (x0, y0, n) = (90, 95, 90);
        let part: Vec<f32> = (0..n * n).map(|i| dot(x0 + i % n, y0 + i / n)).collect();
        let mut small = vec![0.0; 4 * n * n];
        net.run(&part, (n, n), 1, |v| v, &mut small);
        for y in 20..2 * n - 20 {
            for x in 20..2 * n - 20 {
                let (a, b) = (small[y * 2 * n + x], all[(y + 2 * y0) * 2 * w + x + 2 * x0]);
                assert!((a - b).abs() < 1e-4, "{x}×{y}: {a} и {b}");
            }
        }
    }

    #[test]
    fn broken_files_are_refused() {
        let good = file("light").unwrap();
        for bad in [&b"RIFF"[..], &good[..7], &good[..900], &good[..good.len() - 40]] {
            assert!(Net::parse(bad).is_err());
        }
    }
}
