//! Свои стикеры: завести, озвучить, убрать. Видны автору и его друзьям, в комнате — всем, кто в ней.
//! И гифки из KLIPY: по условиям службы ищут и показывают их сами сайт и приложения, сервер лишь даёт ключ и пускает бросок.

use axum::{
    Json, Router,
    body::{Body, Bytes},
    extract::{DefaultBodyLimit, Path, Query, State, rejection::BytesRejection},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::{delete, get, post},
};
use futures_util::StreamExt;
use ring::hmac;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    AppState,
    auth::{User, Viewer},
    config::KLIPY,
    error::{AppError, AppResult, bad},
    stickers::{self, MAX_IMAGE, MAX_SOUND},
};

const MAX_OWN: i64 = 60;
const NAME: usize = 40;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/gifs", get(gifs))
        .route("/api/stickers", get(list).post(add).layer(DefaultBodyLimit::max(MAX_IMAGE)))
        .route("/api/stickers/{id}", delete(remove))
        .route("/api/stickers/{id}/image", get(image))
        .route("/api/stickers/{id}/sound/{sound}", get(sound))
}

/// Отдельно: песня больше общего предела на запрос, а свой предел стоит в самом приёме.
pub fn sounds() -> Router<AppState> {
    Router::new().route("/api/stickers/{id}/sound", post(set_sound).delete(drop_sound))
}

#[derive(sqlx::FromRow)]
struct Row {
    id: Uuid,
    name: String,
    width: i32,
    height: i32,
    sound_id: Option<Uuid>,
    user_id: Uuid,
    by: String,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sticker {
    pub id: String,
    pub name: String,
    pub image_url: Option<String>,
    pub sound_url: Option<String>,
    pub width: i32,
    pub height: i32,
    pub mine: bool,
    /// Чей
    pub by: Option<String>,
}
impl Row {
    fn seen_by(self, u: Uuid) -> Sticker {
        Sticker {
            image_url: Some(format!("/api/stickers/{}/image", self.id)),
            sound_url: self.sound_id.map(|s| format!("/api/stickers/{}/sound/{s}", self.id)),
            id: self.id.to_string(),
            name: self.name,
            width: self.width,
            height: self.height,
            mine: self.user_id == u,
            by: Some(self.by),
        }
    }
}
/// Свои и друзей. `$1` — чьи глаза, `$2` — только этот.
async fn rows(st: &AppState, u: Uuid, only: Option<Uuid>) -> sqlx::Result<Vec<Sticker>> {
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT s.id, s.name, s.width, s.height, s.sound_id, s.user_id, o.name AS by FROM stickers s JOIN users o ON o.id = s.user_id
         WHERE (s.user_id = $1 OR EXISTS (SELECT 1 FROM friendships f WHERE f.user_id = $1 AND f.friend_id = s.user_id AND o.blocked_at IS NULL))
           AND ($2::uuid IS NULL OR s.id = $2)
         ORDER BY s.user_id <> $1, s.added_at DESC LIMIT 300",
    )
    .bind(u)
    .bind(only)
    .fetch_all(&st.db)
    .await?;
    Ok(rows.into_iter().map(|r| r.seen_by(u)).collect())
}
/// Стикер, который этот человек вправе бросить: встроенный, эмодзи, свой или друга.
pub async fn known(st: &AppState, u: &User, id: &str) -> AppResult<Option<Sticker>> {
    if let Ok(own) = Uuid::parse_str(id) {
        return Ok(rows(st, u.id, Some(own)).await?.pop().map(|s| Sticker { mine: false, ..s }));
    }
    let built_in = stickers::BUILT_IN.contains(&id);
    Ok((built_in || stickers::EMOJI.contains(&id)).then(|| Sticker {
        id: id.into(),
        name: String::new(),
        image_url: built_in.then(|| format!("/stickers/{id}.png")),
        sound_url: None,
        width: 512,
        height: 512,
        mine: false,
        by: None,
    }))
}

