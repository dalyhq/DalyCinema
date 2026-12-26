//! Вход без провайдера: временный гость и местный зритель из настроек. Нужны демонстрационному серверу, по умолчанию
//! выключены. Обычные аккаунты с именем и паролем — в `accounts.rs`, но дверь у них общая: `/api/auth/local`.
//!
//! Каждое нажатие «Попробовать демо» заводит отдельного человека на сутки: просмотр и списки у гостей не общие.
//! Настоящих людей сервера гость не видит, и они не видят его.

use axum::{
    Json, Router,
    body::Bytes,
    extract::State,
    http::{HeaderMap, header},
    response::{IntoResponse, Response},
    routing::post,
};
use serde::Deserialize;
use serde_json::json;
use sqlx::{PgConnection, PgPool, types::Json as Db};
use uuid::Uuid;

use crate::{
    AppState, accounts,
    auth::{ClientIp, Settings, User, check_foreign, device_name, device_words, new_token, session_cookie},
    crypto::{random_bytes, secrets_match},
    error::{AppError, AppResult, Body, bad},
    limits::Limits,
    routes::account,
    say::{Lang, lang},
};

/// Столько часов живёт гость
const HOURS: i32 = 24;
/// Больше гостей сразу серверу ни к чему: каждый — строки в базе
const MOST: i64 = 1000;

pub fn routes() -> Router<AppState> {
    Router::new().route("/api/auth/demo", post(demo)).route("/api/auth/local", post(local))
}

/// Приложение называет себя само, у браузера спрашиваем User-Agent.
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Device {
    name: String,
    platform: String,
}
pub async fn enter(st: &AppState, user: Uuid, headers: &HeaderMap, d: &Device) -> AppResult<Response> {
    let (name, platform) = device_words(&d.name, &d.platform);
    let name = if name.is_empty() { device_name(headers) } else { name };
    let token = new_token(&st.db, user, &name, if platform.is_empty() { "web" } else { &platform }).await?;
    let cookie = session_cookie(st, token.clone()).to_string();
    Ok(([(header::SET_COOKIE, cookie)], Json(json!({"token": token}))).into_response())
}

// ─── Гость ───

async fn demo(State(st): State<AppState>, ClientIp(ip): ClientIp, headers: HeaderMap, body: Bytes) -> AppResult<Response> {
    if !st.config.demo {
        return Err(AppError::NotFound);
    }
    check_foreign(&headers, &st)?;
    st.limiter.check(ip, "demo", 10)?;
    let device: Device = if body.is_empty() {
        Device::default()
    } else {
        serde_json::from_slice(&body).map_err(|e| bad(format!("неверный JSON: {e}")))?
    };
    let id = welcome(&st, lang(&headers)).await?;
    enter(&st, id, &headers, &device).await
}

/// Заводит гостя. Списки, оценки и места просмотра он получает от образца, если тот назначен.
async fn welcome(st: &AppState, lang: Lang) -> AppResult<Uuid> {
    let mut tx = st.db.begin().await?;
    let now: i64 = sqlx::query_scalar("SELECT count(*) FROM users WHERE guest").fetch_one(&mut *tx).await?;
    if now >= MOST {
        return Err(AppError::Unavailable("гостей сейчас слишком много, попробуйте позже".into()));
    }
    let like = match &st.config.demo_like {
        Some(who) => {
            let id: Option<Uuid> = sqlx::query_scalar(
                "SELECT id FROM users WHERE NOT guest AND (lower(email) = lower($1) OR issuer = 'local' AND subject IN ($1, 'login:' || $1)) ORDER BY created_at LIMIT 1",
            )
            .bind(who)
            .fetch_optional(&mut *tx)
            .await?;
            if id.is_none() {
                tracing::warn!("nobody matches DALYCINEMA_DEMO_LIKE: guests start with empty lists");
            }
            User::load(&mut *tx, id.as_slice()).await?.pop()
        }
        None => None,
    };
    let [a, b] = random_bytes::<2>()?;
    let name = lang.fill("guest.name", &[("n", &(1000 + u16::from_be_bytes([a, b]) % 9000))]);
    // Согласия и уведомления образца гостя не касаются
    let settings = Settings {
        companions: false,
        only_own_agent: false,
        notify: crate::push::Notify::default(),
        ..like.as_ref().map(User::settings).unwrap_or_default()
    };
    let limits = Limits { requests_per_week: Some(0), own_agent: Some(false), own_plugins: Some(false), ..Limits::default() };
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO users (name, roles, guest, access_until, limits, settings, max_age, library_ids, last_seen_at)
         VALUES ($1, '{viewer}', true, now() + make_interval(hours => $2), $3, $4, $5, $6, now()) RETURNING id",
    )
    .bind(name)
    .bind(HOURS)
    .bind(Db(limits))
    .bind(Db(settings))
    .bind(like.as_ref().and_then(|l| l.max_age))
    .bind(like.as_ref().and_then(|l| l.library_ids.clone()))
    .fetch_one(&mut *tx)
    .await?;
    if let Some(l) = &like {
        copy(&mut tx, l.id, id).await?;
    }
    tx.commit().await?;
    Ok(id)
}

