//! Чей это тайтл: сперва среди своих — по номерам, потом по названию и году, — и только за остальным к поставщикам.

use std::collections::{HashMap, HashSet};

use dalycinema_naming::normalize;
use futures_util::{FutureExt, StreamExt, TryStreamExt, future::BoxFuture, stream};
use sqlx::PgPool;
use uuid::Uuid;

use super::{BATCH, Entry, Ids, patiently, progress};
use crate::{
    AppState,
    metadata::{self, Ask, Hit, anilist, same_name, way::Way},
    routes::discover::LIBRARY,
};

/// Столько тайтлов разбираем, прежде чем показать ход и посмотреть, не отменили ли
const STEP: usize = 60;

/// Находка для каждой строки списка; `None` в целом — перенос отменили.
pub async fn all(st: &AppState, id: Uuid, list: &[Entry]) -> anyhow::Result<Option<Vec<Option<Hit>>>> {
    let mut found = local(&st.db, list).await?;
    let mut done = found.iter().flatten().count();
    if !progress(&st.db, id, done, list.len()).await? {
        return Ok(None);
    }
    let way = &Way::of_server(st, &st.settings().await?).await;
    let left: Vec<usize> = (0..list.len()).filter(|i| found[*i].is_none()).collect();
    for part in left.chunks(STEP) {
        let asks: Vec<BoxFuture<'_, anyhow::Result<Answer>>> = part.iter().map(|i| ask(st, way, list, *i).boxed()).collect();
        let answers: Vec<Answer> = stream::iter(asks).buffer_unordered(6).try_collect().await?;
        found_by_anilist(st, list, answers, &mut found).await?;
        done += part.len();
        if !progress(&st.db, id, done, list.len()).await? {
            return Ok(None);
        }
    }
    Ok(Some(found))
}

/// Номер строки списка и что для неё нашлось.
type Answer = (usize, Option<Hit>);
async fn ask(st: &AppState, way: &Way, list: &[Entry], i: usize) -> anyhow::Result<Answer> {
    Ok((i, patiently(|| remote(st, way, &list[i]).boxed()).await?))
}

// ─── Свои ───

#[derive(sqlx::FromRow)]
struct Row {
    id: Uuid,
    kind: String,
    title: String,
    tmdb_id: Option<i64>,
    imdb_id: Option<String>,
    anilist_id: Option<i64>,
    tvmaze_id: Option<i64>,
    mal: Vec<i64>,
    search_names: Vec<String>,
    year: Option<i32>,
}
impl Row {
    fn is(&self, e: &Entry) -> bool {
        let same = |a: Option<i64>, b: Option<i64>| a.is_some() && a == b;
        e.kind.as_ref().is_none_or(|k| *k == self.kind)
            && (same(self.tmdb_id, e.ids.tmdb) && e.kind.is_some()
                || self.imdb_id.is_some() && self.imdb_id == e.ids.imdb
                || same(self.anilist_id, e.ids.anilist)
                || same(self.tvmaze_id, e.ids.tvmaze)
                || e.ids.mal.is_some_and(|m| self.mal.contains(&m)))
    }
    /// Номера говорят, что это разные тайтлы, как бы они ни назывались.
    fn other(&self, ids: &Ids) -> bool {
        let differ = |a: Option<i64>, b: Option<i64>| a.zip(b).is_some_and(|(a, b)| a != b);
        differ(self.tmdb_id, ids.tmdb) || self.imdb_id.as_ref().zip(ids.imdb.as_ref()).is_some_and(|(a, b)| a != b)
    }
    fn hit(&self) -> Hit {
        Hit {
            provider: LIBRARY.into(),
            kind: self.kind.clone(),
            title: self.title.clone(),
            year: self.year,
            ids: [(LIBRARY.to_string(), self.id.to_string())].into(),
            ..Hit::default()
        }
    }
}