/// Где искать гифки; ключа нет — null. Служба узнаёт человека по постоянной метке, по которой его самого не найти.
async fn gifs(State(st): State<AppState>, Viewer(u): Viewer) -> AppResult<Json<Value>> {
    let Some(key) = st.settings().await?.gif_key else { return Ok(Json(Value::Null)) };
    let mark = hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, &st.config.secret_key), format!("gifs:{}", u.id).as_bytes());
    Ok(Json(json!({
        "api": format!("{}/api/v1/{key}", st.config.hosts.klipy),
        "who": hex::encode(&mark.as_ref()[..16]),
        // Кому открыто не всё кино и кого сервер не знает, тому и гифки строже
        "filter": if u.guest || u.age_limit().is_some() { "high" } else { "medium" },
    })))
}
/// Гифка в руке у бросившего. Прислать можно что угодно, поэтому наружу идут только адреса самой службы.
#[derive(Deserialize)]
pub struct Gif {
    url: String,
    #[serde(default)]
    name: String,
    width: f64,
    height: f64,
}
pub async fn gif(st: &AppState, g: Gif) -> AppResult<Option<Sticker>> {
    let side = |n: f64| (1.0..=4096.0).contains(&n).then_some(n as i32);
    let (Some(width), Some(height), true) = (side(g.width), side(g.height), from_klipy(&g.url, &st.config.hosts.klipy)) else {
        return Ok(None);
    };
    if st.settings().await?.gif_key.is_none() {
        return Ok(None);
    }
    let name = g.name.trim().chars().filter(|c| !c.is_control()).take(NAME).collect();
    Ok(Some(Sticker { id: g.url.clone(), name, image_url: Some(g.url), sound_url: None, width, height, mine: false, by: None }))
}
fn from_klipy(raw: &str, api: &str) -> bool {
    let (Ok(u), true) = (url::Url::parse(raw), raw.len() <= 500) else { return false };
    // В проверках служба своя, и картинки лежат у неё же
    if api != KLIPY {
        return url::Url::parse(api).is_ok_and(|a| a.origin() == u.origin());
    }
    let ours = |h: &str| {
        h.strip_prefix("static").and_then(|h| h.strip_suffix(".klipy.com")).is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit()))
    };
    u.scheme() == "https" && u.port().is_none() && u.username().is_empty() && u.password().is_none() && u.host_str().is_some_and(ours)
}

async fn list(State(st): State<AppState>, Viewer(u): Viewer) -> AppResult<Json<Vec<Sticker>>> {
    Ok(Json(rows(&st, u.id, None).await?))
}

#[derive(Deserialize)]
struct Named {
    #[serde(default)]
    name: String,
}
async fn add(
    State(st): State<AppState>,
    Viewer(u): Viewer,
    Query(q): Query<Named>,
    raw: Result<Bytes, BytesRejection>,
) -> AppResult<Json<Sticker>> {
    // Загруженное видят остальные, а гостя завтра уже не будет
    if u.guest {
        return Err(AppError::Forbidden("гостю свои стикеры не открыты"));
    }
    st.limiter.person(u.id, "sticker", 20)?;
    let raw = raw.map_err(|_| bad("картинка — не больше 4 МБ"))?;
    let have: i64 = sqlx::query_scalar("SELECT count(*) FROM stickers WHERE user_id = $1").bind(u.id).fetch_one(&st.db).await?;
    if have >= MAX_OWN {
        return Err(bad("стикеров уже 60: уберите лишние"));
    }
    let p = tokio::task::spawn_blocking(move || stickers::picture(&raw)).await.map_err(anyhow::Error::from)?.map_err(|e| {
        tracing::info!(error = format!("{e:#}"), "cannot read a sticker");
        bad("подойдёт картинка png, jpg, webp или gif до 2000 точек")
    })?;
    let name: String = q.name.trim().chars().filter(|c| !c.is_control()).take(NAME).collect();
    let id: Uuid =
        sqlx::query_scalar("INSERT INTO stickers (user_id, name, mime, image, width, height) VALUES ($1, $2, $3, $4, $5, $6) RETURNING id")
            .bind(u.id)
            .bind(if name.is_empty() { "Мем" } else { &name })
            .bind(p.mime)
            .bind(p.data)
            .bind(p.width as i32)
            .bind(p.height as i32)
            .fetch_one(&st.db)
            .await?;
    one(&st, &u, id).await
}
async fn one(st: &AppState, u: &User, id: Uuid) -> AppResult<Json<Sticker>> {
    Ok(Json(rows(st, u.id, Some(id)).await?.pop().ok_or(AppError::NotFound)?))
}

