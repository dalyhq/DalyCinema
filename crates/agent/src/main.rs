//! Домашний агент DalyCinema: ходит на сайты источников и плагинов с домашнего адреса, а сервер — через него.
//!
//! К серверу подключается сам, поэтому открывать порты дома не нужно. На диске — только файл с адресом сервера и токеном.

mod config;
mod link;
mod report;
mod step;

use std::{
    io::{IsTerminal, Write},
    process::ExitCode,
    sync::Arc,
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use config::Config;
use dalycinema_indexers::wire::PAIR;
use report::{Reason, Report, State};
use serde::Deserialize;
use tokio::io::{AsyncBufReadExt, BufReader};

const HELP: &str = "\
dalycinema-agent — домашний агент DalyCinema

  dalycinema-agent setup    спросить адрес сервера и токен и запомнить их
  dalycinema-agent setup <адрес сервера> <код>
                            то же с коротким кодом с сайта: Настройки → Устройства → Мои компьютеры
  dalycinema-agent run      работать, пока не остановят
  dalycinema-agent status   настроен ли агент и на связи ли он
  dalycinema-agent unit     напечатать файл автозапуска: launchd на Mac, systemd на Linux, на Windows — команду

Разрешения общего агента для setup и run; без них он открывает только сайты в интернете. Личному они не нужны:
  --home-network            другие устройства домашней сети
  --this-computer           службы на самом этом компьютере

  run --stdio               настройки — первой строкой stdin, состояние — строками JSON в stdout (для приложения)
  hub --stdio               то же для DalyHub: агент один на компьютер и общий с DalyWave (для приложения)

Файл настроек — ~/.config/dalycinema/agent.json (на Windows — %APPDATA%\\dalycinema\\agent.json), другой путь задаёт DALYCINEMA_AGENT_CONFIG.";

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (flags, words): (Vec<&str>, Vec<&str>) = args.iter().map(String::as_str).partition(|a| a.starts_with('-'));
    let has = |f: &str| flags.contains(&f);
    if has("--help") || has("-h") || words.is_empty() && flags.is_empty() {
        println!("{HELP}");
        return ExitCode::SUCCESS;
    }
    if has("--version") {
        println!("dalycinema-agent {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    let known: &[&str] = if matches!(words[..], ["run" | "hub"]) {
        &["--home-network", "--this-computer", "--stdio"]
    } else {
        &["--home-network", "--this-computer"]
    };
    let done = match words[..] {
        // Что именно лишнее, не повторяем: по ошибке сюда вставляют и токен
        _ if flags.iter().any(|f| !known.contains(f)) => Err(anyhow::anyhow!("неизвестный ключ, смотрите dalycinema-agent --help")),
        ["setup"] => setup(has("--home-network"), has("--this-computer")).await,
        ["setup", server, code] => pair(server, code).await,
        ["run"] if has("--stdio") => stdio().await,
        ["hub"] if has("--stdio") => hub().await,
        ["run"] => run(has("--home-network"), has("--this-computer")).await,
        ["status"] => status().await,
        ["unit"] => unit(),
        _ => Err(anyhow::anyhow!("неизвестная команда, смотрите dalycinema-agent --help")),
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e:#}");
            ExitCode::FAILURE
        }
    }
}

// ─── Работа ───

fn saved() -> Result<Config> {
    config::load(&config::path()?)?.context("агент ещё не настроен: выполните dalycinema-agent setup")
}

