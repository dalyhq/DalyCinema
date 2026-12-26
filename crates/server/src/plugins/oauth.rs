//! OAuth 2 плагинов: код авторизации с PKCE и вход по коду с экрана. Адреса и имя приложения описывает плагин, а токен
//! получает, хранит, ставит в запросы и обновляет сервер: плагин его не видит.

use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

use chrono::{DateTime, TimeDelta, Utc};
use dalycinema_indexers::{Answer, FORM, Guard, Jar, Trip, form};
use dalycinema_plugin::{Code, Error, Login, LoginKind, Result};
use reqwest::{
    Method,
    header::{ACCEPT, CONTENT_TYPE, HeaderMap, HeaderValue},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{
    Plugin,
    account::{self, Account, Creds},
    broken,
    desk::Who,
    lock,
};
use crate::{
    AppState,
    auth::User,
    crypto::{pkce_challenge, random_token},
    error::{AppError, AppResult, bad},
};

/// Этот адрес регистрируют на сайте плагина
pub const CALLBACK: &str = "/api/plugins/oauth/callback";
/// Столько человек может провести на странице сайта
const FLOW: Duration = Duration::from_secs(10 * 60);
const FLOWS: usize = 200;
/// Обновляем чуть раньше срока: запрос ещё должен успеть дойти
const EARLY: TimeDelta = TimeDelta::seconds(60);
const MAX_ANSWER: usize = 256 << 10;

/// Приложение, которое администратор зарегистрировал на сайте. Нужно, когда плагин своего номера не дал.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct App {
    pub id: String,
    pub secret: String,
}
pub fn app(st: &AppState, p: &Plugin) -> Option<App> {
    if let Some(id) = way(p).and_then(|w| w.client.clone()) {
        return Some(App { id, secret: String::new() });
    }
    let text = st.vault.open(&account::place(p.id, None, "oauth"), p.oauth_app.as_ref()?)?;
    serde_json::from_str(&text).ok().filter(|a: &App| !a.id.is_empty())
}
pub fn way(p: &Plugin) -> Option<&Login> {
    p.about.sign_in.as_ref()?.way(LoginKind::OAuth)
}
pub fn redirect(st: &AppState) -> String {
    format!("{}{CALLBACK}", st.config.public_url)
}

/// Начатый вход. Живёт минуты, в памяти, и годится один раз.
pub struct Flow {
    at: Instant,
    plugin: Uuid,
    /// Чей будет аккаунт; `None` — общий
    person: Option<Uuid>,
    /// Кто и под каким входом в DalyCinema начал: другому этим не воспользоваться
    user: Uuid,
    session: Uuid,
    /// Вернуть человека в приложение, а не на сайт
    app: bool,
    verifier: String,
    /// Что сайт прислал на обратный адрес: код или отказ
    came: Option<Came>,
    device: Option<Device>,
}
/// `ticket` уходит только в браузер, где вход подтвердили: ссылку можно прислать и другому, но забрать его аккаунт
/// тот, кто её прислал, не сможет.
struct Came {
    code: Option<String>,
    ticket: String,
}
#[derive(Clone)]
struct Device {
    code: String,
    interval: u64,
    next: Instant,
    until: Instant,
}
pub type Flows = std::sync::Mutex<HashMap<String, Flow>>;

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Start {
    /// По коду с экрана: для телевизора
    device: bool,
    app: bool,
}
#[derive(Deserialize)]
pub struct Finish {
    state: String,
}