async fn own(st: &AppState, u: &User, id: Uuid) -> AppResult<()> {
    let mine: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM stickers WHERE id = $1 AND user_id = $2").bind(id).bind(u.id).fetch_optional(&st.db).await?;
    mine.map(|_| ()).ok_or(AppError::NotFound)
}
#[derive(Deserialize)]
struct Cut {
    /// С какой миллисекунды брать звук
    #[serde(default)]
    from: u32,
}
/// Лишнее дочитываем и выбрасываем: оборви мы приём, человек увидел бы не отказ, а «нет связи».
async fn whole(body: Body, max: usize) -> Option<Vec<u8>> {
    let (mut data, mut seen, mut parts) = (Vec::new(), 0, body.into_data_stream());
    while let Some(part) = parts.next().await {
        let part = part.ok()?;
        seen += part.len();
        if seen > max * 10 {
            return None;
        }
        if seen <= max {
            data.extend_from_slice(&part);
        } else {
            data = Vec::new();
        }
    }
    (seen <= max).then_some(data)
}
async fn set_sound(
    State(st): State<AppState>,
    Viewer(u): Viewer,
    Path(id): Path<Uuid>,
    Query(cut): Query<Cut>,
    body: Body,
) -> AppResult<Json<Sticker>> {
    st.limiter.person(u.id, "sticker-sound", 20)?;
    own(&st, &u, id).await?;
    let raw = whole(body, MAX_SOUND).await.ok_or_else(|| bad("звук — не больше 20 МБ"))?;
    let data = stickers::sound(&st, &raw, cut.from).await.map_err(|e| {
        tracing::info!(error = format!("{e:#}"), "cannot read a sticker sound");
        bad("не получилось прочитать звук: подойдёт mp3, m4a, ogg, wav или видео со звуком")
    })?;
    sqlx::query("UPDATE stickers SET sound = $2, sound_id = gen_random_uuid() WHERE id = $1").bind(id).bind(data).execute(&st.db).await?;
    one(&st, &u, id).await
}
async fn drop_sound(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>) -> AppResult<Json<Sticker>> {
    own(&st, &u, id).await?;
    sqlx::query("UPDATE stickers SET sound = NULL, sound_id = NULL WHERE id = $1").bind(id).execute(&st.db).await?;
    one(&st, &u, id).await
}
/// Убирает автор, а чужое неуместное — администратор.
async fn remove(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    let gone = sqlx::query("DELETE FROM stickers WHERE id = $1 AND (user_id = $2 OR $3)")
        .bind(id)
        .bind(u.id)
        .bind(u.is_admin())
        .execute(&st.db)
        .await?;
    if gone.rows_affected() == 0 { Err(AppError::NotFound) } else { Ok(StatusCode::NO_CONTENT) }
}

/// Адрес случайный, а узнать его можно только от автора, друга или в комнате.
async fn image(State(st): State<AppState>, Viewer(_): Viewer, Path(id): Path<Uuid>) -> AppResult<Response> {
    let (mime, data): (String, Vec<u8>) = sqlx::query_as("SELECT mime, image FROM stickers WHERE id = $1")
        .bind(id)
        .fetch_optional(&st.db)
        .await?
        .ok_or(AppError::NotFound)?;
    Ok(file(mime, data))
}
async fn sound(State(st): State<AppState>, Viewer(_): Viewer, Path((id, sound)): Path<(Uuid, Uuid)>) -> AppResult<Response> {
    let data: Vec<u8> = sqlx::query_scalar("SELECT sound FROM stickers WHERE id = $1 AND sound_id = $2")
        .bind(id)
        .bind(sound)
        .fetch_optional(&st.db)
        .await?
        .ok_or(AppError::NotFound)?;
    Ok(file("audio/mp4".into(), data))
}
fn file(mime: String, data: Vec<u8>) -> Response {
    ([(header::CONTENT_TYPE, mime), (header::CACHE_CONTROL, "private, max-age=31536000, immutable".into())], data).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_klipy_pictures_fly() {
        let ok = |u: &str| from_klipy(u, KLIPY);
        assert!(ok("https://static.klipy.com/ii/a/b/c.webp") && ok("https://static2.klipy.com/x.gif"));
        for bad in [
            "http://static.klipy.com/x.gif",
            "https://static.klipy.com.evil.example/x.gif",
            "https://evil.example/static.klipy.com/x.gif",
            "https://static.klipy.com@evil.example/x.gif",
            "https://a@static.klipy.com/x.gif",
            "https://static.klipy.com:8443/x.gif",
            "https://staticx.klipy.com/x.gif",
            "https://api.klipy.com/x.gif",
            "javascript:alert(1)",
            "/api/me",
        ] {
            assert!(!ok(bad), "{bad}");
        }
        assert!(!ok(&format!("https://static.klipy.com/{}", "a".repeat(500))));
        assert!(
            from_klipy("http://127.0.0.1:9000/x.gif", "http://127.0.0.1:9000")
                && !from_klipy("http://127.0.0.1:9001/x.gif", "http://127.0.0.1:9000")
        );
    }
}
