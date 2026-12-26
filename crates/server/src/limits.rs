//! Пределы человека: сколько смотреть сразу, в каком качестве, сколько просить и скачивать.
//!
//! Пределы проверяет только сервер. На администраторов они не действуют, см. [`User::limits`].

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use chrono::{DateTime, Days, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::sync::OwnedMutexGuard;
use uuid::Uuid;

use crate::{
    AppState,
    auth::{User, merge},
    error::{AppError, AppResult, bad, field},
};

/// None — без предела.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Limits {
    pub streams: Option<u32>,
    pub height: Option<i32>,
    /// Перекодирование видео. Звук и субтитры почти ничего не стоят серверу и сюда не входят
    pub transcode: bool,
    pub requests_per_week: Option<u32>,
    pub auto_approve: bool,
    /// Скачано насовсем за 30 дней
    pub downloads_gb: Option<u32>,
    /// Сохранять файлы видео себе. Роли «Загрузки» это и так открыто
    pub download: bool,
    /// Свой домашний агент. Не решено — можно тем, кто сам ищет раздачи, см. [`User::may_own_agent`]
    pub own_agent: Option<bool>,
    /// Свои плагины из каталога. Не решено — см. [`User::may_own_plugins`]
    pub own_plugins: Option<bool>,
    /// Копии в приложении для просмотра без сети. None — не решали: см. [`User::can_offline`]
    pub offline: Option<bool>,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            streams: None,
            height: None,
            transcode: true,
            requests_per_week: None,
            auto_approve: false,
            downloads_gb: None,
            download: false,
            own_agent: None,
            own_plugins: None,
            offline: None,
        }
    }
}
impl Limits {
    /// Накладывает присланные поля на прежние.
    pub fn patched(&self, patch: Value) -> AppResult<Self> {
        if !patch.is_object() {
            return Err(field("limits", "пределы — это набор полей"));
        }
        let mut v = json!(self);
        merge(&mut v, patch);
        let l: Self = serde_json::from_value(v).map_err(|e| field("limits", format!("неверные пределы: {e}")))?;
        let check = |ok: bool, name: &str, message: &str| if ok { Ok(()) } else { Err(field(format!("limits.{name}"), message)) };
        check(l.streams.is_none_or(|n| n <= 50), "streams", "одновременных просмотров — не больше 50")?;
        check(l.height.is_none_or(|h| [720, 1080, 2160].contains(&h)), "height", "качество — 720, 1080 или 2160")?;
        check(l.requests_per_week.is_none_or(|n| n <= 1000), "requestsPerWeek", "заявок в неделю — не больше 1000")?;
        check(l.downloads_gb.is_none_or(|n| n <= 100_000), "downloadsGb", "загрузок — не больше 100 000 ГБ")?;
        Ok(l)
    }
}

/// Очередь к счётчику одного человека: два запроса сразу не должны пройти там, где место одно.
#[derive(Default)]
pub struct Turns(Mutex<HashMap<Uuid, Arc<tokio::sync::Mutex<()>>>>);
impl Turns {
    pub async fn take(&self, user: Uuid) -> OwnedMutexGuard<()> {
        let one = {
            let mut all = self.0.lock().unwrap_or_else(|e| e.into_inner());
            all.retain(|id, m| *id == user || Arc::strong_count(m) > 1);
            all.entry(user).or_default().clone()
        };
        one.lock_owned().await
    }
}

// ─── Заявки ───

