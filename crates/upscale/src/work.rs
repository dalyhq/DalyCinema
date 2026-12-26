//! Кусок видео: ffmpeg раскодирует → сеть рисует яркость вдвое → ffmpeg кодирует. Время каждого кадра остаётся своим.
//!
//! Это отдельный процесс: ему легко понизить приоритет и его легко остановить на середине вместе с обоими ffmpeg.

use std::{
    io::{BufRead, BufReader, Read, Write},
    process::{Child, Command, Stdio},
    sync::mpsc::{Receiver, SyncSender, sync_channel},
    thread,
};

use anyhow::{Context, bail, ensure};
use serde::{Deserialize, Serialize};

use crate::Net;

/// Больше кадров в запасе не нужно: каждый 4K — это 25 МБ
const AHEAD: usize = 2;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Task {
    pub source: String,
    pub out: String,
    pub net: String,
    /// Границы куска по часам файла: кадр ровно на `to` — уже следующий кусок
    pub from: Option<i64>,
    pub to: Option<i64>,
    /// Не больше стольких кадров: проба скорости
    pub most: Option<usize>,
    pub width: usize,
    pub height: usize,
    /// Во сколько вписать готовое: 4K — предел
    pub fit: Option<(usize, usize)>,
    pub fps: f64,
    pub full_range: bool,
    /// Цвет снят по центру четвёрки точек, а не по левому краю
    pub centred: bool,
    pub interlaced: bool,
    /// Первичные цвета, гамма и матрица: как в исходном
    pub colour: [Option<String>; 3],
    pub pixel_shape: Option<String>,
    pub preset: String,
    pub crf: u32,
}

/// Что получилось: сколько кадров и время первого из них.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Done {
    pub frames: usize,
    pub first: Option<i64>,
}

/// Готовый кадр: его время, новая яркость и исходный — ради цвета.
type Frame = (i64, Vec<u16>, Vec<u8>);

/// Делает кусок. `said` слышит о каждом готовом кадре.
pub fn run(t: &Task, mut said: impl FnMut(usize) -> anyhow::Result<()>) -> anyhow::Result<Done> {
    let net = Net::parse(crate::file(&t.net).context("no such net")?)?;
    ensure!(net.deep() == 1, "this net does not work on luma");
    ensure!(t.width > 0 && t.height > 0, "no picture");
    let threads = thread::available_parallelism().map_or(1, usize::from);
    let size = (t.width, t.height);
    let half = (t.width.div_ceil(2), t.height.div_ceil(2));
    let bytes = (t.width * t.height + 2 * half.0 * half.1) * 2;
    let (base, span) = if t.full_range { (0.0, 1023.0) } else { (64.0, 876.0) };

    let mut decoder = Running::start(decode(t))?;
    let (times, read) = (sync_channel::<i64>(4096), sync_channel::<Vec<u8>>(AHEAD));
    let mut raw = decoder.child.stdout.take().context("no stdout")?;
    let log = decoder.child.stderr.take().context("no stderr")?;
    let fps = t.fps;
    let words = thread::spawn(move || listen(log, &times.0, fps));
    thread::spawn(move || {
        loop {
            let mut frame = vec![0; bytes];
            if raw.read_exact(&mut frame).is_err() || read.0.send(frame).is_err() {
                break;
            }
        }
    });

    let mut encoder: Option<(Running, SyncSender<Frame>, thread::JoinHandle<std::io::Result<()>>)> = None;
    let (mut done, mut last, mut stopped) = (Done::default(), i64::MIN, false);
    while let Ok(raw) = read.1.recv() {
        let at = times.1.recv().context("a frame has no time")?;
        if t.from.is_some_and(|f| at < f) || at <= last {
            continue;
        }
        if t.to.is_some_and(|to| at >= to) || t.most.is_some_and(|m| done.frames >= m) {
            stopped = true;
            break;
        }
        last = at;
        if encoder.is_none() {
            let mut e = Running::start(encode(t))?;
            let pipe = e.child.stdin.take().context("no stdin")?;
            let (send, take) = sync_channel(AHEAD);
            let spots = Spots::new(t.centred);
            encoder = Some((e, send, thread::spawn(move || feed(pipe, &take, size, &spots))));
        }
        let luma: Vec<f32> = raw.as_chunks::<2>().0[..t.width * t.height]
            .iter()
            .map(|v| ((f32::from(u16::from_le_bytes(*v)) - base) / span).clamp(0.0, 1.0))
            .collect();
        let mut big = vec![0u16; 4 * t.width * t.height];
        net.run(&luma, size, threads, |v| (v.clamp(0.0, 1.0) * span + base + 0.5) as u16, &mut big);
        if encoder.as_ref().is_some_and(|e| e.1.send((at, big, raw)).is_err()) {
            break;
        }
        done.first.get_or_insert(at);
        done.frames += 1;
        said(done.frames)?;
    }
    drop(read.1);
    drop(times.1);
    if stopped {
        let _ = decoder.child.kill();
        let _ = decoder.child.wait();
    } else if encoder.as_ref().is_none_or(|e| !e.2.is_finished()) {
        let ok = decoder.child.wait()?.success();
        ensure!(ok, "decoder: {}", words.join().unwrap_or_default());
    }
    if let Some((mut e, send, pour)) = encoder {
        drop(send);
        let poured = pour.join().unwrap_or(Ok(()));
        let mut said = String::new();
        if let Some(mut log) = e.child.stderr.take() {
            let _ = log.read_to_string(&mut said);
        }
        ensure!(e.child.wait()?.success(), "encoder: {}", tail(&said));
        poured.context("encoder")?;
    }
    Ok(done)
}

