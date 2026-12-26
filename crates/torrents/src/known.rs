//! Проверенные куски раздачи: по биту на кусок, старший бит — первый.
//!
//! Без этой памяти клиент при каждом открытии читает и хеширует всё, что лежит на диске: у фильма на 17 ГБ это минуты,
//! и всё это время смотреть его нельзя.

use std::{fs::File, io::ErrorKind, path::Path};

use rustix::fs::{SeekFrom, seek};

use crate::storage::Place;

/// Как раздача нарезана на куски.
#[derive(Clone, Copy, Debug)]
pub struct Cut {
    pub piece: u64,
    pub total: u64,
}
impl Cut {
    fn bytes(self) -> usize {
        self.total.div_ceil(self.piece).div_ceil(8) as usize
    }
}

/// Сомневается во всех кусках, которые задевает отрезок раздачи.
fn doubt(bits: &mut [u8], cut: Cut, from: u64, to: u64) {
    if from >= to {
        return;
    }
    for p in from / cut.piece..=(to - 1) / cut.piece {
        if let Some(b) = bits.get_mut((p / 8) as usize) {
            *b &= !(0x80 >> (p % 8));
        }
    }
}

/// Пустоты файла, от и до: туда ничего не записано или это убрал кэш.
fn holes(p: &Place) -> std::io::Result<Vec<(u64, u64)>> {
    let f = match File::open(&p.path) {
        Ok(f) => f,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(vec![(0, p.len)]),
        Err(e) => return Err(e),
    };
    let end = f.metadata()?.len().min(p.len);
    let (mut out, mut at) = (vec![], 0);
    while at < end {
        let data = match seek(&f, SeekFrom::Data(at)) {
            Ok(n) => n.min(end),
            // Дальше только пустота
            Err(rustix::io::Errno::NXIO) => end,
            Err(e) => return Err(e.into()),
        };
        if data > at {
            out.push((at, data));
        }
        if data == end {
            break;
        }
        at = seek(&f, SeekFrom::Hole(data))?.min(end);
    }
    if end < p.len {
        out.push((end, p.len));
    }
    Ok(out)
}

/// Чему из записанного верить: только кускам, которые целиком лежат на диске и не спрятаны от клиента.
/// None — памяти нет, а на диске что-то есть: пусть клиент проверит сам.
pub fn recall(saved: Option<Vec<u8>>, cut: Cut, places: &[Place], hidden: impl Fn(usize) -> bool) -> std::io::Result<Option<Vec<u8>>> {
    let empty = vec![0; cut.bytes()];
    let Some(mut bits) = saved.filter(|b| b.len() == empty.len()) else {
        for p in places {
            if holes(p)?.iter().map(|(a, b)| b - a).sum::<u64>() < p.len {
                return Ok(None);
            }
        }
        return Ok(Some(empty));
    };
    for (i, p) in places.iter().enumerate() {
        for (a, b) in holes(p)? {
            doubt(&mut bits, cut, p.from + a, p.from + b);
        }
        if hidden(i) {
            doubt(&mut bits, cut, p.from + p.head, p.from + p.tail);
        }
    }
    Ok(Some(bits))
}

/// Пишет рядом и переименовывает: наполовину записанной памяти не бывает.
pub fn save(path: &Path, bits: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let part = path.with_extension("bitv.part");
    std::fs::write(&part, bits)?;
    std::fs::rename(&part, path)
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::FileExt;

    use super::*;

    const PIECE: u64 = 1 << 20;

    #[test]
    fn trusts_only_what_is_on_disk() {
        let d = tempfile::tempdir().unwrap();
        let cut = Cut { piece: PIECE, total: 10 * PIECE + 5 };
        // Первый файл кончается посреди пятого куска
        let first = 4 * PIECE + 100;
        let place = |n: &str, from: u64, len: u64| {
            let head = ((from / PIECE + 1) * PIECE).min(from + len) - from;
            let tail = ((from + len - 1) / PIECE * PIECE).max(from) - from;
            Place { path: d.path().join(n), from, len, head, tail }
        };
        let places = [place("a", 0, first), place("b", first, cut.total - first)];
        let all = vec![0xff, 0xe0];
        // Ничего нет — и проверять нечего, что бы ни было записано
        assert_eq!(recall(None, cut, &places, |_| false).unwrap(), Some(vec![0, 0]));
        assert_eq!(recall(Some(all.clone()), cut, &places, |_| false).unwrap(), Some(vec![0, 0]));

        std::fs::write(&places[0].path, vec![7; first as usize]).unwrap();
        // На диске что-то есть, а памяти нет или она от другой раздачи
        assert_eq!(recall(None, cut, &places, |_| false).unwrap(), None);
        assert_eq!(recall(Some(vec![0xff]), cut, &places, |_| false).unwrap(), None);
        // Общий с соседом кусок без соседа не цел
        assert_eq!(recall(Some(all.clone()), cut, &places, |_| false).unwrap(), Some(vec![0xf0, 0]));

        // У второго записаны начало и хвост, между ними пустота
        let b = File::create(&places[1].path).unwrap();
        b.write_all_at(&vec![7; places[1].head as usize], 0).unwrap();
        b.write_all_at(&vec![7; (places[1].len - places[1].tail) as usize], places[1].tail).unwrap();
        assert_eq!(recall(Some(all.clone()), cut, &places, |_| false).unwrap(), Some(vec![0xf8, 0x20]));
        // Готовый файл клиенту не показан: из него верим только крайним кускам
        assert_eq!(recall(Some(all), cut, &places, |i| i == 0).unwrap(), Some(vec![0x88, 0x20]));
        // Чего в памяти нет, то само не появится
        assert_eq!(recall(Some(vec![0x40, 0]), cut, &places, |_| false).unwrap(), Some(vec![0x40, 0]));
    }
}
