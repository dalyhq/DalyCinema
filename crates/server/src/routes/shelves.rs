//! Свои полки человека: отбор каталога с названием. Наполняются при каждом показе, поэтому новое появляется само.

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, Uri},
    routing::{get, patch, put},
};
use futures_util::{StreamExt, TryStreamExt, stream};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{
    catalog::cards,
    explore,
    filters::{self, ListQuery},
};
use crate::{
    AppState,
    auth::{User, Viewer},
    error::{AppError, AppResult, Body, field},
    say::{Lang, lang},
};

const LIMIT: i64 = 20;
const ON_SHELF: usize = 20;
/// Отобранное нами редеет («не смотрел», доступ): столько страниц провайдера просмотрим, чтобы полка не вышла куцей
const PAGES: i64 = 3;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/shelves", get(list).post(create))
        .route("/api/shelves/rows", get(rows))
        .route("/api/shelves/order", put(order))
        .route("/api/shelves/{id}", patch(edit).delete(remove))
}

#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
struct Own {
    id: Uuid,
    title: String,
    section: String,
    source: String,
    query: String,
    home: bool,
}
const FIELDS: &str = "id, title, section, source, query, home";

async fn own(st: &AppState, u: &User) -> sqlx::Result<Vec<Own>> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT {FIELDS} FROM shelves WHERE user_id = $1 ORDER BY ord, id")))
        .bind(u.id)
        .fetch_all(&st.db)
        .await
}

fn name(title: &str) -> AppResult<String> {
    let title: String = title.trim().chars().take(60).collect();
    if title.is_empty() { Err(field("title", "нужно название")) } else { Ok(title) }
}

/// Что можно запомнить. Раздел, поиск и страница сюда не входят: раздел у полки свой.
const SERVER: [&str; 24] = [
    "genres",
    "withoutGenres",
    "studios",
    "countries",
    "tags",
    "ageRatings",
    "yearFrom",
    "yearTo",
    "minutesFrom",
    "minutesTo",
    "minRating",
    "resolution",
    "hdr",
    "audioLang",
    "dub",
    "dubbed",
    "subLang",
    "status",
    "liked",
    "unplayed",
    "inProgress",
    "watched",
    "library",
    "letter",
];
const ALL: [&str; 11] =
    ["genres", "withoutGenres", "yearFrom", "yearTo", "minutesFrom", "minutesTo", "minRating", "country", "status", "unseen", "studio"];

/// Запрос в одном и том же виде: только известное, без пустого, пробел — `%20`, чтобы его поняли все клиенты.
fn tidy(source: &str, query: &str) -> AppResult<String> {
    let known: &[&str] = if source == "all" { &ALL } else { &SERVER };
    let (mut out, mut chosen) = (url::form_urlencoded::Serializer::new(String::new()), false);
    for (k, v) in url::form_urlencoded::parse(query.trim_start_matches('?').as_bytes()) {
        let how = matches!(&*k, "sort" | "order");
        if !v.is_empty() && (how || known.contains(&&*k)) {
            chosen |= !how;
            out.append_pair(&k, &v);
        }
    }
    let out = out.finish().replace('+', "%20");
    match (chosen, out.len()) {
        (false, _) => Err(field("query", "сначала выберите хотя бы один фильтр")),
        (_, 4001..) => Err(field("query", "слишком длинный отбор")),
        _ => Ok(out),
    }
}
fn parse<T: DeserializeOwned>(query: &str) -> AppResult<T> {
    let wrong = || field("query", "отбор не читается");
    let uri: Uri = format!("/?{query}").parse().map_err(|_| wrong())?;
    Ok(Query::<T>::try_from_uri(&uri).map_err(|_| wrong())?.0)
}
impl Own {
    fn on_server(&self) -> AppResult<ListQuery> {
        Ok(ListQuery {
            kind: match self.section.as_str() {
                "movies" => Some("movie".into()),
                "series" => Some("series".into()),
                _ => None,
            },
            anime: Some(self.section == "anime"),
            ..parse(&self.query)?
        })
    }
    fn everywhere(&self) -> AppResult<explore::Page> {
        let mut q: explore::Page = parse(&self.query)?;
        q.section = Some(self.section.clone());
        Ok(q)
    }
    fn check(&self, u: &User) -> AppResult<()> {
        if self.source == "all" { self.everywhere()?.check() } else { filters::check(&self.on_server()?, u) }
    }

    /// Что на полке сейчас и есть ли дальше.
    async fn items(&self, st: &AppState, u: &User, lang: Lang) -> AppResult<(Vec<Value>, bool)> {
        if self.source == "server" {
            let mut ids = filters::found(&st.db, u, &self.on_server()?, 0, ON_SHELF as i64 + 1).await?;
            let more = ids.len() > ON_SHELF;
            ids.truncate(ON_SHELF);
            return Ok((cards(&st.db, u, &ids).await?.iter().map(|c| json!(c)).collect(), more));
        }
        let mut q = self.everywhere()?;
        let mut all: Vec<Value> = Vec::new();
        for page in 1..=PAGES {
            q.page = Some(page);
            let p = explore::open(st, u, "all", &q, lang).await?;
            // Список провайдера сдвигается между страницами, и тайтл приходит дважды
            let same = |a: &Value, b: &Value| ["provider", "kind", "id"].iter().all(|k| a[k] == b[k]);
            for i in p.items {
                if !all.iter().any(|a| same(a, &i)) {
                    all.push(i);
                }
            }
            if all.len() >= ON_SHELF || page >= p.pages {
                let more = all.len() > ON_SHELF || page < p.pages;
                all.truncate(ON_SHELF);
                return Ok((all, more));
            }
        }
        Ok((all, true))
    }
}

