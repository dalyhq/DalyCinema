//! Dolby Vision без HDR10-слоя (профиль 5): цвета в нём записаны по-своему, и обычный декодер показывает
//! зелёно-фиолетовую картинку. Как их пересчитать, сказано в самом потоке, для каждой сцены отдельно.
//!
//! Ядра видеокарты на сервере обычно нет, а честный пересчёт каждой точки процессору не по силам. Поэтому здесь
//! считается таблица «было — стало» на 49³ цветов, а применяет её ffmpeg: это почти ничего не стоит. Описания сцен
//! читает отдельный ffmpeg без декодирования и немного раньше основного; таблицы уходят основному вторым входом, через stdin.
//! В ту же таблицу входит и приведение к обычному экрану: на выходе цепочки — готовый BT.709.

use std::{collections::VecDeque, io::Write, path::Path, time::Duration};

use anyhow::{Context, ensure};
use dolby_vision::rpu::{dovi_rpu::DoviRpu, rpu_data_mapping::DoviReshapingCurve};
use tokio::{io::AsyncReadExt, process::Command, sync::mpsc};

use super::{
    fmp4::{Event, Splitter},
    probe::{command, input},
};

/// Уровень таблицы: 7² = 49 ступеней на цвет, картинка 343×343
const LEVEL: usize = 7;
const STEPS: usize = LEVEL * LEVEL;
const SIDE: usize = LEVEL * LEVEL * LEVEL;
/// Кадры в потоке идут не по порядку показа, но дальше этого друг от друга не уходят
const SHUFFLE_MS: f64 = 1000.0;
/// Столько ждём следующего описания: раздача могла ещё не докачаться
const PATIENCE: Duration = Duration::from_secs(150);

/// Что нужно от файла: таблица для каждой сцены или одна на все кадры — для картинок.
#[derive(Clone, Copy)]
pub enum Take {
    Scenes { fps: Option<f32> },
    Still,
}

/// Подключает к `c` второй вход с таблицами и возвращает фильтр; размер кадра он не меняет. Звать до
/// выходных настроек, а готовую цепочку отдавать через `picture`; `nth` — сколько входов уже есть.
/// `at_ms` — что стоит в `-ss`, `start_ms` — с какого времени начинаются часы самого файла.
pub fn attach(c: &mut Command, nth: usize, path: &Path, at_ms: i64, start_ms: i64, tone: Tone, take: Take) -> anyhow::Result<String> {
    let (reader, writer) = std::io::pipe().context("pipe")?;
    // Без этого ffmpeg сам читал бы из stdin свои команды и съедал бы куски таблиц
    c.arg("-nostdin").stdin(reader);
    // Частота таблиц — целым числом тысячных: ffmpeg и мы считаем время одинаково
    let rate = match take {
        Take::Scenes { fps } => fps.filter(|f| (1.0..=240.0).contains(f)).map_or(25_000, |f| (f64::from(f) * 1000.0).round() as i64),
        Take::Still => 1000,
    };
    let (size, clock) = (format!("{SIDE}x{SIDE}"), format!("{rate}/1000"));
    c.args(["-f", "rawvideo", "-pixel_format", "gbrp12le", "-video_size", &size, "-framerate", &clock, "-i", "pipe:0"]);
    // Таблица начинает действовать на полкадра раньше своего кадра: округление времени не уведёт её на соседний
    let step = 1_000_000.0 / rate as f64;
    let start = (at_ms + start_ms) as f64 - step / 2.0;
    tokio::spawn(feed(path.to_path_buf(), at_ms, start, step, tone, matches!(take, Take::Still), writer));
    // Одна таблица на всё начинает действовать раньше любого кадра
    let shift = if matches!(take, Take::Still) { -1e6 } else { start / 1000.0 };
    Ok(format!(
        "scale=in_range=full:out_range=full,format=yuv444p12le,mergeplanes=format=gbrp12le:map0s=0:map0p=1:map1s=0:map1p=2:map2s=0:map2p=0[dv];\
         [{nth}:v]settb=AVTB,setpts=PTS+({shift:.6})/TB[dvt];\
         [dv][dvt]haldclut,setparams=range=pc:color_primaries=bt709:color_trc=bt709:colorspace=gbr,scale=out_color_matrix=bt709:out_range=tv,format=yuv420p"
    ))
}

