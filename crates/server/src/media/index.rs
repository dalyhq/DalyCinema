//! Ключевые кадры из оглавления файла.
//!
//! ffprobe для этого читает файл целиком. Когда он ещё качается, хватает оглавления: в Matroska это Cues,
//! в MP4 — таблицы внутри `moov`. Из-за нескольких сотен килобайт не нужно ждать гигабайты.
//! По нему же из Matroska вырезается кусок субтитров.

use anyhow::{Context, bail, ensure};
use tokio::io::{AsyncReadExt, AsyncSeekExt};

use super::fmp4::{boxes, find, u32_at, u64_at};

const MAX: u64 = 64 << 20;

/// Откуда читать: файл на диске или раздача, которая ещё качается.
pub trait Source {
    /// До `len` байт с места `at`; меньше — только в конце файла.
    fn read(&mut self, at: u64, len: u64) -> impl Future<Output = anyhow::Result<Vec<u8>>> + Send;
}
impl Source for tokio::fs::File {
    async fn read(&mut self, at: u64, len: u64) -> anyhow::Result<Vec<u8>> {
        self.seek(std::io::SeekFrom::Start(at)).await?;
        let mut b = Vec::with_capacity(len as usize);
        self.take(len).read_to_end(&mut b).await?;
        Ok(b)
    }
}
/// Файл раздачи по пути `torrent://…`.
pub struct Remote<'a>(pub &'a crate::torrents::Torrents, pub &'a std::path::Path);
impl Source for Remote<'_> {
    async fn read(&mut self, at: u64, len: u64) -> anyhow::Result<Vec<u8>> {
        self.0.read(self.1, at, len).await
    }
}

async fn read(r: &mut impl Source, at: u64, len: u64) -> anyhow::Result<Vec<u8>> {
    ensure!(len <= MAX, "index is too big");
    r.read(at, len).await
}

/// Время ключевых кадров видео в мс от начала файла.
pub async fn keyframes(r: &mut impl Source, start_ms: i64) -> anyhow::Result<Vec<i32>> {
    let head = read(r, 0, 12).await?;
    let raw = if head.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]) {
        matroska(r).await?
    } else if head.get(4..8) == Some(b"ftyp") {
        mp4(r).await?
    } else {
        bail!("no index in this container")
    };
    let mut out: Vec<i32> = raw.into_iter().map(|t| (t - start_ms).max(0) as i32).collect();
    out.sort_unstable();
    out.dedup();
    ensure!(!out.is_empty(), "no keyframes");
    // Видео всегда начинается с ключевого кадра, даже если оглавление о нём молчит
    if out[0] > 1000 {
        out.insert(0, 0);
    }
    Ok(out)
}

// ─── Matroska ───

const SEGMENT: u32 = 0x1853_8067;
const SEEK_HEAD: u32 = 0x114d_9b74;
const INFO: u32 = 0x1549_a966;
const TRACKS: u32 = 0x1654_ae6b;
const CUES: u32 = 0x1c53_bb6b;
const CLUSTER: u32 = 0x1f43_b675;

/// (id, размер, длина заголовка). Размер None — «до конца», так пишут при записи в трубу.
fn element(b: &[u8]) -> Option<(u32, Option<u64>, usize)> {
    let first = *b.first()?;
    let n = first.leading_zeros() as usize + 1;
    if n > 4 {
        return None;
    }
    let id = b.get(..n)?.iter().fold(0u32, |a, x| a << 8 | u32::from(*x));
    let s = *b.get(n)?;
    let m = s.leading_zeros() as usize + 1;
    if m > 8 {
        return None;
    }
    let rest = b.get(n + 1..n + m)?;
    let mask = if m == 8 { 0 } else { 0xffu8 >> m };
    let size = rest.iter().fold(u64::from(s & mask), |a, x| a << 8 | u64::from(*x));
    let unknown = size == (1u64 << (7 * m)) - 1;
    Some((id, (!unknown).then_some(size), n + m))
}
fn children(b: &[u8]) -> impl Iterator<Item = (u32, &[u8])> {
    let mut at = 0;
    std::iter::from_fn(move || {
        let (id, size, head) = element(b.get(at..)?)?;
        let from = at + head;
        let to = from.checked_add(usize::try_from(size?).ok()?)?;
        let body = b.get(from..to)?;
        at = to;
        Some((id, body))
    })
}
fn uint(b: &[u8]) -> u64 {
    b.iter().take(8).fold(0, |a, x| a << 8 | u64::from(*x))
}
fn child(b: &[u8], id: u32) -> Option<&[u8]> {
    children(b).find(|c| c.0 == id).map(|c| c.1)
}

