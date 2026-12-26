//! «Нужная озвучка»: до какой серии дошли студии, которые человек любит, и новость, когда вышла следующая.
//!
//! Сами источники раздач отсюда не спрашивают: `dubs` пополняют файлы, плановые проверки слежения и раздачи, которые
//! кто-то и так открыл на странице тайтла.

use std::collections::{BTreeSet, HashMap};

use serde::Serialize;
use sqlx::{AssertSqlSafe, PgConnection, PgPool};
use uuid::Uuid;

use crate::{
    AppState,
    auth::User,
    config::downloads_off,
    error::AppResult,
    library::{
        follow::{
            self,
            choice::{Ep, MOVIE, Out, covers},
        },
        releases::Picked,
        scan,
    },
    notices::WAITING,
};

/// Озвучка серии, вышедшей раньше, — уже не новость
const FRESH: i32 = 60;
/// Столько тайтлов в одной озвучке — это уже привычка
const HABIT: i64 = 2;
/// Эти показывают с субтитрами: в названии раздачи они не об озвучке
const SUBTITLED: [&str; 2] = ["Crunchyroll", "Wakanim"];

// ─── Что озвучено ───

/// Что раздача обещает: сезоны, серии и студии.
pub struct Heard {
    seasons: Vec<i32>,
    episodes: Option<(i32, i32)>,
    studios: Vec<String>,
}
impl Heard {
    pub fn of<T>(p: &Picked<T>) -> Self {
        let studios = p.studios.iter().filter(|s| !SUBTITLED.contains(&s.as_str())).cloned().collect();
        Self { seasons: p.seasons.clone(), episodes: p.episodes, studios }
    }
    /// Серии раздачи. Без номеров внутри может быть и половина сезона, поэтому верим ей, только если он вышел весь.
    fn covers(&self, eps: &[(Ep, Out)]) -> BTreeSet<Ep> {
        let out: Vec<Ep> = eps.iter().filter(|e| e.1 != Out::No).map(|e| e.0).collect();
        let whole = |s: &i32| !eps.iter().any(|(at, out)| at.0 == *s && *out == Out::No);
        let sure = out == [MOVIE] || self.episodes.is_some() && self.seasons.len() == 1;
        let seasons: Vec<i32> = self.seasons.iter().filter(|s| sure || whole(s)).copied().collect();
        covers(&out, &seasons, self.episodes)
    }
}

/// Запоминает озвучки из найденных раздач. `asker` видел их сам: новостью для него они не станут.
pub async fn learn(st: &AppState, title: Uuid, heard: Vec<Heard>, asker: Option<Uuid>) {
    if let Err(error) = note(st, title, heard, asker).await {
        tracing::error!(%error, "cannot remember dubs");
    }
}
async fn note(st: &AppState, title: Uuid, heard: Vec<Heard>, asker: Option<Uuid>) -> AppResult<()> {
    if heard.iter().all(|h| h.studios.is_empty()) {
        return Ok(());
    }
    let Some(t) = follow::titles(&st.db, &[title]).await?.pop().filter(|t| t.anime) else { return Ok(()) };
    let eps: Vec<(Ep, Out)> = t.episodes.iter().map(|e| (e.at, e.out)).collect();
    let mut found: HashMap<&str, BTreeSet<Ep>> = HashMap::new();
    for h in &heard {
        let covered = h.covers(&eps);
        h.studios.iter().for_each(|s| found.entry(s).or_default().extend(&covered));
    }
    let dict = scan::studio_dict(&st.db).await?;
    for (name, covered) in found {
        // Слово после черты в названии — не обязательно студия
        let Some(name) = dict.exact(name).filter(|_| !covered.is_empty()) else { continue };
        let studio = scan::studio_id(&st.db, name).await?;
        let ids: Vec<Option<Uuid>> = t.episodes.iter().filter(|e| covered.contains(&e.at)).map(|e| e.id).collect();
        sqlx::query(
            "INSERT INTO dubs (title_id, episode_id, studio_id, here, told)
             SELECT $1, x.id, $2, false, x.id IS NULL OR coalesce(e.air_date < current_date - $4, false)
             FROM unnest($3::uuid[]) x(id) LEFT JOIN episodes e ON e.id = x.id ON CONFLICT DO NOTHING",
        )
        .bind(title)
        .bind(studio)
        .bind(&ids)
        .bind(FRESH)
        .execute(&st.db)
        .await?;
        if let Some(asker) = asker {
            sqlx::query(
                "INSERT INTO dub_told (user_id, episode_id) SELECT $1, d.episode_id FROM dubs d
                 WHERE d.studio_id = $2 AND NOT d.told AND d.episode_id = ANY($3) AND EXISTS (SELECT 1 FROM users u LEFT JOIN user_titles x ON x.user_id = u.id AND x.title_id = d.title_id
                    WHERE u.id = $1 AND (u.settings->'audioStudios' ? $2::text OR x.prefs->>'audioStudioId' = $2::text))
                 ON CONFLICT DO NOTHING",
            )
            .bind(asker)
            .bind(studio)
            .bind(&ids)
            .execute(&st.db)
            .await?;
        }
    }
    Ok(())
}