/// Кадр из первого входа через цепочку фильтров. Двум входам нужен полный граф, одному хватает простого.
pub fn picture(c: &mut Command, filter: &str) {
    if filter.contains("[dvt]") {
        c.args(["-filter_complex", &format!("[0:V:0]{filter}[v]"), "-map", "[v]"]);
    } else {
        c.args(["-map", "0:V:0", "-vf", filter]);
    }
}

/// Цвета для картинки из файла: что поставить в цепочку фильтров перед остальным.
pub fn still(c: &mut Command, path: &Path, at_ms: i64, hdr: Option<&str>) -> anyhow::Result<String> {
    if hdr != Some("dv") {
        return Ok(String::new());
    }
    Ok(format!("{},", attach(c, 1, path, at_ms, 0, Tone::Hable, Take::Still)?))
}

async fn feed(path: std::path::PathBuf, at_ms: i64, start: f64, step: f64, tone: Tone, still: bool, mut writer: std::io::PipeWriter) {
    let (tx, mut rx) = mpsc::channel::<std::sync::Arc<Vec<u8>>>(2);
    // Труба полна, пока ffmpeg не заберёт прежнее; закрылась — он закончил или его остановили
    let writing = tokio::task::spawn_blocking(move || {
        while let Some(t) = rx.blocking_recv() {
            if writer.write_all(&t).is_err() {
                break;
            }
        }
    });
    if let Err(e) = tables(&path, at_ms, start, step, tone, still, &tx).await {
        tracing::warn!(error = format!("{e:#}"), "cannot read Dolby Vision metadata");
        // Описаний нет: общий пересчёт ближе к правде, чем никакого
        let _ = tx.send(Colors::default().table(tone).into()).await;
    }
    drop(tx);
    let _ = writing.await;
}

async fn tables(
    path: &Path,
    at_ms: i64,
    start: f64,
    step: f64,
    tone: Tone,
    still: bool,
    tx: &mpsc::Sender<std::sync::Arc<Vec<u8>>>,
) -> anyhow::Result<()> {
    let mut c = command("ffmpeg");
    c.args(["-v", "error", "-nostdin"]);
    if at_ms > 0 {
        c.args(["-ss", &format!("{:.3}", at_ms as f64 / 1000.0)]);
    }
    // Из каждого кадра остаётся только описание цветов: NAL с номером 62
    c.arg("-copyts").arg("-i").arg(input(path)).args(["-map", "0:V:0", "-c", "copy", "-bsf:v", "filter_units=pass_types=62"]);
    c.args([
        "-tag:v",
        "hvc1",
        "-movflags",
        "+frag_every_frame+empty_moov+default_base_moof+negative_cts_offsets+frag_discont",
        "-f",
        "mp4",
        "pipe:1",
    ]);
    c.stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null());
    let mut child = c.spawn().context("cannot start ffmpeg")?;
    let mut out = child.stdout.take().context("no stdout")?;
    let mut splitter = Splitter::default();
    let mut buf = vec![0u8; 64 * 1024];
    let mut clock = 1.0;
    let mut scenes: VecDeque<(f64, Colors)> = VecDeque::new();
    let mut now: Option<(Colors, std::sync::Arc<Vec<u8>>)> = None;
    let (mut seen, mut n) = (f64::MIN, 0u64);
    loop {
        let got = tokio::time::timeout(PATIENCE, out.read(&mut buf)).await.context("no more data")??;
        for event in splitter.push(&buf[..got])? {
            match event {
                Event::Init { timescale, .. } => clock = 1000.0 / f64::from(timescale),
                Event::Fragment { data, time, cts, .. } => {
                    let Some(colors) = colors_in(&data) else { continue };
                    let at = (time as f64 + cts as f64) * clock;
                    seen = seen.max(at);
                    let place = scenes.iter().rposition(|s| s.0 <= at).map_or(0, |i| i + 1);
                    scenes.insert(place, (at, colors));
                }
            }
        }
        let over = got == 0;
        ensure!(!over || now.is_some() || !scenes.is_empty(), "the file has no Dolby Vision metadata");
        // Таблица номер n действует с start + n·step: для неё годится последнее описание до начала следующей
        while !scenes.is_empty() && (over || seen - SHUFFLE_MS > start + (n + 1) as f64 * step) {
            let end = start + (n + 1) as f64 * step;
            let mut next = None;
            while scenes.front().is_some_and(|s| s.0 < end || now.is_none() && next.is_none()) {
                next = scenes.pop_front().map(|s| s.1);
            }
            if let Some(colors) = next.filter(|c| now.as_ref().is_none_or(|(was, _)| was != c)) {
                let made = colors.clone();
                now = Some((colors, tokio::task::spawn_blocking(move || made.table(tone)).await?.into()));
            }
            let Some((_, table)) = &now else { break };
            if tx.send(table.clone()).await.is_err() || still {
                return Ok(());
            }
            n += 1;
        }
        if over {
            return Ok(());
        }
    }
}

