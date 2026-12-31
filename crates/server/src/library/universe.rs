//! Кандидаты в рекомендации: тайтлы, которых на сервере нет. Поставщиков спрашиваем о том, что похоже на понравившееся
//! людям, — в фоне, понемногу и не чаще, чем ответ успевает устареть. Кому что показать, решает уже `recommend`.

use std::{collections::HashSet, time::Duration};

use chrono::{Datelike, Utc};
use futures_util::{StreamExt, stream};
use serde_json::{Value, json};
use sqlx::types::Json;

use super::recommend::{self, Key};
use crate::{
    AppState,
    config::ANILIST,
    metadata::{Hit, TitleMeta, anilist, in_tmdb, readable, tmdb::Tmdb},
    state::ServerSettings,
};

/// Дело в расписании
pub const TASK: &str = "recommend";

/// Столько тайтлов людей разбирается за один проход
const SEEDS: i64 = 120;
/// Столько строк хранится: на каждую приходятся вектор и оценка для каждого человека
const LIMIT: i64 = 8000;
/// Подробности: тема, люди, возраст. За раз — столько, чтобы поставщик не заметил
const DETAILS: i64 = 400;
/// AniList терпит 30 запросов в минуту на всех
const DETAILS_ANIME: i64 = 20;
const ANIME_PAUSE: Duration = Duration::from_millis(2500);
/// Поставщик не отвечает: дальше спрашивать незачем
const PATIENCE: usize = 5;
/// Новости, реалити, мыльные оперы и ток-шоу
const NOT_SERIES: &str = "10763,10764,10766,10767";

/// Вопрос поставщику, название вопроса и сколько дней ответ годится.
enum Ask {
    Tmdb { path: String, kind: &'static str, query: Vec<(&'static str, String)> },
    Theme(String),
    Anime(anilist::Choice),
    LikeAnime(i64),
}
type Question = (String, i32, Ask);

pub async fn run(st: &AppState) -> anyhow::Result<()> {
    // Первому, кто откроет витрину, ждать не придётся
    recommend::world(st).await?;
    let s = st.settings().await?;
    let mut all = general(&s);
    all.extend(by_people(st, &s).await?);
    let before: i64 = sqlx::query_scalar("SELECT count(*) FROM universe").fetch_one(&st.db).await?;
    let asked = ask(st, &s, all).await;
    // Что успели узнать, пригодится, даже если поставщик замолчал
    let detailed = details(st, &s, DETAILS).await;
    tidy(st).await?;
    let now: i64 = sqlx::query_scalar("SELECT count(*) FROM universe").fetch_one(&st.db).await?;
    st.recommend.reset();
    st.meanings.wake();
    tracing::info!(before, now, "candidates are gathered");
    asked?;
    detailed
}

/// Человек только что сказал «нравится»: похожее ищется сразу, а не через шесть часов. Запрос его не ждёт.
pub fn notice(st: &AppState, liked: Vec<Key>) {
    let st = st.clone();
    tokio::spawn(async move {
        let done = async {
            let s = st.settings().await?;
            let mut all = Vec::new();
            for k in liked.iter().take(30) {
                let Ok(id) = k.id.parse::<i64>() else { continue };
                all.extend(similar(&s, &k.source, &k.kind, id));
                bring(&st, &s, k, id).await?;
            }
            ask(&st, &s, all).await?;
            details(&st, &s, 60).await
        };
        if let Err(e) = done.await {
            tracing::warn!(error = format!("{e:#}"), "cannot look for similar titles");
        }
        st.recommend.reset();
        st.meanings.wake();
    });
}

