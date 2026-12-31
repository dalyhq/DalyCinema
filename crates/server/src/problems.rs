//! Сообщения о проблемах: что уходит разработчикам и как.
//!
//! Ключей с правами на сервере нет: чужих установок много, и достал бы их любой. Очищенный текст сервер шлёт прямо
//! в Sentry (User Feedback), посредника нет. Адрес проекта открытый и позволяет только присылать, поэтому лежит
//! в коде, а `DALYCINEMA_PROBLEMS_DSN` его меняет или выключает отправку. Не отправляем — сообщение остаётся администратору.

use std::{sync::LazyLock, time::Duration};

use chrono::{DateTime, Utc};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgPool;
use tokio::task::JoinHandle;
use uuid::Uuid;

use crate::{AppState, logs};

const EVERY: Duration = Duration::from_secs(5 * 60);
const WAIT: Duration = Duration::from_secs(20);
/// Дальше повторять незачем: повторы идут всё реже, последний — через неделю с лишним
const TRIES: i32 = 12;
/// Название короче этого вырезаем, только если оно в кавычках: «Оно» и «Она» бывают просто словами
const SHORT: usize = 4;
/// Приложения и устройства: фильмы с такими названиями есть, но в сообщении это не они
const KEEP: &[&str] =
    &["Android", "Apple", "Bluetooth", "Chrome", "DalyCinema", "Firefox", "Google", "Mac", "Safari", "Windows", "YouTube"];

/// Пометки по-английски: их читают в issue, а не на экране
static RULES: LazyLock<Vec<(Regex, &str)>> = LazyLock::new(|| {
    [
        (r"[\w.+-]+@[\w-]+(?:\.[\w-]+)+", "[email]"),
        (r"(?i)\b[a-z][a-z0-9+.-]*://\S+", "[address]"),
        (r"(?i)\bmagnet:\S+", "[address]"),
        // Файл раньше пути: название в имени файла бывает с пробелами
        (r"(?i)[^\s/\\]+\.(?:mkv|mp4|m4v|avi|mov|ts|webm|srt|ass|torrent)\b", "[file]"),
        (r"(?:[A-Za-z]:)?(?:[/\\][^\s/\\]+){2,}[/\\]?", "[path]"),
        (r"\b\d{1,3}(?:\.\d{1,3}){3}(?::\d+)?\b", "[address]"),
        (r"(?i)\b(?:[0-9a-f]{1,4}:){3,7}[0-9a-f]{1,4}\b|\b(?:[0-9a-f]{1,4}:){1,6}:[0-9a-f:]*", "[address]"),
        (r"(?i)\b(?:[a-z0-9](?:[a-z0-9-]*[a-z0-9])?\.)+(?:[a-z]{2,24})(?::\d+)?\b", "[address]"),
        (r"(?i)\blocalhost(?::\d+)?\b", "[address]"),
        (r"\+\d[\d\s()-]{8,}\d", "[phone]"),
        (r"(^|\s)@\w{3,}", "$1[name]"),
    ]
    .into_iter()
    .filter_map(|(r, to)| Some((Regex::new(r).ok()?, to)))
    .collect()
});

/// Как искать слово в тексте.
enum Find {
    /// Целиком, без учёта регистра
    Any,
    /// Только в кавычках: само по себе это обычное слово
    Quoted,
    /// С большой буквы не в начале предложения: «не играет Маяк», но не «Маяк не играет»
    Proper,
}

