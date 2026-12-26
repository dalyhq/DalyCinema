//! Личные полки витрины: отбор с разнообразием, не больше двух частей одной серии и доля непривычного.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use dalycinema_taste::{Role, SignalKind};

use super::{Entry, Facet, Person, Reason, Scope, World, lock, person::Source};
use crate::{library::themes, say::Lang};

/// Столько на странице полки; на витрине — первые двадцать
const LONG: usize = 60;
const SHOWN: usize = 20;
/// Из стольких лучших выбирается полка
const POOL: usize = 300;
/// Насколько разнообразие важно против точности
const DIVERSITY: f32 = 0.3;
/// И насколько важны доли жанров
const MIX: f32 = 0.25;
/// Столько частей одной серии на полке уместно
const MAX_SAME: usize = 2;
/// Каждый пятый — вне привычных жанров: иначе человек увидит только то, что и так знает
const FRESH: usize = 5;
/// «На один вечер»
const EVENING: i64 = 100;

pub struct Made {
    pub id: &'static str,
    /// На что похоже, если полка о чём-то одном
    pub about: Option<usize>,
    pub items: Vec<(usize, Option<Reason>)>,
}

/// Лучшие по оценке, но не повторяющие друг друга.
pub fn choose(w: &World, list: Vec<(usize, f32)>, n: usize) -> Vec<usize> {
    mixed(w, list, n, &HashMap::new())
}

/// То же, но жанров в списке — столько же, сколько среди понравившегося. Иначе самый сильный интерес занял бы весь верх, а
/// остальные ждали бы, пока он кончится. `mix` — доли жанров, в сумме единица.
fn mixed(w: &World, mut list: Vec<(usize, f32)>, n: usize, mix: &HashMap<String, f32>) -> Vec<usize> {
    list.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    list.truncate(POOL.max(n));
    let (Some(first), Some(last)) = (list.first(), list.last()) else { return vec![] };
    let (top, width) = (first.1, (first.1 - last.1).max(1e-6));
    let mut near = vec![0f32; list.len()];
    let mut used = vec![false; list.len()];
    let mut same: HashMap<&str, usize> = HashMap::new();
    let genres: Vec<Vec<String>> = match mix.is_empty() {
        true => vec![vec![]; list.len()],
        false => list.iter().map(|x| w.entries[x.0].hit.genres.iter().map(|g| g.to_lowercase()).collect()).collect(),
    };
    let mut taken: HashMap<&str, f32> = HashMap::new();
    let mut out: Vec<usize> = Vec::with_capacity(n.min(list.len()));
    while out.len() < n {
        // Скольких тайтлов жанру пока не хватает до его доли; лишние — со знаком минус
        let due = |k: usize| {
            let lack = |g: &String| {
                let share = mix.get(g).copied().unwrap_or(0.0) * (out.len() + 1) as f32;
                (share - taken.get(g.as_str()).copied().unwrap_or(0.0)).clamp(-1.0, 1.0)
            };
            genres[k].iter().map(lack).sum::<f32>() / genres[k].len().max(1) as f32
        };
        let value = |k: usize| (1.0 - DIVERSITY) * (1.0 - (top - list[k].1) / width) - DIVERSITY * near[k] + MIX * due(k);
        let full = |e: &Entry| parts(e).any(|p| same.get(p).is_some_and(|c| *c >= MAX_SAME));
        let next = (0..list.len())
            .filter(|k| !used[*k] && !full(&w.entries[list[*k].0]))
            .max_by(|a, b| value(*a).total_cmp(&value(*b)).then(b.cmp(a)));
        let Some(k) = next else { break };
        used[k] = true;
        let at = list[k].0;
        genres[k].iter().for_each(|g| *taken.entry(g).or_default() += 1.0 / genres[k].len() as f32);
        parts(&w.entries[at]).for_each(|p| *same.entry(p).or_default() += 1);
        for (m, other) in list.iter().enumerate().filter(|(m, _)| !used[*m]) {
            near[m] = near[m].max(w.alike(at, other.0));
        }
        out.push(at);
    }
    out
}
/// Одна серия фильмов узнаётся и по номеру подборки, и по названию.
fn parts(e: &Entry) -> impl Iterator<Item = &str> {
    e.franchise.as_deref().into_iter().chain([e.base.as_str()]).filter(|p| !p.is_empty())
}