/// Можно ли просить ещё. Зовут под [`Turns`], вместе с [`count_request`].
pub async fn request(db: &PgPool, u: &User) -> AppResult<()> {
    let Some(limit) = u.limits().requests_per_week else { return Ok(()) };
    // Место освободит заявка, которая по счёту с конца стоит на самом пределе
    let last: Option<DateTime<Utc>> = match limit {
        0 => None,
        n => {
            let edge: Option<DateTime<Utc>> = sqlx::query_scalar(
                "SELECT at FROM asked WHERE user_id = $1 AND at > now() - interval '7 days' ORDER BY at DESC OFFSET $2 LIMIT 1",
            )
            .bind(u.id)
            .bind(i64::from(n) - 1)
            .fetch_optional(db)
            .await?;
            match edge {
                None => return Ok(()),
                edge => edge,
            }
        }
    };
    let until = last.and_then(|t| t.checked_add_days(Days::new(7)));
    let message = match until {
        Some(t) => format!("заявки на эту неделю кончились ({limit} из {limit}), следующая — с {}", t.format("%d.%m.%Y")),
        None => "заявки вам закрыты".into(),
    };
    Err(AppError::Limit { code: "requests_limit", message, details: json!({"limit": limit, "until": until}) })
}
pub async fn count_request(db: &PgPool, user: Uuid, title: Uuid) -> sqlx::Result<()> {
    sqlx::query("INSERT INTO asked (user_id, title_id) VALUES ($1, $2)").bind(user).bind(title).execute(db).await?;
    Ok(())
}
/// Просьбу отозвали до ответа: она никого не заняла.
pub async fn return_request(db: &PgPool, user: Uuid, title: Uuid) -> sqlx::Result<()> {
    sqlx::query("DELETE FROM asked WHERE id = (SELECT id FROM asked WHERE user_id = $1 AND title_id = $2 ORDER BY at DESC LIMIT 1)")
        .bind(user)
        .bind(title)
        .execute(db)
        .await?;
    Ok(())
}

// ─── Загрузки ───

/// Разрешение скачать: держит очередь человека, пока загрузка не записана.
pub struct Room {
    _turn: OwnedMutexGuard<()>,
    user: Uuid,
    hash: String,
    bytes: i64,
}
/// Хватит ли человеку предела на эту раздачу. Ту же раздачу второй раз не считаем.
pub async fn download(st: &AppState, user: Uuid, hash: &str, bytes: u64) -> AppResult<Room> {
    let turn = st.turns.take(user).await;
    let u = User::load(&st.db, &[user]).await?.pop().ok_or_else(|| bad("этого человека больше нет"))?;
    let bytes = i64::try_from(bytes).unwrap_or(i64::MAX);
    if let Some(gb) = u.limits().downloads_gb {
        let used: i64 = sqlx::query_scalar(
            "SELECT coalesce(sum(bytes), 0)::bigint FROM kept WHERE user_id = $1 AND info_hash <> $2 AND at > now() - interval '30 days'",
        )
        .bind(user)
        .bind(hash)
        .fetch_one(&st.db)
        .await?;
        let limit = i64::from(gb) << 30;
        if used.saturating_add(bytes) > limit {
            let shown = |b: i64| format!("{:.1}", b as f64 / f64::from(1 << 30)).replace('.', ",");
            return Err(AppError::Limit {
                code: "downloads_limit",
                message: format!(
                    "не хватает предела загрузок: за 30 дней скачано {} из {gb} ГБ, а нужно ещё {}",
                    shown(used),
                    shown(bytes)
                ),
                details: json!({"usedBytes": used, "limitBytes": limit, "needBytes": bytes}),
            });
        }
    }
    Ok(Room { _turn: turn, user, hash: hash.into(), bytes })
}
impl Room {
    pub async fn count(self, db: &PgPool) -> sqlx::Result<()> {
        sqlx::query("INSERT INTO kept (user_id, info_hash, bytes) VALUES ($1,$2,$3) ON CONFLICT (user_id, info_hash) DO UPDATE SET bytes = $3, at = now()")
            .bind(self.user)
            .bind(self.hash)
            .bind(self.bytes)
            .execute(db)
            .await?;
        Ok(())
    }
}
/// Загрузку убрали недокачанной: в счёт идёт только то, что пришло.
pub async fn return_download(db: &PgPool, download: Uuid) -> sqlx::Result<()> {
    sqlx::query("UPDATE kept k SET bytes = d.done_bytes FROM downloads d WHERE d.id = $1 AND k.info_hash = d.info_hash AND d.keep AND NOT d.downloaded")
        .bind(download)
        .execute(db)
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_are_patched_partially() {
        let l = Limits { streams: Some(2), height: Some(1080), ..Limits::default() };
        let next = l.patched(json!({"height": null, "autoApprove": true})).unwrap();
        assert_eq!(next, Limits { streams: Some(2), auto_approve: true, ..Limits::default() });
        assert!(serde_json::from_str::<Limits>("{}").unwrap().transcode);
        for (bad, at) in
            [(json!({"height": 900}), "limits.height"), (json!({"streams": 99}), "limits.streams"), (json!({"streams": -1}), "limits")]
        {
            match l.patched(bad).unwrap_err() {
                AppError::Field { field, .. } => assert_eq!(field, at),
                e => panic!("{e:?}"),
            }
        }
    }
}