/// Описание цветов в отрезке: перед каждым NAL — его длина, четыре байта.
fn colors_in(fragment: &[u8]) -> Option<Colors> {
    let at = fragment.windows(4).position(|w| w == b"mdat")? + 4;
    let mut rest = &fragment[at..];
    while let Some((len, tail)) = rest.split_first_chunk::<4>() {
        let nal = tail.get(..u32::from_be_bytes(*len) as usize)?;
        if nal.first().is_some_and(|b| b >> 1 & 0x3f == 62) {
            return DoviRpu::parse_unspec62_nalu(nal).ok().as_ref().and_then(Colors::of);
        }
        rest = &tail[nal.len()..];
    }
    None
}

// ─── Пересчёт цвета ───

/// Кусок кривой: многочлен от своего цвета или от всех трёх сразу (MMR).
#[derive(Clone, Debug, PartialEq)]
enum Piece {
    Poly([f64; 3]),
    Cross { constant: f64, terms: Vec<[f64; 7]> },
}
/// Всё, что меняется от сцены к сцене.
#[derive(Clone, Debug, PartialEq)]
struct Colors {
    curves: [Vec<(f64, Piece)>; 3],
    /// Из записанного цвета — в L′M′S′, со сдвигом
    to_lms: [[f64; 3]; 3],
    offset: [f64; 3],
    /// Из линейных L′M′S′ — в обычные LMS
    crosstalk: [[f64; 3]; 3],
    /// Самое яркое место фильма, в сотнях нит
    peak: f64,
}

impl Default for Colors {
    /// Обычные для профиля 5 матрицы и ровные кривые.
    fn default() -> Self {
        let m = |v: [[i32; 3]; 3], by: f64| v.map(|r| r.map(|x| f64::from(x) / by));
        let line = || vec![(0.0, Piece::Poly([0.0, 1.0, 0.0]))];
        Self {
            curves: [line(), line(), line()],
            to_lms: m([[8192, 799, 1681], [8192, -933, 1091], [8192, 267, -5545]], 8192.0),
            offset: [0.0, 0.5, 0.5],
            peak: 10.0,
            crosstalk: m([[17081, -349, -349], [-349, 17081, -349], [-349, -349, 17081]], 16384.0),
        }
    }
}

