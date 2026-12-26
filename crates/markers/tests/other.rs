use dalycinema_markers::*;

const EP: i64 = 1_440_000;

fn ch(list: &[(&str, i64, i64)]) -> Vec<Chapter> {
    list.iter().map(|(t, s, e)| Chapter { title: t.to_string(), start_ms: s * 1000, end_ms: e * 1000 }).collect()
}

fn kinds(f: &[Found]) -> Vec<(Kind, i64, i64)> {
    f.iter().map(|f| (f.kind, f.start_ms / 1000, f.end_ms / 1000)).collect()
}

#[test]
fn named_chapters() {
    let f = from_chapters(
        &ch(&[("Пересказ", 0, 52), ("Опенинг", 58, 148), ("A", 148, 700), ("Эндинг", 1310, 1400), ("Анонс", 1400, 1440)]),
        EP,
    );
    assert_eq!(kinds(&f), [(Kind::Recap, 0, 52), (Kind::Opening, 58, 148), (Kind::Ending, 1310, 1400), (Kind::Preview, 1400, 1440)]);
    // «Intro» рядом с «OP» — сцена до опенинга
    let f = from_chapters(&ch(&[("Intro", 0, 90), ("OP2", 90, 180), ("Part A", 180, 900), ("ED1", 1300, 1390)]), EP);
    assert_eq!(kinds(&f), [(Kind::Opening, 90, 180), (Kind::Ending, 1300, 1390)]);
    let f = from_chapters(&ch(&[("Intro", 30, 75), ("End Credits", 1380, 1440)]), EP);
    assert_eq!(kinds(&f), [(Kind::Opening, 30, 75), (Kind::Credits, 1380, 1440)]);
    // Обычные слова отметками не становятся
    assert!(from_chapters(&ch(&[("Operation", 0, 90), ("Edward", 90, 180), ("Opening", 200, 900)]), EP).is_empty());
}

#[test]
fn blank_chapters_by_length() {
    let f = from_chapters(
        &ch(&[
            ("Chapter 01", 0, 60),
            ("Chapter 02", 60, 150),
            ("Chapter 03", 150, 1300),
            ("Chapter 04", 1300, 1390),
            ("Chapter 05", 1390, 1440),
        ]),
        EP,
    );
    assert_eq!(kinds(&f), [(Kind::Opening, 60, 150), (Kind::Ending, 1300, 1390)]);
    assert!(f.iter().all(|f| f.confidence <= 0.5));
    assert!(from_chapters(&ch(&[("", 0, 600), ("", 600, 1440)]), EP).is_empty());
    assert!(from_chapters(&ch(&[("OP", 90, 10)]), 0).is_empty());
}

#[test]
fn credits() {
    let film = 7_200_000;
    let b = |s: i64, e: i64| BlackRange { start_ms: s, end_ms: e };
    // Строки на чёрном: череда тёмных участков
    let mut black = vec![b(1_000, 3_000), b(3_600_000, 3_602_000)];
    black.extend((0..20).map(|i| b(6_800_000 + i * 20_000, 6_812_000 + i * 20_000)));
    let c = credits_from_black(&black, film).expect("титры");
    assert_eq!((c.start_ms, c.end_ms, c.kind), (6_802_000, film, Kind::Credits));
    assert!(c.confidence < 0.8);
    // Одно затемнение — слабая догадка
    let c = credits_from_black(&[b(6_900_000, 6_901_500)], film).expect("титры");
    assert!(c.confidence < 0.5);
    // Затемнение в середине и в самом конце титрами не считается
    assert!(credits_from_black(&[b(3_600_000, 3_602_000), b(7_190_000, film)], film).is_none());
    assert!(credits_from_black(&[], 0).is_none());
}

fn f(kind: Kind, s: i64, e: i64, confidence: f32, source: Source) -> Found {
    Found { id: 1, kind, start_ms: s * 1000, end_ms: e * 1000, confidence, group: None, source }
}

#[test]
fn merge_by_trust() {
    // Ручная отметка важнее всего
    let m = merge(vec![
        f(Kind::Opening, 60, 150, 0.95, Source::Chapters),
        f(Kind::Opening, 70, 140, 1.0, Source::Manual),
        f(Kind::Opening, 61, 149, 0.9, Source::Audio),
    ]);
    assert_eq!(m, [f(Kind::Opening, 70, 140, 1.0, Source::Manual)]);
    // Безымянная глава и звук сошлись: границы главы, уверенность выше
    let m = merge(vec![f(Kind::Opening, 60, 150, 0.5, Source::Chapters), f(Kind::Opening, 61, 149, 0.75, Source::Audio)]);
    assert_eq!((m.len(), m[0].start_ms, m[0].source), (1, 60_000, Source::Chapters));
    assert!(m[0].confidence > 0.8);
    // Разошлись — верим звуку
    let m = merge(vec![f(Kind::Opening, 300, 390, 0.5, Source::Chapters), f(Kind::Opening, 61, 149, 0.9, Source::Audio)]);
    assert_eq!((m.len(), m[0].source), (1, Source::Audio));
    // Титры и эндинг — одно место; пересказ подрезается по опенингу
    let m = merge(vec![
        f(Kind::Ending, 1300, 1390, 0.9, Source::Audio),
        f(Kind::Credits, 1310, 1440, 0.45, Source::Black),
        f(Kind::Recap, 0, 65, 0.7, Source::Audio),
        f(Kind::Opening, 60, 150, 0.95, Source::Chapters),
    ]);
    assert_eq!(kinds(&m), [(Kind::Recap, 0, 60), (Kind::Opening, 60, 150), (Kind::Ending, 1300, 1390)]);
}
