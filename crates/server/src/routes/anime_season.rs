//! «Что взять в этом сезоне»: новинки сезона аниме, расставленные по вкусу человека.
//!
//! Живёт на месте общей полки «Аниме сезона»: пока о вкусе ничего не известно, там самое популярное.

use std::collections::{HashMap, HashSet};

use futures_util::future::join_all;
use uuid::Uuid;

use super::{
    catalog::{SEEN, my_status},
    discover::owned,
    explore::Reasoned,
};
use crate::{
    AppState,
    auth::User,
    error::AppResult,
    library::recommend::{Person, World, shelves},
    metadata::{Hit, anilist::Choice, feed::List},
    say::Lang,
    state::ServerSettings,
};

/// Больше страниц сезон не занимает; дальше — клипы и повторы
const PAGES: i64 = 3;

/// Все новинки сезона, самые популярные — первыми.
pub async fn whole(st: &AppState, s: &ServerSettings, choice: Choice) -> Vec<Hit> {
    let first = st.feeds.get(st, s, List::Anime(Choice { page: 1, ..choice.clone() })).await;
    // Сколько страниц всего, AniList не говорит: только есть ли следующая
    let last = if first.pages > 1 { PAGES } else { 1 };
    let rest = (2..=last).map(|page| st.feeds.get(st, s, List::Anime(Choice { page, ..choice.clone() })));
    let rest = join_all(rest).await;
    let mut met = HashSet::new();
    let all = [first].into_iter().chain(rest);
    all.flat_map(|p| p.hits.clone()).filter(|h| h.poster_url.is_some() && met.insert(h.id)).collect()
}

/// Новинки по вкусу: лучшее первым, с причиной и без того, что человек уже смотрит, бросил или скрыл. `None` — вкус ещё неизвестен.
pub async fn fitting(st: &AppState, u: &User, w: &World, p: &Person, hits: Vec<Hit>, lang: Lang) -> AppResult<Option<Vec<Reasoned>>> {
    if p.profile.is_empty() {
        return Ok(None);
    }
    let own = owned(&st.db, u, &hits.iter().collect::<Vec<_>>()).await?;
    // Второй сезон у AniList — отдельная запись, а у нас он внутри начатого сериала
    let seasons: HashMap<i64, Uuid> =
        sqlx::query_as::<_, (i64, Uuid)>("SELECT anilist_id, title_id FROM anime_seasons WHERE anilist_id = ANY($1)")
            .bind(hits.iter().filter(|h| h.provider == "anilist").map(|h| h.id).collect::<Vec<_>>())
            .fetch_all(&st.db)
            .await?
            .into_iter()
            .collect();
    let title = |h: &Hit| {
        let part = seasons.get(&h.id).filter(|_| h.provider == "anilist").copied();
        part.or_else(|| own.find(h).map(|r| r.id))
    };
    let begun: HashSet<Uuid> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT t.id FROM titles t {SEEN} WHERE t.id = ANY($2) AND ({} IN ('watching', 'completed', 'paused', 'dropped') OR ut.liked < 0)",
        my_status(true)
    )))
    .bind(u.id)
    .bind(hits.iter().filter_map(&title).collect::<Vec<_>>())
    .fetch_all(&st.db)
    .await?
    .into_iter()
    .collect();
    let place = |h: &Hit| w.find(h).or_else(|| w.by_id(title(h)?));
    let mut list: Vec<(Option<usize>, Hit)> = hits
        .into_iter()
        .filter(|h| !p.refuses(w, h) && title(h).is_none_or(|id| !begun.contains(&id)))
        .map(|h| (place(&h), h))
        .filter(|(at, _)| at.is_none_or(|i| !p.known.contains(&i)))
        .collect();
    // О ком движок ещё не знает, те остаются в конце, по известности
    let score = |at: Option<usize>| at.map_or(f32::NEG_INFINITY, |i| p.scores[i]);
    list.sort_by(|a, b| score(b.0).total_cmp(&score(a.0)));
    let why = |i: usize| shelves::text(w, &p.reason(w, i)?, lang);
    Ok(Some(list.into_iter().map(|(at, h)| (h, at.and_then(why), at.and_then(|i| p.matches(i)))).collect()))
}