async fn local(db: &PgPool, list: &[Entry]) -> sqlx::Result<Vec<Option<Hit>>> {
    let numbers = |of: fn(&Ids) -> Option<i64>| list.iter().filter_map(|e| of(&e.ids)).collect::<Vec<_>>();
    let all: HashSet<String> = list.iter().flat_map(names).collect();
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT t.id, t.kind, t.title, t.tmdb_id, t.imdb_id, t.anilist_id, t.tvmaze_id, t.search_names, t.year,
            array(SELECT a.mal_id FROM anime_seasons a WHERE a.title_id = t.id AND a.mal_id IS NOT NULL) AS mal
         FROM titles t WHERE t.tmdb_id = ANY($1) OR t.imdb_id = ANY($2) OR t.anilist_id = ANY($3) OR t.tvmaze_id = ANY($4) OR t.search_names && $5
            OR t.id IN (SELECT title_id FROM anime_seasons WHERE mal_id = ANY($6)) ORDER BY t.id",
    )
    .bind(numbers(|i| i.tmdb))
    .bind(list.iter().filter_map(|e| e.ids.imdb.clone()).collect::<Vec<_>>())
    .bind(numbers(|i| i.anilist))
    .bind(numbers(|i| i.tvmaze))
    .bind(all.into_iter().collect::<Vec<_>>())
    .bind(numbers(|i| i.mal))
    .fetch_all(db)
    .await?;
    // Списки бывают на тысячи строк: каждую с каждым тайтлом не сравниваем
    let mut by: HashMap<String, Vec<&Row>> = HashMap::new();
    for r in &rows {
        let ids = Ids { tmdb: r.tmdb_id, imdb: r.imdb_id.clone(), anilist: r.anilist_id, tvmaze: r.tvmaze_id, mal: None };
        let mal = r.mal.iter().map(|m| format!("mal:{m}"));
        for k in keys(&ids).into_iter().chain(mal).chain(r.search_names.iter().cloned()) {
            by.entry(k).or_default().push(r);
        }
    }
    let near = |e: &Entry| {
        let same =
            names(e).filter_map(|n| by.get(&n)).flatten().filter(|r| e.kind.as_ref().is_none_or(|k| *k == r.kind) && !r.other(&e.ids));
        // Без года название ни о чём не говорит: одинаковых много
        same.filter_map(|r| Some(((r.year? - e.year?).abs(), r))).filter(|(far, _)| *far <= 1).min_by_key(|(far, _)| *far).map(|x| x.1)
    };
    let exact = |e: &Entry| keys(&e.ids).iter().filter_map(|k| by.get(k)).flatten().find(|r| r.is(e)).copied();
    Ok(list.iter().map(|e| exact(e).or_else(|| near(e).copied()).map(Row::hit)).collect())
}
fn names(e: &Entry) -> impl Iterator<Item = String> + '_ {
    std::iter::once(&e.title).chain(&e.names).map(|n| normalize(n)).filter(|n| !n.is_empty())
}
fn keys(i: &Ids) -> Vec<String> {
    let number = |base: &str, n: Option<i64>| n.map(|n| format!("{base}:{n}"));
    let list = [number("tmdb", i.tmdb), i.imdb.clone(), number("anilist", i.anilist), number("tvmaze", i.tvmaze), number("mal", i.mal)];
    list.into_iter().flatten().collect()
}

// ─── У поставщиков ───