/// Описание файла Matroska без самих данных.
#[derive(Default)]
struct Layout {
    /// Заголовок EBML
    head: Vec<u8>,
    /// Начало содержимого сегмента: от него отсчитаны места в оглавлении
    base: u64,
    info: Vec<u8>,
    tracks: Option<Vec<u8>>,
    /// (время, дорожка, место кластера)
    cues: Option<Vec<(u64, u64, u64)>>,
    /// Где лежит остальное описание
    spots: Vec<u64>,
}
impl Layout {
    async fn read(r: &mut impl Source) -> anyhow::Result<Self> {
        let head = read(r, 0, 4096).await?;
        let (_, size, n) = element(&head).context("bad EBML")?;
        let segment = n + usize::try_from(size.context("bad EBML")?)?;
        let (id, _, n) = element(head.get(segment..).unwrap_or(&[])).context("no segment")?;
        ensure!(id == SEGMENT, "no segment");
        let mut l = Self { base: (segment + n) as u64, head: head[..segment].to_vec(), ..Self::default() };
        let mut at = l.base;
        // До первого кластера лежит всё описание, остальное находится по SeekHead
        for _ in 0..64 {
            let h = read(r, at, 12).await?;
            let Some((id, size, n)) = element(&h) else { break };
            let body = at + n as u64;
            match (id, size) {
                (CLUSTER, _) | (_, None) => break,
                (INFO | TRACKS | CUES | SEEK_HEAD, Some(size)) => l.take(id, read(r, body, size).await?),
                _ => {}
            }
            at = body + size.unwrap_or(0);
        }
        let mut n = 0;
        while l.cues.is_none() || l.tracks.is_none() {
            let Some(spot) = l.spots.get(n).copied() else { break };
            n += 1;
            ensure!(n < 32, "too many seek heads");
            let at = l.base + spot;
            if let Some((id, Some(size), k)) = element(&read(r, at, 12).await?) {
                l.take(id, read(r, at + k as u64, size).await?);
            }
        }
        Ok(l)
    }

    fn take(&mut self, id: u32, b: Vec<u8>) {
        match id {
            INFO => self.info = b,
            TRACKS => self.tracks = Some(b),
            CUES => {
                let points = children(&b).filter(|c| c.0 == 0xbb).flat_map(|c| {
                    let t = child(c.1, 0xb3).map_or(0, uint);
                    let places = children(c.1).filter(|p| p.0 == 0xb7);
                    places.filter_map(move |p| Some((t, child(p.1, 0xf7).map(uint)?, child(p.1, 0xf1).map(uint)?)))
                });
                self.cues = Some(points.collect());
            }
            SEEK_HEAD => {
                for (_, s) in children(&b).filter(|c| c.0 == 0x4dbb) {
                    let what = child(s, 0x53ab).map_or(0, uint) as u32;
                    if matches!(what, SEEK_HEAD | INFO | TRACKS | CUES)
                        && let Some(p) = child(s, 0x53ac)
                    {
                        self.spots.push(uint(p));
                    }
                }
            }
            _ => {}
        }
    }

