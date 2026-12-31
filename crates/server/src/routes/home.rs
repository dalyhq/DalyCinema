//! Главная: «Продолжить», «Для вас» и остальные полки.

use std::collections::HashSet;

use axum::{
    Json, Router,
    extract::{Query, State},
    http::HeaderMap,
    routing::get,
};
use chrono::{DateTime, Utc};
use dalycinema_taste::Why;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{
    catalog::{Card, Target, cards, episodes_by_ids, target, visible},
    filters,
};
use crate::{
    AppState,
    auth::{User, Viewer},
    error::AppResult,
    library::taste,
    say::lang,
    settings::Section,
};

const ON_SHELF: usize = 20;

pub fn routes() -> Router<AppState> {
    Router::new().route("/api/home", get(home))
}

#[derive(Deserialize)]
struct HomeQuery {
    section: Option<String>,
    /// Вместе со спрятанными полками — для страницы настроек
    #[serde(default)]
    all: bool,
}

fn shelf(id: &str, title: &str, reason: Option<String>, query: Option<String>, items: &[Card]) -> Option<Value> {
    (!items.is_empty()).then(|| json!({"id": id, "kind": "titles", "title": title, "reason": reason, "query": query, "items": items}))
}

async fn home(State(st): State<AppState>, Viewer(u): Viewer, Query(q): Query<HomeQuery>, headers: HeaderMap) -> AppResult<Json<Value>> {
    let lang = lang(&headers);
    let own = u.settings().home;
    filters::fresh(&st.db).await?;
    // Начатое и отложенное человек выбрал сам: их не прячем ни за медиатеку, ни за просмотр
    let any = visible(&u);
    let mut open = any.clone();
    let quiet: Vec<String> =
        sqlx::query_scalar("SELECT id::text FROM libraries WHERE options->'hideFromHome' = 'true'").fetch_all(&st.db).await?;
    if !quiet.is_empty() {
        open += &format!(
            " AND EXISTS (SELECT 1 FROM title_facts hx WHERE hx.title_id = t.id AND NOT hx.stored_in <@ '{{{}}}'::uuid[])",
            quiet.join(",")
        );
    }
    if own.hide_watched {
        open += &format!(" AND NOT {}", filters::watched_by(&u));
    }
    let refused = taste::refused(&st.db, u.id).await?;
    if !refused.is_empty() {
        let list: Vec<String> = refused.iter().map(Uuid::to_string).collect();
        open += &format!(" AND t.id <> ALL('{{{}}}'::uuid[])", list.join(","));
    }
    let section = q.section.as_deref().unwrap_or("all");
    let (cond, params) = match section {
        "movies" => ("t.kind = 'movie' AND NOT t.anime", "kind=movie&anime=false"),
        "series" => ("t.kind = 'series' AND NOT t.anime", "kind=series&anime=false"),
        "anime" => ("t.anime", "anime=true"),
        _ => ("true", ""),
    };
    let more = |extra: &str| Some([params, extra].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("&"));
    let here: HashSet<Uuid> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT t.id FROM titles t WHERE {cond} AND {open}")))
        .fetch_all(&st.db)
        .await?
        .into_iter()
        .collect();
    let fit = |ids: Vec<Uuid>| ids.into_iter().filter(|i| here.contains(i)).take(ON_SHELF).collect::<Vec<_>>();
    let mut shelves: Vec<Value> = Vec::new();

    // Продолжить
    let (recent, going) = going(&st, &u, cond, ON_SHELF).await?;
    let mut by_id: std::collections::HashMap<Uuid, Card> =
        cards(&st.db, &u, &going.iter().map(|g| g.0).collect::<Vec<_>>()).await?.into_iter().map(|c| (c.id, c)).collect();
    let stills = episodes_by_ids(&st.db, u.id, going.iter().filter_map(|g| g.2.episode_id).collect()).await?;
    let items: Vec<Value> = going
        .into_iter()
        .filter_map(|(id, at, t)| {
            let still = t.episode_id.and_then(|e| stills.get(&e)?.still.clone());
            Some(json!({"title": by_id.remove(&id)?, "target": t, "still": still, "updatedAt": at}))
        })
        .collect();
    if !items.is_empty() {
        shelves.push(json!({"id": "continue", "kind": "continue", "title": lang.say("home.continue"), "items": items}));
    }

    // По вкусу. Модель знает весь каталог, раздел отбирается из длинной выдачи
    let model = st.taste.model(&st.db).await?;
    let (signals, mut exclude) = taste::signals(&st.db, u.id).await?;
    exclude.extend(model_outside(&st, &here).await?);
    let now = Utc::now().timestamp();
    let profile = model.profile(&signals, now);
    let picks = model.recommend(&profile, &exclude, ON_SHELF + 5);
    let named: Vec<Uuid> = picks
        .iter()
        .filter_map(|p| match &p.why {
            Why::BecauseLiked(i) | Why::BecauseWatched(i) => Some(*i),
            _ => None,
        })
        .collect();
    // Скрытое не называем и причиной
    let names: std::collections::HashMap<Uuid, String> = sqlx::query_as::<_, (Uuid, String)>(sqlx::AssertSqlSafe(format!(
        "SELECT t.id, t.title FROM titles t WHERE t.id = ANY($1) AND {}",
        u.sees()
    )))
    .bind(&named)
    .fetch_all(&st.db)
    .await?
    .into_iter()
    .collect();
    let mut for_you = cards(&st.db, &u, &picks.iter().map(|p| p.id).collect::<Vec<_>>()).await?;
    if !profile.is_empty() {
        for c in &mut for_you {
            let Some(p) = picks.iter().find(|p| p.id == c.id) else { continue };
            c.reason = match &p.why {
                Why::BecauseLiked(i) => names.get(i).map(|n| lang.fill("home.liked", &[("name", n)])),
                Why::BecauseWatched(i) => names.get(i).map(|n| lang.fill("home.watched", &[("name", n)])),
                Why::Genre(g) => Some(lang.fill("why.genre", &[("name", &crate::tell::genre(g, lang).to_lowercase())])),
                Why::Person(p) => Some(lang.fill("why.person", &[("name", p)])),
                Why::Studio(s) => Some(lang.fill("why.studio", &[("name", s)])),
            };
        }
    }
    let mut spotlight = Vec::new();
    for c in for_you.iter().filter(|c| c.backdrop.is_some()).take(5) {
        if let Some(t) = target(&st.db, u.id, c.id).await? {
            spotlight.push(json!({"card": c, "target": t}));
        }
    }
    // Всё уже просмотрено — витрина не пустеет
    if spotlight.is_empty() {
        let ids: Vec<Uuid> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT t.id FROM titles t WHERE {cond} AND {open} ORDER BY t.backdrop_id IS NULL, t.added_at DESC LIMIT 3"
        )))
        .fetch_all(&st.db)
        .await?;
        for c in cards(&st.db, &u, &ids).await? {
            if let Some(t) = target(&st.db, u.id, c.id).await? {
                spotlight.push(json!({"card": c, "target": t}));
            }
        }
    }
    if for_you.len() > 3 {
        for_you.truncate(ON_SHELF);
        shelves.extend(shelf(
            "for-you",
            if profile.is_empty() { lang.say("home.start") } else { lang.say("explore.title.for-you") },
            None,
            None,
            &for_you,
        ));
    }

    let ids: Vec<Uuid> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT t.id FROM titles t WHERE {cond} AND {open} ORDER BY t.added_at DESC, t.id LIMIT {ON_SHELF}"
    )))
    .fetch_all(&st.db)
    .await?;
    shelves.extend(shelf("new", lang.say("home.new"), None, more("sort=added"), &cards(&st.db, &u, &ids).await?));
    for (id, name) in rows(&st, &u, &own.rows).await? {
        let ids: Vec<Uuid> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT t.id FROM titles t WHERE {cond} AND {open} AND EXISTS (SELECT 1 FROM title_facts r WHERE r.title_id = t.id AND $1 = ANY(r.stored_in)) ORDER BY t.added_at DESC, t.id LIMIT {ON_SHELF}"
        )))
        .bind(id)
        .fetch_all(&st.db)
        .await?;
        shelves.extend(shelf(
            &format!("library:{id}"),
            &name,
            None,
            more(&format!("library={id}&sort=added")),
            &cards(&st.db, &u, &ids).await?,
        ));
    }
    let ids: Vec<Uuid> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT t.id FROM user_titles l JOIN titles t ON t.id = l.title_id WHERE l.user_id = $1 AND l.in_list AND {cond} AND {any} ORDER BY l.listed_at DESC LIMIT {ON_SHELF}"
    )))
    .bind(u.id)
    .fetch_all(&st.db)
    .await?;
    shelves.extend(shelf("list", lang.say("home.list"), None, more("inList=true"), &cards(&st.db, &u, &ids).await?));

    // «Потому что вы смотрели…» — по последнему, что человек видел в этом разделе
    if let Some((id, _)) = recent.first() {
        let ids = fit(model.similar(*id, 60).into_iter().map(|s| s.0).filter(|i| !exclude.contains(i)).collect());
        if ids.len() > 3 {
            let name: String = sqlx::query_scalar("SELECT title FROM titles WHERE id = $1").bind(id).fetch_one(&st.db).await?;
            let title = lang.fill("explore.like", &[("name", &name)]);
            shelves.extend(shelf("because", &title, Some(lang.say("explore.because").into()), None, &cards(&st.db, &u, &ids).await?));
        }
    }
    for (id, title, reason, picks) in [
        ("gems", lang.say("explore.title.gems"), lang.say("explore.reason.gems"), model.hidden_gems(&profile, &exclude, ON_SHELF)),
        ("unexpected", lang.say("home.unexpected"), lang.say("explore.reason.unusual"), model.unexpected(&profile, &exclude, ON_SHELF)),
    ] {
        let ids = fit(picks.into_iter().map(|p| p.id).collect());
        if ids.len() > 3 {
            shelves.extend(shelf(id, title, Some(reason.into()), None, &cards(&st.db, &u, &ids).await?));
        }
    }
    let ids = fit(model.forgotten(&signals, now, ON_SHELF));
    shelves.extend(shelf(
        "forgotten",
        lang.say("home.forgotten"),
        Some(lang.say("explore.reason.again").into()),
        None,
        &cards(&st.db, &u, &ids).await?,
    ));

    let top: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT g FROM titles t, unnest(t.genres) g WHERE {cond} AND {open} GROUP BY g HAVING count(*) >= 4 ORDER BY count(*) DESC, g LIMIT 5"))).fetch_all(&st.db).await?;
    for g in top {
        let ids: Vec<Uuid> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT t.id FROM titles t WHERE {cond} AND {open} AND $1 = ANY(t.genres) ORDER BY t.rating DESC NULLS LAST, t.id LIMIT {ON_SHELF}"))).bind(&g).fetch_all(&st.db).await?;
        let encoded: String = url::form_urlencoded::byte_serialize(g.as_bytes()).collect();
        shelves.extend(shelf(
            &format!("genre-{g}"),
            &crate::tell::genre(&g, lang),
            None,
            more(&format!("genre={encoded}&sort=rating")),
            &cards(&st.db, &u, &ids).await?,
        ));
    }
    Ok(Json(
        json!({"spotlight": spotlight, "shelves": arranged(shelves, &own.sections, q.all), "recap": super::recap::invite(&st, &u, lang).await?}),
    ))
}

