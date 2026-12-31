//! Подключение аккаунта: человек вводит вход, сервер сразу проверяет его на сайте и только потом сохраняет.

use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

use chrono::{DateTime, Utc};
use dalycinema_indexers::{Jar, hosts};
use dalycinema_plugin::{Can, Code, Error, LoginKind, Query, Release, Whose, wire::Call};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sqlx::types::Json;
use uuid::Uuid;

use super::{
    Plugin,
    account::{self, Account, Creds, Own, Ride, open_creds, place},
    call, lock, oauth, quiet,
};
use crate::{
    AppState,
    auth::User,
    error::{AppError, AppResult, bad, field},
};

const MAX: usize = 4000;
/// Столько ждём код второго фактора: cookie первого шага входа живут здесь же
const PENDING: Duration = Duration::from_secs(10 * 60);

/// Вход, который ждёт кода от человека.
pub struct Pending {
    at: Instant,
    creds: Creds,
    jar: Arc<Jar>,
}
pub type Waiting = std::sync::Mutex<HashMap<(Uuid, Option<Uuid>), Pending>>;

/// Что прислал человек. Пустой пароль, ключ или cookie — оставить прежние.
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Entry {
    way: Option<LoginKind>,
    login: String,
    password: String,
    code: Option<String>,
    token: String,
    /// Уже отобранные браузером: `a=1; b=2`
    cookies: String,
    /// Чьи они и до какого времени годятся
    site: Option<String>,
    ends_at: Option<DateTime<Utc>>,
    user_agent: String,
}

/// Под каким входом человек сейчас и всё ли в порядке. Секретов здесь нет.
pub fn state(st: &AppState, p: &Plugin, own: Option<&Own>) -> Value {
    let person = own.map(|o| o.user_id);
    let (sealed, cookies) = own.map_or((&p.account, &p.cookies), |o| (&o.account, &o.cookies));
    let creds = open_creds(st, p, person, sealed.as_ref());
    let connected = own.map_or(creds.is_some(), Own::connected);
    let (needs, error, ok) = own.map_or((p.needs_login, &p.last_error, p.last_ok_at), |o| (o.needs_login, &o.last_error, o.last_ok_at));
    let ends = match creds.as_ref() {
        Some(c) if c.way == LoginKind::Cookie => {
            let jar = cookies.as_ref().and_then(|c| st.vault.open(&place(p.id, person, "cookies"), c));
            jar.and_then(|j| Jar::load(&j).ends())
        }
        // Без refresh токен не продлить
        Some(c) if c.way == LoginKind::OAuth && c.refresh.is_empty() => c.ends_at,
        _ => None,
    };
    let state = if !connected {
        "none"
    } else if needs {
        "login"
    } else {
        "connected"
    };
    json!({
        "way": creds.as_ref().map(|c| c.way.as_str()), "login": creds.as_ref().map(|c| &c.login).filter(|l| !l.is_empty()),
        "userAgent": creds.as_ref().map(|c| &c.agent).filter(|a| !a.is_empty()), "state": state,
        "error": error.as_ref().filter(|_| connected), "endsAt": ends, "lastOkAt": ok.filter(|_| connected),
    })
}

/// Есть ли здесь что-то для самого человека: его аккаунт, настройки или согласие.
pub fn offers(p: &Plugin) -> bool {
    p.owner_id.is_some() || account::personal(&p.about) || p.can(Can::Watching)
}
/// Какие домашние агенты сейчас на связи: общий и свой у человека.
#[derive(Clone, Copy)]
pub struct Near {
    pub shared: bool,
    pub own: bool,
}
impl Near {
    pub async fn of(st: &AppState, user: Uuid) -> Self {
        let (shared, own) = tokio::join!(st.shared_agent_ready(), st.own_agent_ready(user));
        Self { shared, own }
    }
}
/// Плагин глазами человека: только его личное.
pub fn mine(st: &AppState, p: &Plugin, own: Option<&Own>, near: Near) -> Value {
    let a = &p.about;
    let none = Own::default();
    let of = own.unwrap_or(&none);
    let personal: Vec<_> = a.settings.iter().filter(|s| s.personal).collect();
    let kept = of.secrets(st, p.id);
    let secrets: Vec<_> = personal.iter().filter(|s| kept.contains_key(&s.key)).map(|s| &s.key).collect();
    json!({
        "own": p.owner_id.is_some(), "enabled": p.enabled, "version": a.version,
        // Свой плагин можно пустить через общего агента, общий — решает администратор
        "viaAgent": p.via_agent, "commonAgent": p.owner_id.is_some() && near.shared,
        "id": p.id, "key": a.key, "name": a.name, "icon": a.icon, "description": a.description, "site": a.hosts.first(), "hosts": a.hosts,
        "provides": a.provides, "settings": personal, "values": of.settings, "hasSecrets": secrets,
        "signIn": a.sign_in.as_ref().filter(|s| s.whose != Whose::Shared), "account": state(st, p, Some(of)),
        "noOauth": super::oauth::way(p).is_some() && super::oauth::app(st, p).is_none(),
        // Пойдут ли вызовы человека без своего аккаунта
        "shared": p.shared_account && account::common_works(st, p),
        "watching": p.can(Can::Watching).then_some(of.watching), "needsAccount": account::needs_own(a),
        "ownAgent": of.own_agent, "hasAgent": near.own && account::keeps_no_secrets(st, p),
    })
}

