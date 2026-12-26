//! Сеть вкуса на выдуманных людях: что она должна выучить и когда обязана промолчать.

use std::{sync::Arc, time::Instant};

use dalycinema_taste::*;
use uuid::Uuid;

const NOW: i64 = 1_790_000_000;
const DAY: i64 = 86_400;
const GENRES: [&str; 6] = ["Нуар", "Комедия", "Фантастика", "Ужасы", "Мелодрама", "Документальный"];

/// Случайность с зерном: проверка не должна зависеть от удачи.
struct Dice(u64);
impl Dice {
    fn roll(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }
    fn below(&mut self, n: usize) -> usize {
        (self.roll() * n as f64) as usize
    }
}

fn id(n: usize) -> Uuid {
    Uuid::from_u128(n as u128 + 1)
}

fn films(n: usize) -> Vec<Item> {
    let mut d = Dice(7);
    (0..n)
        .map(|i| Item {
            id: id(i),
            genres: vec![GENRES[d.below(6)].into(), GENRES[d.below(6)].into()],
            keywords: (0..3).map(|_| format!("тема {}", d.below(60))).collect(),
            people: vec![(format!("Режиссёр {}", d.below(n / 6)), Role::Director), (format!("Актёр {}", d.below(n / 4)), Role::Actor)],
            studios: vec![format!("Студия {}", d.below(12))],
            year: Some(1960 + d.below(65) as i32),
            runtime_ms: Some((75 + d.below(120) as i64) * 60_000),
            rating: Some(5.0 + d.roll() as f32 * 4.0),
            votes: 10 + d.below(5000) as u32,
            ..Item::default()
        })
        .collect()
}

fn world(items: Vec<Item>) -> World {
    World { model: Arc::new(Model::build(items)), meanings: Arc::default() }
}

/// Люди смотрят случайные фильмы раз в `every` дней; досмотрят ли, решает `chance` (человек, фильм).
fn people(items: &[Item], each: usize, every: f64, seed: u64, chance: impl Fn(usize, &Item) -> f64) -> Vec<Past> {
    let mut d = Dice(seed);
    (0..4)
        .map(|p| {
            let mut past = Past::default();
            for n in 0..each {
                let it = &items[d.below(items.len())];
                let from = NOW - ((each - n) as f64 * every * DAY as f64) as i64 + d.below(6 * 3600) as i64;
                let done = d.roll() < chance(p, it);
                let share = if done { 1.0 } else { 0.1 + 0.3 * d.roll() as f32 };
                let to = from + (share * it.runtime_ms.unwrap() as f32 / 1000.0) as i64;
                past.viewings.push(Viewing { item: it.id, episode: None, from_unix: from, to_unix: to, share, done, by_hand: false });
            }
            past
        })
        .collect()
}

/// Длинное бросают, короткое досматривают — о чём бы ни был фильм. Правила этого не знают.
fn hates_long(_: usize, it: &Item) -> f64 {
    if it.runtime_ms.unwrap() > 130 * 60_000 { 0.15 } else { 0.85 }
}

fn features(world: &World, past: &Past, items: &[Item], now: i64) -> Vec<Features> {
    let who = Person::new(world, past, now);
    items.iter().map(|i| who.features(world, i.id).unwrap()).collect()
}

#[test]
fn learns_what_rules_do_not_know() {
    let items = films(800);
    let world = world(items.clone());
    let past = people(&items, 160, 3.0, 5, hates_long);
    let s = study(&world, &past, NOW, None, 1);
    assert_eq!((s.verdict, s.note.as_deref()), (Verdict::New, None));
    assert!(s.rows >= ENOUGH && s.held >= 60, "{} {}", s.rows, s.held);
    assert!(s.network.auc > s.rules.auc + 0.15 && s.network.logloss < s.rules.logloss && s.confidence >= 0.95);
    assert_eq!(s.rows, count(&past, NOW));

    let net = s.net.unwrap();
    let f = features(&world, &past[0], &items, NOW);
    let odds = net.score(&f, None);
    let mean = |long: bool| {
        let of: Vec<f32> =
            items.iter().zip(&odds).filter(|(i, _)| (i.runtime_ms > Some(130 * 60_000)) == long).map(|x| x.1.finish).collect();
        of.iter().sum::<f32>() / of.len() as f32
    };
    assert!(mean(false) > mean(true) + 0.3, "короткое {}, длинное {}", mean(false), mean(true));
    // Никто ничего не похвалил: о «понравится» сеть судить не берётся
    assert!(s.network.like.is_none() && odds.iter().all(|o| o.like == odds[0].like));
    // Из базы — та же сеть
    assert_eq!(Net::from_bytes(&net.to_bytes()).unwrap().score(&f, None), odds);
}