fn command(args: &[&str]) -> Command {
    let mut c = Command::new("ffmpeg");
    c.args(["-hide_banner", "-nostats", "-y"]).args(args).stderr(Stdio::piped());
    c
}

fn decode(t: &Task) -> Command {
    let mut c = command(&["-v", "info", "-nostdin", "-copyts"]);
    if let Some(from) = t.from {
        // Чуть раньше куска: декодер начнёт с прежнего ключевого кадра и к нужному придёт со всеми опорными
        c.args(["-seek_timestamp", "1", "-noaccurate_seek", "-ss", &format!("{:.3}", (from - 1) as f64 / 1000.0)]);
    }
    let range = if t.full_range { "pc" } else { "tv" };
    let comb = if t.interlaced { "bwdif=mode=send_frame:deint=interlaced," } else { "" };
    // Диапазон назван с обеих сторон: иначе ffmpeg мог бы пересчитать яркость сам
    let filter = format!("{comb}scale={}:{}:in_range={range}:out_range={range},format=yuv420p10le,showinfo=checksum=0", t.width, t.height);
    c.arg("-i").arg(format!("file:{}", t.source));
    c.args(["-map", "0:V:0", "-an", "-sn", "-dn", "-vf", &filter, "-fps_mode", "passthrough", "-f", "rawvideo", "pipe:1"]);
    c.stdin(Stdio::null()).stdout(Stdio::piped());
    c
}

fn encode(t: &Task) -> Command {
    let mut c = command(&["-v", "error", "-copyts", "-f", "ivf", "-c:v", "rawvideo", "-i", "pipe:0"]);
    let mut f: Vec<String> = Vec::new();
    if let Some((w, h)) = t.fit {
        f.push(format!("scale={w}:{h}:flags=lanczos+accurate_rnd"));
    }
    f.push(format!("setsar={}", t.pixel_shape.as_deref().unwrap_or("1").replace(':', "/")));
    // Пометки о цвете — на кадрах: заданные самому кодировщику он теряет
    let marks = ["color_primaries", "color_trc", "colorspace"].iter().zip(&t.colour);
    let marks = marks.filter_map(|(k, v)| Some(format!("{k}={}:", v.as_ref()?))).collect::<String>();
    f.push(format!("setparams={marks}range={}", if t.full_range { "pc" } else { "tv" }));
    // Предел битрейта — чтобы зерно не раздуло файл в разы. Ключевые кадры часто: перемотка и куски HLS режутся по ним
    let fps = if t.fps > 1.0 { t.fps } else { 24.0 };
    let gop = (fps * 5.0).round();
    let x265 = format!(
        "log-level=error:keyint={gop}:min-keyint={}:open-gop=0:fps={fps:.3}:vbv-maxrate=50000:vbv-bufsize=100000",
        (fps / 2.0).ceil()
    );
    c.args(["-vf", &f.join(","), "-fps_mode", "passthrough", "-enc_time_base", "1:1000"]);
    c.args(["-c:v", "libx265", "-preset", &t.preset, "-crf", &t.crf.to_string(), "-pix_fmt", "yuv420p10le", "-x265-params", &x265]);
    c.args(["-color_range", if t.full_range { "pc" } else { "tv" }, "-chroma_sample_location", if t.centred { "center" } else { "left" }]);
    c.args(["-f", "matroska"]).arg(format!("file:{}", t.out));
    c.stdin(Stdio::piped()).stdout(Stdio::null());
    c
}

