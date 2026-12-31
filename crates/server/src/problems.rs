//! Сообщения о проблемах: что уходит разработчикам и как.
//!
//! Ключей с правами на сервере нет: чужих установок много, и достал бы их любой. Очищенный текст сервер шлёт прямо
//! в Sentry (User Feedback), посредника нет. Адрес проекта открытый и позволяет только присылать, поэтому лежит
//! в коде, а `DALYCINEMA_PROBLEMS_DSN` его меняет или выключает отправку. Не отправляем — сообщение остаётся администратору.

use std::{sync::LazyLock, time::Duration};

use regex::Regex;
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

/// Отзыв в формате Sentry. Ни человека, ни сервера здесь нет; по `event_id` видно, что это повтор.
fn envelope(p: &Parcel) -> String {
    let id = p.id.simple().to_string();
    let tags: serde_json::Map<_, _> = [
        ("screen", p.screen.as_deref()),
        ("client", Some(p.platform.as_str())),
        ("client.version", Some(p.app.as_str())),
        ("system", p.system.as_deref()),
    ]
    .into_iter()
    .filter_map(|(k, v)| Some((k.to_string(), v?.into())))
    .collect();
    let event = json!({
        "event_id": id,
        "platform": "other",
        "level": "info",
        "release": format!("dalycinema@{}", p.server),
        "contexts": { "feedback": { "message": p.text, "source": "dalycinema" } },
        "tags": tags,
        // Адрес сервера, с которого пришло, к отзыву не прикладывать
        "sdk": { "name": "dalycinema", "version": p.server, "settings": { "infer_ip": "never" } },
    });
    format!("{}\n{}\n{event}\n", json!({ "event_id": id }), json!({ "type": "feedback" }))
}

/// Ответ 200 ещё не значит «принято»: об исчерпанном лимите Sentry говорит заголовком.
fn limited(limits: Option<&str>) -> bool {
    limits.unwrap_or_default().split(',').filter(|l| !l.trim().is_empty()).any(|l| {
        let kinds = l.split(':').nth(1).unwrap_or_default();
        kinds.is_empty() || kinds.split(';').any(|k| k == "feedback")
    })
}

/// Что ответил Sentry на одно сообщение: код и упёрлись ли в лимит.
async fn post(st: &AppState, dsn: &Dsn, p: &Parcel) -> reqwest::Result<(u16, bool)> {
    let auth = format!("Sentry sentry_version=7, sentry_client=dalycinema/{}, sentry_key={}", p.server, dsn.key);
    let r = st
        .http
        .post(&dsn.envelope)
        .timeout(WAIT)
        .header("Content-Type", "application/x-sentry-envelope")
        .header("X-Sentry-Auth", auth)
        .body(envelope(p))
        .send()
        .await?;
    let limits = r.headers().get("x-sentry-rate-limits").and_then(|v| v.to_str().ok());
    Ok((r.status().as_u16(), limited(limits)))
}

/// Отправляет всё, чему пора.
pub async fn send(st: &AppState) -> anyhow::Result<()> {
    let Some(dsn) = &st.config.problems else { return Ok(()) };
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
             RETURNING id, outgoing, screen, platform, app, system, server",
        )
        .bind(TRIES)
        .fetch_optional(&st.db)
        .await?;
        let Some(parcel) = next else { return Ok(()) };
        match post(st, dsn, &parcel).await {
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
    fn a_limit_is_not_a_delivery() {
        assert!(!limited(None) && !limited(Some("60:error;transaction:organization")));
        assert!(limited(Some("60:error:key, 60:feedback:organization")) && limited(Some("60::organization")));
    }
}
