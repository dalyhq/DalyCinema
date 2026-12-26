//! Настоящая раздача на 127.0.0.1: просмотр без скачивания, уборка кэша, скачивание целиком и перезапуск.

use std::{net::SocketAddr, path::Path, sync::Arc, time::Duration};

use axum::{Router, routing::get};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use dalycinema_torrents::{
    Engine, Options, api,
    engine::{Limits, Status},
    storage::disk_size,
};
use librqbit::{
    AddTorrent, AddTorrentOptions, CreateTorrentOptions, ListenerOptions, Session, SessionOptions, spawn_utils::BlockingSpawner,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};

const TOKEN: &str = "test";

fn noise(len: usize, mut seed: u64) -> Vec<u8> {
    (0..len)
        .map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed as u8
        })
        .collect()
}

/// Раздающий и трекер, который знает только его.
async fn seed(dir: &Path) -> (Arc<Session>, Vec<u8>) {
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let tracker = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/announce", tracker.local_addr().unwrap());
    let mut answer = b"d8:intervali1e5:peers6:\x7f\0\0\x01".to_vec();
    answer.extend(port.to_be_bytes());
    answer.push(b'e');
    tokio::spawn(async move { axum::serve(tracker, Router::new().route("/announce", get(move || async { answer }))).await });
    let options = CreateTorrentOptions { piece_length: Some(1 << 16), trackers: vec![url], ..CreateTorrentOptions::default() };
    let torrent = librqbit::create_torrent(dir, options, &BlockingSpawner::new(4)).await.unwrap().as_bytes().unwrap();
    let listen = ListenerOptions { listen_addr: SocketAddr::from(([127, 0, 0, 1], port)), ..ListenerOptions::default() };
    let options = SessionOptions {
        dht: None,
        listen: Some(listen),
        disable_trackers: true,
        disable_local_service_discovery: true,
        ..SessionOptions::default()
    };
    let s = Session::new_with_opts(dir.into(), options).await.unwrap();
    let options = AddTorrentOptions { overwrite: true, output_folder: Some(dir.to_string_lossy().into()), ..AddTorrentOptions::default() };
    let h = s.add_torrent(AddTorrent::from_bytes(torrent.clone()), Some(options)).await.unwrap().into_handle().unwrap();
    h.wait_until_completed().await.unwrap();
    (s, torrent.to_vec())
}