async fn list(State(st): State<AppState>, Viewer(u): Viewer) -> AppResult<Json<Vec<Own>>> {
    Ok(Json(own(&st, &u).await?))
}

#[derive(Deserialize)]
struct Where {
    /// home или раздел
    on: String,
}
async fn rows(State(st): State<AppState>, Viewer(u): Viewer, Query(q): Query<Where>, headers: HeaderMap) -> AppResult<Json<Vec<Value>>> {
    let lang = lang(&headers);
    let mine = own(&st, &u).await?.into_iter().filter(|s| if q.on == "home" { s.home } else { s.section == q.on });
    // Полок до двадцати: сразу все заняли бы все соединения с базой
    let rows = stream::iter(mine.map(|s| {
        let (st, u) = (&st, &u);
        async move {
            // Сломанная полка не прячет остальные
            let (items, more) = s.items(st, u, lang).await.unwrap_or_else(|e| {
                tracing::warn!(shelf = %s.id, error = %e, "cannot fill a shelf");
                (vec![], false)
            });
            Ok::<_, AppError>(json!({"shelf": s, "items": items, "more": more}))
        }
    }))
    .buffered(4);
    Ok(Json(rows.try_collect().await?))
}

#[derive(Deserialize)]
struct New {
    title: String,
    section: String,
    source: String,
    query: String,
    #[serde(default)]
    home: bool,
}
async fn create(State(st): State<AppState>, Viewer(u): Viewer, Body(b): Body<New>) -> AppResult<Json<Own>> {
    if !matches!(b.section.as_str(), "movies" | "series" | "anime") {
        return Err(field("section", "раздел — movies, series или anime"));
    }
    if !matches!(b.source.as_str(), "all" | "server") {
        return Err(field("source", "откуда — all или server"));
    }
    let new = Own {
        id: Uuid::nil(),
        title: name(&b.title)?,
        query: tidy(&b.source, &b.query)?,
        section: b.section,
        source: b.source,
        home: b.home,
    };
    new.check(&u)?;
    let mut tx = st.db.begin().await?;
    // Замок на человеке: два запроса разом предел не перешагнут
    sqlx::query("SELECT 1 FROM users WHERE id = $1 FOR UPDATE").bind(u.id).execute(&mut *tx).await?;
    let (have, last): (i64, i32) =
        sqlx::query_as("SELECT count(*), coalesce(max(ord), 0) FROM shelves WHERE user_id = $1").bind(u.id).fetch_one(&mut *tx).await?;
    if have >= LIMIT {
        return Err(field("title", format!("своих полок может быть не больше {LIMIT}: удалите лишнюю")));
    }
    let made = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "INSERT INTO shelves (user_id, title, section, source, query, home, ord) VALUES ($1,$2,$3,$4,$5,$6,$7) RETURNING {FIELDS}"
    )))
    .bind(u.id)
    .bind(new.title)
    .bind(new.section)
    .bind(new.source)
    .bind(new.query)
    .bind(new.home)
    .bind(last + 1)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(made))
}

#[derive(Deserialize)]
struct Patch {
    title: Option<String>,
    query: Option<String>,
    home: Option<bool>,
}
async fn edit(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>, Body(b): Body<Patch>) -> AppResult<Json<Own>> {
    let mut s = own(&st, &u).await?.into_iter().find(|s| s.id == id).ok_or(AppError::NotFound)?;
    if let Some(q) = b.query {
        s.query = tidy(&s.source, &q)?;
        s.check(&u)?;
    }
    let title = b.title.as_deref().map(name).transpose()?;
    let saved = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "UPDATE shelves SET title = coalesce($3, title), query = $4, home = coalesce($5, home) WHERE id = $1 AND user_id = $2 RETURNING {FIELDS}"
    )))
    .bind(id)
    .bind(u.id)
    .bind(title)
    .bind(s.query)
    .bind(b.home)
    .fetch_one(&st.db)
    .await?;
    Ok(Json(saved))
}
async fn remove(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    let gone = sqlx::query("DELETE FROM shelves WHERE id = $1 AND user_id = $2").bind(id).bind(u.id).execute(&st.db).await?;
    if gone.rows_affected() == 0 { Err(AppError::NotFound) } else { Ok(StatusCode::NO_CONTENT) }
}

#[derive(Deserialize)]
struct Order {
    ids: Vec<Uuid>,
}
/// Чего в списке нет, остаётся в конце в прежнем порядке.
async fn order(State(st): State<AppState>, Viewer(u): Viewer, Body(b): Body<Order>) -> AppResult<StatusCode> {
    sqlx::query(
        "UPDATE shelves s SET ord = n.n FROM (
            SELECT id, row_number() OVER (ORDER BY array_position($2::uuid[], id) NULLS LAST, ord, id) AS n FROM shelves WHERE user_id = $1) n
         WHERE s.id = n.id",
    )
    .bind(u.id)
    .bind(b.ids)
    .execute(&st.db)
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_is_kept_clean() {
        let q = tidy("server", "?genres=Боевик и Приключения,Драма&page=3&kind=movie&hdr=&sort=rating").unwrap();
        assert!(q.starts_with("genres=%D0") && q.contains("%20%D0%B8%20") && q.ends_with("&sort=rating") && !q.contains("kind"), "{q}");
        assert_eq!(parse::<ListQuery>(&q).unwrap().genres.as_deref(), Some("Боевик и Приключения,Драма"));
        assert!(tidy("all", "sort=rating").is_err());
        // Озвучку поставщик описаний не знает
        assert!(tidy("all", "dubbed=true").is_err());
        assert!(parse::<explore::Page>("yearFrom=давно").is_err());
    }
}