/// Озвучки в файлах. Первый обход медиатеки и давно лежащее — не новость; взятое слежением сперва проверяется.
pub async fn sync(db: &mut PgConnection) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO dubs (title_id, episode_id, studio_id, here, told)
         SELECT e.title_id, e.id, tr.studio_id, true, bool_and(l.last_scan_at IS NULL OR f.added_at < now() - interval '7 days')
         FROM titles t JOIN episodes e ON e.title_id = t.id JOIN file_episodes fe ON fe.episode_id = e.id
            JOIN files f ON f.id = fe.file_id AND f.kind <> 'extra' AND f.state = 'matched' AND NOT f.missing
            JOIN libraries l ON l.id = f.library_id
            JOIN tracks tr ON tr.file_id = f.id AND tr.kind = 'audio' AND tr.studio_id IS NOT NULL
         WHERE t.anime AND NOT EXISTS (SELECT 1 FROM dubs d WHERE d.title_id = e.title_id AND d.episode_id = e.id AND d.studio_id = tr.studio_id AND d.here)
            AND NOT EXISTS (SELECT 1 FROM grabs g WHERE g.id = f.grab_id AND g.checked_at IS NULL)
         GROUP BY 1, 2, 3 ON CONFLICT DO NOTHING",
    )
    .execute(db)
    .await?;
    Ok(())
}

// ─── Новости ───

/// Кому и о каких сериях сказать.
#[derive(sqlx::FromRow)]
pub struct News {
    pub user_id: Uuid,
    pub title_id: Uuid,
    pub studio: String,
    /// Уже на сервере; иначе только в раздачах
    pub here: bool,
    seasons: Vec<i32>,
    numbers: Vec<i32>,
}
impl News {
    pub fn episodes(&self) -> Vec<Ep> {
        self.seasons.iter().copied().zip(self.numbers.iter().copied()).collect()
    }
}

/// Новые озвучки — тем, кто их ждёт. О серии человек узнаёт один раз, поэтому она сразу отмечается сказанной.
///
/// О раздаче говорим только тому, кто может её открыть, и не раньше, чем доедет то, что по тайтлу уже качается:
/// тогда новость будет о серии на сервере.
pub async fn news(db: &mut PgConnection) -> sqlx::Result<Vec<News>> {
    sync(db).await?;
    let waiting = WAITING.replace("$1", "n.title_id");
    sqlx::query_as(AssertSqlSafe(format!(
        "WITH new AS (
            UPDATE dubs d SET told = true WHERE NOT told AND (here OR NOT EXISTS (SELECT 1 FROM grabs g WHERE g.title_id = d.title_id AND g.checked_at IS NULL)
                AND NOT EXISTS (SELECT 1 FROM downloads w WHERE w.title_id = d.title_id AND (w.state IN ('queued', 'downloading', 'importing') OR w.finished_at > now() - interval '10 minutes')))
            RETURNING title_id, episode_id, studio_id, here),
         fit AS (
            SELECT DISTINCT ON (u.id, n.episode_id) u.id AS user_id, n.title_id, n.episode_id, s.name AS studio, n.here, e.season, e.number
            FROM new n JOIN episodes e ON e.id = n.episode_id JOIN studios s ON s.id = n.studio_id CROSS JOIN users u
                LEFT JOIN user_titles x ON x.user_id = u.id AND x.title_id = n.title_id
            WHERE (u.settings->'audioStudios' ? n.studio_id::text OR x.prefs->>'audioStudioId' = n.studio_id::text)
                AND (u.idp_admin OR u.roles && CASE WHEN n.here THEN u.roles ELSE ARRAY['admin', 'finder', 'downloader'] END)
                AND x.status IS DISTINCT FROM 'dropped' AND (x.status = 'watching' OR u.id IN ({waiting}))
                AND NOT EXISTS (SELECT 1 FROM watch_state w WHERE w.user_id = u.id AND w.title_id = n.title_id AND w.episode_id = n.episode_id AND w.watched)
                AND NOT EXISTS (SELECT 1 FROM dub_told k WHERE k.user_id = u.id AND k.episode_id = n.episode_id)
            ORDER BY u.id, n.episode_id, n.here DESC, s.name),
         said AS (INSERT INTO dub_told (user_id, episode_id) SELECT user_id, episode_id FROM fit ON CONFLICT DO NOTHING)
         SELECT user_id, title_id, studio, here, array_agg(season ORDER BY season, number) AS seasons, array_agg(number ORDER BY season, number) AS numbers
         FROM fit GROUP BY 1, 2, 3, 4"
    )))
    .fetch_all(db)
    .await
}

