//! «Мой вкус»: из чего складываются советы, словами и долями.

use std::collections::{BTreeMap, HashMap};

use dalycinema_taste::{Role, SignalKind};
use uuid::Uuid;

use super::{Facet, Person, World, shelves::role};
use crate::{
    library::themes::{self, Mood},
    say::Lang,
};

/// Сколько граней каждого вида показывать
const FACETS: [(Facet, usize); 5] = [(Facet::Genre, 8), (Facet::Theme, 10), (Facet::Mood, 5), (Facet::Country, 4), (Facet::Studio, 5)];
const EXAMPLES: usize = 6;

pub struct Side {
    pub key: String,
    pub kind: Facet,
    pub name: String,
    pub share: f32,
    pub examples: Vec<usize>,
    pub muted: bool,
}
pub struct Portrait {
    pub sides: Vec<Side>,
    pub people: Vec<(String, &'static str, usize)>,
    pub decades: Vec<(i32, f32)>,
    pub notes: Vec<String>,
}

fn title(kind: Facet, name: &str, lang: Lang) -> Option<String> {
    let capital = |s: String| {
        let mut c = s.chars();
        c.next().map(|f| f.to_uppercase().chain(c).collect::<String>()).unwrap_or_default()
    };
    match kind {
        Facet::Theme => themes::theme(name, lang).map(capital),
        Facet::Mood => Mood::parse(name).map(|m| capital(m.name(lang).into())),
        Facet::Genre => Some(crate::tell::genre(name, lang)),
        Facet::Country | Facet::Studio => Some(name.into()),
    }
}

pub fn portrait(w: &World, p: &Person, lang: Lang) -> Portrait {
    // Скрытое от человека не всплывает и здесь
    let good: Vec<_> = p.good.iter().filter(|s| p.open[s.at]).collect();
    let mut seen: HashMap<String, (Facet, String, usize, Vec<usize>)> = HashMap::new();
    for s in &good {
        for (kind, name) in w.entries[s.at].facets() {
            let e = seen.entry(kind.key(name)).or_insert_with(|| (kind, name.into(), 0, vec![]));
            if !e.3.contains(&s.at) {
                e.2 += 1;
                e.3.push(s.at);
            }
        }
    }
    let mut sides = Vec::new();
    for (kind, n) in FACETS {
        let mut list: Vec<Side> = seen
            .iter()
            .filter(|(_, x)| x.0 == kind)
            .filter_map(|(key, (_, name, count, at))| {
                let muted = p.muted.contains(key);
                // Один тайтл — ещё не вкус; студия и страна есть у каждого, поэтому и двух мало
                let few = if matches!(kind, Facet::Studio | Facet::Theme) { 2 } else { 1 + usize::from(good.len() > 4) };
                (muted || *count >= few).then_some(())?;
                let share = p.shares.get(key).copied().unwrap_or(0.0).min(1.0);
                let examples = at.iter().copied().take(EXAMPLES).collect();
                Some(Side { key: key.clone(), kind, name: title(kind, name, lang)?, share, examples, muted })
            })
            .collect();
        list.sort_by(|a, b| b.share.total_cmp(&a.share).then_with(|| a.key.cmp(&b.key)));
        // Выключенное видно всегда: иначе его не включить обратно
        let mut left = n;
        list.retain(|s| {
            let keep = left > 0 || s.muted;
            left = left.saturating_sub(1);
            keep
        });
        sides.extend(list);
    }
    // Выключил, а понравившегося с этой гранью больше нет
    for key in &p.muted {
        if let Some((kind, name)) = key.split_once(':').filter(|_| !sides.iter().any(|s| s.key == *key))
            && let Some(kind) = Facet::ALL.into_iter().find(|f| f.name() == kind)
        {
            let name = title(kind, name, lang).unwrap_or_else(|| name.into());
            sides.push(Side { key: key.clone(), kind, name, share: 0.0, examples: vec![], muted: true });
        }
    }

    let mut met: BTreeMap<&str, (Role, usize)> = BTreeMap::new();
    for s in &good {
        let mut once: Vec<&str> = Vec::new();
        for (name, role) in w.entries[s.at].people.iter().filter(|x| x.1 != Role::Other) {
            if !once.contains(&name.as_str()) {
                once.push(name);
                met.entry(name).or_insert((*role, 0)).1 += 1;
            }
        }
    }
    let mut people: Vec<_> = met.into_iter().filter(|x| x.1.1 > 1).collect();
    let rank = |r: Role| [Role::Director, Role::Writer, Role::Actor].iter().position(|x| *x == r);
    people.sort_by(|a, b| b.1.1.cmp(&a.1.1).then(rank(a.1.0).cmp(&rank(b.1.0))).then(a.0.cmp(b.0)));
    people.truncate(12);

    let total: f32 = good.iter().filter(|s| w.entries[s.at].hit.year.is_some()).map(|s| s.weight).sum::<f32>().max(f32::EPSILON);
    let mut decades: BTreeMap<i32, f32> = BTreeMap::new();
    for s in &good {
        if let Some(y) = w.entries[s.at].hit.year {
            *decades.entry(y.div_euclid(10) * 10).or_default() += s.weight / total;
        }
    }
    let decades: Vec<(i32, f32)> = decades.into_iter().collect();
    let notes = notes(w, p, &sides, &decades, lang);
    Portrait { sides, people: people.into_iter().map(|(n, (r, c))| (n.to_string(), role(r, lang), c)).collect(), decades, notes }
}

/// Фразы только о том, что и правда заметно.
fn notes(w: &World, p: &Person, sides: &[Side], decades: &[(i32, f32)], lang: Lang) -> Vec<String> {
    let mut out = Vec::new();
    if p.good.len() < 5 {
        return out;
    }
    let percent = |v: f32| (v * 100.0).round() as i32;
    let first = |kind| sides.iter().find(|s: &&Side| s.kind == kind && !s.muted);
    if let Some(g) = first(Facet::Genre).filter(|g| g.share >= 0.3) {
        out.push(lang.fill("taste.genre", &[("name", &crate::tell::genre(&g.name, lang).to_lowercase()), ("n", &percent(g.share))]));
    }
    if let Some(m) = first(Facet::Mood).filter(|m| m.share >= 0.35) {
        out.push(lang.fill("taste.mood", &[("name", &m.name.to_lowercase())]));
    }
    if let Some((d, share)) = decades.iter().max_by(|a, b| a.1.total_cmp(&b.1)).filter(|d| d.1 >= 0.4) {
        out.push(lang.fill("taste.decade", &[("decade", d), ("n", &percent(*share))]));
    }
    // Начатое и досмотренное: каждый тайтл — один раз
    let mut ends: HashMap<Uuid, bool> = HashMap::new();
    for s in &p.signals {
        match s.kind {
            SignalKind::Completed | SignalKind::Rewatched => drop(ends.insert(s.item, true)),
            SignalKind::Abandoned => drop(ends.entry(s.item).or_insert(false)),
            _ => {}
        }
    }
    let (done, begun) = (ends.values().filter(|d| **d).count(), ends.len());
    if begun >= 10 {
        out.push(lang.fill("taste.finish", &[("done", &done), ("begun", &begun)]));
    }
    let short = |s: &&super::person::Source| w.entries[s.at].hit.kind == "movie";
    let movies: Vec<i64> = p.good.iter().filter(short).filter_map(|s| w.entries[s.at].minutes()).collect();
    if movies.len() >= 5 {
        let mean = movies.iter().sum::<i64>() / movies.len() as i64;
        if mean <= 100 {
            out.push(lang.fill("taste.short", &[("n", &mean)]));
        } else if mean >= 130 {
            out.push(lang.fill("taste.long", &[("n", &mean)]));
        }
    }
    out
}