/// Начатое и отложенное этим человеком: всё недавнее и то из него, что есть чем продолжить. `cond` — условие на `t`.
pub(super) async fn going(st: &AppState, u: &User, cond: &str, most: usize) -> AppResult<(Vec<Recent>, Vec<Going>)> {
    let any = visible(u);
    let recent: Vec<Recent> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT w.title_id, max(w.updated_at) FROM watch_state w JOIN titles t ON t.id = w.title_id LEFT JOIN user_titles x ON x.user_id = w.user_id AND x.title_id = w.title_id
         WHERE w.user_id = $1 AND NOT coalesce(x.hidden, false) AND {cond} AND {any}
            -- Отложенное возвращается, как только его снова включили
            AND NOT coalesce(x.status IN ('completed', 'paused', 'dropped') AND w.updated_at <= x.status_at, false)
         GROUP BY w.title_id, t.id
         -- Досмотренное отсеиваем до предела: иначе сорок отметок подряд опустошили бы полку
         HAVING bool_or(w.position_ms > 0) OR (t.kind = 'series' AND EXISTS (
            SELECT 1 FROM episodes e WHERE e.title_id = t.id AND NOT EXISTS (SELECT 1 FROM watch_state s WHERE s.user_id = $1 AND s.title_id = t.id AND s.episode_id = e.id AND s.watched)
              AND EXISTS (SELECT 1 FROM file_episodes fe JOIN files f ON f.id = fe.file_id AND f.kind = 'video' AND NOT f.missing WHERE fe.episode_id = e.id)))
         ORDER BY 2 DESC LIMIT 40"
    )))
    .bind(u.id)
    .fetch_all(&st.db)
    .await?;
    let mut going = Vec::new();
    for (id, at) in &recent {
        if going.len() == most {
            break;
        }
        if let Some(t) = target(&st.db, u.id, *id).await?.filter(|t| matches!(t.state, "resume" | "next")) {
            going.push((*id, *at, t));
        }
    }
    Ok((recent, going))
}
/// Тайтл и когда его смотрели в последний раз.
pub(super) type Recent = (Uuid, DateTime<Utc>);
pub(super) type Going = (Uuid, DateTime<Utc>, Target);