async fn remote(st: &AppState, way: &Way, e: &Entry) -> anyhow::Result<Option<Hit>> {
    let kinds: Vec<&str> = match e.kind.as_deref() {
        Some(k @ ("movie" | "series")) => vec![k],
        // Серия, клип или игра: у нас такое по отдельности не отметить
        Some(_) => return Ok(None),
        None => vec!["movie", "series"],
    };
    let Some(tmdb) = way.tmdb(st).filter(|_| way.asks("tmdb")) else {
        for kind in kinds {
            for q in std::iter::once(&e.title).chain(&e.names).filter(|q| !q.is_empty()) {
                let found = metadata::search(st, way, &Ask { q, kind, year: e.year, anime: e.anime || kind == "movie" }).await;
                if let Some(h) = pick(e, found) {
                    return Ok(Some(h));
                }
            }
        }
        return Ok(None);
    };
    if let (Some(id), [kind]) = (e.ids.tmdb, kinds.as_slice()) {
        match tmdb.one(id, kind).await {
            Ok(mut found) if !found.is_empty() => return Ok(found.pop()),
            Err(e) if !format!("{e:#}").contains("answered 404") => return Err(e),
            _ => {}
        }
    }
    if let Some(imdb) = &e.ids.imdb {
        for kind in &kinds {
            if let Some(h) = tmdb.known_as(imdb, kind).await? {
                return Ok(Some(h));
            }
        }
    }
    // Letterboxd и IMDb называют фильмы по-английски, а такого названия в русском ответе может и не быть
    for t in [&tmdb, &tmdb.english()] {
        for kind in &kinds {
            for q in std::iter::once(&e.title).chain(&e.names).filter(|q| !q.is_empty()) {
                if let Some(h) = pick(e, t.search(&Ask { q, kind, year: e.year, anime: true }).await?) {
                    return Ok(Some(h));
                }
            }
        }
    }
    Ok(None)
}
/// Название — буквально, год — рядом. Без года берём только единственного с таким названием.
fn pick(e: &Entry, found: Vec<Hit>) -> Option<Hit> {
    let named = |h: &Hit| std::iter::once(&e.title).chain(&e.names).any(|n| h.all_names().any(|m| same_name(n, m)));
    let mut same: Vec<Hit> = found.into_iter().filter(named).collect();
    let Some(year) = e.year else { return if same.len() == 1 { same.pop() } else { None } };
    same.into_iter().filter_map(|h| Some(((h.year? - year).abs(), h))).filter(|(far, _)| *far <= 1).min_by_key(|(far, _)| *far).map(|x| x.1)
}

/// Аниме, которого нет в TMDB, есть в AniList: его номера спрашиваем разом.
async fn found_by_anilist(st: &AppState, list: &[Entry], answers: Vec<Answer>, found: &mut [Option<Hit>]) -> anyhow::Result<()> {
    let mut lost = Vec::new();
    for (i, h) in answers {
        if h.is_none() {
            lost.push(i);
        }
        found[i] = h;
    }
    for mal in [false, true] {
        let field = if mal { "idMal" } else { "id" };
        let number = |i: &usize| if mal { list[*i].ids.mal } else { list[*i].ids.anilist };
        lost.retain(|i| found[*i].is_none());
        let numbers: Vec<i64> = lost.iter().filter_map(number).collect();
        for part in numbers.chunks(BATCH) {
            let media = patiently(|| anilist::many(st, part, mal).boxed()).await?;
            for i in &lost {
                let own = media.iter().find(|m| number(i).is_some() && m[field].as_i64() == number(i) && m["isAdult"] != true);
                if let Some(h) = own.and_then(|m| anilist::hit(m, anilist::kind_of(m))) {
                    found[*i] = Some(h);
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_need_a_year() {
        let hit = |id, title: &str, year| Hit { id, title: title.into(), year: Some(year), ..Hit::default() };
        let e = |title: &str, year| Entry { title: title.into(), year, ..Entry::default() };
        let two = || vec![hit(1, "Маяк", 1980), hit(2, "Маяк", 2019), hit(3, "Маяки", 2019)];
        assert_eq!(pick(&e("маяк", Some(2019)), two()).unwrap().id, 2);
        assert_eq!(pick(&e("Маяк!", Some(1981)), two()).unwrap().id, 1);
        assert!(pick(&e("Маяк", Some(2000)), two()).is_none());
        // Который из двух — не угадать
        assert!(pick(&e("Маяк", None), two()).is_none());
        assert_eq!(pick(&e("Маяки", None), two()).unwrap().id, 3);
    }
}
