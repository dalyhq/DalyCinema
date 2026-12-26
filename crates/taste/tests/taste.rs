use std::{collections::HashSet, time::Instant};

use dalycinema_taste::*;
use uuid::Uuid;

const NOW: i64 = 1_790_000_000;
const DAY: i64 = 86_400;

fn id(n: u128) -> Uuid {
    Uuid::from_u128(n)
}

fn sig(item: Uuid, kind: SignalKind, days_ago: i64) -> Signal {
    Signal { item, kind, at_unix: NOW - days_ago * DAY }
}

fn s(list: &[&str]) -> Vec<String> {
    list.iter().map(|x| x.to_string()).collect()
}

/// Небольшой каталог: жанр задаёт сотню id, внутри жанра — разные режиссёры и темы.
fn catalog() -> Vec<Item> {
    let shelves: [(&str, &[&str]); 5] = [
        ("Нуар", &["детектив", "ночь", "город"]),
        ("Комедия", &["дружба", "свадьба", "офис"]),
        ("Фантастика", &["космос", "время", "роботы"]),
        ("Ужасы", &["дом", "призрак", "лес"]),
        ("Документальный", &["природа", "музыка", "спорт"]),
    ];
    let mut out = Vec::new();
    for (g, (genre, words)) in shelves.iter().enumerate() {
        for i in 0..20usize {
            out.push(Item {
                id: id((g * 100 + i) as u128),
                year: Some(1980 + (i as i32 * 7) % 45),
                genres: s(&[genre, if i % 4 == 0 { "Триллер" } else { "Драма" }]),
                keywords: s(&[words[i % 3], words[(i + 1) % 3]]),
                people: vec![(format!("Режиссёр {genre} {}", i % 6), Role::Director), (format!("Актёр {}", (g * 7 + i) % 25), Role::Actor)],
                studios: vec![format!("Студия {}", i % 5)],
                countries: s(&["США"]),
                runtime_ms: Some(100 * 60_000),
                rating: Some(6.0 + (i % 8) as f32 * 0.4),
                votes: if i % 3 == 0 { 40 } else { 5000 },
                ..Item::default()
            });
        }
    }
    out
}

fn genre(m: &[Item], id: Uuid) -> &str {
    &m.iter().find(|i| i.id == id).unwrap().genres[0]
}

fn share(items: &[Item], picks: &[Pick], g: &str) -> usize {
    picks.iter().filter(|p| genre(items, p.id) == g).count()
}

#[test]
fn noir_lover_gets_noir() {
    let items = catalog();
    let m = Model::build(items.clone());
    let signals = [sig(id(1), SignalKind::Liked, 10), sig(id(5), SignalKind::Liked, 40), sig(id(9), SignalKind::Rewatched, 3)];
    let seen: HashSet<Uuid> = signals.iter().map(|s| s.item).collect();
    let picks = m.recommend(&m.profile(&signals, NOW), &seen, 10);
    assert_eq!(picks.len(), 10);
    assert!(share(&items, &picks, "Нуар") >= 7, "{picks:#?}");
    assert!(picks.iter().all(|p| !seen.contains(&p.id)));
    assert!(matches!(picks[0].why, Why::BecauseLiked(x) if seen.contains(&x)), "{:?}", picks[0]);
}

#[test]
fn dislike_suppresses() {
    let items = catalog();
    let m = Model::build(items.clone());
    let mut signals =
        vec![sig(id(1), SignalKind::Liked, 5), sig(id(101), SignalKind::Completed, 5), sig(id(102), SignalKind::Completed, 5)];
    let none = HashSet::new();
    let before = share(&items, &m.recommend(&m.profile(&signals, NOW), &none, 20), "Комедия");
    signals.extend([sig(id(103), SignalKind::Disliked, 1), sig(id(104), SignalKind::Disliked, 1)]);
    let after = share(&items, &m.recommend(&m.profile(&signals, NOW), &none, 20), "Комедия");
    assert!(before > 2 && after * 4 <= before, "{before} → {after}");
}