pub async fn start(st: &AppState, u: &User, p: &Plugin, person: Option<Uuid>, s: Start) -> AppResult<Value> {
    let w = way(p).ok_or(AppError::NotFound)?;
    let app = app(st, p).ok_or_else(|| bad("администратор ещё не ввёл данные приложения этого сайта"))?;
    let (state, verifier) = (random_token()?, random_token()?);
    let mut flow = Flow {
        at: Instant::now(),
        plugin: p.id,
        person,
        user: u.id,
        session: u.session_id,
        app: s.app,
        verifier,
        came: None,
        device: None,
    };
    let answer = match (&w.authorize, &w.device) {
        (Some(url), _) if !s.device => {
            let mut url: url::Url = url.parse().map_err(|_| bad("неверный адрес входа в описании плагина"))?;
            url.query_pairs_mut()
                .extend_pairs(&w.params)
                .append_pair("response_type", "code")
                .append_pair("client_id", &app.id)
                .append_pair("redirect_uri", &redirect(st))
                .append_pair("state", &state)
                .append_pair("code_challenge", &pkce_challenge(&flow.verifier))
                .append_pair("code_challenge_method", "S256");
            if !w.scopes.is_empty() {
                url.query_pairs_mut().append_pair("scope", &w.scopes.join(" "));
            }
            json!({"state": state, "url": url})
        }
        (_, Some(url)) => {
            let mut fields = vec![("client_id".to_string(), app.id)];
            if !w.scopes.is_empty() {
                fields.push(("scope".into(), w.scopes.join(" ")));
            }
            let (status, v) = post(st, p, person, url, fields).await.map_err(|e| AppError::Unavailable(e.text))?;
            let text = |k: &str| v[k].as_str().map(str::to_string);
            let (Some(code), Some(shown), true) = (text("device_code"), text("user_code"), status < 300) else {
                return Err(AppError::Unavailable(format!("сайт не дал кода для входа: {}", reason(status, &v))));
            };
            let page = text("verification_uri").or_else(|| text("verification_url")).filter(|u| ours(st, p, u));
            let page = page.ok_or_else(|| AppError::Unavailable("сайт не сказал, где вводить код".into()))?;
            let whole = text("verification_uri_complete").filter(|u| ours(st, p, u));
            let seconds = v["expires_in"].as_u64().unwrap_or(600).clamp(60, 1800);
            let interval = v["interval"].as_u64().unwrap_or(5).clamp(1, 60);
            let until = Instant::now() + Duration::from_secs(seconds);
            flow.device = Some(Device { code, interval, next: Instant::now() + Duration::from_secs(interval), until });
            json!({"state": state, "userCode": shown, "url": page, "urlComplete": whole, "intervalMs": interval * 1000,
                "expiresAt": Utc::now() + TimeDelta::seconds(seconds as i64)})
        }
        _ => return Err(bad("так на этот сайт не войти")),
    };
    let mut flows = lock(&st.plugins.flows);
    flows.retain(|_, f| f.alive());
    if flows.len() >= FLOWS {
        let oldest = flows.iter().min_by_key(|(_, f)| f.at).map(|(k, _)| k.clone());
        oldest.and_then(|k| flows.remove(&k));
    }
    flows.insert(state, flow);
    Ok(answer)
}
impl Flow {
    fn alive(&self) -> bool {
        match &self.device {
            Some(d) => d.until > Instant::now(),
            None => self.at.elapsed() < FLOW,
        }
    }
}
/// Страницу для кода человек откроет сам, поэтому она тоже должна быть с адресов плагина.
fn ours(st: &AppState, p: &Plugin, url: &str) -> bool {
    url.parse::<url::Url>().is_ok_and(|u| {
        (u.scheme() == "https" || st.config.plugins_home && u.scheme() == "http") && dalycinema_indexers::hosts::allowed(&p.about.hosts, &u)
    })
}

/// Сайт вернул человека. Код остаётся здесь: в адресах и у клиента ему не место, а забрать его сможет только тот, кто
/// вход начал. Возвращает, куда идти дальше.
const OLD: &str = "/settings/plugins?oauth=old";
pub fn arrived(st: &AppState, state: &str, code: Option<String>, refusal: Option<String>) -> String {
    let mut flows = lock(&st.plugins.flows);
    let Some(flow) = flows.get_mut(state).filter(|f| f.alive() && f.came.is_none() && f.device.is_none()) else {
        return OLD.into();
    };
    let Ok(ticket) = random_token() else { return OLD.into() };
    let state = format!("{state}.{ticket}");
    if let Some(e) = &refusal {
        tracing::info!(error = e.chars().take(100).collect::<String>(), "a site refused to sign in");
    }
    flow.came = Some(Came { code: code.filter(|_| refusal.is_none()), ticket });
    match flow {
        Flow { app: true, .. } => format!("dalycinema://plugins?oauth={state}"),
        Flow { person: None, plugin, .. } => format!("/admin/plugins/{plugin}?oauth={state}"),
        _ => format!("/settings/plugins?oauth={state}"),
    }
}

