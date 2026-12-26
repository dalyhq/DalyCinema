//! Запись метаданных в каталог. Запертые поля (правка человека или `.nfo`) провайдер не меняет.

use dalycinema_naming::normalize;
use futures_util::{StreamExt, stream};
use sqlx::types::Json;
use uuid::Uuid;

use super::{TitleMeta, readable};
use crate::{
    AppState, images,
    library::{cyrillic, premieres},
    plugins::info,
};

/// `later` — у тайтла нет видео: сотни кадров и портретов скачаются, только если на них посмотрят.
async fn picture(st: &AppState, url: Option<String>, later: bool) -> Option<Uuid> {
    let url = url?;
    if later {
        return images::reserve(st, &url).await.ok();
    }
    images::fetch(st, &url).await.inspect_err(|e| tracing::warn!(error = format!("{e:#}"), "cannot fetch image")).ok()
}

#[derive(sqlx::FromRow)]
struct Current {
    title: String,
    original_title: Option<String>,
    search_names: Vec<String>,
    locked: Vec<String>,
    nfo_locked: Vec<String>,
}

/// `local` — из `.nfo`: запирает свои поля от провайдеров, но правку человека не трогает.
pub async fn title(st: &AppState, id: Uuid, mut m: TitleMeta, local: bool) -> anyhow::Result<()> {
    let now: Current = sqlx::query_as("SELECT title, original_title, search_names, locked, nfo_locked FROM titles WHERE id = $1")
        .bind(id)
        .fetch_one(&st.db)
        .await?;
    let free = |f: &str| !now.locked.iter().chain(now.nfo_locked.iter().filter(|_| !local)).any(|l| l == f);
    // Провайдер не знает русского названия, а в имени файла оно было: оставляем его
    if !local
        && let Some(t) = &m.title
        && cyrillic(&now.title)
        && !cyrillic(t)
    {
        if m.original_title.is_none() {
            m.original_title = Some(t.clone());
        }
        m.aliases.push(t.clone());
        m.title = None;
    }
    // Оригинал латиницей уже есть, а TMDB знает только иероглифы: по ним раздачу не найти
    if !local && now.original_title.as_deref().is_some_and(readable) && !m.original_title.as_deref().is_some_and(readable) {
        m.native_title = m.native_title.or(m.original_title.take());
    }
    let mut names = now.search_names.clone();
    for n in m.title.iter().chain(&m.original_title).chain(&m.native_title).chain(&m.aliases) {
        let n = normalize(n);
        if !n.is_empty() && !names.contains(&n) {
            names.push(n);
        }
    }
    names.truncate(60);
    let later: bool = sqlx::query_scalar("SELECT NOT EXISTS (SELECT 1 FROM files WHERE title_id = $1)").bind(id).fetch_one(&st.db).await?;
    let art = async |name: &str, url: Option<String>| if free(name) { picture(st, url, later).await } else { None };
    let (poster, backdrop, logo) =
        tokio::join!(art("images.poster", m.poster.take()), art("images.backdrop", m.backdrop.take()), art("images.logo", m.logo.take()));
    // В `.nfo` серия фильмов названа без номера: если такая уже есть, это она
    let named: Option<Uuid> = match m.franchise.as_ref().filter(|_| local) {
        Some((_, name)) => {
            sqlx::query_scalar("SELECT id FROM franchises WHERE lower(name) = lower($1) ORDER BY key LIKE 'set:%' LIMIT 1")
                .bind(name)
                .fetch_optional(&st.db)
                .await?
        }
        None => None,
    };
    let franchise: Option<Uuid> = match &m.franchise {
        _ if named.is_some() => named,
        Some((key, name)) => Some(
            sqlx::query_scalar(
                "INSERT INTO franchises (key, name) VALUES ($1,$2) ON CONFLICT (key) DO UPDATE SET name = excluded.name RETURNING id",
            )
            .bind(key)
            .bind(name)
            .fetch_one(&st.db)
            .await?,
        ),
        None => None,
    };
    // Идентификатор, занятый другим тайтлом, не пишем: иначе обновление упало бы на уникальности
    macro_rules! own {
        ($column:literal, $value:expr) => {{
            let v = $value;
            let taken: bool = sqlx::query_scalar(concat!("SELECT EXISTS (SELECT 1 FROM titles WHERE ", $column, " = $1 AND id <> $2)"))
                .bind(v)
                .bind(id)
                .fetch_one(&st.db)
                .await?;
            v.filter(|_| !taken)
        }};
    }
    if !free("externalIds") {
        (m.tmdb, m.anilist, m.tvmaze, m.imdb) = (None, None, None, None);
    }
    let (tmdb, anilist, tvmaze) = (own!("tmdb_id", m.tmdb), own!("anilist_id", m.anilist), own!("tvmaze_id", m.tvmaze));
    (m.genres, m.countries) = (crate::tell::genres(m.genres), crate::tell::countries(m.countries));
    let keep = |f: &str, v: Option<String>| v.filter(|_| free(f));
    let keep_list = |f: &str, v: Vec<String>| (!v.is_empty() && free(f)).then_some(v);
    let mut locks: Vec<&str> = Vec::new();
    if local {
        let have = [
            ("title", m.title.is_some()),
            ("originalTitle", m.original_title.is_some()),
            ("overview", m.overview.is_some()),
            ("year", m.year.is_some()),
            ("genres", !m.genres.is_empty()),
            ("ageRating", m.age_rating.is_some()),
            ("people", !m.people.is_empty()),
            ("nativeTitle", m.native_title.is_some()),
            ("tagline", m.tagline.is_some()),
            ("endYear", m.end_year.is_some()),
            ("releaseDate", m.release_date.is_some()),
            ("rating", m.rating.is_some()),
            ("status", m.status.is_some()),
            ("tags", !m.keywords.is_empty()),
            ("studios", !m.studios.is_empty()),
            ("countries", !m.countries.is_empty()),
            ("sortTitle", m.sort_title.is_some()),
        ];
        locks.extend(have.into_iter().filter(|h| h.1).map(|h| h.0));
    }
    sqlx::query(
        "UPDATE titles SET title = coalesce($2, title), original_title = coalesce($3, original_title), native_title = coalesce($4, native_title), search_names = $5,
            year = coalesce($6, year), end_year = coalesce($7, end_year), overview = coalesce($8, overview), tagline = coalesce($9, tagline),
            runtime_ms = coalesce($10, runtime_ms), rating = coalesce($11, rating), votes = coalesce($12, votes), age_rating = coalesce($13, age_rating),
            status = coalesce($14, status), original_lang = coalesce($15, original_lang), countries = coalesce($16, countries), studios = coalesce($17, studios),
            genres = coalesce($18, genres), keywords = coalesce($19, keywords), tmdb_id = coalesce($20, tmdb_id), imdb_id = coalesce($21, imdb_id),
            anilist_id = coalesce($22, anilist_id), tvmaze_id = coalesce($23, tvmaze_id), poster_id = coalesce($24, poster_id), backdrop_id = coalesce($25, backdrop_id),
            franchise_id = coalesce($26, franchise_id), anime = CASE WHEN $27 THEN anime OR coalesce($28, false) ELSE anime END,
            nfo_locked = array(SELECT DISTINCT unnest(nfo_locked || $29))
         WHERE id = $1",
    )
    .bind(id).bind(keep("title", m.title)).bind(keep("originalTitle", m.original_title)).bind(keep("nativeTitle", m.native_title)).bind(&names)
    .bind(m.year.filter(|_| free("year"))).bind(m.end_year.filter(|_| free("endYear"))).bind(keep("overview", m.overview)).bind(keep("tagline", m.tagline))
    .bind(m.runtime_ms).bind(m.rating.filter(|_| free("rating"))).bind(m.votes.filter(|_| free("rating"))).bind(keep("ageRating", m.age_rating))
    .bind(keep("status", m.status)).bind(m.original_lang).bind(keep_list("countries", m.countries)).bind(keep_list("studios", m.studios))
    .bind(keep_list("genres", m.genres)).bind(keep_list("tags", m.keywords)).bind(tmdb).bind(m.imdb)
    .bind(anilist).bind(tvmaze).bind(poster).bind(backdrop).bind(franchise).bind(free("anime")).bind(m.anime).bind(locks)
    .execute(&st.db).await?;
    sqlx::query(
        "UPDATE titles SET release_date = coalesce($2, release_date), logo_id = coalesce($3, logo_id), trailers = CASE WHEN $6 AND trailers <> '[]' THEN trailers ELSE coalesce($4, trailers) END,
            critic = coalesce($5, critic), sort_title = coalesce($7, sort_title) WHERE id = $1",
    )
        .bind(id)
        .bind(m.release_date.filter(|_| free("releaseDate")))
        .bind(logo)
        .bind((!m.trailers.is_empty()).then_some(Json(&m.trailers)))
        .bind(m.critic)
        // Из `.nfo` трейлер один и без языка: найденные у поставщика лучше
        .bind(local)
        .bind(m.sort_title.filter(|_| free("sortTitle")))
        .execute(&st.db)
        .await?;

    if let Some(p) = &m.premiere {
        premieres::learn(&st.db, id, p).await?;
    }
    info::store(st, id, m.ext, m.sources, m.scores).await?;

    if !m.people.is_empty() && free("people") {
        let photos: Vec<Option<Uuid>> = stream::iter(m.people.iter().map(|p| p.photo.clone()).collect::<Vec<_>>())
            .map(|u| picture(st, u, later))
            .buffered(6)
            .collect()
            .await;
        // Людей заводим до транзакции: два тайтла с общими актёрами иначе заблокировали бы друг друга
        let mut ids = Vec::new();
        for (p, photo) in m.people.iter().zip(photos) {
            let person: Uuid = sqlx::query_scalar("INSERT INTO people (name, key, photo_id) VALUES ($1,$2,$3) ON CONFLICT (key) DO UPDATE SET photo_id = coalesce(excluded.photo_id, people.photo_id) RETURNING id")
                .bind(&p.name).bind(&p.key).bind(photo).fetch_one(&st.db).await?;
            ids.push(person);
        }
        let mut tx = st.db.begin().await?;
        sqlx::query("DELETE FROM credits WHERE title_id = $1").bind(id).execute(&mut *tx).await?;
        for (i, (p, person)) in m.people.iter().zip(ids).enumerate() {
            sqlx::query("INSERT INTO credits (title_id, person_id, job, role, ord) VALUES ($1,$2,$3,$4,$5) ON CONFLICT DO NOTHING")
                .bind(id)
                .bind(person)
                .bind(&p.job)
                .bind(p.role.as_deref().unwrap_or(""))
                .bind(i as i32)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
    }

    for s in &m.seasons {
        // Сезоны, которых нет в библиотеке, не заводим: каталог показывает то, что можно смотреть
        let exists: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM seasons WHERE title_id = $1 AND number = $2)")
            .bind(id)
            .bind(s.number)
            .fetch_one(&st.db)
            .await?;
        if !exists {
            continue;
        }
        let poster = picture(st, s.poster.clone(), later).await;
        sqlx::query("UPDATE seasons SET name = coalesce($3, name), overview = coalesce($4, overview), year = coalesce($5, year), poster_id = coalesce($6, poster_id) WHERE title_id = $1 AND number = $2")
            .bind(id).bind(s.number).bind(&s.name).bind(&s.overview).bind(s.year).bind(poster).execute(&st.db).await?;
    }
    let have: Vec<i32> = sqlx::query_scalar("SELECT number FROM seasons WHERE title_id = $1").bind(id).fetch_all(&st.db).await?;
    let stills: Vec<Option<Uuid>> =
        stream::iter(m.episodes.iter().map(|e| e.still.clone().filter(|_| have.contains(&e.season))).collect::<Vec<_>>())
            .map(|u| picture(st, u, later))
            .buffered(6)
            .collect()
            .await;
    for (e, still) in m.episodes.iter().zip(stills) {
        if !have.contains(&e.season) {
            continue;
        }
        // Недостающие серии начатого сезона заводятся: видно, чего в библиотеке нет
        sqlx::query(
            "INSERT INTO episodes (title_id, season, number, title, overview, air_date, runtime_ms, still_id) VALUES ($1,$2,$3,$4,$5,$6,$7,$8)
             ON CONFLICT (title_id, season, number) DO UPDATE SET title = CASE WHEN 'title' = ANY(episodes.locked) THEN episodes.title ELSE coalesce(excluded.title, episodes.title) END,
                overview = CASE WHEN 'overview' = ANY(episodes.locked) THEN episodes.overview ELSE coalesce(excluded.overview, episodes.overview) END,
                air_date = CASE WHEN 'airDate' = ANY(episodes.locked) THEN episodes.air_date ELSE coalesce(excluded.air_date, episodes.air_date) END, runtime_ms = coalesce(excluded.runtime_ms, episodes.runtime_ms), still_id = coalesce(excluded.still_id, episodes.still_id)",
        ).bind(id).bind(e.season).bind(e.number).bind(&e.title).bind(&e.overview).bind(e.air_date).bind(e.runtime_ms).bind(still).execute(&st.db).await?;
    }
    Ok(())
}
