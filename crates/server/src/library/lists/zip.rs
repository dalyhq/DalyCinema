//! Чтение нескольких файлов из ZIP. Читается только то, что просят: вложенные архивы не открываются, а распакованное
//! ограничено общим пределом — что бы ни обещало оглавление.

use std::io::Read;

use crate::error::{AppResult, bad};

/// Списков у человека бывают сотни, каждый — отдельным файлом
const MAX_FILES: usize = 5000;

fn n16(b: &[u8], at: usize) -> Option<usize> {
    Some(usize::from(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?)))
}
fn n32(b: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?) as usize)
}

/// Файлы, чьи пути выбрал `wanted`: он отвечает, под каким именем их вернуть.
pub fn read(raw: &[u8], max: usize, wanted: impl Fn(&str) -> Option<String>) -> AppResult<Vec<(String, Vec<u8>)>> {
    let broken = || bad("архив повреждён: скачайте его ещё раз");
    // Конец оглавления — в хвосте, за ним может стоять примечание
    let tail = raw.len().saturating_sub(22 + 65_535);
    let end = raw[tail..].windows(4).rposition(|w| w == b"PK\x05\x06").ok_or_else(broken)? + tail;
    let (count, mut at) = (n16(raw, end + 10).ok_or_else(broken)?, n32(raw, end + 16).ok_or_else(broken)?);
    if count > MAX_FILES {
        return Err(bad("в архиве слишком много файлов: нужен архив, который выгружает Letterboxd"));
    }
    let (mut out, mut left) = (Vec::new(), max);
    for _ in 0..count {
        let head = raw.get(at..).filter(|h| h.starts_with(b"PK\x01\x02")).ok_or_else(broken)?;
        let field = |n| n16(head, n).ok_or_else(broken);
        let (flags, method, name) = (field(8)?, field(10)?, field(28)?);
        let (size, from) = (n32(head, 20).ok_or_else(broken)?, n32(head, 42).ok_or_else(broken)?);
        at += 46 + name + field(30)? + field(32)?;
        let path = String::from_utf8_lossy(head.get(46..46 + name).ok_or_else(broken)?).into_owned();
        let Some(name) = wanted(&path) else { continue };
        if flags & 1 != 0 {
            return Err(bad("архив закрыт паролем"));
        }
        // У самого файла свои длины имени и примечания
        let local = raw.get(from..).filter(|h| h.starts_with(b"PK\x03\x04")).ok_or_else(broken)?;
        let start = 30 + n16(local, 26).ok_or_else(broken)? + n16(local, 28).ok_or_else(broken)?;
        let data = local.get(start..start + size).ok_or_else(broken)?;
        let mut plain = Vec::new();
        let limit = left as u64 + 1;
        match method {
            0 => data.take(limit).read_to_end(&mut plain),
            8 => flate2::read::DeflateDecoder::new(data).take(limit).read_to_end(&mut plain),
            _ => return Err(broken()),
        }
        .map_err(|_| broken())?;
        left = left.checked_sub(plain.len()).ok_or_else(|| bad("файл после распаковки слишком велик"))?;
        out.push((name, plain));
    }
    Ok(out)
}

#[cfg(test)]
pub mod tests {
    use std::io::Write;

    use super::*;

    /// Простой архив для проверок.
    pub fn pack(files: &[(&str, &[u8])]) -> Vec<u8> {
        let (mut out, mut list) = (Vec::new(), Vec::new());
        for (name, data) in files {
            let mut e = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::fast());
            e.write_all(data).unwrap();
            let body = e.finish().unwrap();
            let common =
                [&[20, 0, 0, 0, 8, 0, 0, 0, 0, 0, 0, 0, 0, 0][..], &(body.len() as u32).to_le_bytes(), &(data.len() as u32).to_le_bytes()]
                    .concat();
            let len = (name.len() as u16).to_le_bytes();
            let from = (out.len() as u32).to_le_bytes();
            out.extend([b"PK\x03\x04", &common[..], &len, &[0, 0], name.as_bytes(), &body].concat());
            list.extend([b"PK\x01\x02", &[20, 0][..], &common, &len, &[0; 12], &from, name.as_bytes()].concat());
        }
        let n = (files.len() as u16).to_le_bytes();
        let at = (out.len() as u32).to_le_bytes();
        let size = (list.len() as u32).to_le_bytes();
        out.extend(list);
        out.extend([b"PK\x05\x06", &[0; 4][..], &n, &n, &size, &at, &[0, 0]].concat());
        out
    }

    #[test]
    fn takes_only_what_is_asked() {
        let zip = pack(&[("a.csv", b"one"), ("deep/a.csv", b"two"), ("b.zip", b"PK")]);
        let get = |max| read(&zip, max, |p| (p == "a.csv").then(|| p.to_string()));
        assert_eq!(get(10).unwrap(), [("a.csv".to_string(), b"one".to_vec())]);
        assert!(get(2).is_err());
    }

    #[test]
    fn lies_and_scraps_do_no_harm() {
        let zip = pack(&[("a.csv", &vec![b' '; 3 << 20])]);
        assert!(zip.len() < 60_000 && read(&zip, 1 << 20, |p| Some(p.into())).is_err());
        for cut in 0..zip.len().min(400) {
            assert!(read(&zip[..cut], 1 << 20, |p| Some(p.into())).is_err());
            // Испорченный байт в любом месте — отказ или пустота, но не паника
            let mut bad = pack(&[("a.csv", b"one"), ("b.csv", b"two")]);
            let at = cut % bad.len();
            bad[at] ^= 0xff;
            let _ = read(&bad, 1 << 20, |p| Some(p.into()));
        }
    }
}