/// Забирает итог входа. `None` — человек ещё не подтвердил код на сайте.
pub async fn finish(st: &AppState, u: &User, p: &Plugin, person: Option<Uuid>, f: Finish) -> AppResult<Option<Creds>> {
    let stale = || AppError::Conflict {
        code: "plugin_oauth_old", message: "этот вход уже закончен или устарел: начните заново".into()
    };
    let mine = |x: &Flow| x.alive() && (x.user, x.session, x.plugin, x.person) == (u.id, u.session_id, p.id, person);
    enum Step {
        Wait,
        Code(String, String),
        Ask(Device),
    }
    let (state, ticket) = f.state.split_once('.').unwrap_or((&f.state, ""));
    let step = {
        let mut flows = lock(&st.plugins.flows);
        // Чужой не должен и гасить вход: для него его просто нет
        let flow = flows.get_mut(state).filter(|x| mine(x)).ok_or_else(stale)?;
        if flow.came.as_ref().is_some_and(|c| c.ticket != ticket) {
            return Err(stale());
        }
        match (&mut flow.device, &flow.came) {
            (Some(d), _) if Instant::now() < d.next => Step::Wait,
            (Some(d), _) => {
                d.next = Instant::now() + Duration::from_secs(d.interval);
                Step::Ask(d.clone())
            }
            (None, None) => Step::Wait,
            (None, Some(_)) => {
                let flow = flows.remove(state).ok_or_else(stale)?;
                match flow.came.and_then(|c| c.code) {
                    Some(code) => Step::Code(code, flow.verifier),
                    _ => return Err(refused()),
                }
            }
        }
    };
    let w = way(p).ok_or(AppError::NotFound)?;
    let app = app(st, p).ok_or_else(stale)?;
    let url = w.token.as_ref().ok_or(AppError::NotFound)?;
    let field = |k: &str, v: &str| (k.to_string(), v.to_string());
    let mut fields = match &step {
        Step::Wait => return Ok(None),
        Step::Code(code, verifier) => vec![
            field("grant_type", "authorization_code"),
            field("code", code),
            field("redirect_uri", &redirect(st)),
            field("code_verifier", verifier),
        ],
        Step::Ask(d) => vec![field("grant_type", "urn:ietf:params:oauth:grant-type:device_code"), field("device_code", &d.code)],
    };
    fields.extend(client(&app));
    let (status, v) = post(st, p, person, url, fields).await.map_err(|e| AppError::Unavailable(e.text))?;
    if let Step::Ask(_) = step {
        let slower = v["error"] == "slow_down";
        if slower || v["error"] == "authorization_pending" {
            if let Some(d) = lock(&st.plugins.flows).get_mut(state).and_then(|x| x.device.as_mut()).filter(|_| slower) {
                d.interval += 5;
            }
            return Ok(None);
        }
        lock(&st.plugins.flows).remove(state).ok_or_else(stale)?;
        if v["error"] == "access_denied" {
            return Err(refused());
        }
    }
    let creds = taken(w, status, &v, None).map_err(|e| AppError::Unavailable(e.text))?;
    Ok(Some(creds))
}
fn refused() -> AppError {
    AppError::Conflict { code: "plugin_oauth_denied", message: "сайт не подтвердил вход".into() }
}
fn client(a: &App) -> Vec<(String, String)> {
    let mut out = vec![("client_id".to_string(), a.id.clone())];
    if !a.secret.is_empty() {
        out.push(("client_secret".into(), a.secret.clone()));
    }
    out
}
fn reason(status: u16, v: &Value) -> String {
    let said = v["error_description"].as_str().or_else(|| v["error"].as_str()).or_else(|| v["message"].as_str());
    said.map_or_else(|| format!("ответ {status}"), |s| s.chars().take(300).collect())
}
/// Токен из ответа сайта. `old` — прежний вход: новый refresh сайты присылают не всегда.
fn taken(w: &Login, status: u16, v: &Value, old: Option<&Creds>) -> Result<Creds> {
    let token = v[w.token_field.as_deref().unwrap_or("access_token")].as_str().filter(|t| !t.is_empty());
    let Some(token) = token.filter(|_| (200..300).contains(&status)) else {
        return Err(Error::new(format!("сайт не дал токен: {}", reason(status, v))));
    };
    let seconds = v["expires_in"].as_i64().or_else(|| v["expires_in"].as_str()?.parse().ok());
    Ok(Creds {
        way: LoginKind::OAuth,
        token: token.into(),
        refresh: v["refresh_token"].as_str().map(str::to_string).or_else(|| old.map(|o| o.refresh.clone())).unwrap_or_default(),
        ends_at: seconds.filter(|s| (1..=10 * 366 * 86_400).contains(s)).map(|s| Utc::now() + TimeDelta::seconds(s)),
        agent: old.map(|o| o.agent.clone()).unwrap_or_default(),
        ..Creds::default()
    })
}

