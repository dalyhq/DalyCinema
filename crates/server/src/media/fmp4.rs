//! Разбор фрагментированного MP4, который ffmpeg пишет в трубу.
//!
//! ffmpeg отдаёт `ftyp moov (moof mdat)*`. Нам нужны заголовок (init) и фрагменты с их временем:
//! сервер сам решает, в какой сегмент HLS попадёт фрагмент, поэтому границы сегментов известны
//! заранее и не зависят от того, с какого места запущен ffmpeg.

use anyhow::{Context, bail, ensure};
use bytes::{Bytes, BytesMut};

/// Защита от мусора вместо MP4: фрагмент — это несколько секунд видео.
const MAX_BOX: u64 = 1 << 30;

#[derive(Debug)]
pub enum Event {
    /// `ftyp` + `moov` и число тиков в секунде.
    Init { data: Bytes, timescale: u32 },
    /// `moof` + `mdat`. `time` — время декодирования первого кадра в тиках, `cts` — насколько позже его
    /// показывают: у видео с B-кадрами это доли секунды.
    Fragment { data: Bytes, time: u64, duration: u64, cts: i64 },
}

#[derive(Default)]
pub struct Splitter {
    buf: BytesMut,
    init: BytesMut,
    moof: Option<(Bytes, Timing)>,
    default_duration: u32,
}

struct Timing {
    time: u64,
    duration: u64,
    cts: i64,
}

pub(super) fn u32_at(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(o..o + 4)?.try_into().ok()?))
}
pub(super) fn u64_at(b: &[u8], o: usize) -> Option<u64> {
    Some(u64::from_be_bytes(b.get(o..o + 8)?.try_into().ok()?))
}

/// (размер бокса, длина заголовка, тип); None — данных пока мало.
fn header(b: &[u8]) -> Option<(u64, usize, [u8; 4])> {
    let size = u32_at(b, 0)?;
    let kind: [u8; 4] = b.get(4..8)?.try_into().ok()?;
    if size == 1 { Some((u64_at(b, 8)?, 16, kind)) } else { Some((u64::from(size), 8, kind)) }
}

/// Вложенные боксы по порядку: (тип, содержимое).
pub(super) fn boxes(b: &[u8]) -> impl Iterator<Item = ([u8; 4], &[u8])> {
    let mut at = 0;
    std::iter::from_fn(move || {
        let (size, head, kind) = header(b.get(at..)?)?;
        let size = usize::try_from(size).ok().filter(|s| *s >= head)?;
        let body = b.get(at + head..at + size)?;
        at += size;
        Some((kind, body))
    })
}

/// Содержимое первого вложенного бокса по пути, например `["trak", "mdia", "mdhd"]`.
pub(super) fn find<'a>(b: &'a [u8], path: &[&[u8; 4]]) -> Option<&'a [u8]> {
    let (want, rest) = path.split_first()?;
    let mut at = 0;
    while let Some((size, head, kind)) = header(b.get(at..)?) {
        let size = usize::try_from(size).ok()?;
        if size < head {
            return None;
        }
        if kind == **want {
            let body = b.get(at + head..at + size)?;
            return if rest.is_empty() { Some(body) } else { find(body, rest) };
        }
        at += size;
    }
    None
}

fn timescale(moov: &[u8]) -> Option<u32> {
    let mdhd = find(moov, &[b"trak", b"mdia", b"mdhd"])?;
    u32_at(mdhd, if *mdhd.first()? == 1 { 20 } else { 12 })
}

/// Время и длительность фрагмента. Дорожка в выводе всегда одна.
fn timing(moof: &[u8], default_duration: u32) -> Option<Timing> {
    let tfdt = find(moof, &[b"traf", b"tfdt"])?;
    let time = if *tfdt.first()? == 1 { u64_at(tfdt, 4)? } else { u64::from(u32_at(tfdt, 4)?) };
    let tfhd = find(moof, &[b"traf", b"tfhd"])?;
    let flags = u32_at(tfhd, 0)? & 0xff_ffff;
    let mut at = 8;
    at += if flags & 0x1 != 0 { 8 } else { 0 };
    at += if flags & 0x2 != 0 { 4 } else { 0 };
    let per_sample = if flags & 0x8 != 0 { u32_at(tfhd, at)? } else { default_duration };

    let trun = find(moof, &[b"traf", b"trun"])?;
    let flags = u32_at(trun, 0)? & 0xff_ffff;
    let count = u32_at(trun, 4)? as usize;
    let mut at = 8;
    at += if flags & 0x1 != 0 { 4 } else { 0 };
    at += if flags & 0x4 != 0 { 4 } else { 0 };
    let size = |mask: u32| [0x100, 0x200, 0x400, 0x800].iter().filter(|f| flags & mask & **f != 0).count() * 4;
    let step = size(0xf00);
    // Знаковое в обеих версиях: ffmpeg пишет отрицательные сдвиги
    let cts = if flags & 0x800 != 0 { i64::from(u32_at(trun, at + size(0x700))? as i32) } else { 0 };
    let duration = if flags & 0x100 == 0 {
        count as u64 * u64::from(per_sample)
    } else {
        (0..count).map(|i| u32_at(trun, at + i * step).map(u64::from)).sum::<Option<u64>>()?
    };
    Some(Timing { time, duration, cts })
}