/// Полки раздела. Считаются один раз, пока человек не сделал чего-то нового.
pub fn personal(w: &World, p: &Person, scope: Scope) -> Arc<Vec<Made>> {
    if let Some(m) = lock(&p.shelves).get(&scope) {
        return m.clone();
    }
    let made = Arc::new(make(w, p, scope));
    lock(&p.shelves).insert(scope, made.clone());
    made
}

fn make(w: &World, p: &Person, scope: Scope) -> Vec<Made> {
    let here = |i: &usize| w.entries[*i].fits(scope) && p.may(*i);
    let all: Vec<usize> = (0..w.entries.len()).filter(here).collect();
    let quality = |e: &Entry| e.hit.rating.unwrap_or(0.0);
    let explain = |list: Vec<usize>| list.into_iter().map(|i| (i, p.reason(w, i))).collect::<Vec<_>>();
    let mut out = Vec::new();
    // Показанное выше второй раз не нужно, если есть чем заменить
    let mut shown: HashSet<usize> = HashSet::new();
    let pick = |list: Vec<(usize, f32)>, shown: &mut HashSet<usize>| {
        let fresh: Vec<_> = list.iter().filter(|x| !shown.contains(&x.0)).copied().collect();
        let list = choose(w, if fresh.len() >= SHOWN { fresh } else { list }, LONG);
        shown.extend(list.iter().take(SHOWN));
        list
    };

    let far: Vec<(usize, f32)> = all
        .iter()
        .filter(|i| p.unusual(&w.entries[**i]) && quality(&w.entries[**i]) >= 7.0 && w.entries[**i].hit.votes >= 50)
        .map(|i| (*i, p.scores[*i] + 0.15 * (quality(&w.entries[*i]) - 7.0)))
        .collect();
    if p.profile.is_empty() {
        // О человеке ничего не известно: советовать «для вас» нечестно
        return out;
    }

    // Для вас
    let best = mixed(w, all.iter().map(|i| (*i, p.scores[*i])).filter(|x| x.1 > 0.0).collect(), LONG, &p.mix);
    let mut new = choose(w, far.clone(), LONG / FRESH * 2).into_iter().filter(|i| !best[..best.len().min(LONG / 2)].contains(i));
    let mut mine: Vec<(usize, Option<Reason>)> = Vec::with_capacity(LONG);
    let mut rest = best.iter().copied();
    while mine.len() < LONG {
        let place = mine.len();
        let taken = |i: &usize| mine.iter().any(|m| m.0 == *i);
        let other = if place % FRESH == FRESH - 1 { new.find(|i| !taken(i)) } else { None };
        match other {
            Some(i) => mine.push((i, w.entries[i].hit.rating.map(Reason::Fresh))),
            None => {
                let Some(i) = rest.find(|i| !taken(i)) else { break };
                mine.push((i, p.reason(w, i)));
            }
        }
    }
    shown.extend(mine.iter().take(SHOWN).map(|m| m.0));
    out.push(Made { id: "for-you", about: None, items: mine });

    // Похоже на последнее, что и правда смотрел: «больше такого» на карточке — ещё не просмотр
    let watched = |k: SignalKind| matches!(k, SignalKind::Completed | SignalKind::Rewatched | SignalKind::Partial(_));
    let when = |s: &Source| p.signals.iter().filter(|x| x.item == w.entries[s.at].id && watched(x.kind)).map(|x| x.at_unix).max();
    let last = p.good.iter().filter(|s| p.open[s.at] && w.entries[s.at].fits(scope)).filter_map(|s| Some((when(s)?, s)));
    let last = last.max_by_key(|x| x.0).map(|x| x.1);
    let like = |at: usize, sense: bool| -> Vec<(usize, f32)> {
        let near = w.space.near(at);
        let by_sense = |i: usize| if near[i] >= 0.2 { near[i] + 0.3 * p.scores[i] } else { 0.0 };
        let by_all = |i: usize| w.alike(at, i) + 0.2 * p.scores[i];
        let list = all.iter().map(|i| (*i, if sense { by_sense(*i) } else { by_all(*i) }));
        list.filter(|x| x.1 > if sense { 0.0 } else { 0.15 }).collect()
    };
    if let Some(s) = last {
        let items = pick(like(s.at, false), &mut shown).into_iter().map(|i| (i, None)).collect();
        out.push(Made { id: "because", about: Some(s.at), items });
    }

    // Похоже по настроению: каждый день на другой из самых любимых
    let last = last.map(|s| s.at);
    let loved: Vec<usize> = p
        .good
        .iter()
        .filter(|s| p.open[s.at] && w.space.has(s.at) && Some(s.at) != last && w.entries[s.at].fits(scope))
        .map(|s| s.at)
        .take(4)
        .collect();
    if !loved.is_empty() {
        let at = loved[(p.now / 86_400) as usize % loved.len()];
        let items = pick(like(at, true), &mut shown).into_iter().map(|i| (i, None)).collect();
        out.push(Made { id: "mood", about: Some(at), items });
    }

    // Скрытые жемчужины: хорошее, о чём мало кто знает
    let mut votes: Vec<i64> = all.iter().map(|i| w.entries[*i].hit.votes).filter(|v| *v > 0).collect();
    votes.sort_unstable();
    let few = votes.get(votes.len() / 3).copied().unwrap_or(0);
    let gem = |i: &usize| {
        let h = &w.entries[*i].hit;
        (10..=few).contains(&h.votes) && h.rating.is_some_and(|r| r >= 7.0) && p.scores[*i] > 0.0
    };
    let gems = all.iter().filter(|i| gem(i)).map(|i| (*i, p.scores[*i] + 0.1 * (quality(&w.entries[*i]) - 7.0))).collect();
    out.push(Made { id: "gems", about: None, items: explain(pick(gems, &mut shown)) });

    let unusual = pick(far, &mut shown).into_iter().map(|i| (i, w.entries[i].hit.rating.map(Reason::Rating))).collect();
    out.push(Made { id: "unusual", about: None, items: unusual });

    let short = |i: &usize| w.entries[*i].hit.kind == "movie" && w.entries[*i].minutes().is_some_and(|m| (40..=EVENING).contains(&m));
    let evening = all.iter().filter(|i| short(i)).map(|i| (*i, p.scores[*i])).filter(|x| x.1 > 0.0).collect();
    out.push(Made { id: "evening", about: None, items: explain(pick(evening, &mut shown)) });

    let again = w.model.forgotten(&p.signals, p.now, LONG).into_iter().filter_map(|id| w.by_id(id));
    let again = again.filter(|i| w.entries[*i].here && p.open[*i] && w.entries[*i].fits(scope));
    out.push(Made { id: "again", about: None, items: again.map(|i| (i, Some(Reason::Again))).collect() });
    out
}