// ─── Человеку ───

/// Кому видны раздачи, тому и отметки о них.
fn seeker(u: &User) -> bool {
    !downloads_off() && u.has("finder")
}

/// Отметка на карточке: студия человека и есть ли она уже на сервере.
#[derive(Clone, Debug, Serialize)]
pub struct Mark {
    studio: String,
    here: bool,
}
pub async fn marks(db: &PgPool, u: &User, ids: &[Uuid]) -> sqlx::Result<HashMap<Uuid, Mark>> {
    let rows: Vec<(Uuid, String, bool)> = sqlx::query_as(
        "SELECT DISTINCT ON (t.id) t.id, s.name, h.here
         FROM titles t LEFT JOIN user_titles x ON x.user_id = $1 AND x.title_id = t.id
            JOIN studios s ON s.id = ANY($3) OR s.id::text = x.prefs->>'audioStudioId'
            CROSS JOIN LATERAL (SELECT EXISTS (SELECT 1 FROM files f JOIN tracks tr ON tr.file_id = f.id AND tr.kind = 'audio'
                WHERE f.title_id = t.id AND f.kind <> 'extra' AND f.state = 'matched' AND NOT f.missing AND tr.studio_id = s.id) AS here) h
         WHERE t.id = ANY($2) AND t.anime AND (h.here OR $4 AND EXISTS (SELECT 1 FROM dubs d WHERE d.title_id = t.id AND d.studio_id = s.id AND NOT d.here))
         ORDER BY t.id, h.here DESC, (s.id::text = x.prefs->>'audioStudioId') DESC NULLS LAST, array_position($3, s.id)",
    )
    .bind(u.id)
    .bind(ids)
    .bind(u.settings().audio_studios)
    .bind(seeker(u))
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().map(|(id, studio, here)| (id, Mark { studio, here })).collect())
}

/// Любимые студии человека: сперва выбранная для этого тайтла, за ней общие.
pub async fn loved(db: &PgPool, u: &User, title: Uuid) -> sqlx::Result<Vec<String>> {
    sqlx::query_scalar(
        "WITH own AS (SELECT (SELECT x.prefs->>'audioStudioId' FROM user_titles x WHERE x.user_id = $1 AND x.title_id = $2) AS id)
         SELECT s.name FROM studios s, own WHERE s.id = ANY($3) OR s.id::text = own.id ORDER BY (s.id::text = own.id) IS TRUE DESC, array_position($3, s.id)",
    )
    .bind(u.id)
    .bind(title)
    .bind(u.settings().audio_studios)
    .fetch_all(db)
    .await
}

/// Последняя озвученная серия; у фильма номеров нет.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Place {
    season: Option<i32>,
    episode: Option<i32>,
}
/// До какой серии дошла студия.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Reach {
    studio_id: Uuid,
    studio: String,
    here: Option<Place>,
    /// Только если в раздачах озвучено дальше, чем на сервере
    release: Option<Place>,
    /// Озвучено всё, что вышло
    all: bool,
}
/// Студии человека у тайтла: сперва выбранная для него самого.
pub async fn reach(db: &PgPool, u: &User, title: Uuid) -> sqlx::Result<Vec<Reach>> {
    let rows: Vec<(Uuid, String, i32, i32, bool)> = sqlx::query_as(
        "WITH own AS (SELECT (SELECT x.prefs->>'audioStudioId' FROM user_titles x WHERE x.user_id = $1 AND x.title_id = $2) AS id),
         mine AS (SELECT s.id, s.name, (s.id::text = own.id) IS TRUE AS own FROM studios s, own WHERE s.id = ANY($3) OR s.id::text = own.id),
         has AS (
            SELECT tr.studio_id, fe.episode_id, true AS here FROM files f JOIN tracks tr ON tr.file_id = f.id AND tr.kind = 'audio' LEFT JOIN file_episodes fe ON fe.file_id = f.id
                WHERE f.title_id = $2 AND f.kind <> 'extra' AND f.state = 'matched' AND NOT f.missing
            UNION SELECT studio_id, episode_id, false FROM dubs WHERE title_id = $2 AND NOT here AND $4)
         SELECT m.id, m.name, coalesce(e.season, 0), coalesce(e.number, 0), h.here
         FROM titles t JOIN has h ON t.id = $2 JOIN mine m ON m.id = h.studio_id LEFT JOIN episodes e ON e.id = h.episode_id
         WHERE t.anime AND (t.kind = 'movie' OR e.season > 0)
         ORDER BY m.own DESC, array_position($3, m.id), 3, 4",
    )
    .bind(u.id)
    .bind(title)
    .bind(u.settings().audio_studios)
    .bind(seeker(u))
    .fetch_all(db)
    .await?;
    if rows.is_empty() {
        return Ok(vec![]);
    }
    let last: Option<Ep> = sqlx::query_as(
        "SELECT season, number FROM episodes WHERE title_id = $1 AND season > 0 AND air_date <= current_date ORDER BY season DESC, number DESC LIMIT 1",
    )
    .bind(title)
    .fetch_optional(db)
    .await?;
    Ok(rows.chunk_by(|a, b| a.0 == b.0).map(|r| told(r, last)).collect())
}
/// `rows` — серии одной студии по порядку, `last` — последняя вышедшая.
fn told(rows: &[(Uuid, String, i32, i32, bool)], last: Option<Ep>) -> Reach {
    let place = |(season, episode): Ep| match (season, episode) {
        MOVIE => Place { season: None, episode: None },
        _ => Place { season: Some(season), episode: Some(episode) },
    };
    let far = |here: bool| rows.iter().filter(|r| r.4 == here).map(|r| (r.2, r.3)).max();
    let (here, release) = (far(true), far(false));
    Reach {
        studio_id: rows[0].0,
        studio: rows[0].1.clone(),
        here: here.map(place),
        release: release.filter(|r| here.is_none_or(|h| *r > h)).map(place),
        all: last.is_some_and(|l| here.max(release) >= Some(l)),
    }
}

