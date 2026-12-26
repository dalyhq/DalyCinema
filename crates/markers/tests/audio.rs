//! Поиск на синтетическом звуке: «музыка» — случайные аккорды, «серия» — своя музыка и шум.

use std::f32::consts::TAU;

use dalycinema_markers::*;

const RATE: usize = SAMPLE_RATE as usize;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn unit(&mut self) -> f32 {
        (self.next() % 100_000) as f32 / 100_000.0
    }
}

/// Мелодия: аккорды по 0,25–0,6 с, у каждого зерна своя.
fn music(seed: u64, secs: f32) -> Vec<f32> {
    let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let total = (secs * RATE as f32) as usize;
    let mut out = Vec::with_capacity(total);
    while out.len() < total {
        let n = ((0.25 + r.unit() * 0.35) * RATE as f32) as usize;
        let notes: Vec<(f32, f32)> = (0..3).map(|_| (110.0 * 2f32.powf((r.next() % 36) as f32 / 12.0), 0.3 + r.unit() * 0.7)).collect();
        for i in 0..n.min(total - out.len()) {
            let t = i as f32 / RATE as f32;
            let fade = (-t * 2.0).exp();
            let s: f32 = notes.iter().map(|(f, a)| a * ((TAU * f * t).sin() + 0.4 * (TAU * 2.0 * f * t).sin())).sum();
            out.push(s * fade * 0.2);
        }
    }
    out
}

/// Содержание серии: своя мелодия плюс «речь» — шум с огибающей.
fn scene(seed: u64, secs: f32) -> Vec<f32> {
    let mut r = Rng(seed.wrapping_mul(0x5851_F42D_4C95_7F2D) | 1);
    let mut low = 0.0;
    music(seed ^ 0xABCD, secs)
        .into_iter()
        .enumerate()
        .map(|(i, m)| {
            low = low * 0.8 + (r.unit() - 0.5) * 0.4;
            let talk = ((i as f32 / RATE as f32) * 3.1 + seed as f32).sin().max(0.0);
            m * 0.7 + low * talk
        })
        .collect()
}

fn noisy(mut s: Vec<f32>, seed: u64, volume: f32, noise: f32) -> Vec<f32> {
    let mut r = Rng(seed | 1);
    for x in &mut s {
        *x = *x * volume + (r.unit() - 0.5) * noise;
    }
    s
}

fn print(parts: &[&[f32]]) -> Vec<u32> {
    let mut f = Fingerprinter::new();
    for p in parts {
        let pcm: Vec<i16> = p.iter().map(|x| (x.clamp(-1.0, 1.0) * 32_000.0) as i16).collect();
        for chunk in pcm.chunks(4096) {
            f.push(chunk);
        }
    }
    f.finish()
}

fn head(id: usize, parts: &[&[f32]]) -> EpisodeAudio {
    EpisodeAudio { id, duration_ms: 1_440_000, head: print(parts), ..Default::default() }
}

#[track_caller]
fn near(f: &Found, start_s: f64, end_s: f64) {
    let (s, e) = (f.start_ms as f64 / 1000.0, f.end_ms as f64 / 1000.0);
    assert!((s - start_s).abs() < 0.8 && (e - end_s).abs() < 0.8, "серия {}: вышло {s:.1}–{e:.1}, ждали {start_s:.1}–{end_s:.1}", f.id);
}

/// Одинаковый опенинг на разных местах, при другой громкости и с шумом.
#[test]
fn same_opening_shifted_and_noisy() {
    let op = music(7, 90.0);
    let starts = [30.0, 47.3, 5.0, 61.8];
    let season: Vec<_> = starts
        .iter()
        .enumerate()
        .map(|(i, at)| {
            let i64 = i as u64 + 1;
            let copy = noisy(op.clone(), i64, 1.0 - i as f32 * 0.2, 0.03 * i as f32);
            head(i + 1, &[&scene(i64 * 11, *at), &copy, &scene(i64 * 17, 80.0)])
        })
        .collect();
    let found = detect(&season, &Config::default());
    assert_eq!(found.len(), 4, "{found:#?}");
    for (f, at) in found.iter().zip(starts) {
        near(f, at as f64, at as f64 + 90.0);
        assert!(f.confidence >= 0.9 && f.group == Some(0) && f.kind == Kind::Opening, "{f:?}");
    }
}

/// Опенинг сменился после третьей серии, у последней его нет вовсе.
#[test]
fn opening_changes_and_missing() {
    let (a, b) = (music(21, 88.0), music(22, 90.0));
    let mut season: Vec<_> = (1..=6)
        .map(|i| {
            let op = if i <= 3 { &a } else { &b };
            head(i, &[&scene(i as u64 * 3, 20.0 + i as f32), op, &scene(i as u64 * 5, 60.0)])
        })
        .collect();
    season.push(head(7, &[&scene(777, 170.0)]));
    let found = detect(&season, &Config::default());
    let groups: Vec<_> = found.iter().map(|f| (f.id, f.group.unwrap())).collect();
    assert_eq!(groups, [(1, 0), (2, 0), (3, 0), (4, 1), (5, 1), (6, 1)]);
}

/// Укороченный опенинг: у полных серий границы полные, у короткой — свои.
#[test]
fn shortened_opening() {
    let op = music(31, 90.0);
    let mut season: Vec<_> = (1..=4).map(|i| head(i, &[&scene(i as u64 * 7, 25.0), &op, &scene(i as u64 * 9, 60.0)])).collect();
    season.push(head(5, &[&scene(500, 40.0), &op[..30 * RATE], &scene(501, 90.0)]));
    let found = detect(&season, &Config::default());
    assert_eq!(found.len(), 5, "{found:#?}");
    for f in &found[..4] {
        near(f, 25.0, 115.0);
    }
    near(&found[4], 40.0, 70.0);
    assert!(found[4].confidence < found[0].confidence);
}

