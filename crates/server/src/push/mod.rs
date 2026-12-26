//! Уведомления на телефон и компьютер, когда сайт и приложение закрыты.
//!
//! Источник один — таблица `notifications`: всё, что в неё попало, уходит в очередь на каждое устройство человека.
//! Очередь лежит в базе, поэтому перезапуск ничего не теряет и не повторяет. Можно ли слать — прочитано ли, виден ли
//! тайтл, не тихие ли часы — решается в последний момент, перед самой отправкой.

pub mod apple;
pub mod web;

use std::time::Duration;

use anyhow::Context;
use aws_lc_rs::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair};
use chrono::{DateTime, NaiveTime, TimeDelta, Utc};
use reqwest::{
    StatusCode,
    header::{self, HeaderMap},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::{
    sync::OnceCell,
    task::{JoinHandle, JoinSet},
};
use uuid::Uuid;

use crate::{
    AppState,
    auth::User,
    crypto::{b64, b64_decode, sha256},
    error::{AppError, AppResult, field},
    notices::Kind,
    routes::notifications,
    say::Lang,
    secrets,
};

const TIMEOUT: Duration = Duration::from_secs(10);
/// Сколько уходит одновременно: молчащая служба не должна держать остальных
const AT_ONCE: usize = 32;
/// На столько письмо занято тем, кто его отправляет
const TAKEN: Duration = Duration::from_secs(60);
const TRIES: i32 = 6;
/// Дольше уведомление устройству не нужно; приглашение в комнату устаревает быстрее
const DAY: Duration = Duration::from_secs(24 * 3600);
const INVITE: Duration = Duration::from_secs(30 * 60);
/// Часы могут перевести, а настройки — поменять: чаще этого очередь всё равно проверяется
const IDLE: Duration = Duration::from_secs(60);

// ─── Настройки человека ───

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Notify {
    /// Виды, о которых на устройства не сообщать. Новый вид, пока его не выключили, приходит
    pub off: Vec<String>,
    pub quiet: Option<Quiet>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Quiet {
    /// «23:00»
    pub from: String,
    pub to: String,
    /// Часовой пояс человека: «Europe/Kyiv»
    #[serde(default)]
    pub zone: String,
    /// Минут к востоку от Гринвича: на случай, если такого пояса база не знает
    #[serde(default)]
    pub offset: i32,
}
fn clock(s: &str) -> Option<NaiveTime> {
    NaiveTime::parse_from_str(s, "%H:%M").ok()
}
impl Notify {
    pub fn validate(&self) -> AppResult<()> {
        if self.off.len() > 40 || self.off.iter().any(|k| k.len() > 20) {
            return Err(field("notify.off", "неизвестный вид уведомлений"));
        }
        let Some(q) = &self.quiet else { return Ok(()) };
        if clock(&q.from).is_none() || clock(&q.to).is_none() {
            return Err(field("notify.quiet", "время — как 23:00"));
        }
        let zone = q.zone.len() <= 60 && q.zone.bytes().all(|b| b.is_ascii_alphanumeric() || b"/_+-".contains(&b));
        if !zone || q.offset.abs() > 14 * 60 {
            return Err(field("notify.quiet", "неизвестный часовой пояс"));
        }
        Ok(())
    }
    fn wants(&self, kind: Kind) -> bool {
        json!(kind).as_str().is_none_or(|k| !self.off.iter().any(|o| o == k))
    }
}
impl Quiet {
    /// Сколько ещё молчать, если на часах человека `now`.
    fn left(&self, now: NaiveTime) -> Option<TimeDelta> {
        let (from, to) = (clock(&self.from)?, clock(&self.to)?);
        let inside = if from <= to { from <= now && now < to } else { now >= from || now < to };
        // Разность времён суток chrono считает по кругу
        inside.then(|| to.signed_duration_since(now)).map(|d| if d < TimeDelta::zero() { d + TimeDelta::days(1) } else { d })
    }
    async fn now(&self, db: &PgPool) -> NaiveTime {
        // Пояса и перевод часов знает Postgres
        let known = sqlx::query_scalar("SELECT (now() AT TIME ZONE $1)::time").bind(&self.zone).fetch_one(db).await;
        known.unwrap_or_else(|_| (Utc::now() + TimeDelta::minutes(self.offset.into())).time())
    }
}

// ─── Ключи сервера ───

#[derive(Default)]
pub struct Push {
    own: OnceCell<EcdsaKeyPair>,
    pub signature: apple::Signature,
}

/// Подпись JWT ключом P-256.
fn jwt(key: &EcdsaKeyPair, head: &Value, claims: &Value) -> anyhow::Result<String> {
    let text = format!("{}.{}", b64(head.to_string()), b64(claims.to_string()));
    let signed = key.sign(&aws_lc_rs::rand::SystemRandom::new(), text.as_bytes()).ok().context("cannot sign")?;
    Ok(format!("{text}.{}", b64(signed)))
}

const VAPID: &str = "push:vapid";
const APPLE: &str = "push:apple";

/// Ключ, по которому браузер узнаёт этот сервер. Создаётся один раз.
pub async fn own_key(st: &AppState) -> anyhow::Result<&EcdsaKeyPair> {
    st.push
        .own
        .get_or_try_init(|| async {
            let read = |text: &str| EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &b64_decode(text)?).ok();
            let mut tx = st.db.begin().await?;
            let kept: Option<String> =
                sqlx::query_scalar("SELECT secret FROM push_keys WHERE name = 'vapid'").fetch_optional(&mut *tx).await?;
            if let Some(key) = kept.and_then(|s| read(&st.vault.open(VAPID, &s)?)) {
                return Ok(key);
            }
            let new = EcdsaKeyPair::generate(&ECDSA_P256_SHA256_FIXED_SIGNING).ok().context("cannot make a key")?;
            let text = b64(new.to_pkcs8v1().ok().context("cannot store the key")?);
            sqlx::query("INSERT INTO push_keys (name, secret) VALUES ('vapid', $1) ON CONFLICT (name) DO UPDATE SET secret = $1")
                .bind(st.vault.seal(VAPID, &text)?)
                .execute(&mut *tx)
                .await?;
            // Ключ сервера сменился: прежние подписки связаны со старым, да и адреса их уже не расшифровать
            sqlx::query("DELETE FROM push_devices").execute(&mut *tx).await?;
            tx.commit().await?;
            Ok(new)
        })
        .await
}

pub async fn apple_key(st: &AppState) -> sqlx::Result<Option<apple::Key>> {
    let row: Option<(String, String, String)> =
        sqlx::query_as("SELECT secret, key_id, team_id FROM push_keys WHERE name = 'apple'").fetch_optional(&st.db).await?;
    Ok(row.and_then(|(sealed, id, team)| Some(apple::Key { pem: st.vault.open(APPLE, &sealed)?, id, team })))
}
pub async fn set_apple_key(st: &AppState, key: &apple::Key) -> AppResult<()> {
    key.check()?;
    sqlx::query(
        "INSERT INTO push_keys (name, secret, key_id, team_id) VALUES ('apple', $1, $2, $3)
         ON CONFLICT (name) DO UPDATE SET secret = $1, key_id = $2, team_id = $3, last_error = NULL",
    )
    .bind(st.vault.seal(APPLE, &key.pem)?)
    .bind(&key.id)
    .bind(&key.team)
    .execute(&st.db)
    .await?;
    st.push.signature.forget();
    Ok(())
}

/// Человек поменял настройки: отложенное до утра, возможно, уже можно слать.
pub async fn reconsider(st: &AppState, user: Uuid) -> sqlx::Result<()> {
    sqlx::query("UPDATE push_queue q SET next_at = now() FROM sessions s WHERE s.id = q.session_id AND s.user_id = $1 AND q.tries = 0")
        .bind(user)
        .execute(&st.db)
        .await?;
    st.live.poke();
    Ok(())
}

// ─── Устройства ───

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Address {
    Web(web::Subscription),
    Apple(apple::Phone),
}
impl Address {
    pub fn check(&self, st: &AppState) -> AppResult<()> {
        match self {
            Self::Web(s) => s.check(st.config.push_home),
            Self::Apple(p) => p.check(),
        }
    }
    fn seal(&self, st: &AppState, login: Uuid) -> anyhow::Result<String> {
        st.vault.seal(&secrets::place("push", login, "address"), &serde_json::to_string(self)?)
    }
}

/// Запоминает устройство этого входа. `renew` — только обновить: убранное с другого устройства само не вернётся.
pub async fn join(st: &AppState, u: &User, to: &Address, lang: Lang, renew: bool) -> AppResult<()> {
    to.check(st)?;
    let (kind, own) = match to {
        Address::Web(s) => ("web", &s.endpoint),
        Address::Apple(p) => ("apple", &p.token),
    };
    let (hash, address) = (sha256(own).to_vec(), to.seal(st, u.session_id)?);
    let mut tx = st.db.begin().await?;
    if renew {
        sqlx::query("SELECT 1 FROM push_devices WHERE session_id = $1").bind(u.session_id).fetch_one(&mut *tx).await?;
    }
    // В этом браузере раньше вошли иначе
    sqlx::query("DELETE FROM push_devices WHERE hash = $1 AND session_id <> $2").bind(&hash).bind(u.session_id).execute(&mut *tx).await?;
    sqlx::query(
        "INSERT INTO push_devices (session_id, kind, address, hash, lang) VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT (session_id) DO UPDATE SET kind = $2, address = $3, hash = $4, lang = $5, last_error = NULL",
    )
    .bind(u.session_id)
    .bind(kind)
    .bind(address)
    .bind(hash)
    .bind(lang.code())
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

// ─── Отправка ───

#[derive(Default, Serialize)]
pub struct Body {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub text: String,
    /// Страница сайта
    pub href: String,
    pub image: Option<String>,
}
pub struct Letter {
    /// Повтор и дополнение заменяют прежнее уведомление, а не встают рядом
    topic: Uuid,
    ttl: Duration,
    urgent: bool,
    body: Body,
}
pub enum Sent {
    Done,
    /// Устройства больше нет
    Gone,
    /// Повторять бесполезно
    Refused(String),
    /// Дело в ключе сервера, а не в устройстве
    Denied(String),
    Later(String, Option<Duration>),
}
fn later(status: StatusCode, headers: &HeaderMap) -> Sent {
    let wait = headers.get(header::RETRY_AFTER).and_then(|v| v.to_str().ok()?.trim().parse().ok()).map(Duration::from_secs);
    Sent::Later(format!("служба уведомлений ответила {}", status.as_u16()), wait.map(|w| w.min(DAY / 4)))
}
fn cut(s: &str, max: usize) -> String {
    if s.chars().count() <= max { s.into() } else { format!("{}…", s.chars().take(max).collect::<String>().trim_end()) }
}
impl Letter {
    /// То же, что в колокольчике. Служба принимает не больше четырёх килобайт.
    fn new(id: Uuid, kind: Kind, notice: &Value) -> Self {
        let text = |key: &str| notice[key].as_str().unwrap_or_default();
        let invite = kind == Kind::Invite;
        Self {
            topic: id,
            ttl: if invite { INVITE } else { DAY },
            urgent: invite,
            body: Body {
                id: id.to_string(),
                kind: text("kind").into(),
                title: cut(text("title"), 150),
                text: cut(text("text"), 400),
                href: text("href").into(),
                image: notice["image"].as_str().map(Into::into),
            },
        }
    }
}

#[derive(sqlx::FromRow)]
struct Device {
    session_id: Uuid,
    user_id: Uuid,
    address: String,
    /// Код языка; такого словаря может уже и не быть
    lang: String,
}
impl Device {
    fn lang(&self) -> Lang {
        Lang::find(&self.lang).unwrap_or(Lang::EN)
    }
}
async fn device(db: &PgPool, login: Uuid) -> sqlx::Result<Option<Device>> {
    sqlx::query_as(
        "SELECT d.session_id, s.user_id, d.address, d.lang FROM push_devices d JOIN sessions s ON s.id = d.session_id
         WHERE d.session_id = $1 AND s.expires_at > now()",
    )
    .bind(login)
    .fetch_optional(db)
    .await
}

async fn send(st: &AppState, d: &Device, letter: &Letter) -> anyhow::Result<Sent> {
    let open = st.vault.open(&secrets::place("push", d.session_id, "address"), &d.address);
    let Some(mut to) = open.and_then(|a| serde_json::from_str::<Address>(&a).ok()) else { return Ok(Sent::Gone) };
    let sent = match &mut to {
        Address::Web(s) => web::send(s, own_key(st).await?, &st.config.public_url, st.config.push_home, letter).await?,
        Address::Apple(phone) => {
            let Some(key) = apple_key(st).await? else { return Ok(Sent::Refused("ключ Apple убрали".into())) };
            let sent = apple::send(phone, &key, &st.push.signature, &st.config.hosts.apns, letter).await?;
            let trouble = if let Sent::Denied(why) = &sent { Some(why) } else { None };
            sqlx::query("UPDATE push_keys SET last_error = $1 WHERE name = 'apple' AND last_error IS DISTINCT FROM $1")
                .bind(trouble)
                .execute(&st.db)
                .await?;
            sent
        }
    };
    if let Sent::Gone = sent {
        // Адрес за это время могли обновить
        sqlx::query("DELETE FROM push_devices WHERE session_id = $1 AND address = $2")
            .bind(d.session_id)
            .bind(&d.address)
            .execute(&st.db)
            .await?;
        return Ok(sent);
    }
    let error = match &sent {
        Sent::Refused(e) | Sent::Denied(e) | Sent::Later(e, _) => Some(e),
        _ => None,
    };
    if let Some(error) = error {
        tracing::warn!(login = %d.session_id, error, "push failed");
    }
    // У приложения мог найтись свой адрес Apple
    let address = if matches!(to, Address::Apple(_)) { to.seal(st, d.session_id)? } else { d.address.clone() };
    sqlx::query("UPDATE push_devices SET last_error = $3, address = $4 WHERE session_id = $1 AND address = $2")
        .bind(d.session_id)
        .bind(&d.address)
        .bind(error)
        .bind(address)
        .execute(&st.db)
        .await?;
    Ok(sent)
}

/// Проба на этом устройстве: сразу и в тихие часы тоже. `Some` — почему не вышло.
pub async fn test(st: &AppState, login: Uuid) -> AppResult<Option<String>> {
    let d = device(&st.db, login).await?.ok_or(AppError::NotFound)?;
    let body = Body {
        id: "test".into(),
        kind: "test".into(),
        title: st.settings().await?.server_name,
        text: d.lang().say("notice.test").into(),
        href: "/settings/notices".into(),
        image: None,
    };
    let letter = Letter { topic: Uuid::nil(), ttl: Duration::from_secs(300), urgent: true, body };
    Ok(match send(st, &d, &letter).await? {
        Sent::Done => None,
        Sent::Gone => Some("подписка устарела: включите уведомления ещё раз".into()),
        Sent::Refused(e) | Sent::Denied(e) | Sent::Later(e, _) => Some(e),
    })
}

// ─── Очередь ───

#[derive(Clone, Copy, sqlx::FromRow)]
struct Turn {
    session_id: Uuid,
    notification_id: Uuid,
    tries: i32,
}
impl Turn {
    /// Пока отправляли, уведомление могли дополнить: тогда попыток снова ноль, и строка остаётся.
    async fn done(self, db: &PgPool) -> sqlx::Result<()> {
        sqlx::query("DELETE FROM push_queue WHERE session_id = $1 AND notification_id = $2 AND tries = $3")
            .bind(self.session_id)
            .bind(self.notification_id)
            .bind(self.tries)
            .execute(db)
            .await?;
        Ok(())
    }
    async fn wait(self, db: &PgPool, tries: i32, at: DateTime<Utc>) -> sqlx::Result<()> {
        sqlx::query("UPDATE push_queue SET next_at = $4, tries = $5 WHERE session_id = $1 AND notification_id = $2 AND tries = $3")
            .bind(self.session_id)
            .bind(self.notification_id)
            .bind(self.tries)
            .bind(at)
            .bind(tries)
            .execute(db)
            .await?;
        Ok(())
    }
    /// Повторить позже, но не без конца. `wait` — сколько просила подождать служба.
    async fn again(self, st: &AppState, wait: Option<Duration>) -> sqlx::Result<()> {
        if self.tries >= TRIES {
            return self.done(&st.db).await;
        }
        let wait = wait.unwrap_or(st.config.push_retry * 4u32.pow(self.tries.clamp(1, TRIES) as u32 - 1));
        self.wait(&st.db, self.tries, Utc::now() + wait).await
    }
}

async fn deliver(st: &AppState, turn: Turn) -> anyhow::Result<()> {
    let Some(d) = device(&st.db, turn.session_id).await? else { return Ok(turn.done(&st.db).await?) };
    let user = User::load(&st.db, &[d.user_id]).await?.pop();
    let Some(u) = user.filter(|u| u.barred().is_ok() && (u.is_admin() || !u.roles.is_empty())) else {
        return Ok(turn.done(&st.db).await?);
    };
    let found = notifications::one(st, &u, turn.notification_id, d.lang()).await?;
    let wishes = u.settings().notify;
    let Some((kind, at, notice)) = found.filter(|f| wishes.wants(f.0)) else { return Ok(turn.done(&st.db).await?) };
    let letter = Letter::new(turn.notification_id, kind, &notice);
    if (Utc::now() - at).to_std().unwrap_or_default() > letter.ttl {
        return Ok(turn.done(&st.db).await?);
    }
    if let Some(q) = &wishes.quiet
        && let Some(left) = q.left(q.now(&st.db).await)
    {
        return Ok(turn.wait(&st.db, 0, Utc::now() + left).await?);
    }
    match send(st, &d, &letter).await? {
        Sent::Done | Sent::Gone | Sent::Refused(_) => turn.done(&st.db).await?,
        Sent::Later(_, wait) => turn.again(st, wait).await?,
        Sent::Denied(_) => turn.again(st, None).await?,
    }
    Ok(())
}

/// Ставит новое в очередь и забирает из неё не больше `free` писем, которым пора.
async fn turns(st: &AppState, free: usize) -> sqlx::Result<Vec<Turn>> {
    sqlx::query(
        "WITH new AS (UPDATE notifications SET pushed_at = at WHERE pushed_at IS DISTINCT FROM at RETURNING id, user_id, read)
         INSERT INTO push_queue (session_id, notification_id)
         SELECT d.session_id, new.id FROM new JOIN sessions s ON s.user_id = new.user_id JOIN push_devices d ON d.session_id = s.id WHERE NOT new.read
         ON CONFLICT (session_id, notification_id) DO UPDATE SET tries = 0, next_at = now()",
    )
    .execute(&st.db)
    .await?;
    // Попытка записывается до отправки: сервер, упавший посреди неё, не начнёт слать без конца
    sqlx::query_as(
        "UPDATE push_queue SET tries = tries + 1, next_at = now() + make_interval(secs => $1)
         WHERE (session_id, notification_id) IN (SELECT session_id, notification_id FROM push_queue WHERE next_at <= now() ORDER BY next_at LIMIT $2)
         RETURNING session_id, notification_id, tries",
    )
    .bind(TAKEN.as_secs_f64())
    .bind(free as i64)
    .fetch_all(&st.db)
    .await
}

pub fn spawn(st: AppState) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut pulse = st.live.pulse();
        let mut busy = JoinSet::new();
        loop {
            match turns(&st, AT_ONCE - busy.len()).await {
                Ok(all) => {
                    for turn in all {
                        let st = st.clone();
                        busy.spawn(async move {
                            if let Err(e) = deliver(&st, turn).await {
                                tracing::error!(error = format!("{e:#}"), "cannot send a push");
                                let _ = turn.again(&st, None).await;
                            }
                        });
                    }
                }
                Err(e) => tracing::error!(error = %e, "push queue"),
            }
            let next: Option<f64> = sqlx::query_scalar("SELECT extract(epoch FROM min(next_at) - now())::float8 FROM push_queue")
                .fetch_one(&st.db)
                .await
                .unwrap_or_default();
            // Заняты все места — ждём, пока одно освободится
            let wait = next.filter(|_| busy.len() < AT_ONCE).map_or(IDLE, |s| Duration::from_secs_f64(s.clamp(0.2, IDLE.as_secs_f64())));
            tokio::select! {
                _ = pulse.changed() => {}
                Some(_) = busy.join_next() => {}
                () = tokio::time::sleep(wait) => {}
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quiet(from: &str, to: &str) -> Quiet {
        Quiet { from: from.into(), to: to.into(), zone: "Europe/Kyiv".into(), offset: 120 }
    }

    #[test]
    fn quiet_hours_cross_midnight() {
        let left = |q: &Quiet, now: &str| q.left(clock(now).unwrap()).map(|d| d.num_minutes());
        let night = quiet("23:00", "08:00");
        assert_eq!(left(&night, "23:30"), Some(510));
        assert_eq!(left(&night, "07:59"), Some(1));
        assert_eq!((left(&night, "08:00"), left(&night, "22:59")), (None, None));
        let day = quiet("13:00", "15:00");
        assert_eq!((left(&day, "14:00"), left(&day, "15:00"), left(&day, "02:00")), (Some(60), None, None));
        assert_eq!(left(&quiet("10:00", "10:00"), "10:00"), None);
    }

    #[test]
    fn wishes_are_checked() {
        let with = |quiet| Notify { off: vec![], quiet: Some(quiet) }.validate().is_ok();
        assert!(with(quiet("23:00", "08:00")));
        assert!(!with(quiet("25:00", "08:00")) && !with(quiet("", "08:00")));
        assert!(!with(Quiet { zone: "x'; --".into(), ..quiet("23:00", "08:00") }));
        let n = Notify { off: vec!["friend".into(), "later".into()], quiet: None };
        assert!(n.validate().is_ok() && !n.wants(Kind::Friend) && n.wants(Kind::Episode));
    }

    #[test]
    fn longest_letter_fits() {
        let long = "ї".repeat(5000);
        let notice = json!({"kind": "request", "title": long, "text": long, "href": "/requests", "image": null});
        let l = Letter::new(Uuid::nil(), Kind::Request, &notice);
        assert!(serde_json::to_vec(&l.body).unwrap().len() < 3900);
        assert_eq!(Letter::new(Uuid::nil(), Kind::Invite, &notice).ttl, INVITE);
    }
}