fn drop_word(text: &str, word: &str, find: Find, to: &str) -> String {
    let w = regex::escape(word.trim());
    let rule = match find {
        Find::Any => format!(r"(?i)(^|[^\p{{L}}\p{{N}}]){w}($|[^\p{{L}}\p{{N}}])"),
        Find::Quoted => format!(r#"(?i)([«"“„]){w}([»"”“])"#),
        Find::Proper => format!(r#"([\p{{L}}\p{{N}}\]),;:»”"] +[(«"“„]?){w}($|[^\p{{L}}\p{{N}}])"#),
    };
    match Regex::new(&rule) {
        Ok(r) => {
            let to = format!("${{1}}{to}${{2}}");
            // Соседние совпадения делят один пробел: второй проход берёт оставшееся
            let once = r.replace_all(text, to.as_str()).into_owned();
            r.replace_all(&once, to.as_str()).into_owned()
        }
        Err(_) => text.into(),
    }
}

/// Имя в падежах: «у Веры», «с Марком». Только с большой буквы, иначе заденет обычные слова.
fn drop_cases(text: &str, name: &str) -> String {
    let stem = name.trim().trim_end_matches(['а', 'я', 'й', 'ь', 'о', 'е', 'и', 'ы']);
    let cyrillic = stem.chars().all(|c| matches!(c, 'А'..='я' | 'Ё' | 'ё'));
    if !cyrillic || stem.chars().count() < 3 || !stem.starts_with(char::is_uppercase) {
        return text.into();
    }
    match Regex::new(&format!(r"(^|[^\p{{L}}\p{{N}}]){stem}\p{{L}}{{0,3}}")) {
        Ok(r) => r.replace_all(text, "${1}[name]").into_owned(),
        Err(_) => text.into(),
    }
}

/// Текст без секретов, адресов, путей, людей и названий.
fn strip(text: &str, people: &[String], titles: &[String]) -> String {
    let mut out = logs::clean(text);
    // Название файла и адрес содержат и название фильма: сперва целое, потом части
    for (rule, to) in RULES.iter() {
        out = rule.replace_all(&out, *to).into_owned();
    }
    let mut titles: Vec<&String> = titles.iter().filter(|t| !t.trim().is_empty() && !KEEP.contains(&t.trim())).collect();
    titles.sort_by_key(|t| std::cmp::Reverse(t.len()));
    for t in titles {
        if t.trim().contains(' ') && t.chars().count() >= SHORT {
            out = drop_word(&out, t, Find::Any, "[title]");
            continue;
        }
        out = drop_word(&out, t, Find::Quoted, "[title]");
        if t.trim().starts_with(char::is_uppercase) && t.trim().chars().count() >= 3 {
            out = drop_word(&out, t, Find::Proper, "[title]");
        }
    }
    // Полное имя раньше его частей, иначе от него останется фамилия
    let mut people: Vec<&String> = people.iter().filter(|p| p.trim().chars().count() >= 3).collect();
    people.sort_by_key(|p| std::cmp::Reverse(p.len()));
    for p in people {
        out = drop_cases(&drop_word(&out, p, Find::Any, "[name]"), p);
    }
    out
}

/// То же с людьми и медиатекой этого сервера.
pub async fn outgoing(db: &PgPool, text: &str) -> sqlx::Result<String> {
    // Имена — все: в тексте они стоят в падежах, поиском по подстроке их не найти
    let people =
        sqlx::query_scalar("SELECT DISTINCT n FROM users u, LATERAL unnest(string_to_array(u.name, ' ') || u.name) n WHERE n <> ''")
            .fetch_all(db)
            .await?;
    let titles = sqlx::query_scalar(
        "SELECT DISTINCT n FROM titles t, LATERAL unnest(ARRAY[t.title, t.original_title, t.native_title]) n
         WHERE n <> '' AND strpos(lower($1), lower(n)) > 0",
    )
    .bind(text)
    .fetch_all(db)
    .await?;
    Ok(strip(text, &people, &titles))
}

#[derive(Debug, sqlx::FromRow)]
struct Parcel {
    id: Uuid,
    #[sqlx(rename = "outgoing")]
    text: String,
    screen: Option<String>,
    platform: String,
    app: String,
    system: Option<String>,
    server: String,
    at: DateTime<Utc>,
    trail: sqlx::types::Json<Vec<Step>>,
    shot: Option<Vec<u8>>,
}

/// Шаг перед проблемой: какой экран открыли, что ответил сервер.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Step {
    /// Сколько секунд назад
    ago: u32,
    kind: StepKind,
    what: String,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum StepKind {
    Screen,
    Api,
}

const STEPS: usize = 30;

/// Только вид экрана и адрес запроса без номеров и слов из поиска: по шагам не видно, что человек смотрел.
pub fn steps(raw: Vec<Step>) -> Vec<Step> {
    let skip = raw.len().saturating_sub(STEPS);
    let shape = |s: &str| !s.is_empty() && s.len() <= 40 && s.chars().all(|c| c.is_ascii_lowercase() || c == '-');
    raw.into_iter()
        .skip(skip)
        .filter_map(|s| {
            let what = match s.kind {
                StepKind::Screen => Some(s.what.clone()).filter(|w| shape(w)),
                StepKind::Api => {
                    let mut parts = s.what.split(' ');
                    let (method, path, status) = (parts.next()?, parts.next()?, parts.next()?);
                    let known = matches!(method, "GET" | "POST" | "PUT" | "PATCH" | "DELETE") && path.len() <= 200;
                    let status: u16 = status.parse().ok()?;
                    let path = path
                        .split(['?', '#'])
                        .next()
                        .unwrap_or_default()
                        .split('/')
                        .map(|p| if p.is_empty() || shape(p) { p } else { "{id}" });
                    known.then(|| format!("{method} {} {status}", path.collect::<Vec<_>>().join("/")))
                }
            }?;
            Some(Step { what, ago: s.ago.min(3600), kind: s.kind })
        })
        .collect()
}

/// Ошибка программы, пойманная приложением.
#[derive(Deserialize)]
pub struct Failure {
    /// Вид ошибки: `TypeError`
    kind: String,
    #[serde(default)]
    message: String,
    /// Стек: первой — строка, где упало
    #[serde(default)]
    frames: Vec<Frame>,
    /// Приложение закрылось само, а не показало ошибку
    #[serde(default)]
    crash: bool,
}
#[derive(Deserialize)]
struct Frame {
    /// Адрес в памяти: у Apple вместо имён, их Sentry находит по dSYM
    address: Option<u64>,
    /// Чей это код: у Apple
    image: Option<Image>,
    /// Файл сборки (`_nuxt/x.js`) или исходника (`Player.kt`)
    file: Option<String>,
    /// Класс: у Kotlin и C#
    module: Option<String>,
    function: Option<String>,
    line: Option<u32>,
    column: Option<u32>,
}

#[derive(Deserialize)]
struct Image {
    name: String,
    uuid: Uuid,
    /// Куда загружен
    base: u64,
}

/// Где случилось.
pub struct Place {
    pub screen: Option<String>,
    pub platform: String,
    pub app: String,
    pub system: Option<String>,
    pub trail: Vec<Step>,
}

/// Проект Sentry, куда уходят сообщения. Ключ в адресе открытый: по нему можно только прислать, а не прочитать.
#[derive(Clone, Debug)]
pub struct Dsn {
    envelope: String,
    key: String,
}

impl Dsn {
    pub fn parse(dsn: &str) -> anyhow::Result<Self> {
        let wrong = || anyhow::anyhow!("a Sentry DSN looks like https://key@o1.ingest.sentry.io/2");
        let u = url::Url::parse(dsn.trim()).map_err(|_| wrong())?;
        let (before, project) = u.path().trim_end_matches('/').rsplit_once('/').ok_or_else(wrong)?;
        let digits = !project.is_empty() && project.chars().all(|c| c.is_ascii_digit());
        if !matches!(u.scheme(), "http" | "https") || u.username().is_empty() || !digits {
            return Err(wrong());
        }
        let host = u.host_str().ok_or_else(wrong)?;
        let port = u.port().map(|p| format!(":{p}")).unwrap_or_default();
        Ok(Self { envelope: format!("{}://{host}{port}{before}/api/{project}/envelope/", u.scheme()), key: u.username().to_string() })
    }
}

const SERVER: &str = env!("CARGO_PKG_VERSION");

/// Релиз — версия приложения у человека, а не сервера: по нему видно, что приложение старое.
fn release(app: &str) -> String {
    format!("dalycinema@{}", app.split([' ', '(']).next().unwrap_or(app))
}

/// Чей это сервер: случайный номер — всегда, адрес — только если администратор разрешил.
struct Home {
    id: Uuid,
    url: Option<String>,
}

async fn home(st: &AppState) -> anyhow::Result<Home> {
    let id = sqlx::query_scalar("SELECT installation FROM server_settings").fetch_one(&st.db).await?;
    let url = if st.settings().await?.address_to_developers { origin(&st.config.public_url) } else { None };
    Ok(Home { id, url })
}

/// Без пути, имени и пароля: в адресе прокси они бывают.
fn origin(url: &str) -> Option<String> {
    let o = url::Url::parse(url).ok()?.origin();
    o.is_tuple().then(|| o.ascii_serialization())
}

fn tags(
    screen: Option<&str>,
    platform: &str,
    app: &str,
    system: Option<&str>,
    server: &str,
    home: &Home,
) -> serde_json::Map<String, serde_json::Value> {
    let id = home.id.to_string();
    [
        ("screen", screen),
        ("client", Some(platform)),
        ("client.version", Some(app)),
        ("system", system),
        ("server.version", Some(server)),
        ("server.id", Some(&id)),
        ("server.url", home.url.as_deref()),
    ]
    .into_iter()
    .filter_map(|(k, v)| Some((k.to_string(), v?.into())))
    .collect()
}

fn crumbs(trail: &[Step], at: DateTime<Utc>) -> serde_json::Value {
    let list: Vec<_> = trail
        .iter()
        .map(|s| {
            let bad = s.kind == StepKind::Api;
            json!({
                "timestamp": (at - chrono::TimeDelta::seconds(s.ago.into())).timestamp(),
                "category": if bad { "api" } else { "navigation" },
                "level": if bad { "error" } else { "info" },
                "message": s.what,
            })
        })
        .collect();
    json!({ "values": list })
}

/// Шаги словами: у отзыва Sentry не показывает хлебных крошек.
fn story(trail: &[Step]) -> String {
    trail.iter().map(|s| format!("-{}s {}", s.ago, s.what)).collect::<Vec<_>>().join("\n")
}

/// Без этого Sentry по адресу сервера дописывает город. Одного `infer_ip` мало: он убирает только сам адрес.
fn nobody() -> serde_json::Value {
    json!({ "geo": {} })
}

/// Отзыв в формате Sentry. Ни человека, ни сервера здесь нет; по `event_id` видно, что это повтор.
fn envelope(p: &Parcel, home: &Home) -> Vec<u8> {
    let id = p.id.simple().to_string();
    let event = json!({
        "event_id": id,
        "platform": "other",
        "level": "info",
        "release": release(&p.app),
        "timestamp": p.at.timestamp(),
        "contexts": { "feedback": { "message": p.text, "source": "dalycinema" }, "steps": { "before": story(&p.trail) } },
        "tags": tags(p.screen.as_deref(), &p.platform, &p.app, p.system.as_deref(), &p.server, home),
        "breadcrumbs": crumbs(&p.trail, p.at),
        "user": nobody(),
        "sdk": { "name": "dalycinema", "version": p.server, "settings": { "infer_ip": "never" } },
    });
    let mut out = format!("{}\n{}\n{event}\n", json!({ "event_id": id }), json!({ "type": "feedback" })).into_bytes();
    if let Some(shot) = &p.shot {
        let about = json!({ "type": "attachment", "length": shot.len(), "filename": "screenshot.jpg", "content_type": "image/jpeg" });
        out.extend_from_slice(format!("{about}\n").as_bytes());
        out.extend_from_slice(shot);
        out.push(b'\n');
    }
    out
}

/// Слово из кода: имя функции, файла, класса. Адреса и названия такими не бывают.
fn code(s: Option<String>) -> Option<String> {
    s.filter(|s| !s.is_empty() && s.len() <= 200 && s.chars().all(|c| c.is_ascii_alphanumeric() || "._$/<>-`+[] ".contains(c)))
}

const FRAMES: usize = 100;

/// Номер таблицы имён R8: Android собирает две сборки, и у каждой версии таблица своя. Тот же считает `ops/release.sh`
fn mapping(platform: &str, app: &str) -> Uuid {
    let build = if platform == "quest" { "quest" } else { "handset" };
    Uuid::new_v5(&Uuid::NAMESPACE_DNS, format!("dalycinema-{build}-{}", app.split([' ', '(']).next().unwrap_or(app)).as_bytes())
}

/// Ошибка в формате Sentry: `message` уже очищен.
fn failure_event(f: Failure, message: &str, p: &Place, home: &Home) -> serde_json::Value {
    let web = p.platform == "web";
    let kind = match p.platform.as_str() {
        "web" => "javascript",
        "android" | "androidtv" | "quest" => "java",
        "windows" => "csharp",
        _ => "cocoa",
    };
    let mut images: Vec<serde_json::Value> = vec![];
    if kind == "java" {
        images.push(json!({ "type": "proguard", "uuid": mapping(&p.platform, &p.app) }));
    }
    for i in f.frames.iter().take(FRAMES).filter_map(|x| x.image.as_ref()) {
        let image =
            json!({ "type": "macho", "debug_id": i.uuid, "code_file": code(Some(i.name.clone())), "image_addr": format!("{:#x}", i.base) });
        if !images.contains(&image) {
            images.push(image);
        }
    }
    let frames: Vec<_> = f
        .frames
        .into_iter()
        .take(FRAMES)
        .map(|x| {
            let file = code(x.file).map(|n| if web { format!("app:///{}", n.trim_start_matches('/')) } else { n });
            let package = x.image.and_then(|i| code(Some(i.name)));
            // У Android имена сжаты: свой ли код, Sentry решит сам, когда их вернёт
            let own = match kind {
                "cocoa" => Some(package.as_deref() == Some("DalyCinema")),
                "csharp" => Some(x.module.as_deref().is_some_and(|m| m.starts_with("DalyCinema"))),
                "java" => None,
                _ => Some(true),
            };
            json!({ "instruction_addr": x.address.map(|a| format!("{a:#x}")), "package": package, "filename": file, "abs_path": file, "module": code(x.module), "function": code(x.function), "lineno": x.line, "colno": x.column, "in_app": own })
        })
        // Sentry ждёт место падения последним
        .rev()
        .collect();
    let now = Utc::now();
    json!({
        "event_id": Uuid::new_v4().simple().to_string(),
        "timestamp": now.timestamp(),
        "platform": kind,
        "level": if f.crash { "fatal" } else { "error" },
        "debug_meta": { "images": images },
        "release": release(&p.app),
        "exception": { "values": [{ "type": code(Some(f.kind)).unwrap_or_else(|| "Error".into()), "value": message, "mechanism": { "type": "app", "handled": !f.crash }, "stacktrace": (!frames.is_empty()).then(|| json!({ "frames": frames })) }] },
        "tags": tags(p.screen.as_deref(), &p.platform, &p.app, p.system.as_deref(), SERVER, home),
        "breadcrumbs": crumbs(&p.trail, now),
        "user": nobody(),
        "sdk": { "name": "dalycinema", "version": SERVER, "settings": { "infer_ip": "never" } },
    })
}

/// Ошибка уходит один раз и без очереди: пропала — придёт следующая такая же.
pub async fn failure(st: &AppState, dsn: &Dsn, f: Failure, place: Place) -> anyhow::Result<()> {
    let short: String = f.message.chars().take(500).collect();
    let message = outgoing(&st.db, &short).await?;
    let event = failure_event(f, &message, &place, &home(st).await?);
    let body = format!("{}\n{}\n{event}\n", json!({ "event_id": event["event_id"] }), json!({ "type": "event" }));
    let (status, _) = post(st, dsn, body.into_bytes()).await?;
    anyhow::ensure!((200..300).contains(&status), "sentry said {status}");
    Ok(())
}

/// Ответ 200 ещё не значит «принято»: об исчерпанном лимите Sentry говорит заголовком.
fn limited(limits: Option<&str>) -> bool {
    limits.unwrap_or_default().split(',').filter(|l| !l.trim().is_empty()).any(|l| {
        let kinds = l.split(':').nth(1).unwrap_or_default();
        kinds.is_empty() || kinds.split(';').any(|k| k == "feedback")
    })
}

/// Что ответил Sentry на одно сообщение: код и упёрлись ли в лимит.
async fn post(st: &AppState, dsn: &Dsn, body: Vec<u8>) -> reqwest::Result<(u16, bool)> {
    let auth = format!("Sentry sentry_version=7, sentry_client=dalycinema/{SERVER}, sentry_key={}", dsn.key);
    let r = st
        .http
        .post(&dsn.envelope)
        .timeout(WAIT)
        .header("Content-Type", "application/x-sentry-envelope")
        .header("X-Sentry-Auth", auth)
        .body(body)
        .send()
        .await?;
    let limits = r.headers().get("x-sentry-rate-limits").and_then(|v| v.to_str().ok());
    Ok((r.status().as_u16(), limited(limits)))
}

/// Отправляет всё, чему пора.
pub async fn send(st: &AppState) -> anyhow::Result<()> {
    let Some(dsn) = &st.config.problems else { return Ok(()) };
    let home = home(st).await?;
    loop {
        // Отправку выключили — ждавшее не уйдёт и тогда, когда её включат снова
        sqlx::query(
            "UPDATE problems SET send_at = NULL WHERE send_at IS NOT NULL AND (NOT $1 OR EXISTS (
                 SELECT 1 FROM users u WHERE u.id = user_id AND (u.settings->>'shareProblems')::boolean IS FALSE))",
        )
        .bind(st.settings().await?.problems_to_developers)
        .execute(&st.db)
        .await?;
        // Следующую попытку назначаем до отправки: оборвётся сервер — сообщение не застрянет и не уйдёт дважды разом
        let next: Option<Parcel> = sqlx::query_as(
            "UPDATE problems SET tries = tries + 1, send_at = CASE WHEN tries + 1 < $1 THEN now() + make_interval(mins => 5 * (1 << tries)) END
             WHERE id = (SELECT id FROM problems WHERE send_at <= now() ORDER BY send_at LIMIT 1 FOR UPDATE SKIP LOCKED)
             RETURNING id, outgoing, screen, platform, app, system, server, at, trail, shot",
        )
        .bind(TRIES)
        .fetch_optional(&st.db)
        .await?;
        let Some(parcel) = next else { return Ok(()) };
        match post(st, dsn, envelope(&parcel, &home)).await {
            Ok((200..=299, false)) => {
                sqlx::query("UPDATE problems SET sent_at = now(), send_at = NULL WHERE id = $1").bind(parcel.id).execute(&st.db).await?;
            }
            // Sentry понял и отказал: повтор ничего не изменит
            Ok((s @ 400..=499, _)) if ![408, 425, 429].contains(&s) => {
                tracing::warn!(status = s, "problem report refused");
                sqlx::query("UPDATE problems SET send_at = NULL WHERE id = $1").bind(parcel.id).execute(&st.db).await?;
            }
            Ok((s, _)) => {
                tracing::warn!(status = s, "problem report delayed");
                return Ok(());
            }
            Err(e) => {
                tracing::warn!(error = %e.without_url(), "problem report delayed");
                return Ok(());
            }
        }
    }
}

