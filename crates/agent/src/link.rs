//! Связь с сервером: одно соединение, много шагов сразу. Оборвалась — агент подключается снова, с растущей случайной паузой.

use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::Context;
use bytes::{Bytes, BytesMut};
use dalycinema_indexers::{
    net::Fault,
    wire::{self, Ask, CHUNK, Down, MAX_MESSAGE, PING, Up, close, pack, unpack},
};
use futures_util::{SinkExt, StreamExt};
use reqwest::{StatusCode, header};
use tokio::{
    sync::mpsc,
    task::{AbortHandle, JoinSet},
    time::timeout,
};
use tokio_tungstenite::{
    WebSocketStream,
    tungstenite::{
        Message,
        handshake::{client::generate_key, derive_accept_key},
        protocol::{Role, WebSocketConfig},
    },
};
use url::Url;

use crate::{
    config::Config,
    report::{Reason, Report, State},
    step::{self, Allowed, MAX_BODY, MAX_TIME},
};

/// Столько шагов сразу обещано серверу, а чуть больше — уже отказ
const AT_ONCE: usize = 32;
const TOO_MANY: usize = 40;
/// Тел запросов, которые ещё не пришли целиком, вместе
const MAX_WAITING: usize = 64 << 20;
const ANSWER: Duration = Duration::from_secs(15);
const FIRST_PAUSE: Duration = Duration::from_millis(500);
const LONGEST_PAUSE: Duration = Duration::from_secs(60);
/// Продержалось столько — связь была настоящей, и паузы начинаются сначала
const GOOD: Duration = Duration::from_secs(30);

pub fn client() -> anyhow::Result<reqwest::Client> {
    let client = reqwest::Client::builder()
        .user_agent(concat!("dalycinema-agent/", env!("CARGO_PKG_VERSION")))
        // Токен не уходит дальше того сервера, который назвал человек
        .redirect(reqwest::redirect::Policy::none())
        // WebSocket в HTTP/2 открывается иначе
        .http1_only()
        .connect_timeout(Duration::from_secs(10))
        .build();
    client.context("нет HTTP-клиента")
}

/// Работает, пока его не остановят. Адрес сервера уже проверен.
pub async fn run(config: Config, server: Url, report: Arc<Report>) -> anyhow::Result<()> {
    let client = client()?;
    let mut pause = FIRST_PAUSE;
    // Вытесненный ждёт, пока место освободится, и сам его не отбирает: иначе два агента гоняли бы друг друга по кругу.
    // Так до следующей удачной связи: сервер мог за это время и перезапуститься
    let mut spare = false;
    loop {
        report.state(State::Connecting);
        let started = Instant::now();
        let reason = talk(&client, &config, &server, &mut spare, &report).await;
        report.state(State::Down(reason));
        if started.elapsed() > GOOD {
            pause = FIRST_PAUSE;
        }
        let wait = if reason.is_refusal() { LONGEST_PAUSE } else { pause };
        pause = (pause * 2).min(LONGEST_PAUSE);
        // Сервер перезапустился — агенты не должны прийти к нему разом
        tokio::time::sleep(wait.mul_f64(0.5 + f64::from(getrandom::u32().unwrap_or(0)) / f64::from(u32::MAX) / 2.0)).await;
    }
}

type Socket = WebSocketStream<reqwest::Upgraded>;

async fn connect(client: &reqwest::Client, config: &Config, server: &Url) -> Result<Socket, Reason> {
    let key = generate_key();
    let ask = client
        .get(format!("{}{}", server.as_str().trim_end_matches('/'), wire::PATH))
        .bearer_auth(&config.token)
        .header(header::CONNECTION, "Upgrade")
        .header(header::UPGRADE, "websocket")
        .header(header::SEC_WEBSOCKET_VERSION, "13")
        .header(header::SEC_WEBSOCKET_KEY, &key)
        .send();
    let res = ask.await.map_err(|_| Reason::Unreachable)?;
    match res.status() {
        StatusCode::SWITCHING_PROTOCOLS => {}
        StatusCode::UNAUTHORIZED => return Err(Reason::BadToken),
        // Так отвечает и прокси, пока сервер перезапускается: своё «не найдено» сервер пишет в JSON
        StatusCode::NOT_FOUND => {
            let ours = res.json::<serde_json::Value>().await.is_ok_and(|v| v["error"]["code"] == "not_found");
            return Err(if ours { Reason::OldServer } else { Reason::Unreachable });
        }
        _ => return Err(Reason::Unreachable),
    }
    let accepted = res.headers().get(header::SEC_WEBSOCKET_ACCEPT).is_some_and(|a| a == derive_accept_key(key.as_bytes()).as_str());
    if !accepted {
        return Err(Reason::Unreachable);
    }
    let stream = res.upgrade().await.map_err(|_| Reason::Unreachable)?;
    let limits = WebSocketConfig::default().max_message_size(Some(MAX_MESSAGE)).max_frame_size(Some(MAX_MESSAGE));
    Ok(WebSocketStream::from_raw_socket(stream, Role::Client, Some(limits)).await)
}

/// Очереди к серверу. Куски тел ждут места и потому идут вперемежку, а короткие сообщения их обгоняют.
#[derive(Clone)]
struct Out {
    first: mpsc::UnboundedSender<Message>,
    data: mpsc::Sender<Message>,
}
fn text(up: &Up) -> Message {
    Message::text(serde_json::to_string(up).unwrap_or_default())
}

