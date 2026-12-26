//! Поиск по описанию, «Что посмотреть» и знакомство.

use std::{collections::HashSet, sync::Arc};

use super::{Entry, Person, Reason, Scope, World, shelves::choose, stems};
use crate::library::themes::{self, Mood};

/// Ниже этого описание о другом. Подобрано на настоящей модели: после вычитания среднего случайная пара даёт около нуля,
/// верный ответ — от 0,20 до 0,45, а бессмыслица и то, чего в каталоге нет, — до 0,17
const NEAR: f32 = 0.19;
/// Слабее лучшего ответа на треть — уже не ответ
const TAIL: f32 = 0.67;
/// Насколько весомы совпавшие слова рядом со смыслом
const WORDS: f32 = 0.45;

/// «Про космос, но без войны» — о чём и чего не надо. Отрицание длится до запятой или до «но».
pub fn told(text: &str) -> (String, String) {
    const NOT: &[&[&str]] = &[
        &["только", "не"],
        &["но", "не"],
        &["но", "без"],
        &["не", "про"],
        &["не", "о"],
        &["not", "about"],
        &["but", "not"],
        &["but", "no"],
        &["без"],
        &["кроме"],
        &["крім"],
        &["окрім"],
        &["without"],
        &["except"],
        &["no"],
    ];
    const BACK: &[&str] = &["но", "а", "зато", "але", "but", "с", "со", "із", "зі", "with"];
    let (mut want, mut not) = (Vec::new(), Vec::new());
    for part in text.split([',', '.', ';', '!', '?', '\n']) {
        let words: Vec<&str> = part.split_whitespace().collect();
        let low: Vec<String> = words.iter().map(|w| w.to_lowercase()).collect();
        let (mut i, mut off) = (0, false);
        while i < words.len() {
            if let Some(n) = NOT.iter().find(|n| low[i..].len() > n.len() && n.iter().zip(&low[i..]).all(|(a, b)| a == b)) {
                (off, i) = (true, i + n.len());
                continue;
            }
            off &= !BACK.contains(&low[i].as_str());
            if off { &mut not } else { &mut want }.push(words[i]);
            i += 1;
        }
    }
    (want.join(" "), not.join(" "))
}

/// Близость каждого тайтла к описанному словами и слова, которые нашлись.
pub struct Asked {
    words: Vec<(String, u32, f32)>,
    total: f32,
    sense: Option<Vec<f32>>,
    /// Чего просили не показывать: слова и близость
    not: (HashSet<u32>, Option<Vec<f32>>),
}
impl Asked {
    pub fn new(w: &World, text: &str, vector: Option<&[f32]>) -> Self {
        let mut words: Vec<(String, u32, f32)> =
            stems(text).into_iter().map(|(name, s)| (name, s, w.rare(w.words.get(&s).copied().unwrap_or(1)))).collect();
        words.dedup_by_key(|x| x.1);
        Self {
            total: words.iter().map(|x| x.2).sum::<f32>().max(f32::EPSILON),
            words,
            sense: vector.map(|v| w.space.query(v)),
            not: Default::default(),
        }
    }
    pub fn without(mut self, w: &World, text: &str, vector: Option<&[f32]>) -> Self {
        self.not = (stems(text).into_iter().map(|x| x.1).collect(), vector.map(|v| w.space.query(v)));
        self
    }
    /// Есть то, чего просили не показывать.
    fn against(&self, w: &World, i: usize) -> bool {
        self.not.0.iter().any(|s| w.entries[i].words.binary_search(s).is_ok()) || self.not.1.as_ref().is_some_and(|s| s[i] >= NEAR)
    }
    fn matched<'a>(&'a self, e: &'a Entry) -> impl Iterator<Item = &'a (String, u32, f32)> {
        self.words.iter().filter(|x| e.words.binary_search(&x.1).is_ok())
    }
    pub fn score(&self, w: &World, i: usize) -> f32 {
        let part = self.matched(&w.entries[i]).map(|x| x.2).sum::<f32>() / self.total;
        self.sense.as_ref().map_or(0.0, |s| s[i]) + WORDS * part
    }
    /// Правда ли это о том, что спросили: близко по смыслу или нашлась хотя бы половина слов.
    fn enough(&self, w: &World, i: usize) -> bool {
        if self.against(w, i) {
            return false;
        }
        // Сказали только, чего не хочется
        if self.words.is_empty() && self.sense.is_none() {
            return !self.not.0.is_empty();
        }
        let part = self.matched(&w.entries[i]).map(|x| x.2).sum::<f32>() / self.total;
        let near = self.sense.as_ref().map_or(0.0, |s| s[i]);
        near >= NEAR || part >= 0.5 && (self.sense.is_none() || near >= NEAR / 2.0)
    }
    pub fn reason(&self, w: &World, i: usize) -> Reason {
        let mut found: Vec<_> = self.matched(&w.entries[i]).collect();
        found.sort_by(|a, b| b.2.total_cmp(&a.2));
        // Одно общее слово из длинного запроса ничего не объясняет
        let part = found.iter().map(|x| x.2).sum::<f32>() / self.total;
        if part >= 0.3 { Reason::Words(found.into_iter().take(3).map(|x| x.0.clone()).collect()) } else { Reason::Close }
    }
}