pub fn spawn(st: AppState) -> JoinHandle<()> {
    tokio::spawn(async move {
        if st.config.problems.is_none() {
            return;
        }
        loop {
            if let Err(e) = send(&st).await {
                tracing::warn!(error = %e, "send problem reports");
            }
            tokio::time::sleep(EVERY).await;
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clean(text: &str) -> String {
        strip(text, &["Вера".into(), "Марк".into(), "Марк Осипов".into()], &["Стеклянный парус".into(), "Звук".into(), "Glass Sail".into()])
    }

    #[test]
    fn personal_things_stay_home() {
        for (text, want) in [
            ("Пишите на vera.k+tv@example.com", "Пишите на [email]"),
            ("Не открывается https://kino.example.org/title/42?token=abc", "Не открывается [address]"),
            ("Сервер kino.example.org:8500 молчит", "Сервер [address] молчит"),
            ("Дома 192.168.1.20:8500 и localhost:3500", "Дома [address] и [address]"),
            ("Адрес fe80::1ff:fe23:4567:890a не открылся", "Адрес [address] не открылся"),
            ("Файл /media/movies/x.mkv не играет", "Файл [path] не играет"),
            (r"Лежит в D:\Кино\Новое", "Лежит в [path]"),
            ("Файл Parus.2021.mkv не играет", "Файл [file] не играет"),
            ("На стеклянный парус нет звука", "На [title] нет звука"),
            ("«Звук» не открывается", "«[title]» не открывается"),
            ("Не играет Звук, хотя звук есть", "Не играет [title], хотя звук есть"),
            ("Смотрели с Марком у Веры", "Смотрели с [name] у [name]"),
            ("Вместе с Вера, Вера и Марк Осипов", "Вместе с [name], [name] и [name]"),
            ("Позвоните +49 170 0000000", "Позвоните [phone]"),
        ] {
            assert_eq!(clean(text), want);
        }
    }

    #[test]
    fn the_problem_itself_survives() {
        for text in [
            "Звук отстаёт на 2.5 секунды, версия 1.2.0",
            "Во весь экран не открывается окно «Настройки»",
            "Кнопка и/или ползунок: 16:9, 1080p, 10-bit",
            "После 00:41:07 картинка замирает.Потом идёт",
        ] {
            assert_eq!(clean(text), text);
        }
    }

    #[test]
    fn dsn_gives_the_envelope_address() {
        let d = Dsn::parse("https://abc@o1.ingest.de.sentry.io/42").unwrap();
        assert_eq!((d.envelope.as_str(), d.key.as_str()), ("https://o1.ingest.de.sentry.io/api/42/envelope/", "abc"));
        let own = Dsn::parse("http://abc@127.0.0.1:9000/sentry/7").unwrap();
        assert_eq!(own.envelope, "http://127.0.0.1:9000/sentry/api/7/envelope/");
        for bad in ["", "https://o1.ingest.sentry.io/42", "https://abc@o1.ingest.sentry.io/", "ftp://abc@example.com/1"] {
            assert!(Dsn::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn steps_say_nothing_about_titles() {
        let step = |kind, what: &str| Step { ago: 5, kind, what: what.into() };
        let got = steps(vec![
            step(StepKind::Screen, "player"),
            step(StepKind::Screen, "Стеклянный парус"),
            step(StepKind::Api, "GET /api/titles/42?name=Парус 502"),
            step(StepKind::Api, "GET /api/people/Вера 404"),
            step(StepKind::Api, "что-то ещё"),
        ]);
        assert_eq!(
            got.iter().map(|s| s.what.as_str()).collect::<Vec<_>>(),
            ["player", "GET /api/titles/{id} 502", "GET /api/people/{id} 404"].to_vec()
        );
    }

    fn somewhere() -> Home {
        Home { id: Uuid::nil(), url: None }
    }

    #[test]
    fn the_address_goes_without_its_secrets() {
        assert_eq!(origin("https://user:secret@kino.example.org:8443/cinema?x=1").as_deref(), Some("https://kino.example.org:8443"));
        let place = Place { screen: None, platform: "web".into(), app: "1.1.0".into(), system: None, trail: vec![] };
        let f = |url| {
            let f = serde_json::from_value(json!({ "kind": "Error" })).unwrap();
            failure_event(f, "", &place, &Home { id: Uuid::nil(), url })["tags"].clone()
        };
        assert_eq!((&f(None)["server.id"], f(None).get("server.url")), (&json!(Uuid::nil()), None));
        assert_eq!(f(Some("https://kino.example.org".into()))["server.url"], json!("https://kino.example.org"));
    }

    #[test]
    fn a_failure_keeps_the_app_version_and_the_place() {
        let f: Failure = serde_json::from_value(json!({ "kind": "TypeError", "frames": [
            { "file": "_nuxt/a.js", "function": "play", "line": 1, "column": 42 },
            { "file": "https://kino.example.org/x.js?q=1", "function": "Стеклянный парус" },
        ] }))
        .unwrap();
        let place = Place { screen: Some("player".into()), platform: "web".into(), app: "1.1.0 (7)".into(), system: None, trail: vec![] };
        let e = failure_event(f, "x is null", &place, &somewhere());
        assert_eq!((&e["release"], &e["tags"]["server.version"]), (&json!("dalycinema@1.1.0"), &json!(SERVER)));
        let frames = e["exception"]["values"][0]["stacktrace"]["frames"].as_array().unwrap();
        assert_eq!((&frames[1]["filename"], &frames[1]["colno"]), (&json!("app:///_nuxt/a.js"), &json!(42)));
        assert_eq!(e["user"], json!({ "geo": {} }));
        assert!(!e.to_string().contains("example") && !e.to_string().contains("парус"));
    }

    #[test]
    fn an_apple_crash_has_addresses_and_their_images() {
        let id = "0a1b2c3d-0000-4000-8000-000000000001";
        let own = json!({ "name": "DalyCinema", "uuid": id, "base": 4096 });
        let f: Failure = serde_json::from_value(json!({ "kind": "SIGTRAP", "crash": true, "frames": [
            { "address": 4660, "image": own }, { "address": 4700, "image": own },
            { "address": 9000, "image": { "name": "SwiftUI", "uuid": "0a1b2c3d-0000-4000-8000-000000000002", "base": 8192 } },
        ] }))
        .unwrap();
        let place = Place { screen: None, platform: "ios".into(), app: "1.3.0 (5)".into(), system: None, trail: vec![] };
        let e = failure_event(f, "", &place, &somewhere());
        let frames = &e["exception"]["values"][0]["stacktrace"]["frames"];
        assert_eq!(
            (&frames[2]["instruction_addr"], &frames[2]["in_app"], &frames[0]["in_app"]),
            (&json!("0x1234"), &json!(true), &json!(false))
        );
        assert_eq!(e["debug_meta"]["images"].as_array().unwrap().len(), 2);
        assert_eq!((&e["level"], &e["platform"]), (&json!("fatal"), &json!("cocoa")));
    }

    #[test]
    fn the_mapping_id_is_the_one_the_release_script_uploads() {
        // python3 -c 'import uuid; print(uuid.uuid5(uuid.NAMESPACE_DNS, "dalycinema-handset-1.3.0"))'
        assert_eq!(mapping("androidtv", "1.3.0 (202612310000)").to_string(), "9e2f4195-d6c2-5ea7-bc50-7c67578d55f1");
    }

    #[test]
    fn a_limit_is_not_a_delivery() {
        assert!(!limited(None) && !limited(Some("60:error;transaction:organization")));
        assert!(limited(Some("60:error:key, 60:feedback:organization")) && limited(Some("60::organization")));
    }
}
