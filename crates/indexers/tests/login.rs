//! Вход по форме на вымышленном сайте в этом же процессе.

use std::sync::{Arc, Mutex};

use axum::{
    Router,
    extract::Request,
    http::{StatusCode, header},
    response::{Html, IntoResponse},
};
use dalycinema_indexers::{HUMAN, Kind, Login, Query, Source, Torrent};
use serde_json::json;

const PASS: &str = "п&роль<1";
const FORM: &str = "<form><input name=q></form><form id=login action='/enter' method=post><input type=hidden name=token value=t1>
    <input name=user><input type=password name=pass></form>";
type Log = Arc<Mutex<Vec<String>>>;

fn closed(port: u16, kind: Kind) -> Source {
    let auth =
        json!({"url": format!("http://127.0.0.1:{port}/login"), "fields": {"user": "{username}", "pass": "{password}"}, "check": ".out"});
    let config = match kind {
        Kind::Html => json!({"rows": ".row", "delayMs": 0, "auth": auth, "login": "#login",
            "fields": {"title": {"select": "a"}, "link": {"select": "a", "attr": "href"}}}),
        _ => json!({"delayMs": 0, "auth": auth, "fields": {"title": {"select": "t"}, "link": {"select": "l"}}}),
    };
    let page = if kind == Kind::Html { "find" } else { "json" };
    Source {
        kind,
        url: format!("http://127.0.0.1:{port}/{page}?q={{q}}"),
        config: serde_json::from_value(config).unwrap(),
        login: Some(Arc::new(Login::new("anna", PASS, ""))),
        ..Source::default()
    }
}

/// Сайт пускает только по cookie, которую выдаёт после формы. `sid` — какая сессия сейчас жива.
async fn site(sid: Arc<Mutex<String>>, form: &'static str) -> (u16, Log) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let log = Log::default();
    let seen = log.clone();
    let app = Router::new().fallback(move |r: Request| {
        let (sid, seen) = (sid.clone(), seen.clone());
        async move {
            let alive = format!("sid={}", sid.lock().unwrap());
            let inside = r.headers().get(header::COOKIE).is_some_and(|c| c == alive.as_str());
            let (path, query) = (r.uri().path().to_string(), r.uri().query().unwrap_or_default().to_string());
            let body = axum::body::to_bytes(r.into_body(), 1 << 20).await.unwrap();
            let body = String::from_utf8_lossy(&body).into_owned();
            let number = {
                let mut seen = seen.lock().unwrap();
                seen.push(path.clone());
                seen.len()
            };
            match path.as_str() {
                "/login" => Html(form).into_response(),
                "/enter" if body == "token=t1&pass=%D0%BF%26%D1%80%D0%BE%D0%BB%D1%8C%3C1&user=anna" => {
                    let next = format!("s{number}-long-value");
                    *sid.lock().unwrap() = next.clone();
                    let cookie = format!("sid={next}; Path=/");
                    (StatusCode::FOUND, [(header::LOCATION, "/home".to_string()), (header::SET_COOKIE, cookie)]).into_response()
                }
                "/enter" => Html(form).into_response(),
                _ if !inside => (StatusCode::FOUND, [(header::LOCATION, "/login")]).into_response(),
                "/home" => "<a class=out>выйти</a>".into_response(),
                "/json" => "[]".into_response(),
                "/get" => "d4:infode".into_response(),
                // Сайт повторяет запрос и сессию прямо на странице
                _ => format!("<div class=row><a href='/get'>Гавань</a></div>{query} {alive} п&amp;роль&lt;1").into_response(),
            }
        }
    });
    tokio::spawn(async move { axum::serve(listener, app).await });
    (port, log)
}
fn posts(log: &Log) -> usize {
    log.lock().unwrap().iter().filter(|l| *l == "/enter").count()
}
fn alive() -> Arc<Mutex<String>> {
    Arc::new(Mutex::new("ещё-никто".into()))
}