/// Переписывает время фрагмента: сдвиг начала файла и сетка звука.
pub fn set_time(data: &mut [u8], time: u64) -> anyhow::Result<()> {
    let base = data.as_ptr() as usize;
    let moof = find(data, &[b"moof"]).context("no moof")?;
    let tfdt = find(moof, &[b"traf", b"tfdt"]).context("no tfdt")?;
    let at = tfdt.as_ptr() as usize - base;
    if data[at] == 1 {
        data[at + 4..at + 12].copy_from_slice(&time.to_be_bytes());
    } else {
        let t = u32::try_from(time).context("tfdt overflow")?;
        data[at + 4..at + 8].copy_from_slice(&t.to_be_bytes());
    }
    Ok(())
}

impl Splitter {
    pub fn push(&mut self, chunk: &[u8]) -> anyhow::Result<Vec<Event>> {
        self.buf.extend_from_slice(chunk);
        let mut out = Vec::new();
        while let Some((size, head, kind)) = header(&self.buf) {
            ensure!(size >= head as u64 && size < MAX_BOX, "bad MP4 box of {size} bytes");
            let size = size as usize;
            if self.buf.len() < size {
                self.buf.reserve(size - self.buf.len());
                break;
            }
            let bx = self.buf.split_to(size).freeze();
            match &kind {
                b"ftyp" => self.init.extend_from_slice(&bx),
                b"moov" => {
                    self.init.extend_from_slice(&bx);
                    let body = &bx[head..];
                    if let Some(trex) = find(body, &[b"mvex", b"trex"]) {
                        self.default_duration = u32_at(trex, 12).unwrap_or(0);
                    }
                    out.push(Event::Init {
                        data: self.init.split().freeze(),
                        timescale: timescale(body).filter(|t| *t > 0).context("no timescale")?,
                    });
                }
                b"moof" => {
                    let timing = timing(&bx[head..], self.default_duration).context("bad moof")?;
                    self.moof = Some((bx, timing));
                }
                b"mdat" => {
                    let Some((moof, Timing { time, duration, cts })) = self.moof.take() else { bail!("mdat without moof") };
                    let mut data = BytesMut::with_capacity(moof.len() + bx.len());
                    data.extend_from_slice(&moof);
                    data.extend_from_slice(&bx);
                    out.push(Event::Fragment { data: data.freeze(), time, duration, cts });
                }
                // styp, sidx, mfra, free — не нужны
                _ => {}
            }
        }
        Ok(out)
    }
}