/// О самом тайтле тоже надо знать: по нему считается вкус.
async fn bring(st: &AppState, s: &ServerSettings, k: &Key, id: i64) -> anyhow::Result<()> {
    let known: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM universe WHERE source = $1 AND kind = $2 AND external_id = $3)
             OR EXISTS (SELECT 1 FROM titles WHERE kind = $2 AND CASE $1 WHEN 'tmdb' THEN tmdb_id WHEN 'anilist' THEN anilist_id END = $3)",
    )
    .bind(&k.source)
    .bind(&k.kind)
    .bind(id)
    .fetch_one(&st.db)
    .await?;
    if known {
        return Ok(());
    }
    let hits = match (k.source.as_str(), s.tmdb()) {
        ("tmdb", Some(key)) => Tmdb::new(st, key, &s.metadata_lang).one(id, &k.kind).await?,
        ("anilist", _) => anilist::one(st, id).await?,
        _ => vec![],
    };
    save(st, &hits).await?;
    Ok(())
}

// ─── О чём спросить ───

fn movies(name: &str, days: i32, query: &[(&'static str, &str)]) -> Question {
    let query = [("include_adult", "false")].iter().chain(query).map(|(k, v)| (*k, v.to_string())).collect();
    (format!("movies:{name}"), days, Ask::Tmdb { path: "/discover/movie".into(), kind: "movie", query })
}
fn series(name: &str, days: i32, query: &[(&'static str, &str)]) -> Question {
    let query =
        [("include_adult", "false"), ("without_genres", NOT_SERIES)].iter().chain(query).map(|(k, v)| (*k, v.to_string())).collect();
    (format!("series:{name}"), days, Ask::Tmdb { path: "/discover/tv".into(), kind: "series", query })
}

/// То, что годится любому: известное, хвалёное и то, что смотрят сейчас.
fn general(s: &ServerSettings) -> Vec<Question> {
    let mut out: Vec<Question> = Vec::new();
    let anime = |name: &str, days, c: anilist::Choice| (format!("anime:{name}"), days, Ask::Anime(c));
    let today = Utc::now().date_naive();
    let season = (["WINTER", "SPRING", "SUMMER", "FALL"][today.month0() as usize / 3], today.year());
    out.push(anime("trending", 1, anilist::Choice { sort: "TRENDING_DESC", page: 1, ..Default::default() }));
    // Новинки сезона каждому расставляет его вкус, а для этого их нужно знать все
    for page in 1..=3 {
        let name = format!("season:{}{}:{page}", season.0, season.1);
        out.push(anime(&name, 3, anilist::Choice { season: Some(season), page, ..Default::default() }));
    }
    for page in 1..=3 {
        out.push(anime(&format!("top:{page}"), 30, anilist::Choice { sort: "SCORE_DESC", page, ..Default::default() }));
        out.push(anime(&format!("popular:{page}"), 30, anilist::Choice { page, ..Default::default() }));
    }
    if s.tmdb().is_none() {
        return out;
    }
    for (path, kind) in [("/trending/movie/week", "movie"), ("/trending/tv/week", "series")] {
        out.push((path.into(), 1, Ask::Tmdb { path: path.into(), kind, query: vec![] }));
    }
    for page in ["1", "2", "3", "4"] {
        let known = [("sort_by", "vote_count.desc"), ("page", page)];
        out.push(movies(&format!("known:{page}"), 30, &known));
        out.push(series(&format!("known:{page}"), 30, &known));
        let best = [("sort_by", "vote_average.desc"), ("page", page)];
        out.push(movies(&format!("best:{page}"), 14, &[&best[..], &[("vote_count.gte", "1500")]].concat()));
        out.push(series(&format!("best:{page}"), 14, &[&best[..], &[("vote_count.gte", "400")]].concat()));
        // Мало кто видел, а оценили высоко
        out.push(movies(&format!("gems:{page}"), 14, &[&best[..], &[("vote_count.gte", "80"), ("vote_count.lte", "600")]].concat()));
    }
    for g in ["28", "12", "16", "35", "80", "99", "18", "10751", "14", "36", "27", "10402", "9648", "10749", "878", "53", "10752", "37"] {
        out.push(movies(&format!("genre:{g}"), 14, &[("with_genres", g), ("sort_by", "vote_average.desc"), ("vote_count.gte", "500")]));
    }
    for g in ["10759", "16", "35", "80", "99", "18", "10751", "9648", "10765", "37"] {
        out.push(series(&format!("genre:{g}"), 14, &[("with_genres", g), ("sort_by", "vote_average.desc"), ("vote_count.gte", "200")]));
    }
    out
}

/// Похожее на один тайтл.
fn similar(s: &ServerSettings, source: &str, kind: &str, id: i64) -> Vec<Question> {
    let (root, kind) = if kind == "movie" { ("movie", "movie") } else { ("tv", "series") };
    match source {
        "tmdb" if s.tmdb().is_some() => ["recommendations", "similar"]
            .into_iter()
            .map(|what| {
                let path = format!("/{root}/{id}/{what}");
                (format!("tmdb:{path}"), 21, Ask::Tmdb { path, kind, query: vec![] })
            })
            .collect(),
        "anilist" => vec![(format!("anilist:{id}"), 21, Ask::LikeAnime(id))],
        _ => vec![],
    }
}

/// Что понравилось людям, которые сюда ходят: сам тайтл, его режиссёры и темы.
async fn by_people(st: &AppState, s: &ServerSettings) -> sqlx::Result<Vec<Question>> {
    let mut out = Vec::new();
    // Каждый человек — поровну: иначе самый усердный зритель занял бы весь подбор
    let liked: Vec<(String, String, i64)> = sqlx::query_as(
        "WITH people AS (SELECT id FROM users WHERE NOT guest AND last_seen_at > now() - interval '90 days'),
         good AS (
            SELECT x.user_id, t.kind, t.tmdb_id, t.anilist_id, opinion_at(x.liked, x.liked_at, x.score, x.score_at, x.status, x.status_at) AS at, 0 AS turn FROM user_titles x JOIN titles t ON t.id = x.title_id WHERE opinion(x.liked, x.score, x.status) > 0
            UNION ALL SELECT w.user_id, t.kind, t.tmdb_id, t.anilist_id, max(w.updated_at), 1 FROM watch_state w JOIN titles t ON t.id = w.title_id WHERE w.watched GROUP BY w.user_id, t.id
            UNION ALL SELECT user_id, kind, CASE WHEN source = 'tmdb' AND external_id ~ '^[0-9]{1,18}$' THEN external_id::bigint END,
                CASE WHEN source = 'anilist' AND external_id ~ '^[0-9]{1,18}$' THEN external_id::bigint END, at, 0 FROM feedback WHERE value IN ('more', 'liked')),
         turns AS (SELECT g.*, row_number() OVER (PARTITION BY user_id ORDER BY turn, at DESC NULLS LAST) AS n FROM good g JOIN people p ON p.id = g.user_id)
         SELECT CASE WHEN tmdb_id IS NULL THEN 'anilist' ELSE 'tmdb' END, kind, coalesce(tmdb_id, anilist_id) FROM turns
         WHERE coalesce(tmdb_id, anilist_id) IS NOT NULL GROUP BY 1, 2, 3 ORDER BY min(n), 3 LIMIT $1",
    )
    .bind(SEEDS)
    .fetch_all(&st.db)
    .await?;
    for (source, kind, id) in &liked {
        out.extend(similar(s, source, kind, *id));
    }
    if s.tmdb().is_none() {
        return Ok(out);
    }
    let own: Vec<i64> = liked.iter().filter(|l| l.0 == "tmdb").map(|l| l.2).collect();
    let directors: Vec<String> = sqlx::query_scalar(
        "SELECT substr(p.key, 6) FROM titles t JOIN credits c ON c.title_id = t.id JOIN people p ON p.id = c.person_id
         WHERE t.tmdb_id = ANY($1) AND c.job = 'Режиссёр' AND p.key LIKE 'tmdb:%' GROUP BY p.id ORDER BY count(DISTINCT t.id) DESC, p.key LIMIT 40",
    )
    .bind(&own)
    .fetch_all(&st.db)
    .await?;
    out.extend(directors.iter().map(|id| movies(&format!("by:{id}"), 30, &[("with_crew", id.as_str()), ("sort_by", "vote_count.desc")])));
    let actors: Vec<String> = sqlx::query_scalar(
        "SELECT substr(p.key, 6) FROM titles t JOIN credits c ON c.title_id = t.id JOIN people p ON p.id = c.person_id
         WHERE t.tmdb_id = ANY($1) AND c.job = 'Актёр' AND p.key LIKE 'tmdb:%' GROUP BY p.id HAVING count(DISTINCT t.id) > 2 ORDER BY count(DISTINCT t.id) DESC, p.key LIMIT 20",
    )
    .bind(&own)
    .fetch_all(&st.db)
    .await?;
    out.extend(actors.iter().map(|id| movies(&format!("with:{id}"), 30, &[("with_people", id.as_str()), ("sort_by", "vote_count.desc")])));
    let themes: Vec<String> = sqlx::query_scalar(
        "SELECT lower(k) FROM (SELECT keywords FROM titles WHERE tmdb_id = ANY($1) UNION ALL SELECT keywords FROM universe WHERE source = 'tmdb' AND external_id = ANY($1)) x, unnest(keywords) k
         GROUP BY 1 HAVING count(*) > 1 ORDER BY count(*) DESC, 1 LIMIT 30",
    )
    .bind(&own)
    .fetch_all(&st.db)
    .await?;
    out.extend(themes.into_iter().map(|t| (format!("theme:{t}"), 30, Ask::Theme(t))));
    // Тому, у кого ограничен возраст, подборки для всех почти не годятся
    let ages: Vec<i32> =
        sqlx::query_scalar("SELECT DISTINCT least(max_age, hub_max_age) FROM users WHERE least(max_age, hub_max_age) IS NOT NULL AND blocked_at IS NULL AND NOT hub_closed").fetch_all(&st.db).await?;
    for age in ages {
        let limit = age.to_string();
        for page in ["1", "2", "3"] {
            let query =
                [("certification_country", "DE"), ("certification.lte", limit.as_str()), ("sort_by", "vote_count.desc"), ("page", page)];
            out.push(movies(&format!("age:{age}:{page}"), 30, &query));
        }
    }
    Ok(out)
}

// ─── Спросить и записать ───

async fn ask(st: &AppState, s: &ServerSettings, all: Vec<Question>) -> anyhow::Result<()> {
    if !st.config.catalogs {
        return Ok(());
    }
    let names: Vec<&str> = all.iter().map(|q| q.0.as_str()).collect();
    let days: Vec<i32> = all.iter().map(|q| q.1).collect();
    let fresh: HashSet<String> = sqlx::query_scalar(
        "SELECT a.key FROM universe_asked a JOIN unnest($1::text[], $2::int[]) q(key, days) USING (key) WHERE a.at > now() - make_interval(days => q.days)",
    )
    .bind(&names)
    .bind(&days)
    .fetch_all(&st.db)
    .await?
    .into_iter()
    .collect();
    let mut met = HashSet::new();
    let (anime, rest): (Vec<Question>, Vec<Question>) = all
        .into_iter()
        .filter(|q| !fresh.contains(&q.0) && met.insert(q.0.clone()))
        .partition(|q| matches!(q.2, Ask::Anime(_) | Ask::LikeAnime(_)));
    let one = |q: Question| async move { (answer(st, s, &q.2).await, q.0) };
    let mut failed = 0;
    let mut last = None;
    let mut found = stream::iter(rest.into_iter().map(one)).buffer_unordered(4).boxed();
    while let Some((hits, name)) = found.next().await {
        match note(st, hits, &name).await {
            Ok(()) => failed = 0,
            Err(e) => (failed, last) = (failed + 1, Some(e)),
        }
        if failed >= PATIENCE {
            break;
        }
    }
    drop(found);
    for q in anime {
        let (hits, name) = one(q).await;
        if let Err(e) = note(st, hits, &name).await {
            last = Some(e);
            break;
        }
        breathe(st).await;
    }
    last.map_or(Ok(()), Err)
}
/// Лимит AniList общий и на подбор, и на людей. У зеркала пределы свои: о них скажет ответ 429.
async fn breathe(st: &AppState) {
    if st.config.hosts.anilist == ANILIST {
        tokio::time::sleep(ANIME_PAUSE).await;
    }
}
async fn note(st: &AppState, hits: anyhow::Result<Vec<Hit>>, name: &str) -> anyhow::Result<()> {
    save(st, &hits?).await?;
    sqlx::query("INSERT INTO universe_asked (key) VALUES ($1) ON CONFLICT (key) DO UPDATE SET at = now()")
        .bind(name)
        .execute(&st.db)
        .await?;
    Ok(())
}

async fn answer(st: &AppState, s: &ServerSettings, a: &Ask) -> anyhow::Result<Vec<Hit>> {
    let tmdb = s.tmdb().map(|key| Tmdb::new(st, key, &s.metadata_lang));
    // У AniList описания английские, а сезоны порознь: где можно, берём тот же тайтл из TMDB
    let ours = async |hits: Vec<Hit>| match &tmdb {
        Some(t) => in_tmdb(t, hits).await,
        None => hits,
    };
    Ok(match a {
        Ask::Anime(c) => ours(anilist::list(st, c).await?.0).await,
        Ask::LikeAnime(id) => ours(anilist::recommended(st, *id).await?).await,
        Ask::Tmdb { path, kind, query } => match &tmdb {
            Some(t) => t.list(path, kind, query).await?.0,
            None => vec![],
        },
        Ask::Theme(name) => {
            let Some(t) = &tmdb else { return Ok(vec![]) };
            let Some(id) = t.keyword(name).await? else { return Ok(vec![]) };
            let query = [("with_keywords", id.to_string()), ("sort_by", "vote_count.desc".into()), ("include_adult", "false".into())];
            let (a, b) = tokio::try_join!(t.list("/discover/movie", "movie", &query), t.list("/discover/tv", "series", &query))?;
            a.0.into_iter().chain(b.0).collect()
        }
    })
}

async fn save(st: &AppState, hits: &[Hit]) -> sqlx::Result<()> {
    let good = |h: &&Hit| matches!(h.provider.as_str(), "tmdb" | "anilist") && h.poster_url.is_some() && readable(&h.title);
    let row = |h: &Hit| {
        json!({"source": h.provider, "external_id": h.id, "kind": h.kind, "anime": h.anime, "title": h.title, "original_title": h.original_title, "year": h.year,
            "overview": h.overview, "rating": h.rating, "votes": h.votes, "popularity": h.popularity, "genres": h.genres, "poster": h.poster_url, "backdrop": h.backdrop_url})
    };
    let mut met = HashSet::new();
    let rows: Vec<Value> = hits.iter().filter(good).filter(|h| met.insert((&h.provider, &h.kind, h.id))).map(row).collect();
    if rows.is_empty() {
        return Ok(());
    }
    sqlx::query(
        "INSERT INTO universe (source, external_id, kind, anime, title, original_title, year, overview, rating, votes, popularity, genres, poster, backdrop)
         SELECT x.* FROM jsonb_to_recordset($1) x(source text, external_id bigint, kind text, anime boolean, title text, original_title text, year int, overview text, rating real, votes int,
            popularity real, genres text[], poster text, backdrop text)
         ORDER BY source, kind, external_id
         ON CONFLICT (source, kind, external_id) DO UPDATE SET title = excluded.title, original_title = excluded.original_title, year = excluded.year,
            overview = coalesce(excluded.overview, universe.overview), rating = excluded.rating, votes = excluded.votes, popularity = excluded.popularity,
            genres = excluded.genres, poster = excluded.poster, backdrop = excluded.backdrop, seen_at = now()",
    )
    .bind(Json(rows))
    .execute(&st.db)
    .await?;
    Ok(())
}

/// Темы, люди и возраст: без них тайтл не с чем сравнить, а детям его не показать.
async fn details(st: &AppState, s: &ServerSettings, limit: i64) -> anyhow::Result<()> {
    if !st.config.catalogs {
        return Ok(());
    }
    let find =
        "SELECT external_id, kind FROM universe WHERE source = $1 AND (detailed_at IS NULL OR detailed_at < now() - interval '90 days')
        ORDER BY detailed_at NULLS FIRST, seen_at DESC, votes DESC NULLS LAST LIMIT $2";
    if let Some(key) = s.tmdb() {
        let rows: Vec<(i64, String)> = sqlx::query_as(find).bind("tmdb").bind(limit).fetch_all(&st.db).await?;
        let tmdb = &Tmdb::new(st, key, &s.metadata_lang);
        let one = |(id, kind): (i64, String)| async move { (tmdb.fetch(id, &kind, &[]).await, id, kind) };
        let mut found = stream::iter(rows.into_iter().map(one)).buffer_unordered(4).boxed();
        let mut failed = 0;
        while let Some((meta, id, kind)) = found.next().await {
            match meta {
                Ok(m) => {
                    failed = 0;
                    detail(st, "tmdb", &kind, id, Some(m)).await?;
                }
                // Тайтл у поставщика удалили: больше не спрашиваем
                Err(e) if e.to_string().contains("answered 404") => detail(st, "tmdb", &kind, id, None).await?,
                Err(e) => {
                    failed += 1;
                    if failed >= PATIENCE {
                        return Err(e);
                    }
                }
            }
        }
    }
    let rows: Vec<(i64, String)> = sqlx::query_as(find).bind("anilist").bind(DETAILS_ANIME).fetch_all(&st.db).await?;
    for (id, kind) in rows {
        let meta = anilist::fetch(st, id, &[], 0).await?;
        detail(st, "anilist", &kind, id, Some(meta)).await?;
        breathe(st).await;
    }
    Ok(())
}
async fn detail(st: &AppState, source: &str, kind: &str, id: i64, m: Option<TitleMeta>) -> sqlx::Result<()> {
    let Some(m) = m else {
        let gone = sqlx::query("DELETE FROM universe WHERE source = $1 AND kind = $2 AND external_id = $3");
        return gone.bind(source).bind(kind).bind(id).execute(&st.db).await.map(drop);
    };
    let mut actors = 0;
    let people: Vec<Value> = m
        .people
        .iter()
        .filter(|p| {
            actors += i32::from(p.job == "Актёр");
            p.job != "Актёр" || actors <= 12
        })
        .map(|p| json!({"name": p.name, "job": p.job}))
        .collect();
    sqlx::query(
        "UPDATE universe SET keywords = $4, studios = $5, countries = $6, franchise = $7, people = $8, age_rating = $9, runtime_ms = $10,
            genres = CASE WHEN cardinality($11::text[]) > 0 THEN $11 ELSE genres END, overview = coalesce(overview, $12), detailed_at = now()
         WHERE source = $1 AND kind = $2 AND external_id = $3",
    )
    .bind(source)
    .bind(kind)
    .bind(id)
    .bind(&m.keywords)
    .bind(&m.studios)
    .bind(crate::tell::countries(m.countries))
    .bind(m.franchise.map(|f| f.0))
    .bind(Json(people))
    .bind(m.age_rating)
    .bind(m.runtime_ms)
    .bind(crate::tell::genres(m.genres))
    .bind(m.overview)
    .execute(&st.db)
    .await?;
    Ok(())
}

/// Уборка: чего давно не советует ни один поставщик и что не поместилось. Отмеченное людьми остаётся — на нём держится вкус.
async fn tidy(st: &AppState) -> sqlx::Result<()> {
    const FREE: &str =
        "NOT EXISTS (SELECT 1 FROM feedback f WHERE f.source = u.source AND f.kind = u.kind AND f.external_id = u.external_id::text)";
    sqlx::query(sqlx::AssertSqlSafe(format!("DELETE FROM universe u WHERE seen_at < now() - interval '90 days' AND {FREE}")))
        .execute(&st.db)
        .await?;
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "DELETE FROM universe u WHERE {FREE} AND id IN (SELECT id FROM universe ORDER BY seen_at::date DESC, votes DESC NULLS LAST, id OFFSET {LIMIT})"
    )))
    .execute(&st.db)
    .await?;
    sqlx::query("DELETE FROM universe_asked WHERE at < now() - interval '90 days'").execute(&st.db).await?;
    Ok(())
}