struct Service {
    engine: Arc<Engine>,
    address: SocketAddr,
    tasks: [tokio::task::JoinHandle<()>; 2],
}
impl Service {
    async fn start(root: &Path) -> Self {
        let engine =
            Engine::new(Options { root: root.into(), port: None, watch: Duration::from_secs(3), guest: Duration::from_secs(4) }).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let app = api::app(engine.clone(), TOKEN);
        let tasks = [tokio::spawn(engine.clone().run()), tokio::spawn(async move { axum::serve(listener, app).await.unwrap() })];
        Self { engine, address, tasks }
    }
    async fn stop(self) {
        self.tasks.iter().for_each(tokio::task::JoinHandle::abort);
        self.engine.stop().await;
    }
    async fn call(&self, method: &str, path: &str, extra: &str, body: &str) -> (u16, Vec<u8>) {
        let mut s = TcpStream::connect(self.address).await.unwrap();
        let head = format!(
            "{method} {path} HTTP/1.1\r\nhost: x\r\nconnection: close\r\ncontent-type: application/json\r\n{extra}content-length: {}\r\n\r\n{body}",
            body.len()
        );
        s.write_all(head.as_bytes()).await.unwrap();
        let mut out = Vec::new();
        tokio::time::timeout(Duration::from_secs(40), s.read_to_end(&mut out)).await.expect("ответ за 40 секунд").unwrap();
        let end = out.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        let code = std::str::from_utf8(&out[9..12]).unwrap().parse().unwrap();
        (code, out.split_off(end + 4))
    }
    async fn read(&self, hash: &str, file: &str, from: usize, to: usize) -> Vec<u8> {
        let (code, body) =
            self.call("GET", &format!("/{TOKEN}/torrents/{hash}/files/{file}"), &format!("range: bytes={from}-{}\r\n", to - 1), "").await;
        assert_eq!(code, 206);
        body
    }
    async fn status(&self, hash: &str) -> Status {
        serde_json::from_slice(&self.call("GET", &format!("/{TOKEN}/torrents/{hash}"), "", "").await.1).unwrap()
    }
    async fn complete(&self, hash: &str, file: usize) {
        for _ in 0..200 {
            if self.status(hash).await.files[file].complete {
                return;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        panic!("файл {file} не докачался: {:?}", self.status(hash).await);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn watch_evict_keep_restart() {
    let (from, to) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    // Размеры не кратны куску: у соседних файлов есть общие куски. Поток читает на 32 МБ вперёд, поэтому первый файл большой
    let data = [noise(60_000_123, 1), noise(40_000_077, 2), noise(4_000_001, 3)];
    for (i, d) in data.iter().enumerate() {
        std::fs::write(from.path().join(format!("{i}.bin")), d).unwrap();
    }
    let (_seeder, torrent) = seed(from.path()).await;
    let info = dalycinema_torrents::parse(&torrent).unwrap();
    let hash = info.hash.clone();
    let file = |name: &str| info.files.iter().position(|f| f.path == name).unwrap();
    let (a, b, c) = (file("0.bin"), file("1.bin"), file("2.bin"));
    let on_disk = |name: &str| disk_size(&to.path().join(&hash).join(name));

    let s = Service::start(to.path()).await;
    assert_eq!(s.call("GET", &format!("/wrong/torrents/{hash}"), "", "").await.0, 404);
    let body = serde_json::to_string(&api::Add { torrent: STANDARD.encode(&torrent), keep: vec![], guest: false }).unwrap();
    assert_eq!(s.call("POST", &format!("/{TOKEN}/torrents"), "", &body).await.0, 204);

    // Кусок из середины приходит сразу, весь файл для этого не нужен
    assert_eq!(s.read(&hash, "0.bin", 20_000_000, 20_100_000).await, data[0][20_000_000..20_100_000]);
    assert!(on_disk("0.bin") < 50_000_000, "{}", on_disk("0.bin"));
    assert_eq!(on_disk("2.bin"), 0);
    // Движок знает, какие части уже есть
    let entry = s.engine.get(&hash).unwrap();
    let have = s.engine.have(&entry, a).await.unwrap();
    assert_eq!(have.size, data[0].len() as u64);
    assert!(have.ranges.iter().any(|(x, y)| *x <= 20_000_000 && *y >= 20_100_000), "{:?}", have.ranges);
    assert!(!have.ranges.contains(&(0, have.size)) && have.ranges.windows(2).all(|w| w[0].1 < w[1].0), "{:?}", have.ranges);

    // Смотрят второй файл: докачивается он один
    s.call("POST", &format!("/{TOKEN}/torrents/{hash}/watch"), "", &format!("{{\"files\":[{b}]}}")).await;
    s.complete(&hash, b).await;
    assert_eq!(s.read(&hash, "1.bin", 0, data[1].len()).await, data[1]);
    assert!(!s.status(&hash).await.files[a].complete);
    assert_eq!(s.engine.have(&entry, b).await.unwrap().ranges, [(0, data[1].len() as u64)]);

    // Лимит тесный: после просмотра место освобождается
    s.engine.set_limits(Limits::default());
    tokio::time::sleep(Duration::from_secs(4)).await;
    s.engine.trim(0).await;
    assert!(on_disk("0.bin") < 200_000 && on_disk("1.bin") < 400_000, "{} {}", on_disk("0.bin"), on_disk("1.bin"));
    assert!(!s.status(&hash).await.files[b].complete);

    // Соседний файл скачивается целиком, хотя крайний кусок у него общий с убранным
    let body = serde_json::to_string(&api::Add { torrent: STANDARD.encode(&torrent), keep: vec![c], guest: false }).unwrap();
    s.call("POST", &format!("/{TOKEN}/torrents"), "", &body).await;
    s.complete(&hash, c).await;
    // Убранное смотрят снова
    assert_eq!(s.read(&hash, "1.bin", 1_000_000, 2_000_000).await, data[1][1_000_000..2_000_000]);
    assert_eq!(s.read(&hash, "0.bin", data[0].len() - 500, data[0].len()).await, data[0][data[0].len() - 500..]);
    s.engine.trim(0).await;
    assert_eq!(std::fs::read(to.path().join(&hash).join("2.bin")).unwrap(), data[2]);
    s.stop().await;

    // После перезапуска готовое готово, остальное читается дальше
    let s = Service::start(to.path()).await;
    assert!(s.status(&hash).await.files[c].complete);
    assert_eq!(s.read(&hash, "2.bin", 5, 3_000_000).await, data[2][5..3_000_000]);
    assert_eq!(s.read(&hash, "1.bin", 0, data[1].len()).await, data[1]);
    s.call("DELETE", &format!("/{TOKEN}/torrents/{hash}?files=true"), "", "").await;
    assert!(!to.path().join(&hash).exists());
    assert!(!known(to.path(), &hash).exists());
    s.stop().await;
}

fn known(root: &Path, hash: &str) -> std::path::PathBuf {
    root.join("known").join(format!("{hash}.bitv"))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn checked_pieces_are_remembered() {
    let (from, to) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let data = noise(60_000_123, 4);
    std::fs::write(from.path().join("0.bin"), &data).unwrap();
    let (seeder, torrent) = seed(from.path()).await;
    let hash = dalycinema_torrents::parse(&torrent).unwrap().hash;
    let s = Service::start(to.path()).await;
    let body = serde_json::to_string(&api::Add { torrent: STANDARD.encode(&torrent), keep: vec![], guest: false }).unwrap();
    s.call("POST", &format!("/{TOKEN}/torrents"), "", &body).await;
    assert_eq!(s.read(&hash, "0.bin", 0, 2_000_000).await, data[..2_000_000]);
    let bits = |b: Vec<u8>| b.iter().map(|b| b.count_ones()).sum::<u32>();
    s.stop().await;
    let before = bits(std::fs::read(known(to.path(), &hash)).unwrap());
    assert!(before >= 30, "{before}");

    // Раздающих больше нет: всё прочитанное после перезапуска — из памяти и с диска
    seeder.stop().await;
    let s = Service::start(to.path()).await;
    assert_eq!(s.read(&hash, "0.bin", 0, 2_000_000).await, data[..2_000_000]);
    s.stop().await;
    assert_eq!(bits(std::fs::read(known(to.path(), &hash)).unwrap()), before);

    // Памяти нет, как после обновления со старой версии: клиент проверит сам и запомнит
    std::fs::remove_file(known(to.path(), &hash)).unwrap();
    let s = Service::start(to.path()).await;
    assert_eq!(s.read(&hash, "0.bin", 0, 2_000_000).await, data[..2_000_000]);
    s.stop().await;
    assert_eq!(bits(std::fs::read(known(to.path(), &hash)).unwrap()), before);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn guests_leave_unless_chosen() {
    let (from, to) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let data = noise(3_000_000, 7);
    std::fs::write(from.path().join("0.bin"), &data).unwrap();
    std::fs::write(from.path().join("1.bin"), noise(50_000, 8)).unwrap();
    let (_seeder, torrent) = seed(from.path()).await;
    let hash = dalycinema_torrents::parse(&torrent).unwrap().hash;
    let body = |guest| serde_json::to_string(&api::Add { torrent: STANDARD.encode(&torrent), keep: vec![], guest }).unwrap();
    let gone = || !to.path().join(&hash).exists() && !to.path().join(format!("{hash}.torrent")).exists();

    let s = Service::start(to.path()).await;
    s.call("POST", &format!("/{TOKEN}/torrents"), "", &body(true)).await;
    assert_eq!(s.read(&hash, "0.bin", 0, 100_000).await, data[..100_000]);
    for _ in 0..200 {
        if s.engine.get(&hash).is_none() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(gone(), "гость ушёл вместе с файлами");

    // Человек выбрал ту, в которую заглядывали: начало уже есть, и уходить ей незачем. Осмотр её гостем больше не сделает
    s.call("POST", &format!("/{TOKEN}/torrents"), "", &body(true)).await;
    s.read(&hash, "0.bin", 0, 100_000).await;
    s.call("POST", &format!("/{TOKEN}/torrents"), "", &body(false)).await;
    s.call("POST", &format!("/{TOKEN}/torrents"), "", &body(true)).await;
    let entry = s.engine.get(&hash).unwrap();
    let from_start = |h: dalycinema_torrents::engine::Have| h.ranges.first().is_some_and(|r| r.0 == 0 && r.1 >= 100_000);
    assert!(from_start(s.engine.have(&entry, 0).await.unwrap()) || from_start(s.engine.have(&entry, 1).await.unwrap()));
    tokio::time::sleep(Duration::from_secs(16)).await;
    assert!(s.engine.get(&hash).is_some() && !gone());
    s.call("DELETE", &format!("/{TOKEN}/torrents/{hash}?files=true"), "", "").await;

    // Перезапуск: гость прошлого запуска никому не нужен
    s.call("POST", &format!("/{TOKEN}/torrents"), "", &body(true)).await;
    s.read(&hash, "0.bin", 0, 1000).await;
    s.stop().await;
    let s = Service::start(to.path()).await;
    assert!(s.engine.get(&hash).is_none() && gone());
    s.stop().await;
}