    /// Ключевые кадры видео: (время в мс, место кластера).
    fn keys(&self) -> anyhow::Result<Vec<(i64, u64)>> {
        let scale = child(&self.info, 0x2a_d7b1).map_or(1_000_000, uint);
        let video = |c: &(u32, &[u8])| c.0 == 0xae && child(c.1, 0x83).map(uint) == Some(1);
        let tracks = self.tracks.as_deref().context("no tracks")?;
        let video = children(tracks).filter(video).find_map(|c| child(c.1, 0xd7).map(uint)).context("no video track")?;
        let cues = self.cues.as_ref().context("no cues")?.iter().filter(|c| c.1 == video);
        Ok(cues.map(|c| ((c.0 as u128 * u128::from(scale) / 1_000_000) as i64, c.2)).collect())
    }
}

async fn matroska(r: &mut impl Source) -> anyhow::Result<Vec<i64>> {
    Ok(Layout::read(r).await?.keys()?.into_iter().map(|k| k.0).collect())
}

fn put(out: &mut Vec<u8>, id: u32, body: &[u8]) {
    out.extend(id.to_be_bytes().into_iter().skip_while(|b| *b == 0));
    out.extend((body.len() as u64 | 1 << 56).to_be_bytes());
    out.extend(body);
}

/// Маленький файл Matroska с одной дорожкой субтитров за время `from`–`to` мс. Время в нём — как в исходном.
///
/// ffmpeg сам остановился бы только на следующей реплике, а при редких надписях до неё — полфильма.
pub async fn subtitles(r: &mut impl Source, idx: i32, (from, to): (i64, i64)) -> anyhow::Result<Vec<u8>> {
    let l = Layout::read(r).await?;
    let keys = l.keys()?;
    let entry = children(l.tracks.as_deref().unwrap_or(&[])).filter(|c| c.0 == 0xae).nth(usize::try_from(idx)?).context("no such track")?.1;
    ensure!(child(entry, 0x83).map(uint) == Some(0x11), "not a subtitle track");
    let number = child(entry, 0xd7).map(uint).context("track without a number")?;
    let first = keys.iter().rev().find(|k| k.0 <= from).or(keys.first()).context("no cues")?.1;
    let last = keys.iter().find(|k| k.0 >= to).map(|k| l.base + k.1);

    let (mut track, mut out) = (Vec::new(), l.head);
    put(&mut track, 0xae, entry);
    out.extend(SEGMENT.to_be_bytes());
    out.extend((u64::MAX >> 7).to_be_bytes());
    put(&mut out, INFO, &l.info);
    put(&mut out, TRACKS, &track);
    let mut at = l.base + first;
    loop {
        let h = read(r, at, 12).await?;
        let Some((id, size, n)) = element(&h) else { break };
        let size = size.context("cluster of unknown size")?;
        if id == CLUSTER {
            let body = read(r, at + n as u64, size).await?;
            let mut cluster = Vec::new();
            for (id, b) in children(&body) {
                let block = if id == 0xa0 { child(b, 0xa1) } else { Some(b) };
                // Номер дорожки в начале блока записан тем же числом, что и размер
                let ours = || block.and_then(|b| element(&[&[0x80], b.get(..b.len().min(8))?].concat())?.1) == Some(number);
                if id == 0xe7 || (matches!(id, 0xa0 | 0xa3) && ours()) {
                    put(&mut cluster, id, b);
                }
            }
            put(&mut out, CLUSTER, &cluster);
        }
        at += n as u64 + size;
        if last.is_some_and(|l| at >= l) {
            break;
        }
    }
    Ok(out)
}

// ─── MP4 ───

async fn mp4(r: &mut impl Source) -> anyhow::Result<Vec<i64>> {
    let mut at = 0;
    let moov = loop {
        let h = read(r, at, 16).await?;
        let size = match u32_at(&h, 0).context("no moov")? {
            1 => u64_at(&h, 8).context("no moov")?,
            0 => bail!("no moov"),
            n => u64::from(n),
        };
        ensure!(size >= 8, "broken box");
        if h.get(4..8) == Some(b"moov") {
            break read(r, at, size).await?;
        }
        at += size;
    };
    let body = moov.get(8..).context("no moov")?;
    boxes(body)
        .filter(|b| b.0 == *b"trak")
        .find(|b| find(b.1, &[b"mdia", b"hdlr"]).and_then(|h| h.get(8..12)) == Some(b"vide"))
        .and_then(|b| sync_times(b.1, find(body, &[b"mvhd"])))
        .context("no video index")
}