/// Студия, которую человек и так выбирает: её стоит предложить в любимые.
pub async fn suggest(db: &PgPool, u: &User) -> sqlx::Result<Option<(Uuid, String)>> {
    let s = u.settings();
    let known: Vec<Uuid> = s.audio_studios.into_iter().chain(s.dubs_declined).collect();
    // Выбранная им озвучка и та, с которой он и правда смотрел. Половина виденного — чтобы не хвалить случайное
    sqlx::query_as(
        "WITH heard AS (
            SELECT x.title_id, x.prefs->>'audioStudioId' AS studio FROM user_titles x JOIN titles t ON t.id = x.title_id AND t.anime WHERE x.user_id = $1 AND x.prefs->>'audioStudioId' IS NOT NULL
            UNION SELECT w.title_id, tr.studio_id::text FROM watch_log w JOIN titles t ON t.id = w.title_id AND t.anime JOIN tracks tr ON tr.id = w.audio_track_id AND tr.studio_id IS NOT NULL
                WHERE w.user_id = $1 AND (w.completed OR w.watched_ms > 600000))
         SELECT s.id, s.name FROM heard h JOIN studios s ON s.id::text = h.studio WHERE s.id <> ALL($2)
         GROUP BY s.id HAVING count(*) >= $3 AND 2 * count(*) >= (SELECT count(DISTINCT title_id) FROM heard) ORDER BY count(*) DESC, s.name LIMIT 1",
    )
    .bind(u.id)
    .bind(known)
    .bind(HABIT)
    .fetch_optional(db)
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heard(seasons: &[i32], episodes: Option<(i32, i32)>) -> Heard {
        Heard { seasons: seasons.to_vec(), episodes, studios: vec![] }
    }
    fn list(h: &Heard, eps: &[(Ep, Out)]) -> Vec<Ep> {
        h.covers(eps).into_iter().collect()
    }

    #[test]
    fn pack_without_numbers_is_trusted_only_when_the_season_is_over() {
        let going = [((1, 1), Out::Yes), ((1, 2), Out::Yes), ((2, 1), Out::Yes), ((2, 2), Out::No)];
        assert_eq!(list(&heard(&[2], None), &going), []);
        assert_eq!(list(&heard(&[1, 2], None), &going), [(1, 1), (1, 2)]);
        // Обещанной наперёд серии ещё нет
        assert_eq!(list(&heard(&[2], Some((1, 2))), &going), [(2, 1)]);
        assert_eq!(list(&heard(&[], None), &[(MOVIE, Out::Yes)]), [MOVIE]);
        assert_eq!(list(&heard(&[], None), &[(MOVIE, Out::No)]), []);
    }

    #[test]
    fn release_matters_only_when_it_is_further() {
        let row = |n, here| (Uuid::nil(), "Своя".to_string(), 1, n, here);
        let at = |n| Some(Place { season: Some(1), episode: Some(n) });
        let r = told(&[row(3, true), row(4, true), row(4, false), row(6, false)], Some((1, 6)));
        assert_eq!((r.here, r.release, r.all), (at(4), at(6), true));
        let r = told(&[row(3, false), row(4, true)], Some((1, 6)));
        assert_eq!((r.here, r.release, r.all), (at(4), None, false));
        let film = told(&[(Uuid::nil(), "Своя".into(), 0, 0, false)], None);
        assert_eq!(film.release, Some(Place { season: None, episode: None }));
    }
}
