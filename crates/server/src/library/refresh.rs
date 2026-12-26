//! Описание тайтла: найти у провайдеров, выбрать подходящее, записать.

use dalycinema_naming::{normalize, similarity};
use dalycinema_plugin::Ids;
use serde_json::Value;
use sqlx::types::Json;
use uuid::Uuid;

use super::{cyrillic, follow, matching, nfo, nfo_write};
use crate::{
    AppState,
    metadata::{self, Ask, Hit, TitleMeta, way::Way},
    plugins::{
        info::{self, Subject},
        titles,
    },
};

/// Ниже — лучше остаться без описания, чем показать чужое
const ENOUGH: f32 = 0.72;

#[derive(sqlx::FromRow)]
struct Row {
    kind: String,
    anime: bool,
    title: String,
    original_title: Option<String>,
    search_names: Vec<String>,
    year: Option<i32>,
    tmdb_id: Option<i64>,
    imdb_id: Option<String>,
    anilist_id: Option<i64>,
    tvmaze_id: Option<i64>,
    /// Номера, которые дали плагины
    external_ids: Json<Ids>,
    locked: Vec<String>,
}

pub async fn title(st: &AppState, id: Uuid, payload: &Value) -> anyhow::Result<()> {
    let Some(t): Option<Row> = sqlx::query_as(
        "SELECT kind, anime, title, original_title, search_names, year, tmdb_id, imdb_id, anilist_id, tvmaze_id, external_ids, locked || nfo_locked AS locked FROM titles WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(&st.db)
    .await?
    else {
        return Ok(());
    };
    let way = Way::of_title(st, id).await?;
    let owned =
        || sqlx::query_scalar::<_, i32>("SELECT number FROM seasons WHERE title_id = $1 ORDER BY number").bind(id).fetch_all(&st.db);
    let seasons = owned().await?;
    let absolute: i32 = sqlx::query_scalar(
        "SELECT coalesce(max((guess->>'absolute')::int), 0) FROM files WHERE title_id = $1 AND NOT manual AND guess->>'season' IS NULL",
    )
    .bind(id)
    .fetch_one(&st.db)
    .await?;
    let mut by_hand = false;
    // Описано в .nfo без номера у провайдера: человек знает лучше поиска по названию
    let mut enough = false;
    let chosen: Option<(String, i64)> = match serde_json::from_value::<Hit>(payload.clone()) {
        Ok(hit) => {
            // Человек сказал «это другой тайтл»: старое описание чужое целиком, и имена тоже —
            // иначе настоящий тайтл с этим названием позже слился бы с нашим
            let guesses: Vec<Value> =
                sqlx::query_scalar("SELECT guess FROM files WHERE title_id = $1 AND kind = 'video'").bind(id).fetch_all(&st.db).await?;
            let mut names: Vec<String> =
                guesses.into_iter().filter_map(|g| serde_json::from_value(g).ok()).flat_map(|g| matching::names(&g)).collect();
            names.push(normalize(&hit.title));
            names.sort_unstable();
            names.dedup();
            sqlx::query("UPDATE titles SET tmdb_id = NULL, anilist_id = NULL, tvmaze_id = NULL, imdb_id = NULL, external_ids = '{}', sources = '{}', ratings = '[]', overview = NULL, tagline = NULL, original_title = NULL, native_title = NULL, title = $2, year = $3, locked = '{}', nfo_locked = '{}', search_names = $4 WHERE id = $1")
                .bind(id).bind(if cyrillic(&t.title) && !cyrillic(&hit.title) { &t.title } else { &hit.title }).bind(hit.year).bind(names).execute(&st.db).await?;
            by_hand = true;
            Some((hit.provider, hit.id))
        }
        Err(_) => {
            let known = |p: &str| match p {
                "tmdb" => t.tmdb_id,
                "anilist" => t.anilist_id,
                "tvmaze" => t.tvmaze_id,
                _ => None,
            };
            match way.providers.iter().filter(|p| way.asks(p)).find_map(|p| Some((p.clone(), known(p)?))) {
                Some(k) => Some(k),
                None if let Some(id) = metadata::by_imdb(st, &way, t.imdb_id.as_deref(), &t.kind).await => Some(("tmdb".into(), id)),
                None if ["title", "overview"].iter().all(|f| t.locked.iter().any(|l| l == f)) => {
                    enough = t.external_ids.is_empty();
                    None
                }
                None => best(st, &way, &t).await,
            }
        }
    };
    // Выбран плагин: описывает он, а встроенный поставщик дополняет, если плагин знает его номер
    let (picked, mut chosen) = chosen.into_iter().partition::<Vec<_>, _>(|c| c.0.starts_with(info::PREFIX));
    let first = picked.first().map(|p| p.0.as_str());
    let mut about = Subject {
        kind: t.kind.clone(),
        anime: t.anime,
        title: t.title.clone(),
        names: t.search_names.clone(),
        year: t.year,
        ids: titles::ids(t.tmdb_id, t.imdb_id.clone(), t.anilist_id, t.tvmaze_id, Ids::new()),
        own: t.external_ids.0.clone(),
    };
    if let Some((provider, id)) = picked.first() {
        let found = metadata::fetch(st, &way, provider, *id, &t.kind, &[], 0).await?;
        if by_hand {
            about.become_other(&found);
        } else {
            about.own.extend(found.ext);
        }
    }
    let mut layers = None;
    if chosen.is_empty() && !enough {
        let found = info::gather(st, &way, &about).await;
        let meta = info::merge(None, &found, &way.providers, &way.pictures, first);
        let known = [("tmdb", meta.tmdb), ("anilist", meta.anilist), ("tvmaze", meta.tvmaze)];
        chosen.extend(known.into_iter().filter(|(p, _)| way.asks(p)).find_map(|(p, id)| Some((p.to_string(), id?))));
        if !found.is_empty() {
            let numbering = meta.numbering();
            if chosen.is_empty() {
                follow::add_seasons(&st.db, id, &meta).await?;
            }
            // Встроенный поставщик, которого назвал плагин, может и не ответить: описание уже будет
            metadata::store::title(st, id, meta, false).await?;
            if chosen.is_empty() {
                matching::resolve_absolute(&st.db, id, &numbering).await?;
            }
        }
        layers = Some(found);
    }
    if let Some((mut provider, mut pid)) = chosen.pop() {
        // Первые сезоны аниме нужны и тогда, когда их нет в библиотеке: у TMDB в первом бывает весь сериал,
        // а по второму видно, сквозной ли счёт серий
        let ask = |mut list: Vec<i32>| {
            if t.anime {
                list.extend([1, 2]);
            }
            list
        };
        let mut anilist = t.anilist_id.filter(|_| !by_hand);
        let mut meta = metadata::fetch(st, &way, &provider, pid, &t.kind, &ask(seasons.clone()), absolute).await?;
        if provider == "tmdb" {
            meta = divided(st, &way, id, meta, anilist).await?;
        } else if provider == "anilist"
            && !by_hand
            && let Some(found) = metadata::twin(st, &way, &meta, &t.kind, &ask(seasons.clone())).await
            && let Some(tmdb) = found.tmdb
            && !taken(st, id, &t.kind, tmdb).await?
        {
            let found = divided(st, &way, id, found, Some(pid)).await?;
            // AniList и TMDB делят аниме на сезоны по-разному. Файлы важнее русского описания: они остаются на местах
            if fits(st, id, &found).await? {
                // Серии без файлов заведены по счёту AniList: у TMDB он свой
                sqlx::query("DELETE FROM episodes e WHERE title_id = $1 AND season > 0 AND NOT EXISTS (SELECT 1 FROM file_episodes fe WHERE fe.episode_id = e.id)")
                    .bind(id).execute(&st.db).await?;
                (provider, anilist, pid, meta) = ("tmdb".into(), Some(pid), tmdb, found);
            }
        }
        let layers = match layers {
            Some(l) => l,
            None => {
                if by_hand {
                    about.become_other(&meta);
                } else {
                    about.ids.extend(info::known(&meta));
                }
                info::gather(st, &way, &about).await
            }
        };
        let whole = |provider: &str, meta| info::merge(Some((provider, meta)), &layers, &way.providers, &way.pictures, first);
        let meta = whole(&provider, meta);
        follow::add_seasons(&st.db, id, &meta).await?;
        let numbering = meta.numbering();
        metadata::store::title(st, id, meta, false).await?;
        matching::resolve_absolute(&st.db, id, &numbering).await?;
        // Серии разошлись по новым сезонам: описания нужны и им
        let now = owned().await?;
        if now != seasons {
            let mut meta = metadata::fetch(st, &way, &provider, pid, &t.kind, &ask(now), absolute).await?;
            if provider == "tmdb" {
                meta = divided(st, &way, id, meta, anilist).await?;
            }
            metadata::store::title(st, id, whole(&provider, meta), false).await?;
        }
    }
    nfo::apply(st, id, nfo::When::Refreshed).await?;
    sqlx::query("UPDATE titles SET metadata_at = now() WHERE id = $1").bind(id).execute(&st.db).await?;
    nfo_write::queue(&st.db, &[id]).await?;
    follow::wake(st, id).await?;
    st.taste.reset();
    Ok(())
}

async fn taken(st: &AppState, id: Uuid, kind: &str, tmdb: i64) -> sqlx::Result<bool> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM titles WHERE kind = $1 AND tmdb_id = $2 AND id <> $3)")
        .bind(kind)
        .bind(tmdb)
        .bind(id)
        .fetch_one(&st.db)
        .await
}

