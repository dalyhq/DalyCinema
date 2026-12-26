//! Сведение отметок из разных источников.

use crate::{Found, Kind, Source};

/// Титры и эндинг — одно место: второй раз предлагать пропуск не нужно.
fn slot(kind: Kind) -> Kind {
    match kind {
        Kind::Credits => Kind::Ending,
        k => k,
    }
}

/// Доверие: ручные > главы > звук > чёрный кадр. Безымянные главы угаданы по длине, поэтому уступают
/// уверенному совпадению звука.
fn rank(f: &Found) -> (Source, bool) {
    match f.source {
        Source::Chapters if f.confidence < 0.6 => (Source::Audio, false),
        s => (s, true),
    }
}

/// Оставляет по одной отметке каждого вида на серию, без наложений. Два независимых источника,
/// сошедшихся в одном месте, повышают уверенность.
pub fn merge(all: Vec<Found>) -> Vec<Found> {
    let mut all: Vec<Found> = all.into_iter().filter(|f| f.end_ms > f.start_ms).collect();
    all.sort_by(|a, b| a.id.cmp(&b.id).then(rank(b).cmp(&rank(a))).then(b.confidence.total_cmp(&a.confidence)));
    let mut out: Vec<Found> = Vec::new();
    for f in all {
        let rival = out.iter_mut().find(|o| o.id == f.id && slot(o.kind) == slot(f.kind));
        if let Some(o) = rival {
            if o.source != f.source && o.source != Source::Manual && o.overlap(&f) > 0.7 {
                o.confidence = (o.confidence.max(f.confidence) + 0.1).min(0.98);
                o.group = o.group.or(f.group);
                // Главы расставлены точно, звук — с точностью до секунды
                if f.source == Source::Chapters && o.source == Source::Audio {
                    (o.start_ms, o.end_ms, o.source) = (f.start_ms, f.end_ms, f.source);
                }
            }
            continue;
        }
        // Наложение на более надёжную отметку: немного подрезаем, иначе отбрасываем
        let mut f = f;
        let mut keep = true;
        for o in out.iter().filter(|o| o.id == f.id) {
            if o.overlap(&f) > 0.4 {
                keep = false;
            } else if f.start_ms < o.start_ms {
                f.end_ms = f.end_ms.min(o.start_ms);
            } else {
                f.start_ms = f.start_ms.max(o.end_ms);
            }
        }
        if keep && f.end_ms - f.start_ms >= 3_000 {
            out.push(f);
        }
    }
    out.sort_by_key(|f| (f.id, f.start_ms));
    out
}