fn sync_times(trak: &[u8], mvhd: Option<&[u8]>) -> Option<Vec<i64>> {
    let clock = |b: &[u8]| u32_at(b, if *b.first()? == 1 { 20 } else { 12 }).filter(|t| *t > 0).map(i64::from);
    let scale = clock(find(trak, &[b"mdia", b"mdhd"])?)?;
    let table = |name: &[u8; 4]| find(trak, &[b"mdia", b"minf", b"stbl", name]);
    let stss = table(b"stss")?;
    let stts = table(b"stts")?;
    let ctts = table(b"ctts");
    // Правка начала: пустой кусок сдвигает показ вперёд, media_time — назад
    let mut shift = 0i64;
    if let (Some(elst), Some(movie)) = (find(trak, &[b"edts", b"elst"]), mvhd.and_then(clock)) {
        let wide = *elst.first()? == 1;
        let step = if wide { 20 } else { 12 };
        for i in 0..u32_at(elst, 4)? as usize {
            let e = elst.get(8 + i * step..)?;
            let (len, time) = if wide {
                (u64_at(e, 0)? as i64, u64_at(e, 8)? as i64)
            } else {
                (i64::from(u32_at(e, 0)?), i64::from(u32_at(e, 4)? as i32))
            };
            if time == -1 {
                shift += len * scale / movie;
            } else {
                shift -= time;
                break;
            }
        }
    }
    // Обе таблицы сжаты повторами: (сколько кадров, значение)
    let mut runs = Runs::new(stts);
    let mut late = ctts.map(Runs::new);
    let count = u32_at(stss, 4)? as usize;
    let mut out = Vec::with_capacity(count.min(1 << 16));
    for i in 0..count {
        let n = u64::from(u32_at(stss, 8 + i * 4)?.checked_sub(1)?);
        let (dts, _) = runs.at(n)?;
        let cts = late.as_mut().and_then(|l| l.at(n)).map_or(0, |v| i64::from(v.1 as i32));
        out.push((dts as i64 + cts + shift) * 1000 / scale);
    }
    Some(out)
}