/// Полки в порядке человека; каких в его списке нет — в конце, как были. Спрятанные отдаются, только если просят все.
fn arranged(mut shelves: Vec<Value>, order: &[Section], all: bool) -> Vec<Value> {
    let place = |s: &Value| order.iter().position(|o| s["id"] == o.id.as_str());
    shelves.sort_by_key(|s| place(s).unwrap_or(usize::MAX));
    shelves.retain_mut(|s| {
        let hidden = place(s).is_some_and(|i| order[i].hidden);
        if hidden {
            s["hidden"] = true.into();
        }
        all || !hidden
    });
    shelves
}

/// Медиатеки, которым человек отвёл свою полку: только открытые ему.
async fn rows(st: &AppState, u: &User, ids: &[Uuid]) -> AppResult<Vec<(Uuid, String)>> {
    let found: Vec<(Uuid, String)> =
        sqlx::query_as("SELECT id, name FROM libraries WHERE id = ANY($1) AND enabled ORDER BY array_position($1, id)")
            .bind(ids)
            .fetch_all(&st.db)
            .await?;
    Ok(found.into_iter().filter(|l| u.is_admin() || u.library_ids.as_ref().is_none_or(|o| o.contains(&l.0))).collect())
}

/// Тайтлы не из этого раздела: их советовать здесь не нужно.
async fn model_outside(st: &AppState, here: &HashSet<Uuid>) -> AppResult<Vec<Uuid>> {
    let all: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM titles").fetch_all(&st.db).await?;
    Ok(all.into_iter().filter(|i| !here.contains(i)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shelves_follow_the_person() {
        let shelves = || ["continue", "new", "gems", "genre-Драма"].map(|id| json!({"id": id})).to_vec();
        let order: Vec<Section> =
            [("gems", false), ("new", true), ("нет такой", false)].map(|(id, hidden)| Section { id: id.into(), hidden }).into();
        let ids = |v: Vec<Value>| v.iter().map(|s| s["id"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        assert_eq!(ids(arranged(shelves(), &order, false)), ["gems", "continue", "genre-Драма"]);
        let all = arranged(shelves(), &order, true);
        assert_eq!(
            (all[1]["hidden"].clone(), ids(all)),
            (json!(true), vec!["gems".into(), "new".into(), "continue".into(), "genre-Драма".into()])
        );
        assert_eq!(ids(arranged(shelves(), &[], false)), ids(shelves()));
    }
}