pub fn allowed(p: &Plugin, person: Option<Uuid>) -> AppResult<&dalycinema_plugin::SignIn> {
    let s = p.about.sign_in.as_ref().ok_or(AppError::NotFound)?;
    match (s.whose, person) {
        (Whose::Own, None) => Err(bad("у этого плагина нет общего аккаунта: каждый подключает свой")),
        (Whose::Shared, Some(_)) => Err(bad("на сайт этого плагина входит администратор: своего аккаунта у него нет")),
        _ => Ok(s),
    }
}
/// Аккаунт, каким он станет с новым входом: личные настройки остаются прежними.
async fn base(st: &AppState, p: &Plugin, person: Option<Uuid>) -> AppResult<Account> {
    Ok(match person {
        Some(user) => {
            let own = Own::load(st, p.id, user).await?.unwrap_or_else(|| Own { user_id: user, ..Own::default() });
            Account::of(st, p, &own)
        }
        None => Account::common(st, p),
    })
}

pub async fn connect(st: &AppState, p: &Plugin, person: Option<Uuid>, e: Entry) -> AppResult<()> {
    let sign = allowed(p, person)?;
    let kind = e.way.filter(|k| *k != LoginKind::OAuth).ok_or_else(|| bad("выберите способ входа"))?;
    let way = sign.way(kind).ok_or_else(|| bad("этот сайт так войти не даёт"))?;
    let long = [&e.login, &e.password, &e.token, &e.user_agent].into_iter().any(|s| s.len() > MAX) || e.cookies.len() > 64 << 10;
    if long || [&e.token, &e.user_agent, &e.cookies].into_iter().any(|s| s.chars().any(char::is_control)) {
        return Err(bad("слишком длинно или есть лишние знаки"));
    }
    if !e.user_agent.is_ascii() {
        return Err(field("userAgent", "User-Agent пишется латиницей: скопируйте его из браузера целиком"));
    }
    let base = base(st, p, person).await?;
    let old = lock(&base.creds).clone().filter(|c| c.way == kind).unwrap_or_default();
    let mut creds = Creds { way: kind, agent: e.user_agent.trim().into(), ..Creds::default() };
    let mut jar = Arc::new(Jar::default());
    let key = (p.id, person);
    match kind {
        LoginKind::None => {}
        LoginKind::Password => {
            creds.login = e.login.trim().into();
            creds.password = e.password;
            if creds.login.is_empty() {
                return Err(field("login", "введите имя на сайте"));
            }
            if creds.password.is_empty() && old.login == creds.login {
                creds.password = old.password;
            }
            if creds.password.is_empty() {
                return Err(field("password", "введите пароль"));
            }
            // Второй шаг продолжает первый: те же cookie
            if let Some(w) =
                lock(&st.plugins.waiting).remove(&key).filter(|w| w.at.elapsed() < PENDING && e.code.is_some() && w.creds == creds)
            {
                jar = w.jar;
            }
        }
        LoginKind::Token => {
            creds.token = if e.token.trim().is_empty() { old.token } else { e.token.trim().into() };
            if creds.token.is_empty() {
                return Err(field("token", "вставьте ключ"));
            }
        }
        LoginKind::Cookie => {
            if e.cookies.trim().is_empty() && old.way == kind && !base.jar.is_empty() {
                jar = Arc::new(Jar::load(&base.jar.dump()));
            } else {
                let site = e.site.filter(|s| suits(&p.about.hosts, way, s)).or_else(|| account::site(&p.about));
                let taken = site.is_some_and(|s| jar.put(&e.cookies, &s, e.ends_at) > 0);
                if !taken {
                    return Err(field("cookies", "здесь нет cookie этого сайта"));
                }
            }
        }
        LoginKind::OAuth => return Err(AppError::NotFound),
    }
    let ride =
        Ride { code: e.code.filter(|c| !c.trim().is_empty()), ..Ride::alone(Arc::new(base.trying(Some(creds.clone()), jar.clone()))) };
    if kind == LoginKind::Password {
        match call::trying::<Value>(st, p, ride.clone(), Call::Login).await {
            Ok(_) => {}
            Err(Error { code: Some(Code::Code), text, .. }) => {
                lock(&st.plugins.waiting).retain(|_, w| w.at.elapsed() < PENDING);
                lock(&st.plugins.waiting).insert(key, Pending { at: Instant::now(), creds, jar });
                return Err(AppError::Conflict { code: "plugin_code", message: text });
            }
            Err(e) => {
                return Err(failed(Error {
                    text: format!("войти не получилось: {}", e.text),
                    code: e.code.filter(|c| *c == Code::Offline),
                    ..e
                }));
            }
        }
    }
    if let Err(e) = probe(st, p, &ride).await {
        match (e.code, kind) {
            (Some(Code::Login), LoginKind::Cookie) => {
                // Cookie часто годятся только с того адреса, где их выдали
                let from = if p.via_agent { "домашний агент" } else { "сервер" };
                let message = format!(
                    "сайт не пускает с этими cookie. Часто они привязаны к адресу, откуда вы входили, а запросы отправляет {from}: пустите их через агента на своём компьютере. Или проверьте User-Agent"
                );
                return Err(AppError::Conflict { code: "plugin_cookie_refused", message });
            }
            (Some(Code::Login), LoginKind::Token) => return Err(field("token", "сайт не принял этот ключ")),
            // Вход уже состоялся, а остальное — дело самого плагина: проверка покажет его отдельно
            (None, LoginKind::Password | LoginKind::None) if e.field.is_none() => {}
            _ => return Err(failed(e)),
        }
    }
    save(st, p, person, Some(&creds), &jar).await
}
/// Вход через OAuth закончен: токен уже есть, остальное — как у других способов.
pub async fn oauth(st: &AppState, u: &User, p: &Plugin, person: Option<Uuid>, f: oauth::Finish) -> AppResult<bool> {
    allowed(p, person)?;
    let Some(creds) = oauth::finish(st, u, p, person, f).await? else { return Ok(false) };
    save(st, p, person, Some(&creds), &Jar::default()).await?;
    Ok(true)
}
fn suits(hosts: &[String], way: &dalycinema_plugin::Login, site: &str) -> bool {
    let rules = if way.hosts.is_empty() { hosts } else { &way.hosts };
    hosts::valid(site) && rules.iter().any(|r| hosts::within(r, site) || r.trim_start_matches("*.").split(':').next() == Some(site))
}