/// Просмотр — слабый знак, лайк — сильный; старое забывается.
#[test]
fn liked_beats_watched_and_fresh_beats_old() {
    let items = catalog();
    let m = Model::build(items.clone());
    let none = HashSet::new();
    let p = m.profile(&[sig(id(1), SignalKind::Liked, 1), sig(id(201), SignalKind::Completed, 1)], NOW);
    let picks = m.recommend(&p, &none, 10);
    assert!(share(&items, &picks, "Нуар") > share(&items, &picks, "Фантастика"));
    let p = m.profile(&[sig(id(1), SignalKind::Completed, 2000), sig(id(201), SignalKind::Completed, 1)], NOW);
    let picks = m.recommend(&p, &none, 10);
    assert!(share(&items, &picks, "Фантастика") >= 7);
}

#[test]
fn shelf_is_not_one_franchise() {
    let mut items = catalog();
    for i in 0..12u128 {
        items.push(Item {
            id: id(900 + i),
            genres: s(&["Боевик", "Фантастика"]),
            keywords: s(&["супергерой", "команда", "щит"]),
            people: vec![("Братья Р.".into(), Role::Director), ("Главный герой".into(), Role::Actor)],
            studios: s(&["Большая студия"]),
            rating: Some(8.5),
            votes: 90_000,
            ..Item::default()
        });
    }
    let m = Model::build(items);
    let signals = [sig(id(900), SignalKind::Liked, 1), sig(id(901), SignalKind::Liked, 1)];
    let picks = m.recommend(&m.profile(&signals, NOW), &HashSet::from([id(900), id(901)]), 12);
    let franchise = picks.iter().filter(|p| p.id.as_u128() >= 900).count();
    assert!((1..=2).contains(&franchise), "{franchise}");
    assert_eq!(picks.len(), 12);
}

#[test]
fn similar_is_similar() {
    let items = catalog();
    let m = Model::build(items.clone());
    let near = m.similar(id(3), 8);
    assert_eq!(near.len(), 8);
    assert!(near.iter().filter(|(i, _)| genre(&items, *i) == "Нуар").count() >= 7);
    // Тот же режиссёр — ближе всех
    assert_eq!(near[0].0.as_u128() % 6, 3);
    assert!(m.similar(id(12345), 5).is_empty());
}

#[test]
fn other_shelves() {
    let items = catalog();
    let m = Model::build(items.clone());
    let signals = [
        sig(id(1), SignalKind::Liked, 700),
        sig(id(2), SignalKind::Liked, 10),
        sig(id(3), SignalKind::Completed, 900),
        sig(id(4), SignalKind::Liked, 800),
        sig(id(4), SignalKind::Disliked, 600),
    ];
    assert_eq!(m.forgotten(&signals, NOW, 10), [id(1)]);

    let p = m.profile(&signals, NOW);
    let gems = m.hidden_gems(&p, &HashSet::new(), 5);
    assert!(!gems.is_empty());
    for g in &gems {
        let it = items.iter().find(|i| i.id == g.id).unwrap();
        assert!(it.votes <= 40 && it.rating.unwrap() >= 7.0);
    }
    let surprise = m.unexpected(&p, &HashSet::new(), 5);
    assert!(!surprise.is_empty() && share(&items, &surprise, "Нуар") == 0);
}

#[test]
fn cold_start_and_garbage() {
    let items = catalog();
    let m = Model::build(items.clone());
    let p = m.profile(&[], NOW);
    assert!(p.is_empty());
    let picks = m.recommend(&p, &HashSet::new(), 5);
    assert_eq!(picks.len(), 5);
    assert!(items.iter().find(|i| i.id == picks[0].id).unwrap().rating.unwrap() > 8.0);

    let empty = Model::build(Vec::new());
    assert!(empty.recommend(&empty.profile(&[sig(id(1), SignalKind::Liked, 0)], NOW), &HashSet::new(), 5).is_empty());
    assert!(empty.hidden_gems(&p, &HashSet::new(), 5).is_empty());

    let odd = Model::build(vec![
        Item { id: id(1), rating: Some(f32::NAN), year: Some(i32::MIN), runtime_ms: Some(-5), ..Item::default() },
        Item { id: id(1), genres: s(&["", " "]), rating: Some(f32::INFINITY), votes: u32::MAX, ..Item::default() },
    ]);
    let p = odd
        .profile(&[sig(id(1), SignalKind::Partial(f32::NAN), 0), Signal { item: id(1), kind: SignalKind::Liked, at_unix: i64::MIN }], NOW);
    let _ = (odd.recommend(&p, &HashSet::new(), 9), odd.unexpected(&p, &HashSet::new(), 9), odd.similar(id(1), 9));
}