/// Запущенный ffmpeg: ушли раньше времени — он не остаётся работать впустую.
struct Running {
    child: Child,
}
impl Running {
    fn start(mut c: Command) -> anyhow::Result<Self> {
        Ok(Self { child: c.spawn().context("cannot start ffmpeg")? })
    }
}
impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn tail(log: &str) -> String {
    let lines: Vec<&str> = log.lines().collect();
    lines[lines.len().saturating_sub(4)..].join(" | ")
}

/// Время кадров — из слов ffmpeg: в сырых кадрах его нет. Отдаёт последнее, что он сказал не о кадрах.
fn listen(log: impl Read, times: &SyncSender<i64>, fps: f64) -> String {
    let mut tick = (1i64, 1000i64);
    let mut last: Option<i64> = None;
    let mut rest = String::new();
    for line in BufReader::new(log).split(b'\n').map_while(Result::ok) {
        let line = String::from_utf8_lossy(&line);
        if !line.contains("showinfo") {
            // «Input #0», «Stream mapping» и прочее ошибкой не бывает, но и мешать не должно
            if rest.len() > 1 << 14 {
                rest.clear();
            }
            rest.push_str(&line);
            rest.push('\n');
            continue;
        }
        if let Some((a, b)) = line.split_once("config in time_base: ").and_then(|x| x.1.split(',').next()?.trim().split_once('/')) {
            tick = (a.parse().unwrap_or(1), b.parse().unwrap_or(1000));
        }
        let Some((_, at)) = line.split_once(" pts:") else { continue };
        let at = match at.split_whitespace().next().and_then(|v| v.parse::<i64>().ok()) {
            Some(v) => millis(v, tick),
            None => last.map_or(0, |l| l + (1000.0 / fps.max(1.0)).round() as i64),
        };
        last = Some(at);
        if times.send(at).is_err() {
            break;
        }
    }
    tail(&rest)
}
/// К ближайшей миллисекунде, как это делает ffmpeg.
fn millis(v: i64, (num, den): (i64, i64)) -> i64 {
    let (x, den) = (i128::from(v) * i128::from(num) * 1000, i128::from(den.max(1)));
    ((2 * x.abs() + den) / (2 * den) * x.signum()) as i64
}

/// Куда ложатся точки цвета вдвое большего кадра: для каждой — сосед слева (или сверху) и доля следующего.
struct Spots {
    across: [(i64, u32); 2],
    down: [(i64, u32); 2],
}
impl Spots {
    fn new(centred: bool) -> Self {
        // Восьмые доли. По центру: точки 2k и 2k+1 стоят на k − ¼ и k + ¼. По левому краю кадр сдвинут на пол-яркости: k − ⅛ и k + ⅜
        let middle = [(-1, 6), (0, 2)];
        Self { across: if centred { middle } else { [(-1, 7), (0, 3)] }, down: middle }
    }
    fn twice(&self, src: &[u16], (sw, sh): (usize, usize), (w, h): (usize, usize), out: &mut Vec<u8>) {
        let near = |i: usize, spots: &[(i64, u32); 2], n: usize| {
            let (shift, part) = spots[i % 2];
            let at = (i / 2) as i64 + shift;
            (at.clamp(0, n as i64 - 1) as usize, (at + 1).clamp(0, n as i64 - 1) as usize, part)
        };
        let columns: Vec<_> = (0..w).map(|x| near(x, &self.across, sw)).collect();
        for y in 0..h {
            let (a, b, down) = near(y, &self.down, sh);
            let (top, bottom) = (&src[a * sw..][..sw], &src[b * sw..][..sw]);
            for (l, r, part) in &columns {
                let mix = |row: &[u16]| u32::from(row[*l]) * (8 - part) + u32::from(row[*r]) * part;
                let v = (mix(top) * (8 - down) + mix(bottom) * down + 32) / 64;
                out.extend_from_slice(&(v as u16).to_le_bytes());
            }
        }
    }
}