/// Строка CODECS (RFC 6381) из init: нужна мастер-плейлисту.
pub fn codec_string(init: &[u8]) -> Option<String> {
    let moov = find(init, &[b"moov"])?;
    let stsd = find(moov, &[b"trak", b"mdia", b"minf", b"stbl", b"stsd"])?;
    let entry = stsd.get(8..)?;
    let (_, head, kind) = header(entry)?;
    let body = &entry[head..];
    Some(match &kind {
        b"avc1" | b"avc3" => {
            let c = find(body.get(78..)?, &[b"avcC"])?;
            format!("avc1.{:02x}{:02x}{:02x}", c.get(1)?, c.get(2)?, c.get(3)?)
        }
        b"hvc1" | b"hev1" => {
            let c = find(body.get(78..)?, &[b"hvcC"])?;
            let b1 = *c.get(1)?;
            let space = ["", "A", "B", "C"][usize::from(b1 >> 6)];
            let tier = if b1 & 0x20 != 0 { 'H' } else { 'L' };
            // Флаги совместимости записываются в обратном порядке битов
            let compat = u32_at(c, 2)?.reverse_bits();
            let mut s = format!("hvc1.{space}{}.{compat:X}.{tier}{}", b1 & 0x1f, c.get(12)?);
            let cons = c.get(6..12)?;
            let used = cons.iter().rposition(|b| *b != 0).map_or(0, |i| i + 1);
            for b in &cons[..used] {
                s.push_str(&format!(".{b:X}"));
            }
            s
        }
        // Профиль и уровень Dolby Vision: два поля по 7 и 6 бит
        b"dvh1" | b"dvhe" => {
            let c = body.get(78..)?;
            let c = find(c, &[b"dvcC"]).or_else(|| find(c, &[b"dvvC"]))?;
            let (a, b) = (*c.get(2)?, *c.get(3)?);
            format!("dvh1.{:02}.{:02}", a >> 1, (a & 1) << 5 | b >> 3)
        }
        b"av01" => {
            let c = find(body.get(78..)?, &[b"av1C"])?;
            let (b1, b2) = (*c.get(1)?, *c.get(2)?);
            let depth = if b2 & 0x40 != 0 { if b2 & 0x20 != 0 { 12 } else { 10 } } else { 8 };
            format!("av01.{}.{:02}{}.{depth:02}", b1 >> 5, b1 & 0x1f, if b2 & 0x80 != 0 { 'H' } else { 'M' })
        }
        b"vp09" => {
            let c = find(body.get(78..)?, &[b"vpcC"])?;
            format!("vp09.{:02}.{:02}.{:02}", c.get(4)?, c.get(5)?, c.get(6)? >> 4)
        }
        b"mp4a" => "mp4a.40.2".into(),
        b"ac-3" => "ac-3".into(),
        b"ec-3" => "ec-3".into(),
        b"fLaC" => "fLaC".into(),
        b"alac" => "alac".into(),
        b"Opus" => "Opus".into(),
        b".mp3" => "mp4a.40.34".into(),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bx(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut v = ((body.len() + 8) as u32).to_be_bytes().to_vec();
        v.extend(kind);
        v.extend(body);
        v
    }
    fn moof(time: u64, durations: &[u32]) -> Vec<u8> {
        let mut tfdt = vec![1, 0, 0, 0];
        tfdt.extend(time.to_be_bytes());
        let mut trun = 0x100u32.to_be_bytes().to_vec();
        trun.extend((durations.len() as u32).to_be_bytes());
        durations.iter().for_each(|d| trun.extend(d.to_be_bytes()));
        let traf = [bx(b"tfhd", &[0, 0, 0, 0, 0, 0, 0, 1]), bx(b"tfdt", &tfdt), bx(b"trun", &trun)].concat();
        bx(b"moof", &bx(b"traf", &traf))
    }
    fn moov() -> Vec<u8> {
        let mut mdhd = vec![0; 12];
        mdhd.extend(1000u32.to_be_bytes());
        mdhd.extend([0; 8]);
        bx(b"moov", &bx(b"trak", &bx(b"mdia", &bx(b"mdhd", &mdhd))))
    }

    #[test]
    fn dolby_vision_has_its_own_name() {
        let entry = bx(b"dvh1", &[vec![0; 78], bx(b"hvcC", &[1; 23]), bx(b"dvcC", &[1, 0, 0x0a, 0x35, 0x10])].concat());
        let stsd = bx(b"stsd", &[vec![0; 8], entry].concat());
        let trak = bx(b"trak", &bx(b"mdia", &bx(b"minf", &bx(b"stbl", &stsd))));
        assert_eq!(codec_string(&bx(b"moov", &trak)).as_deref(), Some("dvh1.05.06"));
    }

    #[test]
    fn splits_a_stream_cut_anywhere() {
        let stream =
            [bx(b"ftyp", b"isom"), moov(), moof(5000, &[40, 40]), bx(b"mdat", b"abc"), moof(5080, &[40]), bx(b"mdat", b"d")].concat();
        for step in [1, 7, 64, stream.len()] {
            let mut s = Splitter::default();
            let events: Vec<Event> = stream.chunks(step).flat_map(|c| s.push(c).unwrap()).collect();
            assert_eq!(events.len(), 3, "порции по {step}");
            assert!(matches!(&events[0], Event::Init { timescale: 1000, .. }));
            assert!(matches!(&events[1], Event::Fragment { time: 5000, duration: 80, .. }));
            assert!(matches!(&events[2], Event::Fragment { time: 5080, duration: 40, .. }));
        }
    }

    #[test]
    fn time_is_rewritten_in_place() {
        let mut f = [moof(5000, &[40]), bx(b"mdat", b"x")].concat();
        set_time(&mut f, 7).unwrap();
        let mut s = Splitter::default();
        assert!(matches!(&s.push(&f).unwrap()[0], Event::Fragment { time: 7, .. }));
    }

    #[test]
    fn garbage_is_an_error_not_a_panic() {
        assert!(Splitter::default().push(&[0, 0, 0, 3, 1, 2, 3, 4, 5]).is_err());
        assert!(Splitter::default().push(&[0xff; 64]).is_err());
        assert!(codec_string(&[0; 40]).is_none());
    }
}