/// Запрос к самому сайту — по правилам плагина: только его адреса и той же дорогой.
async fn post(st: &AppState, p: &Plugin, person: Option<Uuid>, url: &str, fields: Vec<(String, String)>) -> Result<(u16, Value)> {
    let live = st.plugins.live(st, p);
    // Дорога зависит от того, чей это вход, а самого входа может ещё не быть
    let own = match person {
        Some(user) => account::Own::load(st, p.id, user).await.map_err(broken)?.map(|o| Account::of(st, p, &o)),
        None => None,
    };
    // Секрет приложения — администратора: на компьютер человека ему нельзя
    let own = own.filter(|_| fields.iter().all(|(k, _)| k != "client_secret"));
    let account = own.as_ref().unwrap_or(&live.common);
    let via = account::road(st, p, account, account);
    let secrets: Vec<String> = fields
        .iter()
        .filter(|(k, _)| ["client_secret", "code", "refresh_token", "device_code", "token", "code_verifier"].contains(&k.as_str()))
        .map(|(_, v)| v.clone())
        .collect();
    let jar = Jar::default();
    let guard = Guard { hosts: &p.about.hosts, home: p.home, jar: &jar, via: via.as_deref().map(|l| l as _), pass: None };
    let headers =
        HeaderMap::from_iter([(CONTENT_TYPE, HeaderValue::from_static(FORM)), (ACCEPT, HeaderValue::from_static("application/json"))]);
    let url = url.parse().map_err(|_| Error::new("неверный адрес входа"))?;
    let trip = Trip { method: Method::POST, url, headers, body: Some(form(&fields, encoding_rs::UTF_8).into()) };
    let sent = guard.send(trip, MAX_ANSWER).await;
    if via.as_ref().is_some_and(|l| l.lost()) {
        return Err(Error { code: Some(Code::Offline), ..Error::new(dalycinema_indexers::net::Offline) });
    }
    match sent.map_err(|e| Error::new(dalycinema_indexers::hide(&format!("{e:#}"), &secrets)))? {
        Answer::Page(page) => Ok((page.status, serde_json::from_slice(&page.body).unwrap_or_default())),
        Answer::Magnet(_) => Err(Error::new("сайт ответил не тем")),
    }
}

// ─── Обновление ───

