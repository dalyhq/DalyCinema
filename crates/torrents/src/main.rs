use std::{net::SocketAddr, path::PathBuf, time::Duration};

use anyhow::{Context, ensure};
use dalycinema_torrents::{Engine, GUEST, Options, WATCH, serve};
use tokio::{
    net::TcpListener,
    signal::unix::{SignalKind, signal},
};
use tracing_subscriber::EnvFilter;

fn var(name: &str) -> Option<String> {
    std::env::var(format!("DALYCINEMA_{name}")).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let filter =
        var("LOG").and_then(|f| EnvFilter::try_new(f).ok()).unwrap_or_else(|| EnvFilter::new("dalycinema_torrents=info,librqbit=warn"));
    tracing_subscriber::fmt().with_env_filter(filter).with_ansi(std::io::IsTerminal::is_terminal(&std::io::stdout())).init();
    let token = var("TORRENTS_TOKEN").context("DALYCINEMA_TORRENTS_TOKEN is not set: openssl rand -hex 32")?;
    ensure!(
        token.len() >= 32 && token.chars().all(|c| c.is_ascii_alphanumeric()),
        "DALYCINEMA_TORRENTS_TOKEN: at least 32 letters and digits"
    );
    let root = PathBuf::from(var("DATA_DIR").unwrap_or_else(|| "data".into())).join("downloads");
    let port = var("TORRENT_PORT").map(|p| p.parse()).transpose().context("DALYCINEMA_TORRENT_PORT")?;
    let listen: SocketAddr =
        var("TORRENTS_LISTEN").unwrap_or_else(|| "0.0.0.0:8600".into()).parse().context("DALYCINEMA_TORRENTS_LISTEN")?;
    let guest = var("TORRENT_GUEST").map(|s| s.parse()).transpose().context("DALYCINEMA_TORRENT_GUEST")?.map_or(GUEST, Duration::from_secs);
    let engine = Engine::new(Options { root, port, watch: WATCH, guest })?;
    let listener = TcpListener::bind(listen).await.with_context(|| format!("listen on {listen}"))?;
    tracing::info!(address = %listener.local_addr()?, "listening");
    let mut term = signal(SignalKind::terminate())?;
    serve(engine, listener, &token, async move {
        tokio::select! { _ = tokio::signal::ctrl_c() => {}, _ = term.recv() => {} }
    })
    .await
}