/// Сезоны AniList вместо одного общего у TMDB, если файлам это не мешает.
async fn divided(st: &AppState, way: &Way, id: Uuid, m: TitleMeta, anilist: Option<i64>) -> anyhow::Result<TitleMeta> {
    if let Some(anilist) = anilist.filter(|_| way.asks("anilist"))
        && let Some(d) = metadata::divide(st, &m, anilist).await?
        && fits(st, id, &d).await?
    {
        return Ok(d);
    }
    Ok(m)
}

/// Найдётся ли в этом счёте сезонов место каждому разложенному файлу.
async fn fits(st: &AppState, id: Uuid, m: &TitleMeta) -> sqlx::Result<bool> {
    let files: Vec<Placed> = sqlx::query_as(
        "SELECT DISTINCT e.season, e.number, CASE WHEN NOT f.manual AND f.guess->>'season' IS NULL THEN (f.guess->>'absolute')::int END
         FROM files f JOIN file_episodes fe ON fe.file_id = f.id JOIN episodes e ON e.id = fe.episode_id WHERE f.title_id = $1 AND f.kind = 'video' AND e.season > 0",
    ).bind(id).fetch_all(&st.db).await?;
    let numbering = m.numbering();
    Ok(files.iter().all(|f| covered(&numbering, *f)))
}
/// Сезон, серия и сквозной номер, если сезон в имени файла не назван.
type Placed = (i32, i32, Option<i32>);
fn covered(seasons: &[matching::Season], (season, number, absolute): Placed) -> bool {
    match absolute {
        // Ещё не разложен по сезонам: разложится по счёту TMDB
        Some(a) if (season, number) == (1, a) => matching::place(seasons, a).is_some(),
        Some(a) => matching::place(seasons, a) == Some((season, number)),
        None => seasons.iter().any(|s| s.0 == season && (s.1..=s.2).contains(&number)),
    }
}

