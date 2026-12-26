//! Поиск и открытие раздач на вымышленном сайте в этом же процессе.

use std::sync::{Arc, Mutex};

use axum::{
    Router,
    extract::Request,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use dalycinema_indexers::{Config, Kind, Query, Source, Torrent, presets};
use serde_json::json;

const COOKIE: &str = "uid=7; pass=secret-pass";
const KEY: &str = "secret-key";

type Log = Arc<Mutex<Vec<(String, bool)>>>;

/// Записывает адрес каждого запроса (у POST — ещё вид и тело) и то, пришли ли с ним cookie или заголовок источника.
async fn serve(answer: impl Fn(&str, bool) -> Response + Clone + Send + Sync + 'static) -> (u16, Log) {
    let log = Log::default();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen = log.clone();
    let app = Router::new().fallback(move |r: Request| {
        let secret = r.headers().get(header::COOKIE).is_some_and(|c| c == COOKIE) || r.headers().contains_key("x-pass");
        let (seen, answer) = (seen.clone(), answer.clone());
        async move {
            let mut path = r.uri().to_string();
            if r.method() == "POST" {
                let kind = r.headers()[header::CONTENT_TYPE].to_str().unwrap().rsplit(['/', '-']).next().unwrap().to_string();
                let body = axum::body::to_bytes(r.into_body(), 1 << 20).await.unwrap();
                path = format!("{path} {kind} {}", String::from_utf8_lossy(&body));
            }
            seen.lock().unwrap().push((path.clone(), secret));
            answer(&path, secret)
        }
    });
    tokio::spawn(async move { axum::serve(listener, app).await });
    (port, log)
}

fn to(url: String) -> Response {
    (StatusCode::FOUND, [(header::LOCATION, url)]).into_response()
}

fn source(kind: Kind, url: String, config: serde_json::Value) -> Source {
    let config: Config = serde_json::from_value(config).unwrap();
    Source { kind, url, config, api_key: Some(KEY.into()), cookie: Some(COOKIE.into()), ..Source::default() }
}
fn html(port: u16) -> Source {
    let config = json!({
        "rows": ".row", "delayMs": 0, "headers": {"X-Pass": "1"}, "categories": {"movie": "1&hd=1"}, "details": {"link": {"regex": r"href='(/get/\d+)'"}},
        "fields": {"title": {"select": "a"}, "details": {"select": "a", "attr": "href"}},
    });
    source(Kind::Html, format!("http://127.0.0.1:{port}/find?q={{q}}&s={{season:02}}&e={{episode}}&c={{categories}}"), config)
}

#[tokio::test]
async fn search_then_open() {
    let (port, log) = serve(|path, secret| match path {
        _ if !secret => StatusCode::FORBIDDEN.into_response(),
        "/view/1" => "<a href='/get/1'>скачать</a>".into_response(),
        "/view/2" => "<a href='/get/2'>скачать</a>".into_response(),
        "/view/3" => "<p>войдите</p>".into_response(),
        "/get/1" => "d4:infode".into_response(),
        "/get/2" => to("magnet:?xt=urn:btih:ab".into()),
        "/get/3" => "<html>войдите".into_response(),
        "/get/4" => vec![b'd'; (10 << 20) + 1].into_response(),
        _ => "<div class=row><a href='/view/1'>Тихая гавань</a></div>".into_response(),
    })
    .await;
    let s = html(port);
    s.validate().unwrap();
    let words = ["Гавань: море & «ночь» (2020)".to_string(), "Harbour".into()];
    let found = s.search(&Query { words: &words, kind: Some("movie"), season: Some(3), episode: Some(4) }).await.unwrap();
    assert_eq!(found.len(), 1, "одинаковые находки сливаются");
    let q = "%D0%93%D0%B0%D0%B2%D0%B0%D0%BD%D1%8C%20%D0%BC%D0%BE%D1%80%D0%B5%20%C2%AB%D0%BD%D0%BE%D1%87%D1%8C%C2%BB%202020";
    let mut asked: Vec<String> = log.lock().unwrap().iter().map(|l| l.0.clone()).collect();
    asked.sort();
    assert_eq!(asked, [format!("/find?q={q}&s=03&e=4&c=1&hd=1"), "/find?q=Harbour&s=03&e=4&c=1&hd=1".into()]);

    let url = |p: &str| format!("http://127.0.0.1:{port}{p}");
    assert_eq!(s.open(None, found[0].details.as_deref()).await.unwrap(), Torrent::File("d4:infode".into()));
    assert_eq!(s.open(None, Some(&url("/view/2"))).await.unwrap(), Torrent::Magnet("magnet:?xt=urn:btih:ab".into()));
    for (link, details, error) in
        [(None, "/view/3", "нет ссылки"), (Some("/get/3"), "", "просит войти"), (Some("/get/4"), "", "больше 10 МБ")]
    {
        let e = s.open(link.map(url).as_deref(), Some(&url(details))).await.unwrap_err().to_string();
        assert!(e.contains(error), "{e}");
    }
}

#[tokio::test]
async fn secrets_do_not_leave_the_site() {
    let (other, seen) = serve(|_, _| "<div class=row><a href='/view/1'>Тихая гавань</a></div>".into_response()).await;
    let (port, own) = serve(move |path, _| match path {
        "/loop" => to("/loop".into()),
        _ => to(format!("http://localhost:{other}/moved")),
    })
    .await;
    let s = html(port);
    let found = s.search(&Query { words: &["гавань".into()], ..Query::default() }).await.unwrap();
    // Относительная ссылка раскрывается от страницы, на которую привела переадресация
    assert_eq!(found[0].details, Some(format!("http://localhost:{other}/view/1")));
    let _ = s.open(None, found[0].details.as_deref()).await;
    assert!(own.lock().unwrap().iter().all(|r| r.1));
    let seen = seen.lock().unwrap().clone();
    assert!(seen.len() == 2 && seen.iter().all(|r| !r.1), "{seen:?}");
    let e = s.open(Some(&format!("http://127.0.0.1:{port}/loop")), None).await.unwrap_err();
    assert!(e.to_string().contains("по кругу"));
}

#[tokio::test]
async fn outer_source_cannot_reach_home() {
    let (port, seen) = serve(|_, _| "d".into_response()).await;
    let s = source(Kind::Rss, "http://1.1.1.1/feed".into(), json!({}));
    for host in ["127.0.0.1", "localhost", "[::1]", "2130706433"] {
        assert!(s.open(Some(&format!("http://{host}:{port}/x")), None).await.is_err(), "{host}");
    }
    assert!(seen.lock().unwrap().is_empty());
}

#[tokio::test]
async fn errors_and_samples_hide_secrets() {
    let (port, _) = serve(|path, _| match path {
        p if p.starts_with("/blocked") => (StatusCode::FORBIDDEN, format!("нельзя {p} {COOKIE}")).into_response(),
        p if p.starts_with("/big") => vec![b' '; (8 << 20) + 1].into_response(),
        p => format!(r#"<error code="100" description="плохой ключ {}"/>"#, p.replace('&', "&amp;")).into_response(),
    })
    .await;
    let at = |path: &str| format!("http://127.0.0.1:{port}{path}");
    let q = Query { words: &["а".into()], ..Query::default() };
    let e = source(Kind::Torznab, at("/api"), json!({})).search(&q).await.unwrap_err().to_string();
    assert!(e.contains("плохой ключ") && e.contains("•••") && !e.contains(KEY), "{e}");

    let rules = json!({"fields": {"title": {"select": "t"}, "link": {"select": "l"}}, "delayMs": 0});
    let p = source(Kind::Json, at("/blocked?key={apiKey}&q={q}"), rules.clone()).preview(&q).await;
    let sample = p.sample.unwrap();
    assert_eq!((p.ok, p.status), (false, Some(403)));
    assert!(p.error.unwrap().contains("не пускает") && sample.contains("нельзя"));
    assert!(!sample.contains(KEY) && !sample.contains("secret-pass"), "{sample}");

    let e = source(Kind::Json, at("/big"), rules).search(&q).await.unwrap_err();
    assert!(e.to_string().contains("больше 8 МБ"), "{e}");
    let e = source(Kind::Rss, "http://127.0.0.1:1/".into(), json!({})).search(&q).await.unwrap_err();
    assert!(e.to_string().starts_with("не получилось соединиться"), "{e}");
}

#[tokio::test]
async fn feed_without_search_is_filtered() {
    let (port, log) = serve(|_, _| {
        let items: String =
            ["Зелёный луч 1080p", "Красный луч"].iter().map(|t| format!("<item><title>{t}</title><link>/{t}</link></item>")).collect();
        format!("<rss><channel>{items}</channel></rss>").into_response()
    })
    .await;
    let s = source(Kind::Rss, format!("http://127.0.0.1:{port}/feed"), json!({}));
    let found = s.search(&Query { words: &["зеленый луч 2009 S02E05".into(), "green ray".into()], ..Query::default() }).await.unwrap();
    assert_eq!(found.iter().map(|i| i.title.as_str()).collect::<Vec<_>>(), ["Зелёный луч 1080p"]);
    assert_eq!(log.lock().unwrap().len(), 1, "одна и та же лента читается один раз");
}

fn row(n: usize) -> String {
    format!("<div class=row><a href='/view/{n}'>Тихая гавань {n}</a></div>")
}
fn asked(log: &Log) -> Vec<String> {
    log.lock().unwrap().iter().map(|l| l.0.clone()).collect()
}

#[tokio::test]
async fn form_and_json_queries() {
    let (other, seen) = serve(|_, _| "".into_response()).await;
    let (port, log) = serve(move |path, _| match path.split(' ').next().unwrap_or_default() {
        "/form" => to("/results".into()),
        "/away" => (StatusCode::TEMPORARY_REDIRECT, [(header::LOCATION, format!("http://localhost:{other}/"))]).into_response(),
        "/json" => r#"{"list": [{"t": "Гавань", "l": "/1"}]}"#.into_response(),
        _ => row(1).into_response(),
    })
    .await;
    let at = |path: &str| format!("http://127.0.0.1:{port}{path}");
    let words = ["Гавань \"№1\"".to_string()];
    let q = Query { words: &words, season: Some(2), ..Query::default() };
    let mut s = html(port);
    s.url = at("/form");
    s.config.method = Some(dalycinema_indexers::Method::Post);
    s.config.body = Some("nm={q}&s={season}&key={apiKey}".into());
    s.config.charset = Some("windows-1251".into());
    s.validate().unwrap();
    assert_eq!(s.search(&q).await.unwrap().len(), 1);
    s.url = at("/away");
    s.search(&q).await.unwrap();
    assert_eq!(asked(&seen), ["/"], "тело с ключом на чужой сайт не уходит");
    let rules = json!({
        "method": "post", "body": r#"{"query": "{q}", "page": 1}"#, "delayMs": 0, "rows": "list", "fields": {"title": {"select": "t"}, "link": {"select": "l"}},
    });
    let s = source(Kind::Json, at("/json"), rules);
    s.validate().unwrap();
    assert_eq!(s.search(&Query { season: None, ..q }).await.unwrap().len(), 1);
    let form = "urlencoded nm=%C3%E0%E2%E0%ED%FC%20%B91&s=2&key=secret-key";
    assert_eq!(
        asked(&log),
        [format!("/form {form}"), "/results".into(), format!("/away {form}"), r#"/json json {"query": "Гавань №1", "page": 1}"#.into()]
    );
}

#[tokio::test]
async fn pages_until_nothing_new() {
    let (port, log) = serve(|path, _| match path {
        "/a?from=0" => (row(1) + &row(2)).into_response(),
        "/a?from=50" => (row(2) + &row(3)).into_response(),
        "/a?from=100" => row(3).into_response(),
        "/b?from=0" => row(1).into_response(),
        _ => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    })
    .await;
    let mut s = html(port);
    s.config.pages = Some(dalycinema_indexers::Pages { max: 9, start: 0, step: 50 });
    let words = ["гавань".to_string()];
    for (path, n, last) in [("a", 3, "/a?from=100"), ("b", 1, "/b?from=50")] {
        s.url = format!("http://127.0.0.1:{port}/{path}?from={{page}}");
        s.validate().unwrap();
        assert_eq!(s.search(&Query { words: &words, ..Query::default() }).await.unwrap().len(), n);
        assert_eq!(asked(&log).last().unwrap(), last);
    }
    assert_eq!(log.lock().unwrap().len(), 5);
}

#[tokio::test]
async fn polite_to_the_site() {
    let busy = Arc::new(Mutex::new(vec![]));
    let left = busy.clone();
    let (port, log) = serve(move |path, _| {
        let after = |s: &'static str| (StatusCode::TOO_MANY_REQUESTS, [(header::RETRY_AFTER, s)]).into_response();
        match path {
            "/never" => after("3600"),
            _ => left.lock().unwrap().pop().map_or_else(|| row(1).into_response(), after),
        }
    })
    .await;
    let mut s = html(port);
    s.url = format!("http://127.0.0.1:{port}/?q={{q}}");
    let words = ["гавань".to_string(), "маяк".into(), "порт".into()];
    let q = Query { words: &words, ..Query::default() };
    s.config.delay_ms = Some(150);
    let start = std::time::Instant::now();
    s.search(&q).await.unwrap();
    assert!(start.elapsed().as_millis() >= 300 && log.lock().unwrap().len() == 3, "между запросами пауза");

    let q = Query { words: &words[..1], ..Query::default() };
    s.config.delay_ms = Some(0);
    busy.lock().unwrap().extend(["0", "1"]);
    let start = std::time::Instant::now();
    assert_eq!(s.search(&q).await.unwrap().len(), 1, "после отказа — ещё раз");
    assert!(start.elapsed().as_secs() >= 1);
    busy.lock().unwrap().extend(["0", "0", "0"]);
    assert!(s.search(&q).await.unwrap_err().to_string().contains("429"));
    log.lock().unwrap().clear();
    s.url = format!("http://127.0.0.1:{port}/never");
    assert!(s.search(&q).await.is_err());
    assert_eq!(log.lock().unwrap().len(), 1, "час не ждём");
}

#[tokio::test]
async fn login_page_is_named() {
    const FORM: &str = "<form id=enter><input type=password></form>";
    let (port, _) = serve(|path, _| match path {
        "/full" => (FORM.to_string() + &row(1)).into_response(),
        _ => FORM.into_response(),
    })
    .await;
    let words = ["гавань".to_string()];
    let q = Query { words: &words, ..Query::default() };
    let with = |path: &str, cookie: bool, login: Option<&str>| {
        let mut s = html(port);
        s.url = format!("http://127.0.0.1:{port}{path}");
        s.cookie = cookie.then(|| COOKIE.into());
        s.config.login = login.map(Into::into);
        s
    };
    let error = |r: anyhow::Result<Vec<_>>| r.unwrap_err().to_string();
    assert!(error(with("/", true, None).search(&q).await).contains("обновите cookie"));
    assert!(error(with("/", false, Some("#enter")).search(&q).await).contains("добавьте cookie"));
    assert!(with("/", true, None).preview(&q).await.error.unwrap().contains("страницу входа"));
    // Гость ничего не нашёл, а форма входа — просто в шапке
    assert_eq!(with("/", false, None).search(&q).await.unwrap(), []);
    assert_eq!(with("/full", true, None).search(&q).await.unwrap().len(), 1);
    let json =
        source(Kind::Json, format!("http://127.0.0.1:{port}/"), json!({"fields": {"title": {"select": "t"}, "link": {"select": "l"}}}));
    assert!(error(json.search(&q).await).contains("страницу входа"));
}

#[tokio::test]
async fn rows_can_be_left_out() {
    let (port, _) = serve(|path, _| match path {
        "/json" => r#"[{"t": "а", "l": "/1", "dead": true}, {"t": "б", "l": "/2", "dead": false}, {"t": "в", "l": "/3"}]"#.into_response(),
        _ => "<p><a href=/1>Гавань</a><i class=dead></i></p><p><a href=/2>Гавань OST</a></p><p class=ad><a href=/3>Гавань</a></p><p><a href=/4>Гавань</a></p>"
            .into_response(),
    })
    .await;
    let words = ["гавань".to_string()];
    let q = Query { words: &words, ..Query::default() };
    let links = |found: Vec<dalycinema_indexers::Item>| found.iter().map(|i| i.link.clone().unwrap().split_off(7)).collect::<Vec<_>>();
    let at = |path: &str| format!("http://127.0.0.1:{port}{path}");
    let rules = json!({
        "rows": "p", "delayMs": 0, "fields": {"title": {"select": "a"}, "link": {"select": "a", "attr": "href"}},
        "filter": [{"select": ".dead", "not": true}, {"regex": "(?i)\\bost\\b", "not": true}, {"attr": "class", "regex": "ad", "not": true}],
    });
    let s = source(Kind::Html, at("/?q={q}"), rules);
    s.validate().unwrap();
    assert!(links(s.search(&q).await.unwrap())[0].ends_with("/4") && s.preview(&q).await.rows == 1);
    let rules = |regex: &str, not: bool| json!({"delayMs": 0, "fields": {"title": {"select": "t"}, "link": {"select": "l"}}, "filter": [{"select": "dead", "regex": regex, "not": not}]});
    for (regex, not, n) in [("true", true, 2), ("true", false, 1), ("false", false, 1)] {
        assert_eq!(source(Kind::Json, at("/json"), rules(regex, not)).preview(&q).await.items.len(), n);
    }
}

#[test]
fn descriptions_are_checked() {
    for p in presets() {
        Source { kind: p.kind, url: p.url.clone(), config: p.config.clone().unwrap_or_default(), ..Source::default() }.validate().unwrap();
    }
    assert!(!presets().is_empty());
    let ok = json!({"rows": "a", "fields": {"title": {"select": "b"}, "link": {"select": "c"}}});
    let bad = |url: &str, config, error: &str| {
        let e = source(Kind::Html, url.into(), config).validate().unwrap_err();
        assert!(format!("{e:#}").contains(error), "{e:#}");
    };
    bad("ftp://films.example", ok.clone(), "http://");
    bad("https://{q}.example/", ok.clone(), "имени сайта");
    bad("https://films.example/{page}", ok.clone(), "{page}");
    let url = "https://films.example/";
    bad(url, json!({"rows": "a", "fields": {"title": {}}}), "ссылки");
    bad(url, json!({"rows": "a", "fields": {"title": {}, "details": {}}}), "на странице раздачи");
    bad(url, json!({"rows": "a[", "fields": {"title": {}, "link": {}}}), "селектор");
    bad(url, json!({"rows": "a", "fields": {"title": {"regex": r"(\w{1000}){1000}"}, "link": {}}}), "сложное выражение");
    let with = |extra: serde_json::Value| {
        let mut all = ok.clone();
        all.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        all
    };
    bad(url, with(json!({"body": "q={q}"})), "только у запроса POST");
    bad(url, with(json!({"method": "post", "body": r#"{"q": {q}}"#})), "записано с ошибкой");
    bad(url, with(json!({"charset": "utf-99"})), "кодировка");
    bad(url, with(json!({"pages": {"max": 50}})), "от 1 до 10");
    bad(url, with(json!({"pages": {"max": 3}})), "{page}");
    bad(url, with(json!({"delayMs": 60000})), "не больше 10 секунд");
    bad(url, with(json!({"login": "a["})), "страницы входа");
    bad(url, with(json!({"filter": [{"regex": "("}]})), "условие");
    bad(url, json!({"headers": {"Cookie": "a=b"}}), "отдельным полем");
}
