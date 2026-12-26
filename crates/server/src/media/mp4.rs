//! Подписи дорожек MP4: «Russian MVO Jaskier». ffprobe их не показывает, поэтому читаем сами.
//!
//! Подпись лежит в самом конце описания дорожки, за таблицами на мегабайты: таблицы перешагиваем и читаем только нужное.

use std::{collections::HashMap, path::Path};

use anyhow::{Context, bail, ensure};
use reqwest::header;
use tokio::io::{AsyncReadExt, AsyncSeekExt};

/// Больше ящиков в одном месте не бывает: битый файл не должен занять нас надолго.
const BOXES: usize = 2000;
/// Читаем с запасом: соседние заголовки обычно рядом.
const CHUNK: u64 = 4 << 10;

enum Source {
    File(tokio::fs::File),
    /// Файл раздачи
    Net(reqwest::Client, String),
}
struct Reader {
    source: Source,
    size: u64,
    at: u64,
    buf: Vec<u8>,
}

impl Reader {
    async fn open(path: &Path) -> anyhow::Result<Self> {
        let Some(url) = crate::torrents::url(path) else {
            let f = tokio::fs::File::open(path).await?;
            let size = f.metadata().await?.len();
            return Ok(Self { source: Source::File(f), size, at: 0, buf: vec![] });
        };
        let http = reqwest::Client::builder().no_proxy().build()?;
        let mut r = Self { source: Source::Net(http, url), size: CHUNK, at: 0, buf: vec![] };
        r.fill(0).await?;
        Ok(r)
    }
    async fn fill(&mut self, at: u64) -> anyhow::Result<()> {
        let n = CHUNK.min(self.size.saturating_sub(at));
        self.buf.clear();
        self.at = at;
        match &mut self.source {
            Source::File(f) => {
                f.seek(std::io::SeekFrom::Start(at)).await?;
                f.take(n).read_to_end(&mut self.buf).await?;
            }
            Source::Net(http, url) => {
                let r = http.get(url.as_str()).header(header::RANGE, format!("bytes={at}-{}", at + n.max(1) - 1)).send().await;
                let r = r.map_err(reqwest::Error::without_url)?;
                ensure!(r.status() == reqwest::StatusCode::PARTIAL_CONTENT, "torrent service answered {}", r.status());
                let whole = r.headers().get(header::CONTENT_RANGE).and_then(|v| v.to_str().ok()?.rsplit('/').next()?.parse().ok());
                self.size = whole.context("no size")?;
                self.buf = r.bytes().await.map_err(reqwest::Error::without_url)?.into();
            }
        }
        Ok(())
    }
    async fn read(&mut self, at: u64, n: usize) -> anyhow::Result<&[u8]> {
        ensure!(n as u64 <= CHUNK && at + n as u64 <= self.size, "outside of the file");
        if at < self.at || at + n as u64 > self.at + self.buf.len() as u64 {
            self.fill(at).await?;
        }
        let from = (at - self.at) as usize;
        self.buf.get(from..from + n).context("the file is cut")
    }

    /// Что лежит между `at` и `end`: вид ящика, начало и конец содержимого.
    async fn boxes(&mut self, mut at: u64, end: u64) -> anyhow::Result<Vec<([u8; 4], u64, u64)>> {
        let mut out = vec![];
        while at + 8 <= end {
            ensure!(out.len() < BOXES, "too many boxes");
            let head = self.read(at, 8).await?;
            let kind = [head[4], head[5], head[6], head[7]];
            let (body, to) = match u64::from(u32::from_be_bytes([head[0], head[1], head[2], head[3]])) {
                // До конца файла; в конце udta такой ноль — просто точка
                0 => (at + 8, end),
                1 => {
                    let long = self.read(at + 8, 8).await?.try_into()?;
                    (at + 16, at.saturating_add(u64::from_be_bytes(long)))
                }
                n => (at + 8, at + n),
            };
            if to < body || to > end {
                bail!("a broken box");
            }
            out.push((kind, body, to));
            at = to;
        }
        Ok(out)
    }
    async fn text(&mut self, kind: [u8; 4], from: u64, to: u64) -> anyhow::Result<Option<String>> {
        // Перед текстом: у ©nam — длина и язык, у titl — версия и язык
        let skip = match &kind {
            b"name" => 0,
            b"\xa9nam" => 4,
            b"titl" => 6,
            _ => return Ok(None),
        };
        let n = (to - from).min(400) as usize;
        let raw = self.read(from, n).await?.get(skip..).unwrap_or_default();
        let text = String::from_utf8_lossy(raw);
        Ok(Some(text.trim_matches(|c: char| c == '\0' || c == '\u{feff}' || c.is_whitespace()).to_string()).filter(|t| !t.is_empty()))
    }
}

/// Номер дорожки → её подпись.
pub async fn names(path: &Path) -> anyhow::Result<HashMap<u32, String>> {
    let mut r = Reader::open(path).await?;
    let mut out = HashMap::new();
    let top = r.boxes(0, r.size).await?;
    let (_, from, to) = top.into_iter().find(|b| &b.0 == b"moov").context("no moov")?;
    for (_, from, to) in r.boxes(from, to).await?.into_iter().filter(|b| &b.0 == b"trak") {
        let mut id = None;
        for (kind, from, to) in r.boxes(from, to).await? {
            match &kind {
                b"tkhd" => {
                    let at = if r.read(from, 1).await?[0] == 1 { 20 } else { 12 };
                    id = Some(u32::from_be_bytes(r.read(from + at, 4).await?.try_into()?));
                }
                b"udta" => {
                    for (kind, from, to) in r.boxes(from, to).await.unwrap_or_default() {
                        if let (Some(id), Some(t)) = (id, r.text(kind, from, to).await?) {
                            out.entry(id).or_insert(t);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        [&(body.len() as u32 + 8).to_be_bytes()[..], kind, body].concat()
    }
    fn trak(id: u8, udta: &[u8]) -> Vec<u8> {
        let tkhd = [&[0; 15][..], &[id], &[0; 68]].concat();
        // Таблицы больше, чем читается за раз
        b(b"trak", &[b(b"tkhd", &tkhd), b(b"mdia", &vec![1; 20_000]), b(b"udta", udta)].concat())
    }

    #[tokio::test]
    async fn names_of_tracks() {
        let moov = b(
            b"moov",
            &[
                trak(1, &b(b"name", "Русский DUB\0".as_bytes())),
                trak(2, &[b(b"\xa9nam", b"\0\x0a\x55\xc4MVO Jaskier"), vec![0; 4]].concat()),
                trak(3, &b(b"hinf", b"x")),
                trak(4, &b(b"titl", b"\0\0\0\0\x15\xc7English\0")),
            ]
            .concat(),
        );
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("a.m4v");
        // Данные длинным ящиком перед описанием
        let mdat = [&1u32.to_be_bytes()[..], b"mdat", &(16 + 9000u64).to_be_bytes(), &vec![0; 9000]].concat();
        std::fs::write(&f, [b(b"ftyp", b"M4V "), mdat, moov.clone()].concat()).unwrap();
        let n = names(&f).await.unwrap();
        assert_eq!((n.len(), &*n[&1], &*n[&2], &*n[&4]), (3, "Русский DUB", "MVO Jaskier", "English"));
        // Обрезанный и чужой файлы — ошибка, а не паника
        std::fs::write(&f, &moov[..moov.len() / 2]).unwrap();
        assert!(names(&f).await.is_err());
        std::fs::write(&f, b"\x1a\x45\xdf\xa3 matroska").unwrap();
        assert!(names(&f).await.is_err());
    }
}
