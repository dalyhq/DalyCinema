//! Свои мемы: завести картинку или видео, озвучить, убрать. Видны автору и его друзьям, в комнате — всем, кто в ней.
//! И гифки из KLIPY: по условиям службы ищут и показывают их сами сайт и приложения, сервер лишь даёт ключ и пускает бросок.

use axum::{
    Json, Router,
    body::Body,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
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
    stickers::{self, MAX_CLIP, MAX_IMAGE, MAX_SOUND},
};

const MAX_OWN: i64 = 60;
const NAME: usize = 40;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/gifs", get(gifs))
        .route("/api/stickers", get(list))
        .route("/api/stickers/{id}", delete(remove).patch(edit))
        .route("/api/stickers/{id}/image", get(image))
        .route("/api/stickers/{id}/sound/{sound}", get(sound))
        .route("/api/stickers/{id}/clip/{clip}", get(clip))
}

/// Отдельно: песня и видео больше общего предела на запрос, а свой предел стоит в самом приёме.
pub fn uploads() -> Router<AppState> {
    Router::new().route("/api/stickers", post(add)).route("/api/stickers/{id}/sound", post(set_sound).delete(drop_sound))
}

#[derive(sqlx::FromRow)]
struct Row {
    id: Uuid,
    name: String,
    width: i32,
    height: i32,
    sound_id: Option<Uuid>,
    sound_icon: Option<String>,
    sound_color: Option<String>,
    drawing: Option<String>,
    clip_id: Option<Uuid>,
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
    /// Значок звука: смайлик и цвет. У звуков, добавленных раньше, его нет
    pub sound_icon: Option<String>,
    pub sound_color: Option<String>,
    /// Видео вместо картинки: клип службы или своё. Кадр из него — image_url: видео со звуком. Прежним приложениям остаётся немая картинка
    pub clip_url: Option<String>,
    pub width: i32,
    pub height: i32,
    pub mine: bool,
    /// Чей
    pub by: Option<String>,
}
impl Row {
    fn seen_by(self, u: Uuid) -> Sticker {
        Sticker {
            image_url: Some(match &self.drawing {
                Some(d) => format!("/stickers/{d}.png"),
                None => format!("/api/stickers/{}/image", self.id),
            }),
            sound_url: self.sound_id.map(|s| format!("/api/stickers/{}/sound/{s}", self.id)),
            sound_icon: self.sound_icon,
            sound_color: self.sound_color,
            clip_url: self.clip_id.map(|c| format!("/api/stickers/{}/clip/{c}", self.id)),
            id: self.id.to_string(),
            name: self.name,
            width: self.width,
            height: self.height,
            mine: self.user_id == u,
            by: Some(self.by),
        }
    }
}
/// Свои и друзей, впереди те, что со звуком. `$1` — чьи глаза, `$2` — только этот.
async fn rows(st: &AppState, u: Uuid, only: Option<Uuid>) -> sqlx::Result<Vec<Sticker>> {
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT s.id, s.name, s.width, s.height, s.sound_id, s.sound_icon, s.sound_color, s.drawing, s.clip_id, s.user_id, o.name AS by FROM stickers s JOIN users o ON o.id = s.user_id
         WHERE (s.user_id = $1 OR EXISTS (SELECT 1 FROM friendships f WHERE f.user_id = $1 AND f.friend_id = s.user_id AND o.blocked_at IS NULL AND NOT o.hub_closed))
           AND ($2::uuid IS NULL OR s.id = $2)
         ORDER BY s.sound_id IS NULL AND s.clip_id IS NULL, s.user_id <> $1, s.added_at DESC LIMIT 600",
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
        sound_icon: None,
        sound_color: None,
        clip_url: None,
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
    #[serde(default)]
    clip: Option<String>,
    /// Звук поверх гифки: от какого мема. Саму гифку в библиотеку не кладём — условие службы
    voice: Option<Uuid>,
}
pub async fn gif(st: &AppState, u: &User, g: Gif) -> AppResult<Option<Sticker>> {
    let side = |n: f64| (1.0..=4096.0).contains(&n).then_some(n as i32);
    let (Some(width), Some(height), true) = (
        side(g.width),
        side(g.height),
        [Some(&g.url), g.clip.as_ref()].into_iter().flatten().all(|u| from_klipy(u, &st.config.hosts.klipy)),
    ) else {
        return Ok(None);
    };
    if st.settings().await?.gif_key.is_none() {
        return Ok(None);
    }
    let voice = match g.voice.filter(|_| g.clip.is_none()) {
        Some(id) => rows(st, u.id, Some(id)).await?.pop(),
        None => None,
    };
    let name = named(&g.name);
    let sticker = Sticker {
        id: g.url.clone(),
        name,
        image_url: Some(g.url),
        sound_url: voice.as_ref().and_then(|v| v.sound_url.clone()),
        sound_icon: voice.as_ref().and_then(|v| v.sound_icon.clone()),
        sound_color: voice.and_then(|v| v.sound_color),
        clip_url: g.clip,
        width,
        height,
        mine: false,
        by: None,
    };
    Ok(Some(sticker))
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
    /// С какой миллисекунды брать видео
    #[serde(default)]
    from: u32,
}
/// Место для ещё одного. Загруженное видят остальные, а гостя завтра уже не будет.
async fn room_for_one(st: &AppState, u: &User) -> AppResult<()> {
    if u.guest {
        return Err(AppError::Forbidden("гостю свои стикеры не открыты"));
    }
    let have: i64 = sqlx::query_scalar("SELECT count(*) FROM stickers WHERE user_id = $1").bind(u.id).fetch_one(&st.db).await?;
    if have >= MAX_OWN { Err(bad("стикеров уже 60: уберите лишние")) } else { Ok(()) }
}
async fn add(State(st): State<AppState>, Viewer(u): Viewer, Query(q): Query<Named>, body: Body) -> AppResult<Json<Sticker>> {
    room_for_one(&st, &u).await?;
    st.limiter.person(u.id, "sticker", 20)?;
    let raw = whole(body, MAX_CLIP).await.ok_or_else(|| bad("видео — не больше 50 МБ"))?;
    let (p, clip) = if stickers::is_video(&raw) {
        let (still, clip) = stickers::clip(&st, &raw, q.from).await.map_err(|e| {
            tracing::info!(error = format!("{e:#}"), "cannot read a sticker clip");
            bad("не получилось прочитать видео: подойдёт mp4, mov или webm")
        })?;
        (still, Some(clip))
    } else {
        if raw.len() > MAX_IMAGE {
            return Err(bad("картинка — не больше 4 МБ"));
        }
        let p = tokio::task::spawn_blocking(move || stickers::picture(&raw)).await.map_err(anyhow::Error::from)?.map_err(|e| {
            tracing::info!(error = format!("{e:#}"), "cannot read a sticker");
            bad("подойдёт картинка png, jpg, webp или gif до 2000 точек")
        })?;
        (p, None)
    };
    let name = named(&q.name);
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO stickers (user_id, name, mime, image, width, height, clip, clip_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, CASE WHEN $7::bytea IS NOT NULL THEN gen_random_uuid() END) RETURNING id",
    )
    .bind(u.id)
    .bind(if name.is_empty() { "Мем" } else { &name })
    .bind(p.mime)
    .bind(p.data)
    .bind(p.width as i32)
    .bind(p.height as i32)
    .bind(clip)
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
fn named(raw: &str) -> String {
    raw.trim().chars().filter(|c| !c.is_control()).take(NAME).collect()
}
/// Значок видят и другие, поэтому он только из нашего набора.
#[derive(Deserialize)]
struct Icon {
    icon: Option<String>,
    color: Option<String>,
}
impl Icon {
    fn check(&self) -> AppResult<()> {
        let ok = self.icon.as_deref().is_none_or(|i| stickers::ICONS.contains(&i))
            && self.color.as_deref().is_none_or(|c| stickers::COLORS.contains(&c));
        if ok { Ok(()) } else { Err(bad("такого значка нет")) }
    }
}
#[derive(Deserialize)]
struct Cut {
    /// С какой миллисекунды брать звук
    #[serde(default)]
    from: u32,
    /// Не из тела, а как у этого звука
    like: Option<Uuid>,
    #[serde(default)]
    name: String,
    icon: Option<String>,
    color: Option<String>,
}
impl Cut {
    fn icon(&self) -> AppResult<Icon> {
        let icon = Icon { icon: self.icon.clone(), color: self.color.clone() };
        icon.check()?;
        Ok(icon)
    }
}
async fn heard(st: &AppState, body: Body, from: u32) -> AppResult<Vec<u8>> {
    let raw = whole(body, MAX_SOUND).await.ok_or_else(|| bad("звук — не больше 20 МБ"))?;
    stickers::sound(st, &raw, from).await.map_err(|e| {
        tracing::info!(error = format!("{e:#}"), "cannot read a sticker sound");
        bad("не получилось прочитать звук: подойдёт mp3, m4a, ogg, wav или видео со звуком")
    })
}
#[derive(Deserialize)]
struct Edit {
    name: Option<String>,
    #[serde(flatten)]
    icon: Icon,
}
async fn edit(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>, Json(e): Json<Edit>) -> AppResult<Json<Sticker>> {
    own(&st, &u, id).await?;
    e.icon.check()?;
    let name = e.name.as_deref().map(named).filter(|n| !n.is_empty());
    sqlx::query(
        "UPDATE stickers SET name = coalesce($2, name), sound_icon = coalesce($3, sound_icon), sound_color = coalesce($4, sound_color) WHERE id = $1",
    )
    .bind(id)
    .bind(name)
    .bind(e.icon.icon)
    .bind(e.icon.color)
    .execute(&st.db)
    .await?;
    one(&st, &u, id).await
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
/// Звук поверх картинки. Встроенный рисунок общий, поэтому со звуком он становится своим мемом.
async fn set_sound(
    State(st): State<AppState>,
    Viewer(u): Viewer,
    Path(on): Path<String>,
    Query(cut): Query<Cut>,
    body: Body,
) -> AppResult<Json<Sticker>> {
    st.limiter.person(u.id, "sticker-sound", 20)?;
    let mut icon = cut.icon()?;
    let drawing = stickers::BUILT_IN.contains(&on.as_str());
    let mut id = Uuid::nil();
    if drawing {
        room_for_one(&st, &u).await?;
    } else {
        id = Uuid::parse_str(&on).map_err(|_| AppError::NotFound)?;
        own(&st, &u, id).await?;
        let clip: bool = sqlx::query_scalar("SELECT clip_id IS NOT NULL FROM stickers WHERE id = $1").bind(id).fetch_one(&st.db).await?;
        if clip {
            return Err(bad("у видео уже есть свой звук"));
        }
    }
    let data = if let Some(like) = cut.like {
        // Чужой звук берут, только если он и так виден
        let from = rows(&st, u.id, Some(like)).await?.pop().ok_or(AppError::NotFound)?;
        icon = Icon { icon: icon.icon.or(from.sound_icon), color: icon.color.or(from.sound_color) };
        let sound: Option<Vec<u8>> = sqlx::query_scalar("SELECT sound FROM stickers WHERE id = $1").bind(like).fetch_one(&st.db).await?;
        sound.ok_or(AppError::NotFound)?
    } else {
        heard(&st, body, cut.from).await?
    };
    if drawing {
        let name = named(&cut.name);
        id = sqlx::query_scalar("INSERT INTO stickers (user_id, name, drawing, width, height) VALUES ($1, $2, $3, 512, 512) RETURNING id")
            .bind(u.id)
            .bind(if name.is_empty() { "Мем" } else { &name })
            .bind(on)
            .fetch_one(&st.db)
            .await?;
    }
    // Новый звук со старым значком сбивал бы с толку
    sqlx::query("UPDATE stickers SET sound = $2, sound_id = gen_random_uuid(), sound_icon = $3, sound_color = $4 WHERE id = $1")
        .bind(id)
        .bind(data)
        .bind(icon.icon)
        .bind(icon.color)
        .execute(&st.db)
        .await?;
    one(&st, &u, id).await
}
async fn drop_sound(State(st): State<AppState>, Viewer(u): Viewer, Path(id): Path<Uuid>) -> AppResult<Json<Sticker>> {
    own(&st, &u, id).await?;
    sqlx::query("UPDATE stickers SET sound = NULL, sound_id = NULL, sound_icon = NULL, sound_color = NULL WHERE id = $1")
        .bind(id)
        .execute(&st.db)
        .await?;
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
    let (mime, data): (String, Vec<u8>) = sqlx::query_as("SELECT mime, image FROM stickers WHERE id = $1 AND image IS NOT NULL")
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
/// Без входа: проигрыватели телефонов ключ не передают. Адрес случайный и известен тем же, кому и сам мем.
/// Safari и телефоны просят видео кусками и без них не играют.
async fn clip(State(st): State<AppState>, Path((id, clip)): Path<(Uuid, Uuid)>, headers: HeaderMap) -> AppResult<Response> {
    let data: Vec<u8> = sqlx::query_scalar("SELECT clip FROM stickers WHERE id = $1 AND clip_id = $2")
        .bind(id)
        .bind(clip)
        .fetch_optional(&st.db)
        .await?
        .ok_or(AppError::NotFound)?;
    let whole = data.len();
    let Some((from, to)) = headers.get(header::RANGE).and_then(|r| r.to_str().ok()).and_then(|r| part(r, whole)) else {
        let mut r = file("video/mp4".into(), data);
        r.headers_mut().insert(header::ACCEPT_RANGES, header::HeaderValue::from_static("bytes"));
        return Ok(r);
    };
    let mut r = file("video/mp4".into(), data[from..=to].to_vec());
    *r.status_mut() = StatusCode::PARTIAL_CONTENT;
    r.headers_mut().insert(header::ACCEPT_RANGES, header::HeaderValue::from_static("bytes"));
    let said = header::HeaderValue::from_str(&format!("bytes {from}-{to}/{whole}")).map_err(anyhow::Error::from)?;
    r.headers_mut().insert(header::CONTENT_RANGE, said);
    Ok(r)
}
/// Один кусок, оба конца включительно. Непонятное — отдаём целиком.
fn part(range: &str, whole: usize) -> Option<(usize, usize)> {
    let (a, b) = range.strip_prefix("bytes=")?.split_once('-')?;
    let (from, to) = match (a, b) {
        ("", tail) => (whole.checked_sub(tail.parse().ok()?)?, whole.checked_sub(1)?),
        (a, "") => (a.parse().ok()?, whole.checked_sub(1)?),
        (a, b) => (a.parse().ok()?, b.parse::<usize>().ok()?.min(whole.checked_sub(1)?)),
    };
    (from <= to).then_some((from, to))
}
fn file(mime: String, data: Vec<u8>) -> Response {
    ([(header::CONTENT_TYPE, mime), (header::CACHE_CONTROL, "private, max-age=31536000, immutable".into())], data).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn film_goes_in_parts() {
        assert_eq!(part("bytes=0-1", 10), Some((0, 1)));
        assert_eq!(part("bytes=4-", 10), Some((4, 9)));
        assert_eq!(part("bytes=4-99", 10), Some((4, 9)));
        assert_eq!(part("bytes=-3", 10), Some((7, 9)));
        for odd in ["bytes=10-", "bytes=5-4", "bytes=0-1,3-4", "bytes=-", "bytes=-11", "items=0-1"] {
            assert_eq!(part(odd, 10), None, "{odd}");
        }
        assert_eq!(part("bytes=0-", 0), None);
    }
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
