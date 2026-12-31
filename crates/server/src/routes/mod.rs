//! HTTP: сборка маршрутов.

pub mod account;
pub mod admin;
mod agent;
mod anime;
mod anime_season;
pub mod apps;
mod brands;
pub mod bridge;
mod bulk;
pub mod catalog;
mod collections;
pub mod discover;
pub mod downloads;
mod edit;
pub mod explore;
pub mod favorites;
mod files;
mod films;
pub mod filters;
pub mod follow;
pub mod friends;
mod glance;
pub mod home;
pub mod hub;
pub mod invites;
pub mod keys;
mod lists;
pub mod live;
mod marks;
pub mod notifications;
mod offline;
mod overview;
pub mod own_agents;
mod people;
pub mod playback;
mod playlists;
mod plugin_accounts;
mod plugins;
mod problems;
mod push;
mod recall;
mod recap;
pub mod releases;
mod remote;
pub mod requests;
mod rooms;
pub mod safety;
mod seasons;
mod series;
mod server;
mod shelves;
pub mod stats;
pub mod stickers;
pub mod subtitles;
pub mod taste;
pub mod title_search;
pub mod tracks;
mod transfer;
mod upscale;

use axum::{
    Json, Router,
    extract::{MatchedPath, Request, State},
    http::{HeaderValue, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
    routing::{any, get},
};
use serde::Serialize;
use tower_http::{
    compression::CompressionLayer,
    limit::RequestBodyLimitLayer,
    services::{ServeDir, ServeFile},
    set_header::SetResponseHeaderLayer,
    trace::TraceLayer,
};

use crate::{AppState, audit, auth, error::AppError, images};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Page<T> {
    pub items: Vec<T>,
    pub next_cursor: Option<String>,
    pub total: Option<i64>,
}

/// Курсор — смещение строкой: каталог домашнего сервера невелик, а сортировок много.
pub fn offset(cursor: Option<&str>) -> i64 {
    cursor.and_then(|c| c.parse().ok()).unwrap_or(0).clamp(0, 10_000_000)
}
pub fn like(q: &str) -> String {
    format!("%{}%", q.trim().replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"))
}

/// Поле отсутствует — None, пришёл null — Some(None).
fn double<'de, D: serde::Deserializer<'de>, T: serde::Deserialize<'de>>(d: D) -> Result<Option<Option<T>>, D::Error> {
    <Option<T> as serde::Deserialize>::deserialize(d).map(Some)
}

pub fn app(st: AppState) -> Router {
    let mut api = Router::new()
        .route("/api/health", get(health))
        .merge(auth::routes())
        .merge(hub::routes())
        .merge(bridge::routes())
        .merge(home::routes())
        .merge(catalog::routes())
        .merge(marks::routes())
        .merge(glance::routes())
        .merge(recall::routes())
        .merge(recap::routes())
        .merge(anime::routes())
        .merge(lists::routes())
        .merge(filters::routes())
        .merge(favorites::routes())
        .merge(collections::routes())
        .merge(playlists::routes())
        .merge(bulk::routes())
        .merge(discover::routes())
        .merge(explore::routes())
        .merge(series::routes())
        .merge(films::routes())
        .merge(shelves::routes())
        .merge(taste::routes())
        .merge(playback::routes())
        .merge(offline::routes())
        .merge(subtitles::routes())
        .merge(stats::routes())
        .merge(follow::dates())
        .merge(friends::routes())
        .merge(account::routes())
        .merge(safety::routes())
        .merge(problems::routes())
        .merge(crate::guests::routes())
        .merge(crate::accounts::routes())
        .merge(rooms::routes())
        .merge(stickers::routes())
        .merge(remote::routes())
        .merge(notifications::routes())
        .merge(push::routes())
        .merge(admin::routes())
        .merge(edit::routes())
        .merge(upscale::routes())
        .merge(people::routes())
        .merge(invites::routes())
        .merge(keys::routes())
        .merge(overview::routes())
        .merge(server::routes())
        .merge(transfer::routes())
        .merge(plugins::routes())
        .merge(plugin_accounts::routes())
        .merge(agent::routes())
        .merge(apps::routes());
    // Выключенного модуля просто нет: его адреса отвечают, как любые незнакомые
    if st.config.downloads {
        api = api
            .merge(downloads::routes())
            .merge(releases::routes())
            .merge(title_search::routes())
            .merge(follow::routes())
            .merge(own_agents::routes());
    }
    if st.config.catalogs {
        api = api.merge(anime::outside());
    }
    if st.config.requests {
        api = api.merge(requests::routes());
    }
    let api = api
        .layer(axum::middleware::from_fn_with_state(st.clone(), audit::watch))
        .layer(axum::middleware::from_fn(crate::tell::answer))
        .layer(CompressionLayer::new());
    // Видео, звук и картинки уже сжаты: повторное сжатие только грело бы процессор
    let mut media = Router::new()
        .merge(playback::media())
        .merge(offline::media())
        .merge(files::media())
        .merge(glance::media())
        .merge(server::files())
        .merge(apps::files())
        .route("/api/images/{id}", get(images::serve))
        .route("/api/{*rest}", any(|| async { AppError::NotFound }));
    if st.config.downloads {
        media = media.merge(own_agents::files());
    }
    let mut app = api.merge(media.layer(axum::middleware::from_fn(crate::tell::answer)));
    if let Some(dir) = &st.config.static_dir {
        // Адреса внутри приложения знает само приложение: на них отвечает index.html
        let site = ServeDir::new(dir).precompressed_br().precompressed_gzip().fallback(ServeFile::new(dir.join("200.html")));
        // В именах сборки зашит их хеш: они не меняются никогда. Страница, наоборот, должна быть свежей
        let site = tower::ServiceExt::<axum::extract::Request>::map_response(site, |mut r: axum::http::Response<_>| {
            let html = r.headers().get(header::CONTENT_TYPE).is_some_and(|t| t.as_bytes().starts_with(b"text/html"));
            let cache = if html { "no-cache" } else { "public, max-age=3600" };
            r.headers_mut().entry(header::CACHE_CONTROL).or_insert(HeaderValue::from_static(cache));
            r
        });
        let built = tower::ServiceExt::<axum::extract::Request>::map_response(
            ServeDir::new(dir.join("_nuxt")).precompressed_br().precompressed_gzip(),
            |mut r: axum::http::Response<_>| {
                if r.status().is_success() {
                    r.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("public, max-age=31536000, immutable"));
                }
                r
            },
        );
        app = app.nest_service("/_nuxt", built).fallback_service(site);
    }
    app.layer(RequestBodyLimitLayer::new(12 << 20))
        .merge(plugins::upload().merge(stickers::uploads()).layer(axum::middleware::from_fn(crate::tell::answer)))
        .layer(SetResponseHeaderLayer::if_not_present(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff")))
        .layer(SetResponseHeaderLayer::if_not_present(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY")))
        .layer(axum::middleware::from_fn(referrer))
        .layer(TraceLayer::new_for_http().make_span_with(span))
        .with_state(st)
}

/// В адресах входа и приглашений — одноразовые коды: дальше они уйти не должны и заголовком Referer.
async fn referrer(req: Request, next: Next) -> Response {
    let path = req.uri().path();
    let private = ["/join/", "/api/invites/", "/api/auth/oidc/", crate::plugins::oauth::CALLBACK].iter().any(|p| path.starts_with(p));
    let mut res = next.run(req).await;
    let policy = HeaderValue::from_static(if private { "no-referrer" } else { "same-origin" });
    res.headers_mut().entry(header::REFERRER_POLICY).or_insert(policy);
    res
}
/// Журнал доступа знает маршрут, а не адрес: в адресах бывают коды и ключи.
fn span(req: &Request) -> tracing::Span {
    let route = req.extensions().get::<MatchedPath>().map_or("—", MatchedPath::as_str);
    tracing::debug_span!("request", method = %req.method(), route)
}

async fn health(State(st): State<AppState>) -> Response {
    match sqlx::query("SELECT 1").execute(&st.db).await {
        Ok(_) => Json(serde_json::json!({"ok": true, "version": env!("CARGO_PKG_VERSION")})).into_response(),
        Err(_) => (StatusCode::SERVICE_UNAVAILABLE, Json(serde_json::json!({"ok": false}))).into_response(),
    }
}