#[test]
fn noise_does_not_turn_it_on() {
    let items = films(800);
    let world = world(items.clone());
    let on =
        (0..12).filter(|seed| study(&world, &people(&items, 160, 3.0, *seed, |_, _| 0.6), NOW, None, 1).verdict != Verdict::Rules).count();
    assert!(on <= 1, "на шуме включилась {on} раз из 12");
}

#[test]
fn says_what_is_missing() {
    let items = films(800);
    let world = world(items.clone());
    // Закономерность есть, но людей и вечеров мало: версия сохраняется, а решают правила
    let s = study(&world, &people(&items, 50, 3.0, 5, hates_long), NOW, None, 1);
    assert!((100..ENOUGH).contains(&s.rows) && s.net.is_some() && s.verdict == Verdict::Rules);
    assert!(s.note.unwrap().contains(&format!("известно исходов — {}, нужно {ENOUGH}", s.rows)));
    // Совсем мало — и учить нечего
    let s = study(&world, &people(&items, 15, 3.0, 5, hates_long), NOW, None, 1);
    assert!(s.net.is_none() && s.note.is_some() && s.verdict == Verdict::Rules);
    assert_eq!(study(&world, &[], NOW, None, 1).rows, 0);
    assert_eq!(study(&world, &[Past::default()], NOW, None, 1).rows, 0);
    // Досматривают всё подряд: сравнивать не с чем
    let s = study(&world, &people(&items, 160, 3.0, 5, |_, _| 1.0), NOW, None, 1);
    assert!(s.verdict == Verdict::Rules && s.note.unwrap().contains("слишком одинаковые"));
}

#[test]
fn working_network_stays_while_it_is_right() {
    let items = films(800);
    let world = world(items.clone());
    let past = people(&items, 200, 3.0, 5, hates_long);
    let old = study(&world, &past, NOW - 60 * DAY, None, 1).net.unwrap();
    assert_ne!(study(&world, &past, NOW, Some(&old), 1).verdict, Verdict::Rules);
    // Привычка пропала: прежняя сеть больше не точнее правил и выключается
    let turned = people(&items, 200, 3.0, 5, |_, _| 0.6);
    assert_eq!(study(&world, &turned, NOW, Some(&old), 1).verdict, Verdict::Rules);
}

#[test]
fn same_seed_same_network() {
    let items = films(300);
    let past = people(&items, 100, 3.0, 2, hates_long);
    // Каждый раз всё собирается заново: порядок внутри словарей случайный и влиять не должен
    let run = |seed| {
        let world = World { meanings: Arc::new(vectors(&items)), ..world(items.clone()) };
        let s = study(&world, &past, NOW, None, seed);
        (s.net.unwrap().to_bytes(), s.confidence)
    };
    assert_eq!(run(1), run(1));
    assert_ne!(run(1).0, run(2).0);
}

#[test]
fn broken_weights_are_refused() {
    let items = films(300);
    let s = study(&world(items.clone()), &people(&items, 60, 3.0, 2, hates_long), NOW, None, 1);
    let good = String::from_utf8(s.net.unwrap().to_bytes()).unwrap();
    assert!(Net::from_bytes(good.as_bytes()).is_ok());
    for bad in [
        String::new(),
        "{}".into(),
        "null".into(),
        good[..good.len() / 2].into(),
        // Обучена на других признаках или в прежнем виде
        good.replacen("near_good", "near_best", 1),
        good.replacen("\"format\":1", "\"format\":0", 1),
        // Размеры не сходятся, числа невозможные
        good.replacen("\"outputs\":16", "\"outputs\":17", 1),
        good.replacen("\"outputs\":16", "\"outputs\":0", 1),
        good.replacen("\"mean\":[", "\"mean\":[0.0,", 1),
        good.replacen("\"mean\":[", "\"mean\":[1e39,", 1),
        good.replacen("\"w\":[", "\"w\":[null,", 1),
    ] {
        assert_ne!(bad, good, "замена не сработала");
        assert!(Net::from_bytes(bad.as_bytes()).is_err());
    }
    assert!(Net::from_bytes(&[0xff, 0x00, 0x13]).is_err());
}