/// LMS → BT.2020: обратная матрица Ханта — Пойнтера — Эстевеса для этих основных цветов
const TO_2020: [[f64; 3]; 3] = [
    [3.064_418_79, -2.165_976_76, 0.101_558_18],
    [-0.656_121_08, 1.785_541_18, -0.129_437_49],
    [0.017_363_21, -0.047_251_54, 1.030_042_53],
];

/// BT.2020 → BT.709
const TO_709: [[f64; 3]; 3] = [
    [1.660_491_00, -0.587_641_14, -0.072_849_86],
    [-0.124_550_47, 1.132_899_90, -0.008_349_42],
    [-0.018_150_76, -0.100_578_90, 1.118_729_66],
];

/// Как укладывать яркость в обычный экран. Формулы — те же, что у фильтра `tonemap` в ffmpeg.
#[derive(Clone, Copy)]
pub enum Tone {
    Hable,
    Mobius,
    Reinhard,
    Gamma,
    Linear,
    Clip,
}
impl From<&str> for Tone {
    fn from(name: &str) -> Self {
        match name {
            "mobius" => Self::Mobius,
            "reinhard" => Self::Reinhard,
            "gamma" => Self::Gamma,
            "linear" => Self::Linear,
            "clip" => Self::Clip,
            _ => Self::Hable,
        }
    }
}
impl Tone {
    fn squeeze(self, v: f64, peak: f64) -> f64 {
        match self {
            Self::Hable => {
                let f = |x: f64| (x * (x * 0.15 + 0.05) + 0.004) / (x * (x * 0.15 + 0.5) + 0.06) - 0.02 / 0.3;
                f(v) / f(peak)
            }
            Self::Mobius => {
                let j = 0.3;
                let a = -j * j * (peak - 1.0) / (j * j - 2.0 * j + peak);
                let b = (j * j - 2.0 * j * peak + peak) / (peak - 1.0).max(1e-6);
                if v <= j { v } else { (b * b + 2.0 * b * j + j * j) / (b - a) * (v + a) / (v + b) }
            }
            Self::Gamma => (v / peak).powf(1.0 / 1.8),
            Self::Linear => v / peak,
            Self::Clip => v.min(1.0),
            Self::Reinhard => v / (v + 1.0) * (peak + 1.0) / peak,
        }
    }
}

fn times(m: &[[f64; 3]; 3], v: [f64; 3]) -> [f64; 3] {
    m.map(|r| r[0] * v[0] + r[1] * v[1] + r[2] * v[2])
}
// Кривая PQ (SMPTE ST 2084) в обе стороны; единица — 10 000 нит
const M1: f64 = 2610.0 / 16384.0;
const M2: f64 = 2523.0 / 32.0;
const C1: f64 = 3424.0 / 4096.0;
const C2: f64 = 2413.0 / 128.0;
const C3: f64 = 2392.0 / 128.0;
fn from_pq(v: f64) -> f64 {
    let p = v.clamp(0.0, 1.0).powf(1.0 / M2);
    ((p - C1).max(0.0) / (C2 - C3 * p)).powf(1.0 / M1)
}
#[cfg(test)]
fn to_pq(v: f64) -> f64 {
    let p = v.clamp(0.0, 1.0).powf(M1);
    ((C1 + C2 * p) / (1.0 + C3 * p)).powf(M2)
}