#[tokio::test]
async fn one_login_serves_everyone_and_renews_itself() {
    let sid = alive();
    let (port, log) = site(sid.clone(), FORM).await;
    let s = closed(port, Kind::Html);
    s.validate().unwrap();
    let words = ["Гавань".to_string(), "Harbour".into(), "Порт".into()];
    let q = Query { words: &words, ..Query::default() };
    let found = s.search(&q).await.unwrap().remove(0);
    assert_eq!(posts(&log), 1, "три запроса разом — один вход");
    assert!(matches!(s.open(found.link.as_deref(), None).await.unwrap(), Torrent::File(_)));
    assert_eq!(posts(&log), 1);
    // Сайт забыл сессию
    *sid.lock().unwrap() = "другая".into();
    assert!(matches!(s.open(found.link.as_deref(), None).await.unwrap(), Torrent::File(_)));
    assert_eq!(posts(&log), 2);
    // Сессия переживает перезапуск сервера
    let saved = s.login.as_ref().unwrap().jar.dump();
    let s = Source { login: Some(Arc::new(Login::new("anna", PASS, &saved))), ..s };
    s.search(&q).await.unwrap();
    assert_eq!(posts(&log), 2);
}

#[tokio::test]
async fn wrong_password_is_tried_twice_and_secrets_are_never_shown() {
    let (port, log) = site(alive(), FORM).await;
    let good = closed(port, Kind::Html);
    let s = Source { login: Some(Arc::new(Login::new("anna", "не-тот-пароль", ""))), ..good.clone() };
    let words = [PASS.to_string()];
    let q = Query { words: &words, ..Query::default() };
    for _ in 0..2 {
        let e = s.search(&q).await.unwrap_err().to_string();
        assert!(e.contains("вход не удался: проверьте"), "{e}");
    }
    let e = s.search(&q).await.unwrap_err().to_string();
    assert!(e.contains("дважды подряд") && e.contains("30 мин"), "{e}");
    assert_eq!(posts(&log), 2);
    let p = good.preview(&q).await;
    let text = p.sample.as_deref().unwrap();
    assert!(p.ok && text.contains("•••") && !text.contains("роль") && !text.contains("long-value"), "{text}");
}

#[tokio::test]
async fn robots_checks_and_strangers_do_not_get_the_password() {
    let words = ["a".to_string()];
    let q = Query { words: &words, ..Query::default() };
    let captcha =
        "<form action=/enter><input name=user><input type=password name=pass><div class='g-recaptcha' data-sitekey=1></div></form>";
    let (port, log) = site(alive(), captcha).await;
    assert_eq!(closed(port, Kind::Html).search(&q).await.unwrap_err().to_string(), HUMAN);
    assert_eq!(posts(&log), 0);
    let (port, log) = site(alive(), "<form action='http://localhost:1/enter'><input name=user><input name=pass></form>").await;
    let e = closed(port, Kind::Html).search(&q).await.unwrap_err().to_string();
    assert!(e.contains("на другой сайт: localhost"), "{e}");
    assert_eq!(*log.lock().unwrap(), ["/login"]);
    let s = closed(port, Kind::Html);
    let mut plain = s.clone();
    plain.config.auth.as_mut().unwrap().url = "http://films.invalid/login".into();
    let e = plain.search(&q).await.unwrap_err().to_string();
    assert!(e.contains("без шифрования"), "{e}");
    // Cookie администратора важнее формы: войти сам сервер уже не пытается
    let s = Source { cookie: Some("sid=чужая".into()), ..s };
    assert!(s.search(&q).await.is_err());
}

#[tokio::test]
async fn json_sources_log_in_too() {
    let (port, log) = site(alive(), FORM).await;
    let mut s = closed(port, Kind::Json);
    s.validate().unwrap();
    s.search(&Query { words: &["a".into()], ..Query::default() }).await.unwrap();
    assert_eq!(posts(&log), 1);
    s.config.auth.as_mut().unwrap().fields.remove("pass");
    assert!(s.validate().unwrap_err().to_string().contains("{password}"));
}