fn vectors(items: &[Item]) -> Meanings {
    let mut d = Dice(3);
    Meanings::new(items.iter().map(|i| (i.id, (0..32).map(|_| d.roll() as f32 + 1.0).collect())).collect())
}

#[test]
fn never_looks_ahead() {
    let items = films(300);
    let world = World { meanings: Arc::new(vectors(&items)), ..world(items.clone()) };
    let whole = people(&items, 100, 3.0, 2, hates_long).remove(0);
    let then = NOW - 100 * DAY;
    let mut early = whole.clone();
    early.viewings.retain(|v| v.to_unix < then);
    let mut whole = whole;
    whole.marks.push(Signal { item: id(1), kind: SignalKind::Liked, at_unix: then + 5 });
    whole.answers.push(Signal { item: id(2), kind: SignalKind::Disliked, at_unix: then + 5 });
    // Начал раньше, закончил позже: в тот момент о нём ещё ничего не известно
    whole.viewings.push(Viewing {
        item: id(3),
        episode: None,
        from_unix: then - 60,
        to_unix: then + 60,
        share: 1.0,
        done: true,
        by_hand: false,
    });
    assert_eq!(features(&world, &whole, &items, then), features(&world, &early, &items, then));
    assert_ne!(features(&world, &whole, &items, NOW), features(&world, &early, &items, then));
    assert_eq!(whole.rows(then), early.rows(then));
}

#[test]
fn title_is_not_like_itself() {
    let items = films(300);
    let world = World { meanings: Arc::new(vectors(&items)), ..world(items.clone()) };
    let mark = |n, kind| Signal { item: id(n), kind, at_unix: NOW - DAY };
    let mut past = Past { marks: vec![mark(1, SignalKind::Liked), mark(2, SignalKind::Disliked)], ..Past::default() };
    let before = features(&world, &past, &items[5..6], NOW)[0];
    past.marks.push(mark(5, SignalKind::Listed));
    let after = features(&world, &past, &items[5..6], NOW)[0];
    let changed: Vec<&str> = before.iter().zip(after.iter()).filter(|(a, b)| (a.1 - b.1).abs() > 1e-5).map(|x| x.0.0).collect();
    // Меняются только сама отметка «в списке» и общие привычки, а не сходство
    assert!(changed.contains(&"listed"));
    assert!(!changed.iter().any(|n| n.starts_with("fit") || n.starts_with("near") || n.starts_with("sense")), "{changed:?}");
}

#[test]
fn unseen_feature_is_ignored() {
    // Модель смысла включили после обучения: сеть о ней ничего не знает и меняться не должна
    let items = films(300);
    let plain = world(items.clone());
    let past = people(&items, 100, 3.0, 2, hates_long);
    let net = study(&plain, &past, NOW, None, 1).net.unwrap();
    let sense = World { meanings: Arc::new(vectors(&items)), ..plain.clone() };
    let (a, b) = (features(&plain, &past[0], &items, NOW), features(&sense, &past[0], &items, NOW));
    assert_ne!(a, b);
    assert_eq!(net.score(&a, None), net.score(&b, None));
}

