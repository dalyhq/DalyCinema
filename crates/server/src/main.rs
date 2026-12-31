use std::{net::SocketAddr, time::Duration};

use anyhow::Context;
use dalycinema_server::{
    AppState, Config, MIGRATOR, backup, boot, flow, guests, hub, jobs, library, logs, plugins, problems, push, releases, routes, schedule,
    secrets, tell, upscale,
};
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;

/// Столько после сигнала ждём начатые ответы
const LAST_WORDS: Duration = Duration::from_secs(4);

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // Кусок готового 4K: ни база, ни настройки ему не нужны, а процессор он уступает всем
    if args.first().is_some_and(|a| a == upscale::KIND) {
        upscale::quietly();
        return dalycinema_upscale::work::command_line(&args[1..]);
    }
    serve(args)
}

#[tokio::main]
async fn serve(args: Vec<String>) -> anyhow::Result<()> {
    let _ = dotenvy::dotenv();
    boot::init_tracing("dalycinema=info,dalycinema_server=info,librqbit=warn");
    let config = Config::from_env()?;
    logs::hide(&config);
    let db = boot::connect(&config.database_url, 16).await?;
    MIGRATOR.run(&db).await.context("run migrations")?;
    tell::tidy(&db).await.context("tidy genres and countries")?;
    if args.first().is_some_and(|a| a == "restore") {
        return backup::restore(&db, &config, &args[1..]).await;
    }
    if args.first().is_some_and(|a| a == "pair" || a == "unpair") {
        return hub::command(&db, &config, &args).await;
    }
    let state = AppState::new(db, config).await?;
    hub::load(&state).await.context("read how the hub is connected")?;
    let c = &state.config;
    if state.oidc().is_none() && c.admin_password.is_none() && c.local.is_none() && !c.accounts && !c.demo {
        tracing::warn!("no way to sign in: set DALYCINEMA_OIDC_* or DALYCINEMA_ADMIN_PASSWORD");
    }
    guests::local_user(&state).await.context("create the local viewer")?;
    secrets::seal_old(&state).await.context("encrypt old secrets")?;
    let mut background = schedule::spawn(&state);
    background.extend([
        jobs::spawn(state.clone()),
        library::watch::spawn(state.clone()),
        library::meaning::spawn(state.clone()),
        plugins::spawn(state.clone()),
        state.spawn_sweeper(),
        flow::spawn(state.clone()),
        push::spawn(state.clone()),
        releases::spawn(state.clone()),
        problems::spawn(state.clone()),
    ]);
    background.extend(hub::spawn(&state));
    if state.config.downloads {
        state.downloads.start(state.clone());
    }

    let listener = TcpListener::bind(state.config.listen).await.with_context(|| format!("listen on {}", state.config.listen))?;
    tracing::info!(address = %listener.local_addr()?, public_url = %state.config.public_url, "listening");
    let app = routes::app(state.clone()).into_make_service_with_connect_info::<SocketAddr>();
    let stopping = CancellationToken::new();
    let (told, st) = (stopping.clone(), state.clone());
    let served = axum::serve(listener, app).with_graceful_shutdown(async move {
        boot::shutdown_signal().await;
        // Зависший плагин не должен держать сервер
        st.plugins.close();
        told.cancel();
    });
    tokio::select! {
        done = served => done?,
        // Кто не успел договорить, того не ждём: docker даёт на всё десять секунд
        () = async { stopping.cancelled().await; tokio::time::sleep(LAST_WORDS).await } => {}
    }
    background.iter().for_each(tokio::task::JoinHandle::abort);
    plugins::flush(&state).await;
    state.torrents.stop().await;
    Ok(())
}