/// Всё, из чего складываются «Моё» и рекомендации. Журнала просмотров нет: сеансов гостя ещё не было.
async fn copy(tx: &mut PgConnection, from: Uuid, to: Uuid) -> sqlx::Result<()> {
    for sql in [
        "INSERT INTO user_titles (user_id, title_id, in_list, listed_at, liked, liked_at, prefs, hidden, status, status_at, status_by, score, score_at, score_by)
         SELECT $2, title_id, in_list, listed_at, liked, liked_at, prefs, hidden, status, status_at, status_by, score, score_at, score_by FROM user_titles WHERE user_id = $1",
        "INSERT INTO watch_state (user_id, title_id, episode_id, position_ms, duration_ms, watched, plays, updated_at)
         SELECT $2, title_id, episode_id, position_ms, duration_ms, watched, plays, updated_at FROM watch_state WHERE user_id = $1",
        "INSERT INTO favorite_episodes (user_id, episode_id, at) SELECT $2, episode_id, at FROM favorite_episodes WHERE user_id = $1",
        "INSERT INTO favorite_people (user_id, person_id, at) SELECT $2, person_id, at FROM favorite_people WHERE user_id = $1",
        "INSERT INTO feedback (user_id, source, kind, external_id, value, onboarding, at)
         SELECT $2, source, kind, external_id, value, onboarding, at FROM feedback WHERE user_id = $1",
        "INSERT INTO taste_state (user_id, muted, since, onboarded_at) SELECT $2, muted, since, onboarded_at FROM taste_state WHERE user_id = $1",
        // Общие плейлисты видны гостю и так
        "WITH own AS MATERIALIZED (SELECT id, uuidv7() AS made, title, description, created_at FROM playlists WHERE user_id = $1 AND NOT shared),
            made AS (INSERT INTO playlists (id, user_id, title, description, created_at) SELECT made, $2, title, description, created_at FROM own)
         INSERT INTO playlist_items (playlist_id, title_id, episode_id, ord) SELECT o.made, i.title_id, i.episode_id, i.ord FROM playlist_items i JOIN own o ON o.id = i.playlist_id",
    ] {
        sqlx::query(sql).bind(from).bind(to).execute(&mut *tx).await?;
    }
    Ok(())
}

/// Гость ушёл — уходит и всё его.
pub async fn sweep(st: &AppState) -> AppResult<()> {
    let gone: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM users WHERE guest AND access_until < now()").fetch_all(&st.db).await?;
    if gone.is_empty() {
        return Ok(());
    }
    let mut tx = st.db.begin().await?;
    account::erase(&mut tx, &gone).await?;
    tx.commit().await?;
    account::forget(st, &gone).await
}

// ─── Местный зритель ───

const LOCAL: &str = "INSERT INTO users (issuer, subject, name, roles) VALUES ('local', 'login:' || $1, $1, '{viewer}')
    ON CONFLICT (issuer, subject) DO UPDATE SET name = users.name RETURNING id";
async fn local_id(db: &PgPool, login: &str) -> sqlx::Result<Uuid> {
    sqlx::query_scalar(LOCAL).bind(login).fetch_one(db).await
}
pub async fn local_user(st: &AppState) -> sqlx::Result<()> {
    if let Some(l) = &st.config.local {
        local_id(&st.db, &l.login).await?;
    }
    Ok(())
}

#[derive(Deserialize)]
struct Login {
    login: String,
    password: String,
    #[serde(flatten)]
    device: Device,
}
async fn local(State(st): State<AppState>, ClientIp(ip): ClientIp, headers: HeaderMap, Body(b): Body<Login>) -> AppResult<Response> {
    let known = st.config.local.clone();
    if known.is_none() && !st.config.accounts {
        return Err(AppError::NotFound);
    }
    check_foreign(&headers, &st)?;
    st.limiter.check(ip, "local", 5)?;
    // И со всех адресов сразу: иначе перебор с тысячи адресов занял бы ещё и процессор
    st.limiter.person(Uuid::nil(), "local", 60)?;
    let own = accounts::check(&st, &b.login, b.password.clone()).await?;
    let id = match (own, known) {
        (Some(id), _) => Some(id),
        // Пароль считаем и для чужого имени: по времени ответа не узнать, угадано ли оно
        (None, Some(known)) => {
            let (hash, password) = (known.password, b.password);
            let right = tokio::task::spawn_blocking(move || hash.matches(&password)).await.map_err(anyhow::Error::from)?;
            // Свой аккаунт он мог и удалить: тогда вход заводит его заново, уже пустым
            if secrets_match(&known.login, b.login.trim()) & right { Some(local_id(&st.db, &known.login).await?) } else { None }
        }
        (None, None) => None,
    };
    let id = id.ok_or(AppError::WrongLogin(lang(&headers).say("guest.wrongLogin")))?;
    enter(&st, id, &headers, &b.device).await
}