impl Colors {
    fn of(rpu: &DoviRpu) -> Option<Self> {
        let (map, dm) = (rpu.rpu_data_mapping.as_ref()?, rpu.vdr_dm_data.as_ref()?);
        let one = (1u64 << rpu.header.coefficient_log2_denom.min(40)) as f64;
        let most = ((1u64 << (rpu.header.bl_bit_depth_minus8 + 8).min(16)) - 1) as f64;
        let [a, b, c] = &map.curves;
        let ycc = [
            [dm.ycc_to_rgb_coef0, dm.ycc_to_rgb_coef1, dm.ycc_to_rgb_coef2],
            [dm.ycc_to_rgb_coef3, dm.ycc_to_rgb_coef4, dm.ycc_to_rgb_coef5],
            [dm.ycc_to_rgb_coef6, dm.ycc_to_rgb_coef7, dm.ycc_to_rgb_coef8],
        ];
        let lms = [
            [dm.rgb_to_lms_coef0, dm.rgb_to_lms_coef1, dm.rgb_to_lms_coef2],
            [dm.rgb_to_lms_coef3, dm.rgb_to_lms_coef4, dm.rgb_to_lms_coef5],
            [dm.rgb_to_lms_coef6, dm.rgb_to_lms_coef7, dm.rgb_to_lms_coef8],
        ];
        Some(Self {
            curves: [curve(a, one, most)?, curve(b, one, most)?, curve(c, one, most)?],
            to_lms: ycc.map(|r| r.map(|v| f64::from(v) / 8192.0)),
            offset: [dm.ycc_to_rgb_offset0, dm.ycc_to_rgb_offset1, dm.ycc_to_rgb_offset2].map(|v| f64::from(v) / f64::from(1u32 << 28)),
            peak: (from_pq(f64::from(dm.source_max_pq) / 4095.0) * 100.0).max(2.0),
            crosstalk: lms.map(|r| r.map(|v| f64::from(v) / 16384.0)),
        })
    }

    fn reshape(&self, c: usize, v: [f64; 3]) -> f64 {
        let pieces = &self.curves[c];
        let i = pieces.iter().rposition(|p| p.0 <= v[c]).unwrap_or(0);
        let made = match &pieces[i].1 {
            Piece::Poly([a, b, c2]) => a + v[c] * (b + v[c] * c2),
            Piece::Cross { constant, terms } => {
                let [x, y, z] = v;
                let base = [x, y, z, x * y, x * z, y * z, x * y * z];
                terms
                    .iter()
                    .enumerate()
                    .fold(*constant, |sum, (n, k)| sum + k.iter().zip(base).map(|(k, b)| k * b.powi(n as i32 + 1)).sum::<f64>())
            }
        };
        made.clamp(0.0, 1.0)
    }
    /// Записанный цвет → BT.2020, линейно, единица — 100 нит.
    fn light(&self, v: [f64; 3]) -> [f64; 3] {
        let shaped: [f64; 3] = std::array::from_fn(|c| self.reshape(c, v) - self.offset[c]);
        times(&TO_2020, times(&self.crosstalk, times(&self.to_lms, shaped).map(from_pq))).map(|v| v * 100.0)
    }
    /// Записанный цвет → обычный экран: BT.709 с гаммой 2,4.
    fn screen(&self, v: [f64; 3], tone: Tone) -> [f64; 3] {
        let rgb = times(&TO_709, self.light(v)).map(|v| v.max(0.0));
        let top = rgb.iter().copied().fold(1e-9, f64::max);
        let by = tone.squeeze(top, self.peak) / top;
        rgb.map(|v| (v * by).clamp(0.0, 1.0).powf(1.0 / 2.4))
    }
    /// Таблица картинкой для haldclut: быстрее всего меняется красный — у нас это яркость, потом зелёный и синий.
    /// Формат — gbrp, но плоскости таблицы haldclut читает подряд как R, G, B: так во всех ffmpeg с 7.1 по 9.
    fn table(&self, tone: Tone) -> Vec<u8> {
        let mut out = vec![0u8; SIDE * SIDE * 6];
        let part = |i: usize| i as f64 / (STEPS - 1) as f64;
        for i in 0..SIDE * SIDE {
            let [r, g, b] = self.screen([part(i % STEPS), part(i / STEPS % STEPS), part(i / STEPS / STEPS)], tone);
            for (plane, v) in [r, g, b].into_iter().enumerate() {
                let at = (plane * SIDE * SIDE + i) * 2;
                out[at..at + 2].copy_from_slice(&((v * 4095.0).round() as u16).to_le_bytes());
            }
        }
        out
    }
}