/// Кадры для кодировщика — в самой простой обёртке, где у каждого есть своё время: IVF.
fn feed(mut to: impl Write, take: &Receiver<Frame>, (w, h): (usize, usize), spots: &Spots) -> std::io::Result<()> {
    let half = (w.div_ceil(2), h.div_ceil(2));
    let size = (4 * w * h + 2 * w * h) * 2;
    let mut head = b"DKIF\0\0\x20\0Y3\x0b\x0a".to_vec();
    head.extend(((2 * w) as u16).to_le_bytes());
    head.extend(((2 * h) as u16).to_le_bytes());
    head.extend(1000u32.to_le_bytes());
    head.extend(1u32.to_le_bytes());
    head.extend([0; 8]);
    to.write_all(&head)?;
    let mut frame = Vec::with_capacity(size + 12);
    while let Ok((at, luma, raw)) = take.recv() {
        frame.clear();
        frame.extend((size as u32).to_le_bytes());
        frame.extend(at.to_le_bytes());
        luma.iter().for_each(|v| frame.extend(v.to_le_bytes()));
        let colour: Vec<u16> = raw.as_chunks::<2>().0[w * h..].iter().map(|v| u16::from_le_bytes(*v)).collect();
        for plane in colour.chunks_exact(half.0 * half.1) {
            spots.twice(plane, half, (w, h), &mut frame);
        }
        to.write_all(&frame)?;
    }
    to.flush()
}

/// Отдельный процесс: просьба — в первом слове, о ходе — строками в stdout.
pub fn command_line(args: &[String]) -> anyhow::Result<()> {
    let task: Task = serde_json::from_str(args.first().context("no task")?)?;
    let mut out = std::io::stdout();
    // Слушать некому — сервера больше нет, и работать незачем
    let done = run(&task, |n| Ok(writeln!(out, "frame {n}")?))?;
    if done.frames == 0 && task.most.is_some() {
        bail!("no frames");
    }
    writeln!(out, "done {} {}", done.frames, done.first.map_or_else(String::new, |f| f.to_string()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_round_like_ffmpeg() {
        assert_eq!([0, 1001, 2002, 3003].map(|v| millis(v, (1, 24000))), [0, 42, 83, 125]);
        assert_eq!(millis(-512, (1, 12800)), -40);
    }

    #[test]
    fn colour_stays_where_it_was() {
        let ramp: Vec<u16> = (0..8).map(|x| 100 + x * 80).collect();
        let grown = |centred: bool| {
            let mut out = Vec::new();
            Spots::new(centred).twice(&ramp, (8, 1), (16, 2), &mut out);
            out.as_chunks::<2>().0[..16].iter().map(|b| u16::from_le_bytes(*b)).collect::<Vec<_>>()
        };
        // Место точки цвета j в исходной сетке: j/2 − ⅛ или j/2 − ¼
        assert_eq!(grown(false)[2..6], [170, 210, 250, 290]);
        assert_eq!(grown(true)[2..6], [160, 200, 240, 280]);
        assert_eq!([grown(false)[0], grown(false)[15]], [100, 660], "края повторяют крайнюю точку");
        let flat = vec![512u16; 12];
        let mut out = Vec::new();
        Spots::new(false).twice(&flat, (4, 3), (7, 5), &mut out);
        assert_eq!(out.len(), 7 * 5 * 2);
        assert!(out.as_chunks::<2>().0.iter().all(|b| u16::from_le_bytes(*b) == 512));
    }

    #[test]
    fn words_of_ffmpeg() {
        let log = "Input #0\n[Parsed_showinfo_2 @ 0x1] config in time_base: 1/24000, frame_rate: 24/1\n[Parsed_showinfo_2 @ 0x1] n:   0 pts:   1001 pts_time:0.04\n\
                   [Parsed_showinfo_2 @ 0x1] n:   1 pts:NOPTS pts_time:NOPTS\nmoov atom not found\n";
        let (send, take) = sync_channel(8);
        assert_eq!(listen(log.as_bytes(), &send, 25.0), "Input #0 | moov atom not found");
        assert_eq!(take.try_iter().collect::<Vec<_>>(), [42, 82]);
    }
}