#[test]
fn outcomes() {
    let view = |item, days_ago: i64, share: f32| Viewing {
        item: id(item),
        episode: None,
        from_unix: NOW - days_ago * DAY,
        to_unix: NOW - days_ago * DAY + 5000,
        share,
        done: share >= 1.0,
        by_hand: false,
    };
    let mark = |item, kind, days_ago: i64| Signal { item: id(item), kind, at_unix: NOW - days_ago * DAY };
    let series = |item, episode: usize, days_ago| Viewing { episode: Some(id(1000 + episode)), ..view(item, days_ago, 1.0) };
    let past = Past {
        viewings: vec![
            view(1, 90, 1.0),
            view(2, 90, 0.2),
            view(3, 90, 0.7),
            view(4, 5, 1.0),
            view(5, 90, 1.0),
            view(5, 60, 1.0),
            view(6, 90, 1.0),
            Viewing { by_hand: true, ..view(7, 90, 1.0) },
            series(8, 1, 90),
            series(8, 2, 3),
            series(9, 1, 90),
        ],
        marks: vec![
            mark(6, SignalKind::Disliked, 89),
            mark(10, SignalKind::Liked, 200),
            mark(11, SignalKind::Listed, 200),
            mark(7, SignalKind::Liked, 1),
        ],
        answers: vec![mark(12, SignalKind::Liked, 50)],
        shown: vec![
            Shown { item: id(13), first_unix: NOW - 9 * DAY, last_unix: NOW - DAY, days: 4 },
            Shown { item: id(14), first_unix: NOW - 9 * DAY, last_unix: NOW - DAY, days: 1 },
        ],
        episodes: [(id(8), 10), (id(9), 10)].into(),
    };
    let rows = past.rows(NOW);
    let of = |n| rows.iter().find(|r| r.item == id(n)).map(|r| r.labels);
    let (yes, no) = (Some(true), Some(false));
    assert_eq!(of(1), Some([yes, None, no]), "досмотрел, но не сказал, понравилось ли");
    assert_eq!(of(2), Some([no, no, yes]), "бросил в начале");
    assert_eq!(of(3), Some([no, None, no]), "не досмотрел, но и не бросил сразу");
    assert_eq!(of(4), None, "начато недавно: по одним досмотренным судить нельзя");
    assert_eq!(of(5), Some([yes, yes, no]), "пересмотрел");
    assert_eq!(of(6), Some([yes, no, no]), "досмотрел и не понравилось");
    assert_eq!(of(7), None, "отмечено рукой: когда смотрел — неизвестно");
    assert_eq!(of(8), Some([None, None, no]), "сериал ещё смотрит");
    assert_eq!(of(9), Some([no, no, yes]), "сериал бросил после первой серии");
    assert_eq!(of(10), Some([None, yes, None]), "оценил без просмотра");
    assert_eq!((of(11), of(12), of(14)), (None, None, None), "список, знакомство и один показ — не исход");
    assert_eq!(of(13), Some([None, no, None]));
    assert!(rows.iter().all(|r| r.weak == (r.item == id(13))));
    assert!(rows.is_sorted_by_key(|r| r.at_unix));
}

#[test]
#[ignore = "сводка для настройки, а не проверка"]
fn table() {
    let items = films(800);
    let world = world(items.clone());
    for each in [40, 80, 160, 400] {
        for (name, rule) in [("закономерность", true), ("шум", false)] {
            let (mut on, mut gain, mut took) = (0, 0.0, 0.0);
            let runs = 40;
            for seed in 0..runs {
                let past = people(&items, each, 3.0, seed * 31 + 5, |p, it| if rule { hates_long(p, it) } else { 0.6 });
                let t = Instant::now();
                let s = study(&world, &past, NOW, None, 1);
                took += t.elapsed().as_secs_f64();
                on += usize::from(s.verdict == Verdict::New);
                gain += s.network.auc - s.rules.auc;
            }
            println!(
                "{name:>15}, строк на человека {each}: включилась {on}/{runs}, AUC +{:.3}, {:.2} с",
                gain / runs as f64,
                took / runs as f64
            );
        }
    }
}

#[test]
#[ignore = "сводка для настройки, а не проверка"]
fn year_of_nights() {
    let items = films(800);
    let world = world(items.clone());
    for (name, rule) in [("закономерность", 1), ("слабая закономерность", 2), ("шум", 0)] {
        let (mut on, mut all, mut ever) = (0, 0, 0);
        for seed in 0..20 {
            let whole = people(&items, 300, 3.0, seed * 17 + 3, |p, it| match rule {
                1 => hates_long(p, it),
                2 => {
                    if it.runtime_ms.unwrap() > 130 * 60_000 {
                        0.5
                    } else {
                        0.7
                    }
                }
                _ => 0.6,
            });
            let (mut net, mut was): (Option<Net>, _) = (None, false);
            for week in (0..52).rev() {
                let s = study(&world, &whole, NOW - week * 7 * DAY, net.as_ref(), 1);
                net = match s.verdict {
                    Verdict::New => s.net,
                    Verdict::Current => net,
                    Verdict::Rules => None,
                };
                on += usize::from(net.is_some());
                was |= net.is_some();
                all += 1;
            }
            ever += usize::from(was);
        }
        println!("{name}: включена {on} недель из {all}; хоть раз — у {ever} из 20 серверов");
    }
}

