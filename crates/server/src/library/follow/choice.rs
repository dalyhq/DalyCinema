//! Решения слежения: что уже вышло, когда искать снова, какую раздачу взять и почему. Ни сети, ни базы.

use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet},
    sync::LazyLock,
    time::Duration,
};

use chrono::{DateTime, NaiveDate, NaiveTime, Utc};
use dalycinema_naming::normalize;
use regex::Regex;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Сезон и серия. У фильма одна «серия» — [`MOVIE`].
pub type Ep = (i32, i32);
pub const MOVIE: Ep = (0, 0);

/// Правила профиля качества.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Rules {
    /// Допустимые высоты по убыванию желания
    pub heights: Vec<i32>,
    /// До какой высоты улучшать готовое
    pub upgrade_to: Option<i32>,
    /// bluray, web, hdtv, dvd; пусто — любые, кроме записи с экрана
    pub sources: Vec<String>,
    pub langs: Vec<String>,
    pub studio_ids: Vec<Uuid>,
    pub require_lang: bool,
    pub codecs: Vec<String>,
    pub min_seeders: i32,
    pub max_gb_per_hour: Option<f32>,
    pub words: Words,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Words {
    pub require: Vec<String>,
    pub ban: Vec<String>,
    pub prefer: Vec<String>,
}
impl Default for Rules {
    fn default() -> Self {
        Self {
            heights: vec![1080, 720],
            upgrade_to: None,
            sources: vec![],
            langs: vec![],
            studio_ids: vec![],
            require_lang: false,
            codecs: vec![],
            min_seeders: 1,
            max_gb_per_hour: None,
            words: Words::default(),
        }
    }
}

/// Серия, которая уже есть, но бывает лучше.
#[derive(Clone, Debug, Default)]
pub struct Current {
    pub height: i32,
    pub langs: Vec<String>,
}
#[derive(Clone, Debug, Default)]
pub struct Need {
    pub missing: BTreeSet<Ep>,
    pub better: BTreeMap<Ep, Current>,
}
impl Need {
    pub fn is_empty(&self) -> bool {
        self.missing.is_empty() && self.better.is_empty()
    }
    pub fn drop(&mut self, done: &[Ep]) {
        for ep in done {
            self.missing.remove(ep);
            self.better.remove(ep);
        }
    }
}

/// Найденная раздача глазами слежения.
#[derive(Clone, Debug, Default)]
pub struct Offer {
    pub title: String,
    /// 0 — неизвестно
    pub size: i64,
    pub seeders: Option<i32>,
    pub covers: BTreeSet<Ep>,
    pub height: Option<i32>,
    pub codec: Option<&'static str>,
    pub source: Option<&'static str>,
    pub langs: Vec<String>,
    pub studios: Vec<String>,
    /// Тот же релиз, что брали раньше: новая серия или раздача, которую дополнили
    pub again: bool,
    pub blocked: bool,
    /// Недавно никто из раздающих не откликнулся: берём, только если больше нечего
    pub silent: bool,
    /// Важность источника, меньше — важнее
    pub priority: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub index: usize,
    /// Ради каких серий берём
    pub eps: Vec<Ep>,
    pub reason: String,
}

/// Группа источника записи, как её называет профиль.
fn origin(source: &str) -> &'static str {
    match source {
        "Remux" | "BluRay" => "bluray",
        "WEB-DL" | "WEBRip" | "HDRip" => "web",
        "HDTV" => "hdtv",
        "DVD" => "dvd",
        _ => "cam",
    }
}
fn has(title: &str, word: &str) -> bool {
    title.to_lowercase().contains(&word.trim().to_lowercase())
}
fn junk(o: &Offer) -> bool {
    static BAD: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\b(3D|half-?(ou|sbs)|telesync|camrip|ts-?rip|звук с ts|экранка|sample|trailer|трейлер)\b").expect("regex")
    });
    o.source.is_some_and(|s| origin(s) == "cam") || BAD.is_match(&o.title)
}

/// Нужные серии раздачи: недостающие и те, что с ней станут лучше.
fn gain(r: &Rules, need: &Need, o: &Offer) -> (Vec<Ep>, Vec<Ep>) {
    let height = o.height.unwrap_or(0);
    let better = |ep: &Ep| {
        need.better.get(ep).is_some_and(|c| {
            let voice = r.langs.iter().find(|l| c.langs.contains(l));
            height > c.height && r.upgrade_to.is_some_and(|to| height <= to) && voice.is_none_or(|v| o.langs.contains(v))
        })
    };
    (o.covers.intersection(&need.missing).copied().collect(), o.covers.iter().copied().filter(better).collect())
}