/// Одно соединение от начала до конца. Возвращает, почему оно кончилось.
async fn talk(client: &reqwest::Client, config: &Config, server: &Url, spare: &mut bool, report: &Arc<Report>) -> Reason {
    let socket = match timeout(ANSWER, connect(client, config, server)).await {
        Ok(Ok(s)) => s,
        Ok(Err(reason)) => return reason,
        Err(_) => return Reason::Unreachable,
    };
    let (mut sink, mut stream) = socket.split();
    let hello = Up::Hello {
        protocol: wire::VERSION,
        version: env!("CARGO_PKG_VERSION").into(),
        name: config.name(),
        os: std::env::consts::OS.into(),
        home_network: config.home_network,
        this_computer: config.this_computer,
        at_once: AT_ONCE,
        spare: *spare,
    };
    if !matches!(timeout(ANSWER, sink.send(text(&hello))).await, Ok(Ok(()))) {
        return Reason::Unreachable;
    }

    let (first, mut firsts) = mpsc::unbounded_channel();
    let (data, mut datas) = mpsc::channel(4);
    let out = Out { first, data };
    // Всё, что начато ради этого соединения, кончается вместе с ним
    let mut works = JoinSet::new();
    works.spawn(async move {
        loop {
            let message = tokio::select! {
                biased;
                Some(m) = firsts.recv() => m,
                Some(m) = datas.recv() => m,
                else => return,
            };
            if sink.send(message).await.is_err() {
                return;
            }
        }
    });

    let mut allowed = Allowed { home_network: config.home_network, this_computer: config.this_computer };
    let mut running: HashMap<u32, AbortHandle> = HashMap::new();
    let mut waiting: HashMap<u32, (Ask, BytesMut)> = HashMap::new();
    loop {
        // Сервер пингует сам: долгая тишина — связи нет, хотя соединение об этом ещё не знает
        let Ok(Some(Ok(message))) = timeout(PING * 5, stream.next()).await else { return Reason::Unreachable };
        while works.try_join_next().is_some() {}
        let ready = match message {
            Message::Text(t) => match serde_json::from_str(&t) {
                Ok(Down::Welcome { own, .. }) => {
                    if own {
                        allowed = Allowed::OUTSIDE;
                    }
                    *spare = false;
                    report.state(State::Online);
                    continue;
                }
                Ok(Down::Stop { id }) => {
                    waiting.remove(&id);
                    if let Some(work) = running.remove(&id) {
                        work.abort();
                    }
                    continue;
                }
                Ok(Down::Ask(ask)) => {
                    running.retain(|_, w| !w.is_finished());
                    let promised: usize = waiting.values().map(|w| w.0.body.unwrap_or(0)).sum();
                    let body = ask.body.unwrap_or(0);
                    let known = running.contains_key(&ask.id) || waiting.contains_key(&ask.id);
                    if known || running.len() + waiting.len() >= TOO_MANY || body > MAX_BODY || promised + body > MAX_WAITING {
                        let _ = out.first.send(text(&Up::Fault { id: ask.id, fault: Fault::Busy }));
                        continue;
                    }
                    if body > 0 {
                        waiting.insert(ask.id, (ask, BytesMut::new()));
                        continue;
                    }
                    (ask, Bytes::new())
                }
                // Новее нас: этого сообщения мы не знаем
                Ok(Down::Other) | Err(_) => continue,
            },
            Message::Binary(frame) => {
                let Some((id, chunk)) = unpack(frame) else { continue };
                let Some((ask, body)) = waiting.get_mut(&id) else { continue };
                body.extend_from_slice(&chunk);
                match body.len().cmp(&ask.body.unwrap_or(0)) {
                    std::cmp::Ordering::Less => continue,
                    std::cmp::Ordering::Equal => {}
                    std::cmp::Ordering::Greater => {
                        waiting.remove(&id);
                        let _ = out.first.send(text(&Up::Fault { id, fault: Fault::Other }));
                        continue;
                    }
                }
                let Some((ask, body)) = waiting.remove(&id) else { continue };
                (ask, body.freeze())
            }
            Message::Close(why) => {
                return match why.map(|w| u16::from(w.code)) {
                    Some(close::REPLACED) => {
                        *spare = true;
                        Reason::Replaced
                    }
                    Some(close::REVOKED) => Reason::BadToken,
                    Some(close::OLD_AGENT) => Reason::OldAgent,
                    _ => Reason::Unreachable,
                };
            }
            _ => continue,
        };
        let id = ready.0.id;
        running.insert(id, works.spawn(serve(ready.0, ready.1, allowed, out.clone(), report.clone())));
    }
}

/// Делает шаг и отсылает ответ. Прерванный шаг обрывает и запрос к сайту.
async fn serve(ask: Ask, body: Bytes, allowed: Allowed, out: Out, report: Arc<Report>) {
    let (id, source) = (ask.id, ask.source.clone());
    let host = ask.url.parse::<Url>().ok().and_then(|u| u.host_str().map(str::to_string)).unwrap_or_default();
    let left = Duration::from_millis(ask.left_ms).min(MAX_TIME);
    let work = async {
        let mut opened = step::start(ask, body, allowed).await?;
        let head = Up::Head { id, status: opened.status, headers: wire::headers(&opened.headers) };
        let _ = out.first.send(text(&head));
        while let Some(chunk) = opened.chunk().await? {
            for part in chunk.chunks(CHUNK) {
                let _ = out.data.send(Message::Binary(pack(id, part))).await;
            }
        }
        Ok(())
    };
    let done = timeout(left, work).await.unwrap_or(Err(Fault::Late));
    report.request(&source, &host, done.is_ok());
    let _ = match done {
        // Вслед за кусками, а не вперёд них
        Ok(()) => out.data.send(text(&Up::End { id })).await.is_ok(),
        Err(fault) => out.first.send(text(&Up::Fault { id, fault })).is_ok(),
    };
}