/// Перед вызовом: срок токена вот-вот выйдет — обновляет заранее.
pub async fn ready(st: &AppState, p: &Plugin, who: &Arc<Who>) -> Result<()> {
    let signer = &who.ride.signer;
    let old = lock(&signer.creds).as_ref().filter(|c| c.way == LoginKind::OAuth).map(|c| (c.ends_at, c.token.clone()));
    match old {
        Some((ends, token)) if token.is_empty() || ends.is_some_and(|t: DateTime<Utc>| t - EARLY < Utc::now()) => {
            renew(st, p, who, &token).await
        }
        _ => Ok(()),
    }
}
/// Меняет токен `seen` на новый. Просят сразу несколько вызовов — к сайту идёт один, остальные берут его итог.
pub async fn renew(st: &AppState, p: &Plugin, who: &Arc<Who>, seen: &str) -> Result<()> {
    let signer = &who.ride.signer;
    let _one = signer.renewing.lock().await;
    if signer.token() != seen {
        return Ok(());
    }
    // Настройки могли поправить посреди обновления: тогда в базе вход свежее, чем здесь
    let saved = account::sealed(st, p.id, signer.person).await?;
    if saved != *lock(&signer.sealed) {
        let now = account::open_creds(st, p, signer.person, saved.as_ref());
        *lock(&signer.sealed) = saved;
        let fresh = now.as_ref().is_some_and(|c| c.way == LoginKind::OAuth && c.token != seen);
        if now.is_some() {
            *lock(&signer.creds) = now;
        }
        if fresh {
            return Ok(());
        }
    }
    let gone = || Error { code: Some(Code::Login), ..Error::new("вход закончился: войдите ещё раз") };
    let old = lock(&signer.creds).clone().filter(|c| !c.refresh.is_empty()).ok_or_else(gone)?;
    let (Some(w), Some(app)) = (way(p), app(st, p)) else { return Err(gone()) };
    let Some(url) = &w.token else { return Err(gone()) };
    let mut fields = vec![("grant_type".to_string(), "refresh_token".to_string()), ("refresh_token".into(), old.refresh.clone())];
    fields.extend(client(&app));
    let (status, v) = post(st, p, signer.person, url, fields).await?;
    match taken(w, status, &v, Some(&old)) {
        Ok(new) => keep(st, p, signer, new).await,
        // Отозвали или вышел срок: пробовать тем же больше незачем
        Err(_) if (400..500).contains(&status) && status != 429 => {
            keep(st, p, signer, Creds { token: String::new(), refresh: String::new(), ends_at: None, ..old }).await?;
            Err(gone())
        }
        Err(e) => Err(e),
    }
}
async fn keep(st: &AppState, p: &Plugin, signer: &Account, new: Creds) -> Result<()> {
    let sealed = seal(st, p.id, signer.person, &new).map_err(broken)?;
    let before = lock(&signer.sealed).clone();
    let done = match signer.person {
        Some(user) => {
            sqlx::query("UPDATE plugin_people SET account = $3 WHERE plugin_id = $1 AND user_id = $2 AND account IS NOT DISTINCT FROM $4")
                .bind(p.id)
                .bind(user)
                .bind(&sealed)
                .bind(before)
        }
        None => sqlx::query("UPDATE plugins SET account = $2 WHERE id = $1 AND account IS NOT DISTINCT FROM $3")
            .bind(p.id)
            .bind(&sealed)
            .bind(before),
    };
    done.execute(&st.db).await.map_err(broken)?;
    *lock(&signer.sealed) = Some(sealed);
    *lock(&signer.creds) = Some(new);
    Ok(())
}
pub fn seal(st: &AppState, plugin: Uuid, person: Option<Uuid>, c: &Creds) -> anyhow::Result<String> {
    st.vault.seal(&account::place(plugin, person, "account"), &serde_json::to_string(c)?)
}

/// Отзывает токен на сайте. Не вышло — не беда: у нас его всё равно больше нет.
pub async fn revoke(st: &AppState, p: &Plugin, person: Option<Uuid>, c: &Creds) {
    let (Some(url), Some(app)) = (way(p).and_then(|w| w.revoke.as_ref()), app(st, p)) else { return };
    let token = if c.refresh.is_empty() { &c.token } else { &c.refresh };
    if c.way != LoginKind::OAuth || token.is_empty() {
        return;
    }
    let mut fields = vec![("token".to_string(), token.clone())];
    fields.extend(client(&app));
    let done = tokio::time::timeout(Duration::from_secs(5), post(st, p, person, url, fields)).await;
    if !matches!(done, Ok(Ok((200..=299, _)))) {
        tracing::warn!(plugin = p.about.key, "cannot revoke a token");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_read_from_any_answer() {
        let w = Login::oauth("https://a.example/a", "https://a.example/t");
        let old = Creds { refresh: "прежний".into(), agent: "Браузер".into(), ..Creds::default() };
        let c = taken(&w, 200, &json!({"access_token": "т", "expires_in": "3600"}), Some(&old)).unwrap();
        assert_eq!((c.token.as_str(), c.refresh.as_str(), c.agent.as_str()), ("т", "прежний", "Браузер"));
        assert!(c.ends_at.unwrap() > Utc::now() + TimeDelta::minutes(59));
        assert_eq!(taken(&w.clone().token_field("key"), 200, &json!({"key": "т"}), None).unwrap().token, "т");
        let e = taken(&w, 400, &json!({"error": "invalid_grant", "error_description": "код истёк"}), None).err().unwrap();
        assert!(e.text.ends_with("код истёк"));
        assert!(taken(&w, 200, &Value::Null, None).is_err());
    }
}