pub const BLOCKED: &str = "в чёрном списке";
pub const USELESS: &str = "нужных серий в ней нет";
pub const NO_BETTER: &str = "не лучше того, что уже есть";

/// Почему раздача не подходит. `hours` — сколько длится одна серия.
fn refusal(r: &Rules, need: &Need, hours: f32, o: &Offer) -> Option<String> {
    if o.blocked {
        return Some(BLOCKED.into());
    }
    let (missing, better) = gain(r, need, o);
    if missing.is_empty() && better.is_empty() {
        let known = o.covers.iter().any(|e| need.better.contains_key(e));
        return Some(if known { NO_BETTER } else { USELESS }.into());
    }
    if junk(o) {
        return Some("запись с экрана, 3D или отрывок".into());
    }
    if let Some(w) = r.words.ban.iter().find(|w| has(&o.title, w)) {
        return Some(format!("в названии запрещённое «{w}»"));
    }
    if let Some(w) = r.words.require.iter().find(|w| !has(&o.title, w)) {
        return Some(format!("в названии нет обязательного «{w}»"));
    }
    match o.height {
        None => return Some("качество не указано".into()),
        Some(h) if !r.heights.contains(&h) => return Some(format!("{h}p в профиле нет")),
        _ => {}
    }
    if !r.sources.is_empty() {
        match o.source {
            None => return Some("не указано, откуда запись".into()),
            Some(s) if !r.sources.iter().any(|x| x == origin(s)) => return Some(format!("{s} в профиле нет")),
            _ => {}
        }
    }
    if r.require_lang && !r.langs.iter().any(|l| o.langs.contains(l)) {
        return Some("нет нужной озвучки".into());
    }
    match o.seeders {
        Some(0) => return Some("никто не раздаёт".into()),
        Some(n) if n < r.min_seeders => return Some(format!("раздающих всего {n}")),
        _ => {}
    }
    if o.size > 0 {
        let rate = o.size as f32 / 1e9 / (o.covers.len().max(1) as f32 * hours.max(0.01));
        if rate < 0.1 {
            return Some("подозрительно мало весит".into());
        }
        if let Some(max) = r.max_gb_per_hour.filter(|m| rate > *m) {
            return Some(format!("слишком большая: {rate:.1} ГБ на час при пределе {max}"));
        }
    }
    None
}

/// Лучшая раздача по профилю и объяснения, почему отпали остальные. Порядок важности: есть ли недостающие серии,
/// озвучка, качество, студия, тот же релиз, что и раньше, желанные слова, сколько серий закроет сразу.
pub fn choose(r: &Rules, studios: &[String], need: &Need, hours: f32, offers: &[Offer]) -> (Option<Choice>, Vec<(usize, String)>) {
    // Чем раньше в списке желаний, тем больше
    fn wish<T: PartialEq>(list: &[T], has: impl Fn(&T) -> bool) -> usize {
        list.iter().position(has).map_or(0, |i| list.len() - i)
    }
    let mut refused = Vec::new();
    let mut fit = Vec::new();
    for (index, o) in offers.iter().enumerate() {
        match refusal(r, need, hours, o) {
            Some(why) => refused.push((index, why)),
            None => fit.push((index, o)),
        }
    }
    let rank = |(_, o): &(usize, &Offer)| {
        let (missing, better) = gain(r, need, o);
        (
            (!missing.is_empty(), !o.silent, wish(&r.langs, |l| o.langs.contains(l)), wish(&r.heights, |h| o.height == Some(*h))),
            (wish(studios, |s| o.studios.contains(s)), o.again, r.words.prefer.iter().filter(|w| has(&o.title, w)).count()),
            (missing.len() + better.len(), wish(&r.codecs, |c| o.codec == Some(c)), crowd(o.seeders)),
            (Reverse(o.priority), Reverse(o.size)),
        )
    };
    let best = fit.into_iter().max_by_key(rank).map(|(index, o)| {
        let (mut eps, better) = gain(r, need, o);
        let mut why = vec![if o.covers.contains(&MOVIE) { "фильм".to_string() } else { label(o.covers.iter().copied()) }];
        if eps.is_empty() {
            let was = better.iter().filter_map(|e| need.better.get(e)).map(|c| c.height).min().unwrap_or(0);
            why.push(format!("лучше того, что есть: было {was}p"));
        }
        why.push([o.height.map(|h| format!("{h}p")), o.source.map(str::to_string)].into_iter().flatten().collect::<Vec<_>>().join(" "));
        match r.langs.iter().find(|l| o.langs.contains(l)) {
            Some(l) if o.studios.is_empty() => why.push(format!("озвучка {l}")),
            Some(l) => why.push(format!("озвучка {l}: {}", o.studios.join(", "))),
            None if !r.langs.is_empty() => why.push("нужной озвучки не указано".into()),
            None => {}
        }
        if o.again {
            why.push("тот же релиз, что и раньше".into());
        }
        why.extend(o.seeders.map(|n| format!("раздающих {n}")));
        eps.extend(better);
        Choice { index, eps, reason: why.join(", ") }
    });
    (best, refused)
}
/// 40 и 60 раздающих — одно и то же, 2 и 60 — нет.
fn crowd(seeders: Option<i32>) -> u32 {
    seeders.and_then(i32::checked_ilog2).map_or(0, |n| n + 1)
}