async fn save(st: &AppState, p: &Plugin, person: Option<Uuid>, creds: Option<&Creds>, jar: &Jar) -> AppResult<()> {
    let sealed = creds.map(|c| oauth::seal(st, p.id, person, c)).transpose()?;
    let cookies = (!jar.is_empty()).then(|| st.vault.seal(&place(p.id, person, "cookies"), &jar.dump())).transpose()?;
    // Из памяти — и до, и после: вызов, который ещё идёт, не должен вернуть прежнее
    forget(st, p, person);
    match person {
        Some(user) => {
            let was = account::sealed(st, p.id, person).await.map_err(failed)?;
            let was = open_creds(st, p, person, was.as_ref());
            // Вошли иначе или под другим именем: узнанное под прежним аккаунтом больше не про него
            if was.is_none_or(|w| creds.is_none_or(|c| (c.way, &c.login) != (w.way, &w.login))) {
                sqlx::query("DELETE FROM plugin_people_store WHERE plugin_id = $1 AND user_id = $2 AND account")
                    .bind(p.id)
                    .bind(user)
                    .execute(&st.db)
                    .await?;
            }
            sqlx::query(
                "INSERT INTO plugin_people (plugin_id, user_id, account, cookies, last_ok_at) VALUES ($1, $2, $3, $4, now())
                 ON CONFLICT (plugin_id, user_id) DO UPDATE SET account = $3, cookies = $4, needs_login = false, last_error = NULL, last_ok_at = now()",
            )
            .bind(p.id)
            .bind(user)
            .bind(sealed)
            .bind(cookies)
            .execute(&st.db)
            .await?
        }
        None => {
            sqlx::query(
                "UPDATE plugins SET account = $2, cookies = $3, needs_login = false, last_error = NULL, resting_until = NULL WHERE id = $1",
            )
            .bind(p.id)
            .bind(sealed)
            .bind(cookies)
            .execute(&st.db)
            .await?
        }
    };
    forget(st, p, person);
    if person.is_none() {
        sqlx::query("UPDATE indexers SET streak = 0, paused_until = NULL WHERE plugin_id = $1").bind(p.id).execute(&st.db).await?;
    }
    Ok(())
}
fn forget(st: &AppState, p: &Plugin, person: Option<Uuid>) {
    match person {
        Some(user) => st.plugins.forget_person(p.id, user),
        None => st.plugins.forget(p.id),
    }
}