struct Runs<'a> {
    table: &'a [u8],
    i: usize,
    from: u64,
    sum: u64,
}
impl<'a> Runs<'a> {
    fn new(table: &'a [u8]) -> Self {
        Self { table, i: 0, from: 0, sum: 0 }
    }
    /// (сумма значений до кадра `n`, значение у него). Кадры спрашивают по возрастанию.
    fn at(&mut self, n: u64) -> Option<(u64, u32)> {
        loop {
            let (count, value) = (u64::from(u32_at(self.table, 8 + self.i * 8)?), u32_at(self.table, 12 + self.i * 8)?);
            if n < self.from + count {
                return Some((self.sum.wrapping_add((n - self.from).wrapping_mul(value.into())), value));
            }
            self.from += count;
            self.sum = self.sum.wrapping_add(count.wrapping_mul(value.into()));
            self.i += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{path::Path, process::Command};

    use super::*;
    use crate::media::probe;

    /// Оглавление обязано совпасть с тем, что ffprobe находит полным чтением.
    #[tokio::test]
    async fn index_matches_ffprobe() {
        let d = tempfile::tempdir().unwrap();
        for (name, args) in [
            ("a.mkv", &["-c:v", "libx264", "-bf", "2"][..]),
            ("front.mkv", &["-c:v", "libx264", "-reserve_index_space", "50k"][..]),
            ("a.mp4", &["-c:v", "libx264", "-bf", "2"][..]),
            ("front.mp4", &["-c:v", "libx264", "-movflags", "+faststart"][..]),
        ] {
            let f = d.path().join(name);
            let made = Command::new("ffmpeg")
                .args([
                    "-v",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "testsrc2=s=160x90:r=24:d=30",
                    "-f",
                    "lavfi",
                    "-i",
                    "sine=d=30",
                    "-g",
                    "50",
                    "-preset",
                    "ultrafast",
                ])
                .args(args)
                .args(["-c:a", "aac"])
                .arg(&f)
                .status()
                .unwrap();
            assert!(made.success());
            let start = probe::probe(Path::new(&f)).await.unwrap().start_ms;
            let slow = probe::keyframes(&f, start).await.unwrap();
            let fast = keyframes(&mut tokio::fs::File::open(&f).await.unwrap(), start).await.unwrap();
            assert!(slow.len() > 10, "{name}");
            assert_eq!(slow.len(), fast.len(), "{name}");
            for (a, b) in slow.iter().zip(&fast) {
                assert!((a - b).abs() <= 1, "{name}: {a} и {b}");
            }
        }
    }

    /// Реплики раз в сто секунд: лишнее не читается, а время остаётся прежним.
    #[tokio::test]
    async fn subtitles_are_cut_out() {
        struct Counting(tokio::fs::File, u64);
        impl Source for Counting {
            async fn read(&mut self, at: u64, len: u64) -> anyhow::Result<Vec<u8>> {
                let b = Source::read(&mut self.0, at, len).await?;
                self.1 += b.len() as u64;
                Ok(b)
            }
        }
        let d = tempfile::tempdir().unwrap();
        let (srt, f) = (d.path().join("a.srt"), d.path().join("a.mkv"));
        std::fs::write(&srt, "1\n00:00:05,000 --> 00:00:08,000\nпервая\n\n2\n00:01:45,500 --> 00:01:48,000\nвторая\n\n3\n00:03:20,000 --> 00:03:22,000\nтретья\n")
            .unwrap();
        let made = Command::new("ffmpeg")
            .args(["-v", "error", "-f", "lavfi", "-i", "testsrc2=s=320x180:r=24:d=210", "-i"])
            .arg(&srt)
            .args(["-map", "0", "-map", "1", "-c:v", "libx264", "-preset", "ultrafast", "-g", "48", "-c:s", "srt"])
            .arg(&f)
            .status()
            .unwrap();
        assert!(made.success());
        let all = std::fs::metadata(&f).unwrap().len();
        for (from, to, text) in
            [(100_000, 120_000, Some("01:45.500 --> 01:48.000\nвторая")), (0, 20_000, Some("00:05.000")), (120_000, 140_000, None)]
        {
            let mut r = Counting(tokio::fs::File::open(&f).await.unwrap(), 0);
            let cut = d.path().join("cut.mkv");
            std::fs::write(&cut, subtitles(&mut r, 1, (from, to)).await.unwrap()).unwrap();
            assert!(r.1 < all / 4, "прочитано {} из {all}", r.1);
            let vtt = Command::new("ffmpeg").args(["-v", "error", "-copyts", "-i"]).arg(&cut).args(["-f", "webvtt", "-"]).output().unwrap();
            let vtt = String::from_utf8(vtt.stdout).unwrap();
            assert!(vtt.starts_with("WEBVTT"), "{vtt}");
            assert_eq!(vtt.matches("-->").count(), usize::from(text.is_some()), "{vtt}");
            assert!(vtt.contains(text.unwrap_or("")), "{vtt}");
        }
    }

    #[tokio::test]
    async fn garbage_is_an_error() {
        let d = tempfile::tempdir().unwrap();
        for raw in [
            &b""[..],
            b"RIFF1234AVI ",
            &[0x1a, 0x45, 0xdf, 0xa3, 0xff, 0xff],
            b"\0\0\0\x08ftyp\0\0\0\0",
            &[0x1a, 0x45, 0xdf, 0xa3, 0x80, 0x18, 0x53, 0x80, 0x67, 0x81, 0x00],
        ] {
            let f = d.path().join("x");
            std::fs::write(&f, raw).unwrap();
            assert!(keyframes(&mut tokio::fs::File::open(&f).await.unwrap(), 0).await.is_err());
        }
    }
}