/// Какие серии каталога обещает раздача. `seasons` и `episodes` — из её заголовка.
pub fn covers(known: &[Ep], seasons: &[i32], episodes: Option<(i32, i32)>) -> BTreeSet<Ep> {
    if known == [MOVIE] {
        return [MOVIE].into();
    }
    // Серии при нескольких сезонах — сквозной счёт: по нему не понять, чего в раздаче нет
    let span = episodes.filter(|_| seasons.len() == 1);
    known.iter().copied().filter(|e| seasons.contains(&e.0) && span.is_none_or(|(a, b)| (a..=b).contains(&e.1))).collect()
}

/// «S01E02–E05, S02E01»; у фильма пусто.
pub fn label(eps: impl IntoIterator<Item = Ep>) -> String {
    let run = |(s, a, b): (i32, i32, i32)| if a == b { format!("S{s:02}E{a:02}") } else { format!("S{s:02}E{a:02}–E{b:02}") };
    runs(eps).into_iter().map(run).collect::<Vec<_>>().join(", ")
}
/// Серии подряд: сезон, первая, последняя.
pub fn runs(eps: impl IntoIterator<Item = Ep>) -> Vec<(i32, i32, i32)> {
    let mut eps: Vec<Ep> = eps.into_iter().filter(|e| *e != MOVIE).collect();
    eps.sort_unstable();
    let mut runs: Vec<(i32, i32, i32)> = Vec::new();
    for (s, n) in eps {
        match runs.last_mut() {
            Some((season, _, last)) if *season == s && *last + 1 == n => *last = n,
            _ => runs.push((s, n, n)),
        }
    }
    runs
}

/// Название без номеров серий: одинаково у соседних серий одного релиза и у раздачи, которую дополнили.
pub fn family(title: &str) -> String {
    static NUMBERS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b(s\d{1,2})[ ._-]*e\d+\b([ ._-]*e?\d+\b)*").expect("regex"));
    let t = NUMBERS.replace_all(title, "$1 ");
    normalize(&t).split(' ').filter(|w| !w.chars().all(|c| c.is_ascii_digit())).collect::<Vec<_>>().join(" ")
}

// ─── Что вышло ───

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Out {
    Yes,
    /// Дата неизвестна, а сезон идёт: искать стоит, но недостающей такую серию не назвать
    Maybe,
    No,
}

/// Вышли ли серии. Список — по порядку номеров; `running` — сериал ещё выходит.
pub fn out(eps: &[(Ep, Option<NaiveDate>)], running: bool, today: NaiveDate) -> Vec<Out> {
    let last = eps.iter().map(|e| e.0.0).max().unwrap_or(0);
    let aired = |d: &NaiveDate| *d <= today;
    eps.iter()
        .map(|((season, number), date)| match date {
            Some(d) if aired(d) => Out::Yes,
            Some(_) => Out::No,
            None => {
                let near = || eps.iter().filter(|e| e.0.0 == *season);
                // Следующая уже вышла — значит, и эта
                if near().any(|e| e.0.1 > *number && e.1.as_ref().is_some_and(aired)) {
                    Out::Yes
                } else if near().any(|e| e.1.is_some()) {
                    Out::No
                } else if running && *season == last {
                    Out::Maybe
                } else {
                    Out::Yes
                }
            }
        })
        .collect()
}