/// Заставка студии, тишина и разные серии опенингом не считаются.
#[test]
fn logo_silence_and_nothing() {
    let logo = music(41, 8.0);
    let quiet = vec![0.0; 60 * RATE];
    let season: Vec<_> = (1..=4).map(|i| head(i, &[&logo, &scene(i as u64 * 13, 50.0), &quiet, &scene(i as u64 * 19, 50.0)])).collect();
    let found = detect(&season, &Config::default());
    assert!(found.is_empty(), "{found:#?}");
    let silent: Vec<_> = (1..=3).map(|i| head(i, &[&quiet])).collect();
    assert!(detect(&silent, &Config::default()).is_empty());
    assert!(detect(&[], &Config::default()).is_empty());
    let empty: Vec<_> = (1..=3).map(|id| EpisodeAudio { id, ..Default::default() }).collect();
    assert!(detect(&empty, &Config::default()).is_empty());
}

/// Та же песня ещё раз звучит в середине, а фоновая тема повторяется далеко от начала.
#[test]
fn repeated_song_and_background_theme() {
    let op = music(51, 90.0);
    let theme = music(52, 40.0);
    let season: Vec<_> = (1..=3u64)
        .map(|i| {
            let mid = 60.0 + i as f32 * 9.0;
            head(
                i as usize,
                &[&scene(i, 15.0), &op, &scene(i + 40, mid), &op[..45 * RATE], &scene(i + 60, 90.0), &theme, &scene(i + 90, 20.0)],
            )
        })
        .collect();
    let found = detect(&season, &Config::default());
    assert_eq!(found.len(), 3, "{found:#?}");
    found.iter().for_each(|f| near(f, 15.0, 105.0));

    // Одна только тема на шестой минуте — не опенинг
    let season: Vec<_> = (1..=2u64)
        .map(|i| {
            let mut e = head(i as usize, &[&scene(i + 200, 60.0), &theme, &scene(i + 300, 60.0)]);
            e.head_offset_ms = 300_000;
            e
        })
        .collect();
    let found = detect(&season, &Config::default());
    assert!(found.is_empty(), "{found:#?}");
}

#[test]
fn ending_in_tail_up_to_the_very_end() {
    let ed = music(61, 90.0);
    let season: Vec<_> = (1..=3u64)
        .map(|i| {
            let before = 40.0 + i as f32 * 4.0;
            let tail = print(&[&scene(i + 5, before), &ed]);
            EpisodeAudio {
                id: i as usize,
                duration_ms: 1_440_000,
                tail,
                tail_offset_ms: 1_440_000 - ((before + 90.0) * 1000.0) as i64,
                ..Default::default()
            }
        })
        .collect();
    let found = detect(&season, &Config::default());
    assert_eq!(found.len(), 3, "{found:#?}");
    for f in &found {
        assert_eq!(f.kind, Kind::Ending);
        near(f, 1350.0, 1440.0);
    }
}

/// Два подтверждения — ещё не повод пропускать само.
#[test]
fn two_episodes_need_confirmation() {
    let op = music(71, 90.0);
    let season: Vec<_> = (1..=2u64).map(|i| head(i as usize, &[&scene(i, 20.0), &op, &scene(i + 9, 40.0)])).collect();
    let found = detect(&season, &Config::default());
    assert_eq!(found.len(), 2);
    assert!(found.iter().all(|f| f.confidence < 0.8), "{found:#?}");
}

#[test]
fn references_find_new_episode() {
    let op = music(81, 90.0);
    let season: Vec<_> = (1..=3u64).map(|i| head(i as usize, &[&scene(i, 20.0), &op, &scene(i + 9, 60.0)])).collect();
    let found = detect(&season, &Config::default());
    let r = Reference::cut(&season[0], &found[0], 0, true).expect("эталон");
    let new = head(9, &[&scene(99, 73.0), &noisy(op.clone(), 5, 0.6, 0.04), &scene(98, 60.0)]);
    let hit = match_references(std::slice::from_ref(&r), &new, &Config::default());
    assert_eq!(hit.len(), 1);
    near(&hit[0], 73.0, 163.0);
    assert!(hit[0].confidence > 0.85 && hit[0].group == Some(0));
    let other = head(10, &[&scene(100, 200.0)]);
    assert!(match_references(&[r], &other, &Config::default()).is_empty());
}

/// Сезон из 24 серий с 10 минутами начала и 6 минутами конца. Отпечатки случайные: меряем поиск.
#[test]
fn full_season_is_fast() {
    let mut r = Rng(4242);
    let mut rand = |n: usize| -> Vec<u32> { (0..n).map(|_| (r.next() >> 16) as u32).collect() };
    let (op, ed) = (rand(730), rand(730));
    let season: Vec<_> = (0..24usize)
        .map(|id| {
            let mut head = rand(4850);
            let at = 200 + id * 37;
            head[at..at + 730].copy_from_slice(&op);
            let mut tail = rand(2900);
            tail[1500..2230].copy_from_slice(&ed);
            EpisodeAudio { id, duration_ms: 1_440_000, head, head_offset_ms: 0, tail, tail_offset_ms: 1_080_000 }
        })
        .collect();
    let t = std::time::Instant::now();
    let found = detect(&season, &Config::default());
    let took = t.elapsed();
    assert_eq!(found.len(), 48);
    assert!(took.as_secs_f32() < if cfg!(debug_assertions) { 20.0 } else { 2.0 }, "{took:?}");
}