async fn run(home_network: bool, this_computer: bool) -> Result<()> {
    let mut config = saved()?;
    config.home_network |= home_network;
    config.this_computer |= this_computer;
    let server = config.server()?;
    ensure!(config::is_safe(&server), Reason::Insecure.text());
    let report = Arc::new(Report::new(host(&server), false));
    tokio::select! {
        done = link::run(config, server, report) => done,
        () = stopped() => Ok(()),
    }
}
/// Как показать сервер человеку: без пути и параметров.
fn host(server: &url::Url) -> String {
    server.origin().ascii_serialization()
}
#[cfg(not(unix))]
async fn stopped() {
    // Без консоли спросить не у кого — это не просьба выйти
    if tokio::signal::ctrl_c().await.is_err() {
        std::future::pending::<()>().await;
    }
}
#[cfg(unix)]
async fn stopped() {
    let Ok(mut term) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) else {
        return std::future::pending().await;
    };
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        _ = term.recv() => {}
    }
}

/// Режим приложений для Mac и Windows: ни файлов, ни вопросов. Приложение закрылось — закрылся и stdin, и агенту пора.
async fn stdio() -> Result<()> {
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    let first = lines.next_line().await?.context("первой строкой нужны настройки")?;
    // Текст ошибки показал бы кусок строки, а в ней токен
    let config: Config = serde_json::from_str(&first).ok().context("первая строка — не настройки агента")?;
    drop(first);
    let server = config.server();
    let report = Arc::new(Report::new(server.as_ref().map(host).unwrap_or_default(), true));
    let work = async {
        match server {
            Ok(server) if !config::is_safe(&server) => report.state(State::Down(Reason::Insecure)),
            Ok(_) if !config::is_token(&config.token) => report.state(State::Down(Reason::BadToken)),
            Ok(server) => return link::run(config, server, report.clone()).await,
            Err(_) => report.state(State::Down(Reason::Insecure)),
        }
        // Причину приложение уже знает, решать ему
        std::future::pending().await
    };
    let end = async {
        #[derive(Deserialize)]
        struct Told {
            r#type: String,
        }
        while let Ok(Some(line)) = lines.next_line().await {
            if serde_json::from_str::<Told>(&line).is_ok_and(|t| t.r#type == "stop") {
                break;
            }
        }
    };
    tokio::select! {
        done = work => done?,
        () = end => {}
        () = stopped() => {}
    }
    // Чтение stdin держит поток, и сам по себе процесс ждал бы следующей строки
    std::process::exit(0)
}

/// Режим приложений для серверов, подключённых к DalyHub: привязкой, замком и туннелем занят сам `daly-agent`.
async fn hub() -> Result<()> {
    tokio::select! {
        done = daly_agent::stdio() => done?,
        () = stopped() => {}
    }
    std::process::exit(0)
}

// ─── Настройка ───

fn ask(question: &str) -> Result<String> {
    if std::io::stdin().is_terminal() {
        print!("{question}: ");
        std::io::stdout().flush()?;
    }
    let mut line = String::new();
    std::io::stdin().read_line(&mut line)?;
    Ok(line.trim().to_string())
}
fn ask_secret(question: &str) -> Result<String> {
    if !std::io::stdin().is_terminal() {
        return ask(question);
    }
    // Токен на экране не нужен никому, а в аргументах команды его увидел бы любой процесс
    Ok(rpassword::prompt_password(format!("{question}: "))?.trim().to_string())
}

async fn setup(home_network: bool, this_computer: bool) -> Result<()> {
    let path = config::path()?;
    let mut config = Config { server: ask("Адрес сервера")?, home_network, this_computer, ..Config::default() };
    let server = config.server()?;
    ensure!(config::is_safe(&server), Reason::Insecure.text());
    config.server = server.as_str().trim_end_matches('/').to_string();
    config.token = ask_secret("Токен (создаётся на сайте: Управление → Домашний агент)")?;
    ensure!(config::is_token(&config.token), "это не токен домашнего агента: он начинается с dca_");
    match look(&config).await {
        Ok(_) => {}
        Err(Some(reason)) if reason.is_refusal() => bail!(reason.text()),
        Err(_) => eprintln!("Сервер сейчас не отвечает, токен проверится при запуске."),
    }
    config::save(&path, &config)?;
    println!("Готово, настройки — в {}. Запустите: dalycinema-agent run", path.display());
    Ok(())
}