/// Поиск по описанию среди того, что человеку открыто. Виденное не прячем: ищут и его.
pub fn search(w: &World, p: &Person, asked: &Asked, n: usize) -> Vec<(usize, Reason)> {
    let mut list: Vec<(usize, f32)> =
        (0..w.entries.len()).filter(|i| p.open[*i] && asked.enough(w, *i)).map(|i| (i, asked.score(w, i))).collect();
    list.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    let bar = list.first().map_or(0.0, |x| x.1 * TAIL);
    list.into_iter().take_while(|x| x.1 >= bar).take(n).map(|(i, _)| (i, asked.reason(w, i))).collect()
}

#[derive(Default)]
pub struct Wish {
    pub minutes: Option<i64>,
    pub mood: Option<Mood>,
    pub scope: Option<Scope>,
    pub skip: HashSet<usize>,
    pub here: bool,
}

/// Три совета. Первый среди людей — тот, кто просит: его причины и называются.
pub fn pick(w: &World, people: &[Arc<Person>], wish: &Wish, asked: Option<&Asked>) -> Vec<(usize, Option<Reason>)> {
    let Some(me) = people.first() else { return vec![] };
    let fits = |i: &usize| {
        let e = &w.entries[*i];
        people.iter().all(|p| p.may(*i))
            && !wish.skip.contains(i)
            && (!wish.here || e.here)
            && wish.scope.is_none_or(|s| e.fits(s))
            && wish.minutes.is_none_or(|limit| e.minutes().is_some_and(|m| m <= limit))
            && wish.mood.is_none_or(|m| e.moods.contains(&m))
    };
    let all: Vec<usize> = (0..w.entries.len()).filter(fits).collect();
    if all.is_empty() {
        return vec![];
    }
    // Оценки разных людей между собой не сравнить, а места в очереди — можно
    let mut worst = vec![1f32; all.len()];
    let mut mean = vec![0f32; all.len()];
    for p in people {
        let mut order: Vec<usize> = (0..all.len()).collect();
        order.sort_by(|a, b| p.scores[all[*b]].total_cmp(&p.scores[all[*a]]).then(a.cmp(b)));
        for (place, k) in order.into_iter().enumerate() {
            let v = 1.0 - place as f32 / all.len() as f32;
            // Никто не должен быть против: решает тот, кому подходит меньше всех
            worst[k] = worst[k].min(v);
            mean[k] += v / people.len() as f32;
        }
    }
    let mut list: Vec<(usize, f32)> = all.iter().enumerate().map(|(k, i)| (*i, worst[k] + 0.25 * mean[k])).collect();
    if let Some(a) = asked {
        let told: Vec<(usize, f32)> = list.iter().filter(|x| a.enough(w, x.0)).map(|x| (x.0, 0.4 * x.1 + 2.0 * a.score(w, x.0))).collect();
        // Ничего похожего на описанное — честнее вернуть пусто, чем первое попавшееся
        list = told;
    }
    if let Some(m) = wish.mood {
        list.iter_mut().for_each(|x| x.1 += 0.15 * themes::mood(m, &w.entries[x.0].hit.genres, &w.entries[x.0].keywords).min(2.0));
    }
    let reason = |i: usize| asked.filter(|a| !a.words.is_empty() || a.sense.is_some()).map(|a| a.reason(w, i)).or_else(|| me.reason(w, i));
    choose(w, list, 3).into_iter().map(|i| (i, reason(i))).collect()
}

/// Известные и непохожие тайтлы для знакомства.
pub fn famous(w: &World, p: &Person, n: usize) -> Vec<usize> {
    let known = |i: &usize| p.may(*i) && w.entries[*i].hit.votes >= 50;
    let fame = |i: usize| (w.entries[i].hit.votes as f32).ln();
    let mut list: Vec<(usize, f32)> = (0..w.entries.len()).filter(known).map(|i| (i, fame(i))).collect();
    list.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    // Поровну кино, сериалов и аниме, сколько найдётся: иначе одни фильмы вытеснили бы остальное
    let kind = |i: usize| (w.entries[i].hit.anime, w.entries[i].hit.kind == "movie");
    let mut out: Vec<usize> = Vec::new();
    for (k, share) in [((false, true), n / 2), ((false, false), n / 3), ((true, false), n / 6), ((true, true), n / 6)] {
        out.extend(choose(w, list.iter().filter(|x| kind(x.0) == k).copied().take(150).collect(), share));
    }
    let more: Vec<_> = list.iter().filter(|x| !out.contains(&x.0)).copied().take(150).collect();
    if out.len() < n {
        out.extend(choose(w, more, n - out.len()));
    }
    out.truncate(n);
    out.sort_by(|a, b| fame(*b).total_cmp(&fame(*a)).then(a.cmp(b)));
    out
}

#[cfg(test)]
mod tests {
    use super::told;

    #[test]
    fn hears_what_is_not_wanted() {
        for (text, want, not) in [
            ("про космос, но без войны", "про космос", "войны"),
            ("Про космос но без войны и крови", "Про космос", "войны и крови"),
            ("комедия без ужасов с собакой", "комедия с собакой", "ужасов"),
            ("детектив, не про маньяков, зимой", "детектив зимой", "маньяков"),
            ("space movie without war", "space movie", "war"),
            ("without war", "", "war"),
            ("про космос", "про космос", ""),
            ("человек не спит", "человек не спит", ""),
            ("остался без", "остался без", ""),
        ] {
            assert_eq!(told(text), (want.to_string(), not.to_string()), "{text}");
        }
    }
}