/// Причина словами.
pub fn text(w: &World, r: &Reason, lang: Lang) -> Option<String> {
    let name = |at: usize| &w.entries[at].hit.title;
    let number = |r: f32| format!("{r:.1}").replace('.', lang.say("format.decimal"));
    Some(match r {
        Reason::Liked(i) => lang.fill("why.liked", &[("name", name(*i))]),
        Reason::Watched(i) => lang.fill("why.watched", &[("name", name(*i))]),
        Reason::Sense(i) => lang.fill("why.mood", &[("name", name(*i))]),
        Reason::Genre(g) => lang.fill("why.genre", &[("name", &crate::tell::genre(g, lang).to_lowercase())]),
        Reason::Theme(t) => lang.fill("why.theme", &[("name", &themes::theme(t, lang)?)]),
        Reason::Director(n) => lang.fill("why.director", &[("name", n)]),
        Reason::Person(n) => lang.fill("why.person", &[("name", n)]),
        Reason::Studio(n) => lang.fill("why.studio", &[("name", n)]),
        Reason::Rating(r) => lang.fill("why.rating", &[("n", &number(*r))]),
        Reason::Fresh(r) => lang.fill("why.fresh", &[("n", &number(*r))]),
        Reason::Again => lang.say("explore.reason.again").into(),
        Reason::Words(list) => lang.fill("why.words", &[("words", &list.join(", "))]),
        Reason::Close => lang.say("why.close").into(),
    })
}

pub fn role(r: Role, lang: Lang) -> &'static str {
    match r {
        Role::Director => lang.say("role.director"),
        Role::Writer => lang.say("role.writer"),
        Role::Actor => lang.say("role.actor"),
        Role::Other => lang.say("role.other"),
    }
}

/// Насколько полка из жанра близка человеку: по ней выбирается место полки.
pub fn affinity(p: &Person, name: &str) -> f32 {
    p.share(Facet::Genre, name)
}