/// Личный агент: короткий код с сайта вместо токена.
async fn pair(server: &str, code: &str) -> Result<()> {
    let path = config::path()?;
    let mut config = Config { server: server.into(), ..Config::default() };
    let url = config.server()?;
    ensure!(config::is_safe(&url), Reason::Insecure.text());
    config.server = url.as_str().trim_end_matches('/').to_string();
    // Здесь мог работать и общий агент: молча его не заменяем
    if let Some(old) = config::load(&path)?
        && !matches!(look(&old).await, Err(Some(Reason::BadToken)))
    {
        bail!(
            "этот компьютер уже подключён к {}: удалите {} или задайте для второго агента свой файл в DALYCINEMA_AGENT_CONFIG",
            old.server,
            path.display()
        );
    }
    let ask = link::client()?.post(format!("{}{}", config.server, PAIR)).json(&serde_json::json!({"code": code, "name": config.name()}));
    let res = ask.timeout(Duration::from_secs(15)).send().await.ok().context(Reason::Unreachable.text())?;
    let good = res.status().is_success();
    let told: serde_json::Value = res.json().await.unwrap_or_default();
    if !good {
        // Старый сервер отвечает «не найдено», но кода в его словах нет
        bail!("{}", told["error"]["message"].as_str().filter(|m| *m != "не найдено").unwrap_or(Reason::OldServer.text()));
    }
    config.token = told["token"].as_str().unwrap_or_default().to_string();
    ensure!(config::is_token(&config.token), "сервер ответил непонятно");
    config::save(&path, &config)?;
    println!("Готово, этот компьютер подключён. Запустите: dalycinema-agent run");
    Ok(())
}

#[derive(Deserialize)]
struct Seen {
    online: bool,
    host: Option<String>,
}
/// Что об агенте думает сервер. `Err(None)` — ответил непонятно.
async fn look(config: &Config) -> Result<Seen, Option<Reason>> {
    let client = link::client().map_err(|_| None)?;
    let url = format!("{}/api/agent/status", config.server.trim_end_matches('/'));
    let res = client.get(url).bearer_auth(&config.token).timeout(Duration::from_secs(15)).send().await;
    let res = res.map_err(|_| Some(Reason::Unreachable))?;
    match res.status().as_u16() {
        200 => res.json().await.map_err(|_| None),
        401 => Err(Some(Reason::BadToken)),
        _ => Err(None),
    }
}
async fn status() -> Result<()> {
    let config = saved()?;
    let server = config.server()?;
    println!("Сервер: {}", host(&server));
    let yes = |b: bool| if b { "открыта" } else { "закрыта" };
    println!("Домашняя сеть: {}", yes(config.home_network));
    println!("Этот компьютер: {}", if config.this_computer { "открыт" } else { "закрыт" });
    ensure!(config::is_safe(&server), Reason::Insecure.text());
    match look(&config).await {
        Ok(Seen { online: true, host }) => println!("На связи: {}", host.unwrap_or_default()),
        Ok(_) => println!("Не на связи: запустите dalycinema-agent run"),
        Err(Some(reason)) => bail!(reason.text()),
        Err(None) => bail!("сервер ответил непонятно: возможно, он ещё не знает о домашнем агенте"),
    }
    Ok(())
}

/// Файл автозапуска с путём к этой программе.
fn unit() -> Result<()> {
    let own = std::env::current_exe()?;
    if cfg!(windows) {
        println!("schtasks /Create /F /SC ONLOGON /TN DalyCinemaAgent /TR \"\\\"{}\\\" run\"", own.display());
        return Ok(());
    }
    let text = if cfg!(target_os = "macos") {
        include_str!("../units/rest.daly.cinema.agent.plist")
    } else {
        include_str!("../units/dalycinema-agent.service")
    };
    print!("{}", text.replace("/usr/local/bin/dalycinema-agent", &own.to_string_lossy()));
    Ok(())
}