/// «Отключить»: значения, вход, cookie и узнанное под этим аккаунтом стираются. Согласие на рассказ о просмотре — тоже:
/// без аккаунта рассказывать некуда.
pub async fn disconnect(st: &AppState, p: &Plugin, person: Option<Uuid>) -> AppResult<()> {
    let sealed = account::sealed(st, p.id, person).await.map_err(failed)?;
    let creds = open_creds(st, p, person, sealed.as_ref());
    match person {
        Some(user) => {
            forget(st, p, person);
            let mut tx = st.db.begin().await?;
            sqlx::query("DELETE FROM plugin_people WHERE plugin_id = $1 AND user_id = $2").bind(p.id).bind(user).execute(&mut *tx).await?;
            sqlx::query("DELETE FROM plugin_people_store WHERE plugin_id = $1 AND user_id = $2 AND account")
                .bind(p.id)
                .bind(user)
                .execute(&mut *tx)
                .await?;
            tx.commit().await?;
            forget(st, p, person);
        }
        None => save(st, p, None, None, &Jar::default()).await?,
    }
    if let Some(c) = creds {
        oauth::revoke(st, p, person, &c).await;
    }
    Ok(())
}

/// Пускает ли сайт: проверка самого плагина, а если её нет — самое простое из того, что он умеет.
async fn probe(st: &AppState, p: &Plugin, ride: &Ride) -> dalycinema_plugin::Result<()> {
    match call::trying::<Value>(st, p, ride.clone(), Call::CheckSettings).await {
        Err(Error { code: Some(Code::Unsupported), .. }) => {}
        done => return done.map(drop),
    }
    if !p.can(Can::Indexer) {
        return Ok(());
    }
    match call::trying::<Vec<Release>>(st, p, ride.clone(), Call::Latest(1)).await {
        Err(Error { code: Some(Code::Unsupported), .. }) => {
            let q = Query { words: vec!["film".into()], ..Query::default() };
            quiet(call::trying::<Vec<Release>>(st, p, ride.clone(), Call::Search(q)).await).map(drop)
        }
        done => done.map(drop),
    }
}
/// «Проверить» у человека: под тем аккаунтом, с которым пойдут и остальные его вызовы.
pub async fn check(st: &AppState, p: &Plugin, person: Uuid) -> dalycinema_plugin::Result<()> {
    let ride = st.plugins.live(st, p).ride(st, p, Some(person), false).await?;
    probe(st, p, &ride).await
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Mine {
    values: Map<String, Value>,
    watching: Option<bool>,
    own_agent: Option<bool>,
    /// Только у своего плагина: работает ли он и ходит ли через общего агента
    enabled: Option<bool>,
    via_agent: Option<bool>,
}
/// Правка своих настроек и согласия.
pub async fn change(st: &AppState, p: &Plugin, user: Uuid, c: Mine) -> AppResult<()> {
    if c.enabled.is_some() || c.via_agent.is_some() {
        if p.owner_id != Some(user) {
            return Err(bad("этот плагин общий: включает его администратор"));
        }
        sqlx::query("UPDATE plugins SET enabled = coalesce($2, enabled), via_agent = coalesce($3, via_agent) WHERE id = $1")
            .bind(p.id)
            .bind(c.enabled)
            .bind(c.via_agent)
            .execute(&st.db)
            .await?;
        st.plugins.forget(p.id);
        if c.values.is_empty() && c.watching.is_none() && c.own_agent.is_none() {
            return Ok(());
        }
    }
    let own = Own::load(st, p.id, user).await?.unwrap_or_else(|| Own { user_id: user, ..Own::default() });
    let mut secrets: Map<String, Value> = own.secrets(st, p.id).into_iter().map(|(k, v)| (k, v.into())).collect();
    let (mut values, mut secret_changed) = (own.settings.0.clone(), false);
    for (key, v) in &c.values {
        let s = p.about.settings.iter().find(|s| s.key == *key && s.personal);
        let s = s.ok_or_else(|| bad(format!("у плагина нет личной настройки «{key}»")))?;
        secret_changed |= account::secret(s);
        let to = if account::secret(s) { &mut secrets } else { &mut values };
        match super::about::value(s, v).map_err(|e| field(key, e))? {
            Some(v) => to.insert(key.clone(), v),
            None => to.remove(key),
        };
    }
    let sealed =
        (!secrets.is_empty()).then(|| st.vault.seal(&place(p.id, Some(user), "secrets"), &json!(secrets).to_string())).transpose()?;
    let new = Own {
        settings: Json(values),
        secrets: sealed,
        cookies: own.cookies.clone().filter(|_| !secret_changed),
        watching: c.watching.unwrap_or(own.watching),
        own_agent: c.own_agent.unwrap_or(own.own_agent),
        ..own.clone()
    };
    if c.watching == Some(true) {
        if !p.can(Can::Watching) {
            return Err(AppError::NotFound);
        }
        let live = st.plugins.live(st, p);
        let own = new.connected().then(|| Arc::new(Account::of(st, p, &new)));
        account::choose(p, st, Some(user), live.common.clone(), own, true).map_err(failed)?;
    }
    if !c.values.is_empty() && new.connected() {
        let a = Account::of(st, p, &new);
        let full: HashMap<String, String> = secrets.iter().map(|(k, _)| (k.clone(), String::new())).collect();
        if let Some(s) = account::lacks(&p.about, &new.settings, &full) {
            return Err(field(&s.key, format!("заполните «{}»", s.label)));
        }
        // Проверяются настройки целиком. Входа ещё нет — проверять рано
        let live = st.plugins.live(st, p);
        if let Ok(ride) = account::choose(p, st, Some(user), live.common.clone(), Some(Arc::new(a)), false) {
            match call::trying::<Value>(st, p, ride, Call::CheckSettings).await {
                Ok(_) | Err(Error { code: Some(Code::Unsupported), .. }) => {}
                Err(e) => return Err(failed(e)),
            }
        }
    }
    st.plugins.forget_person(p.id, user);
    sqlx::query(
        "INSERT INTO plugin_people (plugin_id, user_id, settings, secrets, cookies, watching, own_agent) VALUES ($1, $2, $3, $4, $5, $6, $7)
         ON CONFLICT (plugin_id, user_id) DO UPDATE SET settings = $3, secrets = $4, cookies = $5, watching = $6, own_agent = $7,
            last_error = NULL, needs_login = false",
    )
    .bind(p.id)
    .bind(user)
    .bind(&new.settings)
    .bind(&new.secrets)
    .bind(&new.cookies)
    .bind(new.watching)
    .bind(new.own_agent)
    .execute(&st.db)
    .await?;
    if c.watching == Some(false) {
        // Передумал — не уйдёт и то, что ещё ждало
        sqlx::query("DELETE FROM plugin_watching WHERE plugin_id = $1 AND user_id = $2").bind(p.id).bind(user).execute(&st.db).await?;
    }
    st.plugins.forget_person(p.id, user);
    Ok(())
}

/// Ошибка плагина на языке сайта: по коду он поймёт, что человеку пора подключить аккаунт или войти заново.
pub fn failed(e: Error) -> AppError {
    match (e.code, e.field) {
        (_, Some(f)) => field(f, e.text),
        (Some(Code::Account), _) => AppError::Conflict { code: "plugin_account", message: e.text },
        (Some(Code::Login), _) => AppError::Conflict { code: "plugin_login", message: e.text },
        (Some(Code::Offline), _) => AppError::Conflict { code: crate::agent::OFFLINE, message: e.text },
        _ => bad(e.text),
    }
}