/// Сериал закончен? None — неизвестно.
pub fn ended(status: Option<&str>) -> Option<bool> {
    match status?.to_lowercase().as_str() {
        "ended" | "canceled" | "cancelled" | "finished" | "released" | "completed" => Some(true),
        _ => Some(false),
    }
}

// ─── Когда искать снова ───

#[derive(Clone, Debug, Default)]
pub struct Waiting {
    /// Когда вышла самая свежая из недостающих
    pub missing: Option<NaiveDate>,
    /// Есть недостающие без даты
    pub undated: bool,
    /// То же для серий, которые хочется улучшить
    pub better: Option<NaiveDate>,
    /// Ближайшая будущая
    pub upcoming: Option<NaiveDate>,
    pub ended: bool,
}

/// Свежую серию ждут каждые `every`, старую ищут всё реже. `spread` от 0 до 1 разводит тайтлы по времени,
/// чтобы источники не получали все запросы разом.
pub fn pause(w: &Waiting, every: Duration, now: DateTime<Utc>, spread: f32) -> Duration {
    let age = |d: NaiveDate| (now.date_naive() - d).num_days();
    let mut steps = if w.ended { 336.0 } else { 48.0 };
    if let Some(d) = w.missing {
        steps = match age(d) {
            ..=2 => 1.0,
            3..=14 => 6.0,
            15..=60 => 24.0,
            _ => 96.0,
        };
    }
    if w.undated {
        steps = f32::min(steps, 12.0);
    }
    if let Some(d) = w.better {
        steps = f32::min(steps, if age(d) <= 30 { 48.0 } else { 336.0 });
    }
    let usual = every.mul_f32(steps * (0.85 + 0.3 * spread));
    // В день выхода — с полуночи, но не все тайтлы в одну минуту
    let premiere = w.upcoming.and_then(|d| (d.and_time(NaiveTime::MIN).and_utc() - now).to_std().ok()).map(|t| t + every.mul_f32(spread));
    premiere.map_or(usual, |p| p.min(usual))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }
    fn need(missing: &[Ep]) -> Need {
        Need { missing: missing.iter().copied().collect(), ..Need::default() }
    }
    fn rules() -> Rules {
        Rules { upgrade_to: Some(1080), langs: vec!["ru".into(), "uk".into()], ..Rules::default() }
    }
    fn offer(title: &str, height: i32, eps: &[Ep]) -> Offer {
        Offer {
            title: title.into(),
            size: eps.len() as i64 * 1_500_000_000,
            seeders: Some(20),
            covers: eps.iter().copied().collect(),
            height: Some(height),
            source: Some("WEB-DL"),
            langs: vec!["ru".into()],
            priority: 25,
            ..Offer::default()
        }
    }
    fn best<'a>(r: &Rules, n: &Need, list: &'a [Offer]) -> (&'a str, Vec<Ep>, String) {
        let c = choose(r, &["Голос".into()], n, 0.75, list).0.expect("есть из чего выбрать");
        (&list[c.index].title, c.eps, c.reason)
    }
    fn why(r: &Rules, n: &Need, o: Offer) -> String {
        choose(r, &[], n, 0.75, &[o]).1.pop().map(|x| x.1).unwrap_or_default()
    }
    const SEASON: [Ep; 3] = [(1, 1), (1, 2), (1, 3)];

    #[test]
    fn order_of_wishes() {
        let n = need(&SEASON);
        let (one, pack) = (offer("Тихий маяк S01E01", 1080, &SEASON[..1]), offer("Тихий маяк S01", 1080, &SEASON));
        let few = Offer { seeders: Some(2), ..pack.clone() };
        assert_eq!(best(&rules(), &n, &[one.clone(), few]).0, "Тихий маяк S01", "сезон целиком лучше одной серии");
        // Желанное качество важнее числа серий, озвучка — важнее качества
        let hd = offer("Тихий маяк S01 720p", 720, &SEASON);
        assert_eq!(best(&rules(), &n, &[hd.clone(), one]).0, "Тихий маяк S01E01");
        let silent = Offer { langs: vec!["en".into()], title: "Quiet Beacon".into(), ..pack.clone() };
        assert_eq!(best(&rules(), &n, &[silent.clone(), hd]).0, "Тихий маяк S01 720p");
        // Любимая студия, затем тот же релиз, что и раньше
        let studio = Offer { studios: vec!["Голос".into()], title: "Голос".into(), seeders: Some(3), ..pack.clone() };
        let again = Offer { again: true, title: "Прежний".into(), ..pack.clone() };
        let list = [pack.clone(), again.clone(), studio];
        let (title, eps, reason) = best(&rules(), &n, &list);
        assert_eq!((title, eps), ("Голос", SEASON.to_vec()));
        assert_eq!(reason, "S01E01–E03, 1080p WEB-DL, озвучка ru: Голос, раздающих 3");
        assert_eq!(best(&rules(), &n, &[pack.clone(), again]).0, "Прежний");
        // При прочих равных — более важный источник
        let main = Offer { priority: 1, title: "Важный".into(), ..pack.clone() };
        assert_eq!(best(&rules(), &n, &[pack, main]).0, "Важный");
        assert!(best(&rules(), &n, &[silent]).2.contains("нужной озвучки не указано"));
    }

    #[test]
    fn every_refusal_is_explained() {
        let (n, r) = (need(&SEASON[..1]), rules());
        let base = || offer("Тихий маяк S01E01", 1080, &SEASON[..1]);
        assert_eq!(why(&r, &n, base()), "");
        assert_eq!(why(&r, &n, Offer { blocked: true, ..base() }), "в чёрном списке");
        assert_eq!(why(&r, &n, offer("Тихий маяк S01E02", 1080, &SEASON[1..2])), "нужных серий в ней нет");
        assert_eq!(why(&r, &n, Offer { source: Some("CAM"), ..base() }), "запись с экрана, 3D или отрывок");
        assert_eq!(why(&r, &n, Offer { height: Some(480), ..base() }), "480p в профиле нет");
        assert_eq!(why(&r, &n, Offer { height: None, ..base() }), "качество не указано");
        assert_eq!(why(&r, &n, Offer { seeders: Some(0), ..base() }), "никто не раздаёт");
        assert_eq!(why(&Rules { min_seeders: 30, ..r.clone() }, &n, base()), "раздающих всего 20");
        assert_eq!(why(&r, &n, Offer { size: 1_000_000, ..base() }), "подозрительно мало весит");
        assert_eq!(why(&r, &n, Offer { size: 0, seeders: None, ..base() }), "", "неизвестное — не повод отказать");
        assert_eq!(why(&Rules { max_gb_per_hour: Some(1.0), ..r.clone() }, &n, base()), "слишком большая: 2.0 ГБ на час при пределе 1");
        assert_eq!(why(&Rules { sources: vec!["bluray".into()], ..r.clone() }, &n, base()), "WEB-DL в профиле нет");
        assert_eq!(why(&Rules { require_lang: true, ..r.clone() }, &n, Offer { langs: vec![], ..base() }), "нет нужной озвучки");
        let words = |require: &[&str], ban: &[&str]| Rules {
            words: Words {
                require: require.iter().map(|s| s.to_string()).collect(),
                ban: ban.iter().map(|s| s.to_string()).collect(),
                prefer: vec![],
            },
            ..r.clone()
        };
        assert_eq!(why(&words(&[], &["МАЯК"]), &n, base()), "в названии запрещённое «МАЯК»");
        assert_eq!(why(&words(&["HDR"], &[]), &n, base()), "в названии нет обязательного «HDR»");
    }

    #[test]
    fn upgrades_only_up_to_the_limit() {
        let have = |height, langs: &[&str]| Need {
            better: [((1, 1), Current { height, langs: langs.iter().map(|s| s.to_string()).collect() })].into(),
            ..Need::default()
        };
        let one = |h| offer("Тихий маяк S01E01", h, &SEASON[..1]);
        let r = Rules { heights: vec![2160, 1080, 720], ..rules() };
        let list = [one(2160), one(1080), one(720)];
        let (c, refused) = choose(&r, &[], &have(720, &["ru"]), 0.75, &list);
        assert_eq!(c.as_ref().map(|c| c.index), Some(1));
        assert!(c.unwrap().reason.contains("было 720p"));
        assert!(refused.iter().all(|x| x.1 == "не лучше того, что уже есть"));
        let silent = Offer { langs: vec!["en".into()], ..one(1080) };
        assert!(choose(&r, &[], &have(720, &["ru"]), 0.75, std::slice::from_ref(&silent)).0.is_none(), "озвучка дороже качества");
        assert!(choose(&r, &[], &have(720, &["en"]), 0.75, &[silent]).0.is_some());
        // Недостающая серия важнее улучшения
        let both = Need { missing: [(1, 2)].into(), ..have(720, &["ru"]) };
        let list = [one(1080), offer("Тихий маяк S01E02", 720, &[(1, 2)])];
        assert_eq!(best(&r, &both, &list).0, "Тихий маяк S01E02");
    }

    #[test]
    fn promised_episodes() {
        let known = [(1, 1), (1, 2), (2, 1), (2, 2), (2, 3)];
        assert_eq!(covers(&known, &[2], Some((2, 9))), [(2, 2), (2, 3)].into());
        assert_eq!(covers(&known, &[1, 2], Some((1, 5))).len(), 5);
        assert_eq!(covers(&known, &[2], None).len(), 3);
        assert!(covers(&known, &[3], None).is_empty());
        assert_eq!(covers(&[MOVIE], &[], None), [MOVIE].into());
        assert_eq!(label([(2, 1), (1, 2), (1, 3), (1, 5)]), "S01E02–E03, S01E05, S02E01");
    }

    #[test]
    fn supplemented_release_is_recognised() {
        let old = family("Станция Сайто / Saitou no Eki [TV-1] [5 из 12] [2025, WEB-DL 1080p] | Голос");
        assert_eq!(old, family("Станция Сайто / Saitou no Eki [TV-1] [6 из 12] [2025, WEB-DL 1080p] | Голос"));
        assert_ne!(old, family("Станция Сайто / Saitou no Eki [TV-1] [6 из 12] [2025, WEB-DL 720p] | Голос"));
        assert_eq!(family("Quiet.Beacon.S02E05.1080p.WEB-DL-GRP"), family("Quiet.Beacon.S02E06-E07.1080p.WEB-DL-GRP"));
        assert_ne!(family("Quiet.Beacon.S02E05.1080p.WEB-DL-GRP"), family("Quiet.Beacon.S02E05.1080p.WEB-DL-OTHER"));
        assert_ne!(family("Quiet.Beacon.S02E05.1080p.WEB-DL-GRP"), family("Quiet.Beacon.S02E05.720p.WEB-DL-GRP"));
    }

    #[test]
    fn what_is_out() {
        use Out::*;
        let today = day("2026-12-22");
        let dates = |list: &[(Ep, &str)], running| out(&list.iter().map(|(e, d)| (*e, d.parse().ok())).collect::<Vec<_>>(), running, today);
        // Без даты, но раньше вышедшей — вышла; после неё — ещё нет
        let list = [((1, 1), "2026-12-01"), ((1, 2), ""), ((1, 3), "2026-12-22"), ((1, 4), ""), ((1, 5), "2026-12-29")];
        assert_eq!(dates(&list, true), [Yes, Yes, Yes, No, No]);
        // Дат нет совсем: прошлые сезоны вышли, про текущий неизвестно
        let bare = [((1, 1), ""), ((2, 1), "")];
        assert_eq!((dates(&bare, true), dates(&bare, false)), (vec![Yes, Maybe], vec![Yes, Yes]));
        assert_eq!(
            ["Returning Series", "RELEASING", "Ended", "FINISHED"].map(|s| ended(Some(s))),
            [Some(false), Some(false), Some(true), Some(true)]
        );
    }

    #[test]
    fn fresh_is_searched_more_often() {
        let now = day("2026-12-22").and_hms_opt(12, 0, 0).unwrap().and_utc();
        let hour = Duration::from_secs(3600);
        let hours = |w: &Waiting| pause(w, hour, now, 0.5).as_secs_f32() / 3600.0;
        let missing = |d| Waiting { missing: Some(day(d)), ..Waiting::default() };
        let steps = ["2026-12-21", "2026-12-12", "2026-11-10", "2020-01-01"].map(|d| hours(&missing(d)).round());
        assert_eq!(steps, [1.0, 6.0, 24.0, 96.0]);
        // Старое ждёт, но премьера завтра — проверим к ней
        let w = Waiting { upcoming: Some(day("2026-12-23")), ..missing("2020-01-01") };
        assert_eq!(hours(&w), 12.5);
        assert_eq!(hours(&Waiting::default()), 48.0);
        assert_eq!(hours(&Waiting { better: Some(day("2020-01-01")), ended: true, ..Waiting::default() }), 336.0);
        // Разброс разводит тайтлы, но не дальше чем на шестую часть
        let spread = [0.0, 1.0].map(|s| pause(&missing("2026-12-21"), hour, now, s).as_secs());
        assert!(spread[0] < spread[1] && spread[0] >= 3000 && spread[1] <= 4200, "{spread:?}");
    }
}