async fn best(st: &AppState, way: &Way, t: &Row) -> Option<(String, i64)> {
    let mut queries: Vec<&str> = vec![&t.title];
    queries.extend(t.original_title.as_deref());
    let mut top: Option<(f32, String, i64)> = None;
    for q in queries {
        for (rank, hit) in metadata::search(st, way, &Ask { q, kind: &t.kind, year: t.year, anime: t.anime }).await.into_iter().enumerate()
        {
            // Кто первый в порядке поставщиков, тот при равенстве побеждает
            let first = way.providers.first() == Some(&hit.provider);
            let s = score(t, &hit) - rank as f32 * 0.002 + if first { 0.03 } else { 0.0 };
            if s >= ENOUGH && top.as_ref().is_none_or(|b| s > b.0) {
                top = Some((s, hit.provider, hit.id));
            }
        }
        if top.is_some() {
            break;
        }
    }
    top.map(|(_, p, i)| (p, i))
}

fn score(t: &Row, h: &Hit) -> f32 {
    let name = std::iter::once(h.title.as_str())
        .chain(h.original_title.as_deref())
        .flat_map(|a| t.search_names.iter().map(move |b| similarity(a, b)))
        .fold(0.0, f32::max);
    let year = match (t.year, h.year) {
        (Some(a), Some(b)) if a == b => 0.08,
        (Some(a), Some(b)) if (a - b).abs() == 1 => 0.0,
        (Some(_), Some(_)) => -0.3,
        _ => 0.0,
    };
    name + year
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrong_year_and_name_are_rejected() {
        let t = Row {
            kind: "movie".into(),
            anime: false,
            title: "Дюна".into(),
            original_title: None,
            search_names: vec![dalycinema_naming::normalize("Дюна")],
            year: Some(2021),
            tmdb_id: None,
            imdb_id: None,
            anilist_id: None,
            tvmaze_id: None,
            external_ids: Json(Ids::new()),
            locked: vec![],
        };
        let hit = |title: &str, year| Hit {
            provider: "tmdb".into(),
            id: 1,
            kind: "movie".into(),
            title: title.into(),
            year: Some(year),
            ..Hit::default()
        };
        assert!(score(&t, &hit("Дюна", 2021)) > 1.0);
        assert!(score(&t, &hit("Дюна", 2021)) > score(&t, &hit("Дюна", 1984)));
        assert!(score(&t, &hit("Остров проклятых", 2021)) < ENOUGH);
    }

    #[test]
    fn seasons_must_agree() {
        // TMDB: 25 серий и 12. AniList делил первые 25 на 12 и 13
        let tmdb = [(0, 1, 3), (1, 1, 25), (2, 1, 12)];
        assert!(covered(&tmdb, (1, 13, None)) && covered(&tmdb, (2, 12, None)));
        assert!(!covered(&tmdb, (2, 13, None)) && !covered(&tmdb, (3, 1, None)));
        assert!(covered(&tmdb, (1, 30, Some(30))), "разложится сам");
        assert!(covered(&tmdb, (2, 1, Some(26))));
        assert!(!covered(&tmdb, (2, 1, Some(13))), "уже лежит по счёту AniList");
        assert!(!covered(&tmdb, (1, 40, Some(40))));
    }
}
