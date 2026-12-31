//! Сервер целиком и поддельный Хаб рядом. Нужен Postgres: `DALYCINEMA_TEST_DATABASE_URL` — любая его база, свою проверка
//! заводит и убирает сама. Нет переменной — проверки пропускаются.
//!
//! Ответы поддельного Хаба собраны из типов общего договора и сверены с его кодом: `services.rs`, `bridge.rs`, `agent.rs`, `ost.rs`.

use std::{future::Future, net::SocketAddr, panic::AssertUnwindSafe, pin::Pin};

use axum::{
    Form, Json, Router,
    body::Body,
    extract::{Path, Query, State as Its},
    http::{HeaderMap, HeaderValue, StatusCode as Code, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use dalycinema_indexers::net::{Carrier, Errand, Fault, Home, Offline, Step};
use dalyhub_protocol::agent::{Computer, Fetch, HEAD, Head};
use futures_util::FutureExt;
use sqlx::Executor;

use super::*;
use crate::{
    MIGRATOR,
    auth::{self, User},
    boot,
    config::{Hosts, Pace},
    images, routes,
};

const CODE: &str = "PAIR-7KQM-4X9T";
const SECRET_WORD: &str = "client-secret-of-the-test";
const TOKEN_WORD: &str = "bridge-token-of-the-test";

fn n(i: u128) -> Uuid {
    Uuid::from_u128(i)
}

// ─── Поддельный Хаб ───

/// Что случится с запросом через домашний компьютер.
#[derive(Clone)]
enum Trip {
    Answer(u16, &'static str),
    Fault(&'static str),
    /// Связь с Хабом рвётся на середине ответа
    Cut,
}
struct Fake {
    url: String,
    known: Vec<Uuid>,
    /// Старый Хаб: о `people/known` и `agent/status` ещё не знает
    old: bool,
    /// Подключение на его стороне отменили
    forgot: bool,
    ready: Ready,
    trip: Trip,
    fetched: Vec<Fetch>,
    /// Одноразовые коды входа: что о человеке скажет id_token
    logins: HashMap<String, Value>,
    letters: Vec<(String, Value)>,
    asked: Vec<HashMap<String, String>>,
    soundtrack: Value,
    pairing: Option<pair::Request>,
}
type Den = Arc<Mutex<Fake>>;

fn refused(status: Code, code: &str) -> Response {
    (status, Json(json!({"error": {"code": code, "message": code}}))).into_response()
}
fn ours(den: &Den, headers: &HeaderMap) -> Result<(), Response> {
    let good = headers.get(header::AUTHORIZATION).is_some_and(|v| v == &format!("Bearer {TOKEN_WORD}"));
    if good && !lock(den).forgot { Ok(()) } else { Err(refused(Code::UNAUTHORIZED, "unauthorized")) }
}
fn jwt(claims: &Value) -> String {
    let text = format!("{}.{}", URL_SAFE_NO_PAD.encode(r#"{"alg":"HS256","typ":"JWT"}"#), URL_SAFE_NO_PAD.encode(claims.to_string()));
    let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, SECRET_WORD.as_bytes());
    format!("{text}.{}", URL_SAFE_NO_PAD.encode(ring::hmac::sign(&key, text.as_bytes())))
}

async fn fake() -> Den {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let den = Arc::new(Mutex::new(Fake {
        url: format!("http://{}", listener.local_addr().unwrap()),
        known: vec![],
        old: false,
        forgot: false,
        ready: Ready::default(),
        trip: Trip::Answer(200, "тело"),
        fetched: vec![],
        logins: HashMap::new(),
        letters: vec![],
        asked: vec![],
        soundtrack: Value::Null,
        pairing: None,
    }));
    let discovery = async |Its(den): Its<Den>| {
        let u = lock(&den).url.clone();
        Json(json!({
            "issuer": u, "authorization_endpoint": format!("{u}/oauth/authorize"), "token_endpoint": format!("{u}/oauth/token"),
            "jwks_uri": format!("{u}/oauth/jwks"), "friends_endpoint": format!("{u}/api/friends"),
            "scopes_supported": ["openid", "email", "profile", "friends"], "token_endpoint_auth_methods_supported": ["client_secret_post"],
        }))
    };
    let pairing = async |Its(den): Its<Den>, Json(r): Json<pair::Request>| {
        if r.code != CODE {
            return refused(Code::BAD_REQUEST, "bad_code");
        }
        let mut hub = lock(&den);
        hub.pairing = Some(r);
        Json(pair::Response {
            service_id: n(900),
            hub_name: "Дом Мельниковых".into(),
            hub_url: hub.url.clone(),
            oidc_issuer: hub.url.clone(),
            oidc_client_id: "cinema-1".into(),
            oidc_client_secret: SECRET_WORD.into(),
            friends_endpoint: format!("{}/api/friends", hub.url),
            bridge_token: TOKEN_WORD.into(),
        })
        .into_response()
    };
    let token = async |Its(den): Its<Den>, Form(f): Form<HashMap<String, String>>| {
        let mut hub = lock(&den);
        let Some(mut claims) = hub.logins.remove(&f["code"]).filter(|_| f["client_secret"] == SECRET_WORD) else {
            return (Code::BAD_REQUEST, Json(json!({"error": "invalid_grant"}))).into_response();
        };
        // Код из браузера обменивают с адресом возврата, код телевизора — с его именем
        assert_eq!(claims["redirect"].take(), f["redirect_uri"]);
        crate::auth::merge(
            &mut claims,
            json!({"iss": hub.url, "aud": "cinema-1", "iat": Utc::now().timestamp(), "exp": Utc::now().timestamp() + 600}),
        );
        Json(json!({"access_token": "a", "token_type": "Bearer", "id_token": jwt(&claims)})).into_response()
    };
    let known = async |Its(den): Its<Den>, headers: HeaderMap, Json(s): Json<Subs>| {
        if let Err(r) = ours(&den, &headers) {
            return r;
        }
        let hub = lock(&den);
        if hub.old {
            return refused(Code::NOT_FOUND, "not_found");
        }
        Json(Subs { subs: s.subs.into_iter().filter(|s| hub.known.contains(s)).collect() }).into_response()
    };
    let status = async |Its(den): Its<Den>, headers: HeaderMap, Query(q): Query<HashMap<String, String>>| {
        if let Err(r) = ours(&den, &headers) {
            return r;
        }
        let hub = lock(&den);
        if hub.old {
            return refused(Code::NOT_FOUND, "not_found");
        }
        let own = hub.ready.own.clone().filter(|_| q.contains_key("sub"));
        Json(Ready { own, shared: hub.ready.shared.clone() }).into_response()
    };
    let machines = async |Its(den): Its<Den>, headers: HeaderMap, Json(r): Json<Value>| {
        if let Err(r) = ours(&den, &headers) {
            return r;
        }
        let url = lock(&den).url.clone();
        lock(&den).letters.push(("machines".into(), r));
        (
            Code::CREATED,
            Json(json!({"machineId": n(700), "token": "dham_test", "hubUrl": url, "tunnelUrl": "ws://hub.example/api/agent/tunnel"})),
        )
            .into_response()
    };
    let fetch = async |Its(den): Its<Den>, headers: HeaderMap, Json(f): Json<Fetch>| {
        if let Err(r) = ours(&den, &headers) {
            return r;
        }
        lock(&den).fetched.push(f);
        let trip = lock(&den).trip.clone();
        let head = |status| URL_SAFE_NO_PAD.encode(json!(Head { status, headers: vec![("x-from".into(), "дом".into())] }).to_string());
        match trip {
            Trip::Answer(status, body) => ([(HEAD, head(status))], body).into_response(),
            Trip::Fault(kind) => {
                (Code::BAD_GATEWAY, Json(json!({"error": {"code": "agent_fault", "message": ""}, "fault": {"kind": kind}}))).into_response()
            }
            Trip::Cut => {
                // Начало должно успеть уйти: иначе обрыв неотличим от молчащего Хаба
                let parts = futures_util::stream::unfold(0, async |n| match n {
                    0 => Some((Ok("нача"), 1)),
                    _ => {
                        tokio::time::sleep(Duration::from_millis(200)).await;
                        Some((Err(std::io::Error::other("оборвалось")), 2))
                    }
                });
                ([(HEAD, head(200))], Body::from_stream(parts)).into_response()
            }
        }
    };
    let ost = async |Its(den): Its<Den>, headers: HeaderMap, Query(q): Query<HashMap<String, String>>| {
        if let Err(r) = ours(&den, &headers) {
            return r;
        }
        lock(&den).asked.push(q);
        Json(json!({"soundtrack": lock(&den).soundtrack})).into_response()
    };
    let letter = async |Its(den): Its<Den>, Path(what): Path<String>, headers: HeaderMap, Json(v): Json<Value>| {
        if let Err(r) = ours(&den, &headers) {
            return r;
        }
        lock(&den).letters.push((what, v));
        Code::NO_CONTENT.into_response()
    };
    let app = Router::new()
        .route("/.well-known/openid-configuration", get(discovery))
        .route(pair::PATH, post(pairing))
        .route("/oauth/token", post(token))
        .route("/oauth/jwks", get(async || Json(json!({"keys": []}))))
        .route("/api/friends/{sub}", get(async || Json(json!({"friends": [], "incoming": [], "outgoing": []}))))
        .route("/api/bridge/people/known", post(known))
        .route("/api/bridge/agent/status", get(status))
        .route("/api/bridge/agent/machines", post(machines))
        .route("/api/bridge/agent/fetch", post(fetch))
        .route("/api/bridge/ost", get(ost))
        .route("/api/bridge/{what}", post(letter))
        .with_state(den.clone());
    tokio::spawn(async move { axum::serve(listener, app).await });
    den
}

// ─── Сервер ───

struct Lab {
    st: AppState,
    base: String,
    hub: Den,
    http: reqwest::Client,
}
struct Answer {
    status: Code,
    v: Value,
}

fn config(database_url: String, listen: SocketAddr, data: &std::path::Path) -> Config {
    let nowhere = || "http://127.0.0.1:9".to_string();
    Config {
        database_url,
        public_url: format!("http://{listen}"),
        listen,
        secret_key: vec![7; 32],
        static_dir: None,
        data_dir: data.join("data"),
        media_roots: vec![data.to_path_buf()],
        oidc: None,
        hub: None,
        admin_password: None,
        downloads: true,
        requests: true,
        catalogs: false,
        demo: false,
        demo_like: None,
        local: None,
        accounts: true,
        tmdb_key: None,
        torrent_port: None,
        torrent_guest: Duration::from_secs(60),
        // Раздач здесь нет: свой торрент-сервис проверке ни к чему
        torrents: Some((nowhere(), "x".into())),
        follow: Pace { every: Duration::from_secs(3600), stall: Duration::from_secs(3600) },
        webhooks_home: false,
        push_home: false,
        push_retry: Duration::from_secs(60),
        plugins_home: false,
        plugins_dir: None,
        plugins_catalog: None,
        agents_dir: data.join("agents"),
        apps_dir: data.join("apps"),
        app_store: None,
        own_store: None,
        releases: None,
        problems: None,
        models_dir: None,
        hosts: Hosts {
            tmdb: nowhere(),
            anilist: nowhere(),
            jikan: nowhere(),
            klipy: nowhere(),
            models: nowhere(),
            github: nowhere(),
            itunes: nowhere(),
            apns: [nowhere(), nowhere()],
        },
    }
}

type Check<'a> = Pin<Box<dyn Future<Output = ()> + 'a>>;
/// Поднимает сервер на своей базе, проверяет и убирает за собой, чем бы проверка ни кончилась.
fn lab(change: fn(&mut Config, &Fake), check: impl for<'a> FnOnce(&'a Lab) -> Check<'a>) {
    let Ok(home) = std::env::var("DALYCINEMA_TEST_DATABASE_URL") else {
        eprintln!("пропущено: нет DALYCINEMA_TEST_DATABASE_URL");
        return;
    };
    let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    runtime.block_on(async {
        let name = format!("cinema_hub_{}", Uuid::now_v7().simple());
        let master = PgPool::connect(&home).await.unwrap();
        master.execute(sqlx::AssertSqlSafe(format!("CREATE DATABASE {name}"))).await.unwrap();
        let mut address = url::Url::parse(&home).unwrap();
        address.set_path(&name);
        let data = tempfile::tempdir().unwrap();
        let result = AssertUnwindSafe(async {
            let db = boot::connect(address.as_str(), 8).await.unwrap();
            MIGRATOR.run(&db).await.unwrap();
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let hub = fake().await;
            let mut config = config(address.to_string(), listener.local_addr().unwrap(), data.path());
            change(&mut config, &lock(&hub));
            let base = config.public_url.clone();
            let st = AppState::new(db, config).await.unwrap();
            let background = spawn(&st);
            let app = routes::app(st.clone()).into_make_service_with_connect_info::<SocketAddr>();
            tokio::spawn(async move { axum::serve(listener, app).await });
            let http = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
            let lab = Lab { st, base, hub, http };
            let done = AssertUnwindSafe(check(&lab)).catch_unwind().await;
            background.iter().for_each(tokio::task::JoinHandle::abort);
            lab.st.db.close().await;
            done
        })
        .catch_unwind()
        .await;
        master.execute(sqlx::AssertSqlSafe(format!("DROP DATABASE {name} WITH (FORCE)"))).await.unwrap();
        if let Err(e) = result.and_then(|r| r) {
            std::panic::resume_unwind(e);
        }
    });
}
fn as_is(_: &mut Config, _: &Fake) {}

impl Lab {
    async fn ask(&self, method: Method, path: &str, token: Option<&str>, body: Option<Value>) -> Answer {
        let mut r = self.http.request(method, format!("{}{path}", self.base)).header("accept-language", "ru");
        if let Some(t) = token {
            r = r.bearer_auth(t);
        }
        if let Some(b) = body {
            r = r.json(&b);
        }
        let r = r.send().await.unwrap();
        let status = r.status();
        let text = r.text().await.unwrap();
        for secret in [SECRET_WORD, TOKEN_WORD] {
            assert!(!text.contains(secret), "секрет ушёл в ответ {path}");
        }
        Answer { status, v: serde_json::from_str(&text).unwrap_or(Value::Null) }
    }
    async fn get(&self, path: &str, token: &str) -> Value {
        let a = self.ask(Method::GET, path, Some(token), None).await;
        assert_eq!(a.status, Code::OK, "{path}: {}", a.v);
        a.v
    }
    async fn post(&self, path: &str, token: &str, body: Value) -> Answer {
        self.ask(Method::POST, path, Some(token), Some(body)).await
    }
    async fn sql(&self, text: &str) {
        self.st.db.execute(sqlx::AssertSqlSafe(text.to_string())).await.unwrap_or_else(|e| panic!("{e}: {text}"));
    }
    async fn one<T>(&self, text: &str) -> T
    where
        T: Send + Unpin + for<'r> sqlx::Decode<'r, sqlx::Postgres> + sqlx::Type<sqlx::Postgres>,
    {
        sqlx::query_scalar(sqlx::AssertSqlSafe(text.to_string())).fetch_one(&self.st.db).await.unwrap_or_else(|e| panic!("{e}: {text}"))
    }
    /// Человек с входом через `issuer` и токен его устройства.
    async fn person(&self, id: Uuid, name: &str, issuer: &str, sub: Uuid, role: &str) -> String {
        sqlx::query("INSERT INTO users (id, issuer, subject, name, roles) VALUES ($1, $2, $3, $4, ARRAY[$5])")
            .bind(id)
            .bind(issuer)
            .bind(sub.to_string())
            .bind(name)
            .bind(role)
            .execute(&self.st.db)
            .await
            .unwrap();
        auth::new_token(&self.st.db, id, "Проверка", "web").await.unwrap()
    }
    /// Вход в браузере: сервер уводит к провайдеру, а тот возвращает человека с кодом. Куда увёл и куда вернул в конце.
    async fn sign_in(&self, query: &str, mut claims: Value) -> (url::Url, String) {
        let r = self.http.get(format!("{}/api/auth/oidc/login?{query}", self.base)).send().await.unwrap();
        let to = url::Url::parse(r.headers()[header::LOCATION].to_str().unwrap()).unwrap();
        let cookie = r.headers()[header::SET_COOKIE].to_str().unwrap().split(';').next().unwrap().to_string();
        let q: HashMap<_, _> = to.query_pairs().into_owned().collect();
        crate::auth::merge(&mut claims, json!({"redirect": q["redirect_uri"], "nonce": q["nonce"]}));
        lock(&self.hub).logins.insert("web".into(), claims);
        let back = format!("{}/api/auth/oidc/callback?code=web&state={}", self.base, q["state"]);
        let r = self.http.get(back).header(header::COOKIE, cookie).send().await.unwrap();
        (to, r.headers()[header::LOCATION].to_str().unwrap().to_string())
    }
    async fn tv(&self, code: &str) -> Answer {
        self.ask(
            Method::POST,
            "/api/auth/hub/code",
            None,
            Some(json!({"code": code, "codeVerifier": "v", "name": "Гостиная", "platform": "tvos"})),
        )
        .await
    }
    fn hub_url(&self) -> String {
        lock(&self.hub).url.clone()
    }
    async fn pair(&self, admin: &str) {
        let a = self.post("/api/admin/hub/pair", admin, json!({"url": self.hub_url(), "code": "pair 7kqm 4x9t"})).await;
        assert_eq!((a.status, &a.v["connected"]), (Code::OK, &json!(true)), "{}", a.v);
    }
    /// Письма Хабу на эту тему, которые уже дошли.
    fn letters(&self, what: &str) -> Vec<Value> {
        lock(&self.hub).letters.iter().filter(|l| l.0 == what).map(|l| l.1.clone()).collect()
    }
    async fn until(&self, what: &str, ok: impl Fn() -> bool) {
        for _ in 0..200 {
            if ok() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("не дождались: {what}; письма: {:?}", lock(&self.hub).letters);
    }
    async fn library(&self) {
        self.sql("INSERT INTO libraries (id, name, kind, path) VALUES ('00000000-0000-0000-0000-000000000001', 'Кино', 'movies', '/media/movies')").await;
    }
    async fn title(&self, id: Uuid, kind: &str, title: &str, age: i32) {
        self.sql(&format!(
            "INSERT INTO titles (id, kind, title, sort_title, original_title, year, overview, age_rating, imdb_id, tmdb_id) VALUES ('{id}', '{kind}', '{title}', '{title}', 'Salt {title}', 2021, 'Про море.', '{age}+', 'tt00{0}', {0})",
            id.as_u128()
        ))
        .await;
    }
    async fn file(&self, id: Uuid, title: Uuid, episode: Option<Uuid>) {
        self.sql(&format!(
            "INSERT INTO files (id, library_id, path, kind, size_bytes, mtime, state, title_id, duration_ms) VALUES ('{id}', '{}', '/nowhere/{id}.mkv', 'video', 1000, now(), 'matched', '{title}', 6000000)",
            n(1)
        ))
        .await;
        if let Some(e) = episode {
            self.sql(&format!("INSERT INTO file_episodes (file_id, episode_id) VALUES ('{id}', '{e}')")).await;
        }
    }
    async fn seen(&self, user: Uuid, title: Uuid, episode: Option<Uuid>, position: i64) {
        self.sql(&format!(
            "INSERT INTO watch_state (user_id, title_id, episode_id, position_ms, duration_ms, watched, plays) VALUES ('{user}', '{title}', {}, {position}, 6000000, {}, 1)",
            episode.map_or("NULL".into(), |e| format!("'{e}'")),
            position == 0
        ))
        .await;
    }
}

// ─── Проверки ───

#[test]
fn without_hub_everything_is_as_before() {
    lab(as_is, |l| {
        Box::pin(async move {
            let admin = l.person(n(10), "Ада", "local", n(110), "admin").await;
            let methods = l.get("/api/auth/methods", &admin).await;
            assert_eq!((&methods["hub"], &methods["oidc"], &methods["local"]), (&Value::Null, &Value::Null, &json!(true)));
            assert_eq!(
                l.get("/api/me/hub", &admin).await,
                json!({"connected": false, "name": null, "url": null, "account": false, "agent": null, "sub": null})
            );
            assert_eq!(l.get("/api/admin/hub", &admin).await["connected"], false);
            for (method, path) in [
                (Method::GET, "manifest"),
                (Method::GET, "feed"),
                (Method::GET, "rooms"),
                (Method::GET, "search"),
                (Method::POST, "people"),
            ] {
                let a = l.ask(method, &format!("/api/hub/v1/{path}"), Some(TOKEN_WORD), None).await;
                assert_eq!(a.status, Code::UNAUTHORIZED, "{path}");
            }
            let a = l.post("/api/me/hub/computer", &admin, json!({"fingerprint": "f", "name": "Мак", "os": "macos"})).await;
            assert_eq!((a.status, &a.v["error"]["code"]), (Code::CONFLICT, &json!("no_hub")));
            let a = l
                .ask(
                    Method::POST,
                    "/api/auth/hub/code",
                    None,
                    Some(json!({"code": "c", "codeVerifier": "v", "name": "ТВ", "platform": "tv"})),
                )
                .await;
            assert_eq!((a.status, &a.v["error"]["code"]), (Code::CONFLICT, &json!("no_hub")));
            l.library().await;
            l.title(n(50), "movie", "Причал", 12).await;
            assert_eq!(l.get(&format!("/api/titles/{}/soundtrack", n(50)), &admin).await, json!({"soundtrack": null}));
            assert_eq!(l.ask(Method::DELETE, "/api/admin/hub", Some(&admin), None).await.status, Code::NO_CONTENT, "отключать нечего");
            // Приватная сессия работает и сама по себе, а писем писать некому
            let a = l.ask(Method::PATCH, "/api/me/settings", Some(&admin), Some(json!({"privateSession": true}))).await;
            assert_eq!(a.v["privateSession"], true);
            assert!(l.st.hub.outbox.waiting().is_empty());
        })
    });
}

#[test]
fn pairs_by_code_and_signs_in() {
    lab(as_is, |l| {
        Box::pin(async move {
            let admin = l.person(n(10), "Ада", "local", n(110), "admin").await;
            let viewer = l.person(n(11), "Лев", "local", n(111), "viewer").await;
            let ask = async |url: &str, code: &str| {
                let a = l.post("/api/admin/hub/pair", &admin, json!({"url": url, "code": code})).await;
                (a.status.as_u16(), a.v["error"]["code"].as_str().unwrap_or_default().to_string())
            };
            let url = l.hub_url();
            assert_eq!(ask("http://hub.example.com", CODE).await, (400, "bad_url".into()), "открытый http — только дома");
            assert_eq!(ask("https://hub.example.com/страница", CODE).await, (400, "bad_url".into()));
            assert_eq!(ask(&url, "PAIR-1").await, (400, "bad_code".into()));
            assert_eq!(ask(&url, "PAIR-2222-2222").await, (400, "bad_code".into()), "Хаб кода не знает");
            assert_eq!(ask("http://127.0.0.1:9", CODE).await, (502, "hub_unreachable".into()));
            assert_eq!(l.post("/api/admin/hub/pair", &viewer, json!({"url": url, "code": CODE})).await.status, Code::FORBIDDEN);

            l.pair(&admin).await;
            let r = lock(&l.hub).pairing.clone().unwrap();
            assert_eq!(
                (r.manifest.kind, &r.manifest.public_url, &r.redirect_uris[..]),
                (Kind::Cinema, &l.base, &[format!("{}{CALLBACK}", l.base)][..])
            );
            let stored: String = l.one("SELECT client_secret || token FROM hub").await;
            assert!(!stored.contains(SECRET_WORD) && !stored.contains(TOKEN_WORD), "в базе — только зашифрованное");
            let shown = l.get("/api/admin/hub", &admin).await;
            assert_eq!(
                (&shown["source"], &shown["hub"]["name"], &shown["hub"]["state"]),
                (&json!("code"), &json!("Дом Мельниковых"), &json!("ok"))
            );
            let methods = l.ask(Method::GET, "/api/auth/methods", None, None).await.v;
            assert_eq!(methods["hub"], json!({"name": "Дом Мельниковых", "url": url}));
            assert_eq!((&methods["oidc"]["name"], &methods["local"]), (&json!("Дом Мельниковых"), &json!(true)), "свои аккаунты остаются");

            // Браузер: сервер уводит в Хаб, а вернувшийся код меняет на вход
            let claims = json!({"sub": n(201), "name": "Мира", "roles": ["admin"], "max_age_rating": null, "private_session": true});
            let (to, end) = l.sign_in("next=/films", claims).await;
            let q: HashMap<_, _> = to.query_pairs().into_owned().collect();
            assert!(to.as_str().starts_with(&url) && q["scope"].contains("friends") && q["code_challenge_method"] == "S256");
            assert_eq!(end, "/films");
            let mira: (bool, bool, Option<i32>) = sqlx::query_as(
                "SELECT idp_admin, (settings->>'privateSession')::boolean, hub_max_age FROM users WHERE subject = $1 AND issuer = $2",
            )
            .bind(n(201).to_string())
            .bind(&url)
            .fetch_one(&l.st.db)
            .await
            .unwrap();
            assert_eq!(mira, (true, true, None), "админ Хаба — админ и здесь, приватная сессия — как там");

            // Телевизор: код принёс он сам, nonce у него нет
            lock(&l.hub).logins.insert(
                "tv".into(),
                json!({"redirect": dalyhub_protocol::tv::REDIRECT, "sub": n(202), "name": "Тим", "roles": [], "max_age_rating": 12, "private_session": false}),
            );
            let a = l.tv("tv").await;
            assert_eq!(a.status, Code::OK, "{}", a.v);
            let tim = a.v["token"].as_str().unwrap().to_string();
            let a = l.tv("tv").await;
            assert_eq!((a.status, &a.v["error"]["code"]), (Code::UNAUTHORIZED, &json!("denied")), "код одноразовый");
            assert_eq!(l.one::<i32>(&format!("SELECT hub_max_age FROM users WHERE subject = '{}'", n(202))).await, 12);

            // Приложению: кто это в Хабе и готов ли его компьютер
            lock(&l.hub).ready.own = Some(Computer { name: "Мак Тима".into(), online: true, home_network: false });
            let v = l.get("/api/me/hub", &tim).await;
            assert_eq!(
                (&v["connected"], &v["account"], &v["sub"], &v["agent"]["own"]["name"]),
                (&json!(true), &json!(true), &json!(n(202)), &json!("Мак Тима"))
            );
            let v = l.get("/api/me/hub", &admin).await;
            assert_eq!(
                (&v["connected"], &v["account"], &v["sub"], &v["agent"]["own"]),
                (&json!(true), &json!(false), &Value::Null, &Value::Null)
            );
            let computer = json!({"fingerprint": "f1", "name": "Мак", "os": "macos"});
            let a = l.post("/api/me/hub/computer", &tim, computer.clone()).await;
            assert_eq!(
                (a.status, &a.v["machineId"], &a.v["token"], &a.v["sub"]),
                (Code::CREATED, &json!(n(700)), &json!("dham_test"), &json!(n(202)))
            );
            assert_eq!(l.letters("machines")[0]["sub"], json!(n(202)));
            let a = l.post("/api/me/hub/computer", &admin, computer).await;
            assert_eq!((a.status, &a.v["error"]["code"]), (Code::CONFLICT, &json!("no_hub_account")));

            // Подключение отменили на той стороне: больше не стучимся, пока Хаб не заговорит сам
            lock(&l.hub).forgot = true;
            l.st.hub.link().unwrap().forget_ready();
            l.get("/api/me/hub", &tim).await;
            assert_eq!(l.get("/api/admin/hub", &admin).await["hub"]["state"], "denied");
            assert_eq!(l.ask(Method::GET, "/api/hub/v1/manifest", Some(TOKEN_WORD), None).await.status, Code::OK);
            assert_eq!(l.st.hub.link().unwrap().state(), State::Ok);

            assert_eq!(l.ask(Method::DELETE, "/api/admin/hub", Some(&admin), None).await.status, Code::NO_CONTENT);
            assert_eq!(l.ask(Method::GET, "/api/hub/v1/manifest", Some(TOKEN_WORD), None).await.status, Code::UNAUTHORIZED);
            assert_eq!(l.get("/api/auth/methods", &admin).await["oidc"], Value::Null);
            let left: (Vec<String>, bool) = sqlx::query_as("SELECT roles, idp_admin FROM users WHERE subject = $1")
                .bind(n(201).to_string())
                .fetch_one(&l.st.db)
                .await
                .unwrap();
            assert_eq!(left, (vec!["admin".to_string()], false), "без Хаба права снимает здешний администратор");
        })
    });
}

/// Доступ, открытый в Хабе, выдавать здесь второй раз не нужно. Но только новому человеку и только по слову Хаба.
#[test]
fn newcomers_of_the_hub_watch_at_once() {
    lab(as_is, |l| {
        Box::pin(async move {
            let admin = l.person(n(10), "Ада", "local", n(110), "admin").await;
            l.pair(&admin).await;
            let came = |sub: u128, role: Value| json!({"sub": n(sub), "name": "Кто-то", "email": format!("p{sub}@example.com"), "email_verified": true, "roles": [], "service_role": role});
            let roles = async |sub: u128| l.one::<Vec<String>>(&format!("SELECT roles FROM users WHERE subject = '{}'", n(sub))).await;
            let viewer = vec!["viewer".to_string()];

            l.sign_in("next=/", came(201, json!("member"))).await;
            assert_eq!(roles(201).await, viewer);
            let mut claims = came(202, json!("admin"));
            claims["redirect"] = json!(dalyhub_protocol::tv::REDIRECT);
            lock(&l.hub).logins.insert("tv".into(), claims);
            assert_eq!(l.tv("tv").await.status, Code::OK);
            assert_eq!(roles(202).await, viewer, "телевизор — такой же вход");
            for (sub, odd) in [(203, Value::Null), (204, json!("none")), (205, json!(["member"]))] {
                l.sign_in("next=/", came(sub, odd)).await;
                assert!(roles(sub).await.is_empty());
            }

            // Доступ забрал здешний администратор — вход его не вернёт. То же с найденным по почте
            l.sql(&format!("UPDATE users SET roles = '{{}}' WHERE subject = '{}'", n(201))).await;
            l.sign_in("next=/", came(201, json!("member"))).await;
            assert!(roles(201).await.is_empty());
            l.sql("INSERT INTO users (name, email) VALUES ('Тим', 'p206@example.com')").await;
            l.sign_in("next=/", came(206, json!("member"))).await;
            assert!(roles(206).await.is_empty());

            // Приглашение решает само: выданная раньше роль отменила бы его возраст и медиатеки
            let a = l.post("/api/admin/invites", &admin, json!({"name": "Для Веры", "roles": ["viewer"], "maxAge": 12})).await;
            assert!(a.status.is_success(), "{}", a.v);
            let code = a.v["code"]
                .as_str()
                .map(str::to_string)
                .unwrap_or_else(|| a.v["url"].as_str().unwrap().rsplit('/').next().unwrap().to_string());
            assert_eq!(l.sign_in(&format!("invite={code}&next=/"), came(207, json!("member"))).await.1, "/");
            let vera: (Vec<String>, Option<i32>) = sqlx::query_as("SELECT roles, max_age FROM users WHERE subject = $1")
                .bind(n(207).to_string())
                .fetch_one(&l.st.db)
                .await
                .unwrap();
            assert_eq!(vera, (viewer.clone(), Some(12)));
        })
    });
}

#[test]
fn another_provider_gives_no_access() {
    let ordinary = |c: &mut Config, hub: &Fake| {
        c.oidc = Some(provider("Другой центр", &hub.url, "cinema-1".into(), SECRET_WORD.into(), format!("{}/api/friends", hub.url)));
    };
    lab(ordinary, |l| {
        Box::pin(async move {
            let (_, end) = l.sign_in("next=/", json!({"sub": n(201), "name": "Мира", "roles": [], "service_role": "member"})).await;
            assert_eq!(end, "/");
            assert!(l.one::<Vec<String>>("SELECT roles FROM users WHERE name = 'Мира'").await.is_empty());
        })
    });
}

#[test]
fn people_move_and_come_back() {
    const OLD: &str = "https://id.example.com";
    lab(as_is, |l| {
        Box::pin(async move {
            let admin = l.person(n(10), "Ада", "local", n(110), "admin").await;
            let (hub, token) = (l.hub_url(), l.person(n(20), "Мира", OLD, n(201), "viewer").await);
            l.person(n(21), "Лев", OLD, n(202), "viewer").await;
            l.person(n(22), "Тим", OLD, n(203), "viewer").await;
            // У этого в Хабе уже есть второй аккаунт здесь
            l.person(n(23), "Вера", OLD, n(204), "viewer").await;
            l.pair(&admin).await;
            l.person(n(24), "Вера снова", &hub, n(204), "viewer").await;
            l.sql(&format!(
                "INSERT INTO friendships (user_id, friend_id, shared) VALUES ('{0}','{1}',true),('{1}','{0}',true)",
                n(20),
                n(22)
            ))
            .await;
            lock(&l.hub).known = vec![n(201), n(202), n(204)];
            // О Мире Хаб рассказал раньше, чем её здесь узнали
            let about = json!({"sub": n(201), "access": true, "admin": false, "maxAgeRating": 12, "privateSession": true});
            assert_eq!(l.post("/api/hub/v1/people", TOKEN_WORD, about).await.status, Code::NO_CONTENT);

            let former = l.get("/api/admin/hub", &admin).await["former"].clone();
            assert_eq!(former, json!([{"issuer": OLD, "people": 4, "known": 3, "conflicts": 1}]));
            lock(&l.hub).old = true;
            assert_eq!(l.get("/api/admin/hub", &admin).await["former"][0]["known"], Value::Null, "старый Хаб не ответит");
            let a = l.post("/api/admin/hub/move", &admin, json!({"from": OLD})).await;
            assert_eq!((a.status, &a.v["error"]["code"]), (Code::CONFLICT, &json!("hub_too_old")));
            lock(&l.hub).old = false;

            let a = l.post("/api/admin/hub/move", &admin, json!({"from": OLD})).await;
            assert_eq!((a.status, a.v), (Code::OK, json!({"moved": 2, "left": 1, "conflicts": 1})));
            let on = async |issuer: &str| -> Vec<Uuid> {
                sqlx::query_scalar("SELECT id FROM users WHERE issuer = $1 ORDER BY id").bind(issuer).fetch_all(&l.st.db).await.unwrap()
            };
            assert_eq!((on(&hub).await, on(OLD).await), (vec![n(20), n(21), n(24)], vec![n(22), n(23)]));
            assert_eq!(l.get("/api/me", &token).await["name"], "Мира", "сессии переезд не трогает");
            assert_eq!(l.one::<i32>(&format!("SELECT hub_max_age FROM users WHERE id = '{}'", n(20))).await, 12);
            assert!(!l.one::<bool>("SELECT bool_or(shared) FROM friendships").await, "дружбы не сотрёт первая же сверка");
            let v = l.get("/api/admin/hub", &admin).await;
            assert_eq!((&v["moved"][0]["people"], &v["former"][0]["people"]), (&json!(2), &json!(2)));

            // Пока жили с Хабом, пришёл новый человек: возвращать его некуда
            l.person(n(25), "Гость", &hub, n(205), "viewer").await;
            assert_eq!(l.ask(Method::DELETE, "/api/admin/hub?moveBack=true", Some(&admin), None).await.status, Code::NO_CONTENT);
            assert_eq!((on(&hub).await, on(OLD).await), (vec![n(24), n(25)], vec![n(20), n(21), n(22), n(23)]));
            let kept: (Option<i32>, Option<i32>) =
                sqlx::query_as("SELECT max_age, hub_max_age FROM users WHERE id = $1").bind(n(20)).fetch_one(&l.st.db).await.unwrap();
            assert_eq!(kept, (Some(12), None), "запрет Хаба остаётся, но снять его может здешний администратор");
        })
    });
}

#[test]
fn bridge_shows_only_what_a_person_may_see() {
    lab(as_is, |l| {
        Box::pin(async move {
            let admin = l.person(n(10), "Ада", "local", n(110), "admin").await;
            l.pair(&admin).await;
            let hub = l.hub_url();
            l.library().await;
            l.title(n(50), "movie", "Причал", 12).await;
            l.title(n(51), "movie", "Причал ночью", 18).await;
            l.title(n(52), "series", "Маяк", 6).await;
            l.file(n(60), n(50), None).await;
            l.file(n(61), n(51), None).await;
            for i in 0..3 {
                l.sql(&format!(
                    "INSERT INTO episodes (id, title_id, season, number, title, overview) VALUES ('{}', '{}', 2, {}, 'Туман {i}', '')",
                    n(70 + i),
                    n(52),
                    i + 1
                ))
                .await;
                l.file(n(62 + i), n(52), Some(n(70 + i))).await;
            }
            l.sql(&format!("WITH p AS (INSERT INTO people (key, name) VALUES ('t:1', 'Ида Клён') RETURNING id) INSERT INTO credits (title_id, person_id, job, ord) SELECT '{}', id, 'Композитор', 0 FROM p", n(50))).await;
            let mut picture = std::io::Cursor::new(vec![]);
            image::DynamicImage::new_rgb8(200, 300).write_to(&mut picture, image::ImageFormat::Png).unwrap();
            let poster = images::save(&l.st, "test:poster", picture.into_inner()).await.unwrap();
            l.sql(&format!("UPDATE titles SET poster_id = '{poster}' WHERE id = '{}'", n(50))).await;
            let mira = l.person(n(20), "Мира", &hub, n(201), "viewer").await;
            let kid = l.person(n(21), "Тим", &hub, n(202), "viewer").await;
            l.sql(&format!("UPDATE users SET hub_max_age = 12 WHERE id = '{}'", n(21))).await;
            for user in [n(20), n(21)] {
                l.seen(user, n(50), None, 3_000_000).await;
                l.seen(user, n(51), None, 1_500_000).await;
                l.seen(user, n(52), Some(n(70)), 0).await;
            }

            for (method, path) in [
                (Method::GET, "manifest"),
                (Method::GET, "feed"),
                (Method::GET, "rooms"),
                (Method::GET, "search?q=x"),
                (Method::POST, "people"),
            ] {
                for token in [None, Some("чужой"), Some(mira.as_str())] {
                    // В заголовке кириллице не место, а токен человека мост не открывает
                    let token = token.filter(|t| t.is_ascii()).or(Some("other"));
                    let a = l.ask(method.clone(), &format!("/api/hub/v1/{path}"), token, None).await;
                    assert_eq!(a.status, Code::UNAUTHORIZED, "{path}");
                }
            }
            let ask = async |path: &str| l.get(&format!("/api/hub/v1/{path}"), TOKEN_WORD).await;

            let m: Manifest = serde_json::from_value(ask("manifest?lang=en").await).unwrap();
            assert_eq!(
                (m.kind, m.protocol, &m.public_url, m.version.as_str()),
                (Kind::Cinema, bridge::VERSION, &l.base, env!("CARGO_PKG_VERSION"))
            );
            assert!(m.builds.iter().any(|b| b.url == l.base));
            for _ in 0..40 {
                if !ask("manifest").await["disks"].as_array().unwrap().is_empty() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            let m: Manifest = serde_json::from_value(ask("manifest?lang=en").await).unwrap();
            assert!(m.disks[0].total_bytes > 0 && m.load.is_some());
            assert!(m.health.iter().any(|h| h.name == "Database" && h.state == bridge::State::Ok), "{:?}", m.health);

            let feed: bridge::Feed = serde_json::from_value(ask(&format!("feed?sub={}&lang=ru", n(201))).await).unwrap();
            assert_eq!(feed.items.len(), 3, "{:?}", feed.items);
            let card = feed.items.iter().find(|c| c.title == "Причал").unwrap();
            assert_eq!((card.kind, card.progress, card.remaining_ms), (bridge::CardKind::Movie, Some(0.5), Some(3_000_000)));
            assert_eq!(card.cover_url.as_deref(), Some(&*format!("/api/images/{poster}?w=640")));
            assert!(
                card.open.web_url.starts_with(&l.base) && card.open.app_url.as_ref().unwrap().starts_with("dalycinema://"),
                "{:?}",
                card.open
            );
            let next = feed.items.iter().find(|c| c.title == "Маяк").unwrap();
            assert_eq!(
                (next.kind, next.line.as_deref(), next.id.clone()),
                (bridge::CardKind::Episode, Some("2 сезон, 2 серия"), n(71).to_string())
            );
            assert_eq!(next.title_id, Some(n(52).to_string()));
            let titles =
                |v: &Value| v["items"].as_array().unwrap().iter().map(|i| i["title"].as_str().unwrap().to_string()).collect::<Vec<_>>();
            let less = ask(&format!("feed?sub={}", n(202))).await;
            assert_eq!(
                (titles(&less).len(), titles(&less).contains(&"Причал ночью".to_string())),
                (2, false),
                "ребёнку — только по возрасту"
            );
            assert_eq!(ask(&format!("feed?sub={}", n(999))).await, json!({"items": [], "news": null}), "незнакомый");

            let found = ask(&format!("search?sub={}&q=причал&lang=en&limit=6", n(201))).await;
            assert_eq!(titles(&found), ["Причал", "Причал ночью"]);
            let hit: bridge::Hit = serde_json::from_value(found["items"][0].clone()).unwrap();
            assert_eq!(
                (hit.subtitle.as_deref(), hit.about.composer.as_deref(), hit.about.year),
                (Some("Movie, 2021"), Some("Ида Клён"), Some(2021))
            );
            assert_eq!((hit.about.imdb_id.as_deref(), hit.about.title_id), (Some("tt0050"), Some(n(50).to_string())));
            assert_eq!(titles(&ask(&format!("search?sub={}&q=причал", n(202))).await), ["Причал"]);
            assert_eq!(ask(&format!("search?sub={}&q=", n(201))).await, json!({"items": []}));

            // Комнаты: вести могут только туда, что человеку открыто, и к тем, с кем он дружит
            let people = User::load(&l.st.db, &[n(20)]).await.unwrap().remove(0);
            let night = l.st.rooms.open(&people, n(51), None, 6_000_000, 0);
            let _here = night.join(&people).unwrap();
            let own = ask(&format!("rooms?sub={}&lang=ru", n(201))).await;
            assert_eq!(
                (titles(&own), &own["items"][0]["people"], &own["items"][0]["guests"]),
                (vec!["Причал ночью".to_string()], &json!([n(201)]), &json!(0))
            );
            assert_eq!(own["items"][0]["state"], "на паузе");
            let room_url = own["items"][0]["open"]["webUrl"].as_str().or(own["items"][0]["webUrl"].as_str()).unwrap().to_string();
            assert!(room_url.starts_with(&l.base) && room_url.contains(&night.id.to_string()), "{room_url}");
            l.sql(&format!("INSERT INTO friendships (user_id, friend_id) VALUES ('{0}','{1}'),('{1}','{0}')", n(20), n(21))).await;
            assert!(titles(&ask(&format!("rooms?sub={}", n(202))).await).is_empty(), "друг там, но кино не по возрасту");
            l.sql(&format!("UPDATE users SET hub_max_age = NULL WHERE id = '{}'", n(21))).await;
            assert_eq!(titles(&ask(&format!("rooms?sub={}", n(202))).await), ["Причал ночью"]);
            assert_eq!(l.get("/api/rooms", &kid).await.as_array().unwrap().len(), 1);
            l.sql(&format!("UPDATE users SET settings = settings || '{{\"privateSession\": true}}' WHERE id = '{}'", n(20))).await;
            assert!(titles(&ask(&format!("rooms?sub={}", n(202))).await).is_empty(), "друг смотрит втайне");
            assert_eq!(titles(&ask(&format!("rooms?sub={}", n(201))).await).len(), 1, "а сам он свою комнату видит");
            assert_eq!(l.get("/api/rooms", &kid).await, json!([]));

            // Картинки мост открывает, остальное — нет
            let r = l.http.get(format!("{}/api/images/{poster}?w=640", l.base)).bearer_auth(TOKEN_WORD).send().await.unwrap();
            assert_eq!((r.status(), r.headers()[header::CONTENT_TYPE].to_str().unwrap().starts_with("image/")), (Code::OK, true));
            for path in ["/api/home", "/api/me", "/api/admin/hub", &format!("/api/titles/{}", n(50))] {
                assert_eq!(l.ask(Method::GET, path, Some(TOKEN_WORD), None).await.status, Code::UNAUTHORIZED, "{path}");
            }
        })
    });
}

#[test]
fn hub_decides_about_people() {
    lab(as_is, |l| {
        Box::pin(async move {
            let admin = l.person(n(10), "Ада", "local", n(110), "admin").await;
            l.pair(&admin).await;
            let (hub, link) = (l.hub_url(), l.st.hub.link().unwrap());
            let mira = l.person(n(20), "Мира", &hub, n(201), "viewer").await;
            let lev = l.person(n(21), "Лев", &hub, n(202), "viewer").await;
            l.sql(&format!("INSERT INTO friendships (user_id, friend_id) VALUES ('{0}','{1}'),('{1}','{0}')", n(20), n(21))).await;
            let say = async |v: Value| {
                let mut p = json!({"sub": n(201), "access": true, "admin": false, "maxAgeRating": null, "privateSession": false});
                crate::auth::merge(&mut p, v);
                assert_eq!(l.post("/api/hub/v1/people", TOKEN_WORD, p).await.status, Code::NO_CONTENT);
            };
            l.until("первые слова", || !l.letters("changed").is_empty()).await;

            say(json!({"admin": true, "maxAgeRating": 16})).await;
            assert_eq!(l.get("/api/admin/hub", &mira).await["connected"], true, "админом стал сразу");
            say(json!({"maxAgeRating": 16})).await;
            assert_eq!(l.ask(Method::GET, "/api/admin/hub", Some(&mira), None).await.status, Code::FORBIDDEN);
            assert_eq!(User::load(&l.st.db, &[n(20)]).await.unwrap()[0].age_limit(), Some(16));

            // Приватная сессия: от Хаба — сюда и на устройства, но не обратно
            say(json!({"privateSession": true})).await;
            assert_eq!(l.get("/api/me", &mira).await["settings"]["privateSession"], true);
            let friend = l.get(&format!("/api/friends/{}", n(20)), &lev).await;
            assert_eq!(
                (&friend["friend"]["online"], &friend["friend"]["lastSeenAt"], &friend["friend"]["watching"]),
                (&json!(false), &Value::Null, &Value::Null)
            );
            tokio::time::sleep(Duration::from_millis(300)).await;
            assert!(l.letters("private").is_empty(), "Хабу его же слова не повторяем");
            // Отсюда — в Хаб, один раз
            for _ in 0..2 {
                l.ask(Method::PATCH, "/api/me/settings", Some(&mira), Some(json!({"privateSession": false}))).await;
            }
            l.until("письмо о приватной сессии", || !l.letters("private").is_empty()).await;
            tokio::time::sleep(Duration::from_millis(300)).await;
            assert_eq!(l.letters("private"), [json!({"sub": n(201), "on": false})]);

            // Просмотренное втайне друзья не увидят, а сам человек продолжит
            l.library().await;
            l.title(n(50), "movie", "Причал", 12).await;
            l.file(n(60), n(50), None).await;
            let watch = async || {
                routes::playback::stopped(&l.st.db, (n(20), n(50), None), n(60), (2_000_000, 6_000_000), false, 0).await.unwrap();
                l.get(&format!("/api/friends/{}", n(20)), &lev).await["recent"].as_array().unwrap().len()
            };
            say(json!({"privateSession": true})).await;
            assert_eq!(watch().await, 0);
            assert_eq!(l.get(&format!("/api/titles/{}/friends", n(50)), &lev).await, json!([]));
            assert_eq!(l.get(&format!("/api/hub/v1/feed?sub={}", n(201)), TOKEN_WORD).await["items"].as_array().unwrap().len(), 1);
            say(json!({})).await;
            assert_eq!(watch().await, 1, "дальше смотрит у всех на виду");

            // Доступ закрыли: выходит отовсюду, и новый вход откроет его только с разрешения Хаба
            say(json!({"access": false})).await;
            assert_eq!(l.ask(Method::GET, "/api/me", Some(&mira), None).await.status, Code::UNAUTHORIZED);
            assert_eq!(l.one::<i64>(&format!("SELECT count(*) FROM sessions WHERE user_id = '{}'", n(20))).await, 0);
            assert_eq!(user_of(&l.st, &link, n(201)).await.unwrap(), Some(n(20)));
            assert_eq!(l.get(&format!("/api/hub/v1/feed?sub={}", n(201)), TOKEN_WORD).await["items"], json!([]));
        })
    });
}

#[test]
fn news_reach_the_hub() {
    lab(as_is, |l| {
        Box::pin(async move {
            let admin = l.person(n(10), "Ада", "local", n(110), "admin").await;
            l.pair(&admin).await;
            let hub = l.hub_url();
            let mira = l.person(n(20), "Мира", &hub, n(201), "viewer").await;
            let lev = l.person(n(21), "Лев", &hub, n(202), "viewer").await;
            l.sql(&format!("INSERT INTO friendships (user_id, friend_id) VALUES ('{0}','{1}'),('{1}','{0}')", n(20), n(21))).await;
            l.library().await;
            l.title(n(50), "movie", "Причал", 12).await;
            l.file(n(60), n(50), None).await;
            l.until("манифест", || l.letters("changed").iter().any(|c| c["what"] == json!(["manifest"]))).await;

            let watched = l.ask(Method::PUT, &format!("/api/titles/{}/watched", n(50)), Some(&mira), Some(json!({"watched": true}))).await;
            assert_eq!(watched.status, Code::NO_CONTENT, "{}", watched.v);
            l.until("полка", || l.letters("changed").contains(&json!({"what": ["feed"], "subs": [n(201)]}))).await;

            let room = l.post("/api/rooms", &mira, json!({"titleId": n(50)})).await.v;
            let me = User::load(&l.st.db, &[n(20)]).await.unwrap().remove(0);
            let here = l.st.rooms.get(room["id"].as_str().unwrap().parse().unwrap()).unwrap();
            let seat = here.join(&me).unwrap();
            l.until("комнаты", || {
                l.letters("changed").iter().any(|c| c["what"] == json!(["rooms"]) && c["subs"].as_array().unwrap().len() == 2)
            })
            .await;
            let a = l.post(&format!("/api/rooms/{}/invite", here.id), &mira, json!({"userId": n(21)})).await;
            assert!(a.status.is_success(), "{}", a.v);
            l.until("приглашение", || !l.letters("notify").is_empty()).await;
            let note = l.letters("notify").remove(0);
            assert_eq!((&note["to"], &note["topic"], &note["urgent"]), (&json!([n(202)]), &json!("room"), &json!(true)));
            assert!(note["webUrl"].as_str().unwrap().starts_with(&l.base) && !note["key"].as_str().unwrap().is_empty(), "{note}");
            drop(seat);

            // Хаб замолчал: письма ждут, а сервер живёт дальше
            lock(&l.hub).soundtrack = json!({
                "id": "a1", "playlist": false, "title": "Причал (OST)", "artist": "Ида Клён", "coverUrl": null, "year": 2021, "trackCount": 12, "durationMs": 1,
                "tracks": [], "confidence": 0.9, "appUrl": "dalywave://album/a1", "webUrl": "https://wave.example.com/album/a1",
            });
            let found = l.get(&format!("/api/titles/{}/soundtrack", n(50)), &mira).await;
            assert_eq!(
                found["soundtrack"],
                json!({"id": "a1", "playlist": false, "title": "Причал (OST)", "artist": "Ида Клён", "year": 2021, "trackCount": 12,
                "appUrl": "dalywave://album/a1", "webUrl": "https://wave.example.com/album/a1"})
            );
            l.get(&format!("/api/titles/{}/soundtrack", n(50)), &mira).await;
            let asked = lock(&l.hub).asked.clone();
            assert_eq!(asked.len(), 1, "ответ помним");
            assert_eq!(
                (asked[0]["title"].as_str(), asked[0]["originalTitle"].as_str(), asked[0]["year"].as_str()),
                ("Причал", "Salt Причал", "2021")
            );

            // Музыка открыта не всем: про каждого спрашиваем отдельно, а кого Хаб не знает — тому кнопки нет
            let path = format!("/api/titles/{}/soundtrack", n(50));
            lock(&l.hub).soundtrack = Value::Null;
            assert_eq!(l.get(&path, &lev).await, json!({"soundtrack": null}));
            assert_eq!(l.get(&path, &mira).await["soundtrack"]["id"], json!("a1"), "ответ Льву ей не достался");
            assert_eq!(l.get(&path, &admin).await, json!({"soundtrack": null}));
            let subs: Vec<Option<String>> = lock(&l.hub).asked.iter().map(|q| q.get("sub").cloned()).collect();
            assert_eq!(subs, [Some(n(201).to_string()), Some(n(202).to_string())]);
        })
    });
}

#[test]
fn sources_go_through_the_computer_of_the_hub() {
    lab(as_is, |l| {
        Box::pin(async move {
            let admin = l.person(n(10), "Ада", "local", n(110), "admin").await;
            l.pair(&admin).await;
            let hub = l.hub_url();
            l.person(n(20), "Мира", &hub, n(201), "viewer").await;
            let errand = || Errand {
                step: Step {
                    method: Method::POST,
                    url: "https://archive.example/search".parse().unwrap(),
                    headers: [(header::REFERER, HeaderValue::from_bytes("/поиск".as_bytes()).unwrap())].into_iter().collect(),
                    body: Some("q=море".into()),
                },
                hosts: vec!["archive.example".into()],
                home: Home::No,
                max: 1 << 20,
                left: Duration::from_secs(5),
            };
            let forget = || l.st.hub.link().unwrap().forget_ready();
            // Ни там, ни здесь никого
            assert!(!l.st.shared_agent_ready().await);
            let e = l.st.shared_agent("Архив").carry(errand()).await.unwrap_err();
            assert!(e.is::<Offline>(), "{e}");
            assert!(lock(&l.hub).fetched.is_empty(), "без компьютера Хаб не беспокоим");

            lock(&l.hub).ready.shared = Some(Computer { name: "Дом".into(), online: true, home_network: false });
            forget();
            assert!(l.st.shared_agent_ready().await && !l.st.own_agent_ready(n(20)).await, "общий личным не притворяется");
            let r = l.st.shared_agent("Архив").carry(errand()).await.unwrap();
            assert_eq!((r.status, r.body.as_slice(), r.headers["x-from"].as_bytes()), (200, "тело".as_bytes(), "дом".as_bytes()));
            let f = lock(&l.hub).fetched.pop().unwrap();
            assert_eq!(
                (f.sub, f.ask.method.as_str(), f.ask.url.as_str(), &f.ask.hosts[..]),
                (None, "POST", "https://archive.example/search", &["archive.example".to_string()][..])
            );
            assert!(f.ask.source.contains("Архив") && !f.ask.home);
            assert_eq!((f.body, &f.ask.headers), (Some(STANDARD.encode("q=море")), &vec![("referer".to_string(), "/поиск".to_string())]));

            lock(&l.hub).ready.own = Some(Computer { name: "Мак Миры".into(), online: true, home_network: false });
            forget();
            assert!(l.st.own_agent_ready(n(20)).await);
            assert!(!l.st.own_agent_ready(n(10)).await, "у входящего не через Хаб компьютера там нет");
            l.st.own_agent(n(20), "Архив").carry(errand()).await.unwrap();
            assert_eq!(lock(&l.hub).fetched.pop().unwrap().sub, Some(n(201)));

            for (kind, want) in [("busy", Fault::Busy), ("late", Fault::Late)] {
                lock(&l.hub).trip = Trip::Fault(kind);
                let e = l.st.shared_agent("Архив").carry(errand()).await.unwrap_err();
                assert_eq!(e.downcast_ref::<Fault>(), Some(&want), "{e}");
            }
            // Обрыв на середине — беда этого запроса, а пропажа компьютера — повод спросить заново
            lock(&l.hub).trip = Trip::Cut;
            let e = l.st.shared_agent("Архив").carry(errand()).await.unwrap_err();
            assert!(e.downcast_ref::<Fault>().is_some() && !e.is::<Offline>(), "{e}");
            lock(&l.hub).trip = Trip::Fault("offline");
            let line = l.st.shared_agent("Архив");
            assert!(line.carry(errand()).await.unwrap_err().is::<Offline>() && line.lost());
            lock(&l.hub).ready.shared = None;
            assert!(!l.st.shared_agent_ready().await, "память о готовности сброшена");
        })
    });
}

#[test]
fn hub_from_the_environment_is_not_changed_here() {
    let by_env = |c: &mut Config, hub: &Fake| {
        c.hub = Some(HubConfig { url: hub.url.clone(), token: TOKEN_WORD.into() });
        c.oidc = Some(OidcConfig {
            title: "Дом".into(),
            ..provider("Дом", &hub.url, "cinema-1".into(), SECRET_WORD.into(), format!("{}/api/friends", hub.url))
        });
    };
    lab(by_env, |l| {
        Box::pin(async move {
            let admin = l.person(n(10), "Ада", "local", n(110), "admin").await;
            let v = l.get("/api/admin/hub", &admin).await;
            assert_eq!((&v["connected"], &v["source"], &v["hub"]["name"]), (&json!(true), &json!("env"), &json!("Дом")));
            assert_eq!(l.ask(Method::GET, "/api/hub/v1/feed", Some(TOKEN_WORD), None).await.status, Code::OK);
            let a = l.ask(Method::DELETE, "/api/admin/hub", Some(&admin), None).await;
            assert_eq!((a.status, &a.v["error"]["code"]), (Code::CONFLICT, &json!("hub_by_env")));
            let a = l.post("/api/admin/hub/pair", &admin, json!({"url": l.hub_url(), "code": CODE})).await;
            assert_eq!((a.status, &a.v["error"]["code"]), (Code::CONFLICT, &json!("hub_by_env")));
        })
    });
}

#[test]
fn command_pairs_and_the_server_notices() {
    lab(as_is, |l| {
        Box::pin(async move {
            const OLD: &str = "https://id.example.com";
            l.person(n(20), "Мира", OLD, n(201), "viewer").await;
            lock(&l.hub).known = vec![n(201)];
            let run = async |line: &str| {
                let args: Vec<String> = line.split(' ').map(Into::into).collect();
                command(&l.st.db, &l.st.config, &args).await
            };
            assert!(run("pair").await.is_err() && run("unpair --now").await.is_err());
            assert!(run(&format!("pair {} PAIR-2222-2222", l.hub_url())).await.is_err());
            run(&format!("pair {} {CODE} --move-from {OLD}", l.hub_url())).await.unwrap();
            l.until("сервер заметит подключение", || l.st.hub.link().is_some()).await;
            assert_eq!(l.one::<String>("SELECT issuer FROM users").await, l.hub_url());
            run("unpair --move-back").await.unwrap();
            l.until("сервер заметит отключение", || l.st.hub.link().is_none()).await;
            assert_eq!(l.one::<String>("SELECT issuer FROM users").await, OLD);
        })
    });
}

#[test]
fn addresses() {
    for (typed, want) in [
        ("https://hub.example.com", Some("https://hub.example.com")),
        (" hub.example.com/ ", Some("https://hub.example.com")),
        ("https://hub.example.com:8443", Some("https://hub.example.com:8443")),
        ("http://localhost:8600", Some("http://localhost:8600")),
        ("192.168.1.5:8600", Some("http://192.168.1.5:8600")),
        ("http://dalyhub:8600", Some("http://dalyhub:8600")),
        ("http://hub.example.com", None),
        ("https://hub.example.com/admin", None),
        ("https://a:b@hub.example.com", None),
        ("https://hub.example.com/?x=1", None),
        ("ftp://hub.example.com", None),
        ("", None),
    ] {
        assert_eq!(address(typed).as_deref(), want, "{typed}");
    }
}