#[test]
fn big_catalog_is_fast() {
    let mut x: u64 = 88_172_645_463_325_252;
    let mut r = move |n: u64| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x % n
    };
    let items: Vec<Item> = (0..50_000u128)
        .map(|i| Item {
            id: id(i),
            year: Some(1950 + r(76) as i32),
            genres: (0..3).map(|_| format!("жанр {}", r(25))).collect(),
            keywords: (0..12).map(|_| format!("тема {}", r(8000))).collect(),
            people: (0..10).map(|k| (format!("человек {}", r(60_000)), if k == 0 { Role::Director } else { Role::Actor })).collect(),
            studios: vec![format!("студия {}", r(2000))],
            countries: vec![format!("страна {}", r(40))],
            rating: Some(4.0 + r(50) as f32 / 10.0),
            votes: r(20_000) as u32,
            ..Item::default()
        })
        .collect();
    let slow = if cfg!(debug_assertions) { 25 } else { 1 };
    let t = Instant::now();
    let m = Model::build(items);
    let built = t.elapsed();
    let signals: Vec<Signal> =
        (0..500).map(|i| sig(id(i * 97), if i % 3 == 0 { SignalKind::Liked } else { SignalKind::Completed }, i as i64)).collect();
    let t = Instant::now();
    let p = m.profile(&signals, NOW);
    let picks = m.recommend(&p, &HashSet::new(), 30);
    let took = t.elapsed();
    println!("сборка {built:?}, выдача {took:?}");
    assert_eq!(picks.len(), 30);
    assert!(built.as_millis() < 2000 * slow && took.as_millis() < 50 * slow, "{built:?} {took:?}");
}

#[test]
fn parts_of_score() {
    let items = catalog();
    let model = Model::build(items.clone());
    let profile = model.profile(&[sig(id(1), SignalKind::Liked, 1), sig(id(301), SignalKind::Disliked, 1)], NOW);
    let fits = model.fits(&profile);
    assert!(fits.iter().map(|f| f.id).eq(items.iter().map(|i| i.id)), "порядок — как в каталоге");
    assert!(fits.iter().all(|f| (0.0..=1.0).contains(&f.quality)));
    let mean = |g: usize| fits[g * 20..(g + 1) * 20].iter().map(|f| f.fit).sum::<f32>();
    assert!(mean(0) > mean(1) && mean(1) > mean(3), "любимый жанр, посторонний, отвергнутый");
    // Без вкуса подходит всё одинаково
    assert!(model.fits(&model.profile(&[], NOW)).iter().all(|f| f.fit == 0.0));

    for p in model.recommend(&profile, &HashSet::from([id(1)]), 10) {
        assert_eq!(model.why(&profile, p.id), Some(p.why), "причина та же, что на полке");
    }
    assert_eq!(model.why(&profile, id(9999)), None);

    let (near, score) = model.similar(id(1), 1)[0];
    assert!(score > 0.0 && model.closeness(id(1), near) > model.closeness(id(1), id(301)));
    assert_eq!(model.closeness(id(1), near), model.closeness(near, id(1)));
    assert!((model.closeness(id(1), id(1)) - 1.0).abs() < 1e-5);
    assert_eq!(model.closeness(id(1), id(9999)), 0.0);
}

/// Чем выше оценка, тем ближе похожее; ниже середины — отталкивает. Досмотрел ли при этом, уже неважно.
#[test]
fn score_counts_by_strength() {
    let m = Model::build(catalog());
    let fit = |signals: &[Signal]| m.fits(&m.profile(signals, NOW)).iter().find(|f| f.id == id(3)).unwrap().fit;
    // Рядом — неизменная любовь к другому жанру: с ней и видно, что сколько весит
    let steady = sig(id(201), SignalKind::Liked, 1);
    let with = |n| fit(&[steady, sig(id(1), SignalKind::Scored(n), 1)]);
    let all: Vec<f32> = (1..=10).map(with).collect();
    assert!(all.is_sorted_by(|a, b| a < b), "{all:?}");
    let plain = fit(&[steady]);
    assert!(all[2] < plain - 0.1 && all[6] > plain && all[9] > all[6] + 0.08, "без оценки {plain}, с оценкой {all:?}");
    let seen = [steady, sig(id(1), SignalKind::Completed, 1), sig(id(1), SignalKind::Scored(3), 1)];
    assert_eq!(fit(&seen), with(3));
}