fn curve(c: &DoviReshapingCurve, one: f64, most: f64) -> Option<Vec<(f64, Piece)>> {
    // Коэффициент — целая часть и дробь отдельно
    let join = |int: i64, part: u64| int as f64 + part as f64 / one;
    // Начала кусков записаны приращениями: каждое — от предыдущего
    let from = |i: usize| c.pivots.get(..=i).map(|p| p.iter().map(|v| f64::from(*v)).sum::<f64>() / most);
    let made: Option<Vec<_>> = if let Some(p) = &c.polynomial {
        let piece = |i: usize| {
            let (ints, parts) = (p.poly_coef_int.get(i)?, p.poly_coef.get(i)?);
            let k = |n: usize| ints.get(n).zip(parts.get(n)).map_or(0.0, |(a, b)| join(*a, *b));
            Some((from(i)?, Piece::Poly([k(0), k(1), k(2)])))
        };
        (0..p.poly_coef.len()).map(piece).collect()
    } else if let Some(m) = &c.mmr {
        let piece = |i: usize| {
            let terms = m.mmr_coef_int.get(i)?.iter().zip(m.mmr_coef.get(i)?.iter());
            let terms = terms.map(|(a, b)| std::array::from_fn(|n| a.get(n).zip(b.get(n)).map_or(0.0, |(a, b)| join(*a, *b)))).collect();
            Some((from(i)?, Piece::Cross { constant: join(*m.mmr_constant_int.get(i)?, *m.mmr_constant.get(i)?), terms }))
        };
        (0..m.mmr_coef.len()).map(piece).collect()
    } else {
        None
    };
    made.filter(|p| !p.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grey_stays_grey_and_the_curve_goes_both_ways() {
        let c = Colors::default();
        for v in [0.0, 0.1, 0.35, 0.6, 1.0] {
            let [r, g, b] = c.light([v, 0.5, 0.5]).map(|v| to_pq(v / 100.0));
            assert!((r - v).abs() < 0.004 && (g - v).abs() < 0.004 && (b - v).abs() < 0.004, "{v}: {r} {g} {b}");
            assert!((to_pq(from_pq(v)) - v).abs() < 1e-6);
        }
    }

    #[test]
    fn brightness_fits_the_screen() {
        for tone in ["hable", "mobius", "reinhard", "gamma", "linear"].map(Tone::from) {
            assert!((tone.squeeze(10.0, 10.0) - 1.0).abs() < 1e-9);
            assert!(tone.squeeze(0.0, 10.0).abs() < 1e-9 && tone.squeeze(1.0, 10.0) < tone.squeeze(2.0, 10.0));
        }
    }

    #[test]
    fn curves_pick_their_piece() {
        let mut c = Colors::default();
        c.curves[0] = vec![(0.0, Piece::Poly([0.1, 0.0, 0.0])), (0.5, Piece::Poly([0.0, 0.5, 0.5]))];
        c.curves[1] = vec![(0.0, Piece::Cross { constant: 0.1, terms: vec![[0.2, 0.0, 0.0, 0.4, 0.0, 0.0, 0.0]] })];
        assert_eq!((c.reshape(0, [0.2; 3]), c.reshape(0, [1.0; 3])), (0.1, 1.0));
        assert!((c.reshape(1, [0.5, 0.5, 0.0]) - 0.3).abs() < 1e-9);
    }

    #[test]
    fn table_fits_the_picture() {
        let t = Colors::default().table(Tone::Hable);
        assert_eq!(t.len(), SIDE * SIDE * 3 * 2);
        // Чёрный без цвета: и зелёный, и синий на середине
        let i = (STEPS / 2) * STEPS + (STEPS / 2) * STEPS * STEPS;
        assert_eq!(&t[i * 2..i * 2 + 2], &[0, 0]);
    }
}