#[test]
#[ignore = "замер времени"]
fn speed() {
    let items = films(20_000);
    let mut d = Dice(3);
    let vectors = items.iter().map(|i| (i.id, (0..384).map(|_| d.roll() as f32 - 0.3).collect())).collect();
    let world = World { model: Arc::new(Model::build(items.clone())), meanings: Arc::new(Meanings::new(vectors)) };
    for each in [250, 1000, 5000] {
        let past = people(&items, each, 0.5, 9, hates_long);
        let t = Instant::now();
        let s = study(&world, &past, NOW, None, 1);
        println!("обучение, исходов {}: {:?}", s.rows, t.elapsed());
        let net = s.net.unwrap();
        let t = Instant::now();
        let who = Person::new(&world, &past[0], NOW);
        let person = t.elapsed();
        let t = Instant::now();
        let f: Vec<Features> = items[..500].iter().map(|i| who.features(&world, i.id).unwrap()).collect();
        let features = t.elapsed();
        let t = Instant::now();
        assert!(Own::of(&net, &world, &past[0], NOW).is_some());
        println!("  поправка: {:?}", t.elapsed());
        let t = Instant::now();
        assert_eq!(net.score(&f, None).len(), 500);
        println!(
            "  500 кандидатов: человек {person:?}, признаки {features:?}, сеть {:?}; веса — {} байт",
            t.elapsed(),
            net.to_bytes().len()
        );
    }
}

/// У каждого своя привычка: первый бросает длинное, второй — короткое, третий — старое, четвёртый — новое.
fn each_his_own(p: usize, it: &Item) -> f64 {
    let (long, old) = (it.runtime_ms.unwrap() > 130 * 60_000, it.year.unwrap() < 1990);
    if [long, !long, old, !old][p] { 0.2 } else { 0.8 }
}

#[test]
fn everyone_has_their_own_correction() {
    let items = films(800);
    let world = world(items.clone());
    let past = people(&items, 160, 3.0, 5, each_his_own);
    let s = study(&world, &past, NOW, None, 1);
    // В среднем привычек нет, и одной сети на всех сказать нечего; с поправкой — есть
    assert!(s.own.auc > s.common.auc + 0.1 && s.own.logloss < s.common.logloss, "{:?} {:?}", s.common, s.own);
    assert_eq!((s.verdict, s.network), (Verdict::New, s.own));
    let net = s.net.unwrap();
    assert!(net.personal() && Net::from_bytes(&net.to_bytes()).unwrap().personal());

    let gap = |p: usize| {
        let own = Own::of(&net, &world, &past[p], NOW);
        let odds = net.score(&features(&world, &past[p], &items, NOW), own.as_ref());
        let mean = |long: bool| {
            let of: Vec<f32> =
                items.iter().zip(&odds).filter(|(i, _)| (i.runtime_ms > Some(130 * 60_000)) == long).map(|x| x.1.finish).collect();
            of.iter().sum::<f32>() / of.len() as f32
        };
        mean(true) - mean(false)
    };
    assert!(gap(0) < -0.15 && gap(1) > 0.15, "одна сеть, а ответы разные: {} и {}", gap(0), gap(1));
    // Кто ещё ничего не сделал, тому поправки нет
    assert!(Own::of(&net, &world, &Past::default(), NOW).is_none());

    // Привычка одна на всех — поправка не нужна
    let same = study(&world, &people(&items, 160, 3.0, 5, hates_long), NOW, None, 1);
    assert!(!same.net.unwrap().personal());
}

#[test]
#[ignore = "сводка для настройки, а не проверка"]
fn own_table() {
    let items = films(800);
    let world = world(items.clone());
    for each in [40, 80, 160, 400] {
        for (name, kind) in [("у каждого своё", 2), ("одно на всех", 1), ("шум", 0)] {
            let runs = 40;
            let (mut own, mut on, mut sum) = (0, 0, [0.0; 4]);
            for seed in 0..runs {
                let past = people(&items, each, 3.0, seed * 31 + 5, |p, it| match kind {
                    2 => each_his_own(p, it),
                    1 => hates_long(p, it),
                    _ => 0.6,
                });
                let s = study(&world, &past, NOW, None, 1);
                on += usize::from(s.verdict == Verdict::New);
                own += usize::from(s.net.is_some_and(|n| n.personal()));
                for (x, y) in sum.iter_mut().zip([s.rules.auc, s.common.auc, s.own.auc, s.own.logloss - s.common.logloss]) {
                    *x += y / runs as f64;
                }
            }
            println!(
                "{name:>15}, на человека {each}: правила {:.3}, общая {:.3}, с поправкой {:.3} (logloss {:+.3}); поправка {own}/{runs}, сеть {on}/{runs}",
                sum[0], sum[1], sum[2], sum[3]
            );
        }
    }
}
