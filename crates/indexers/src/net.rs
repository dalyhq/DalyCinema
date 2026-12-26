//! Один шаг запроса: без переадресаций, с проверкой, куда ведёт имя сайта.
//!
//! Его исполняет либо сам сервер, либо домашний агент: код один и тот же. Всё, что между шагами, — в [`crate::http`].

use std::{
    collections::HashMap,
    error::Error,
    fmt,
    net::{IpAddr, SocketAddr, UdpSocket},
    sync::{Arc, LazyLock, Mutex},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, ensure};
use bytes::Bytes;
use futures_util::future::BoxFuture;
use reqwest::{
    Client, ClientBuilder, Method,
    header::{self, HeaderMap},
};
use serde::{Deserialize, Serialize};
use url::{Host, Url};

/// Дольше человек ждать не станет
pub const MAX_WAIT: Duration = Duration::from_secs(30);

// ─── Адреса ───

/// Чей это адрес, если смотреть с этого компьютера.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Zone {
    Public,
    /// Соседи по домашней сети
    Home,
    /// Сам этот компьютер
    Here,
    /// Туда не ходят вовсе: групповые, служебные и переходные адреса
    Odd,
}
pub fn zone(ip: IpAddr) -> Zone {
    match ip.to_canonical() {
        IpAddr::V4(v) => {
            let [a, b, ..] = v.octets();
            match a {
                0 | 127 => Zone::Here,
                224.. => Zone::Odd,
                _ if v.is_private() || v.is_link_local() || a == 100 && (64..128).contains(&b) => Zone::Home,
                _ => Zone::Public,
            }
        }
        IpAddr::V6(v) => match v.segments() {
            _ if v.is_loopback() || v.is_unspecified() => Zone::Here,
            _ if v.is_unique_local() || v.is_unicast_link_local() => Zone::Home,
            // Переходники 6to4 и Teredo: внутри них бывает адрес IPv4
            [0x2002, ..] | [0x2001, 0, ..] => Zone::Odd,
            [0x2000..0x4000, ..] => Zone::Public,
            _ => Zone::Odd,
        },
    }
}
fn is_public(ip: IpAddr) -> bool {
    zone(ip) == Zone::Public
}
/// Собственный адрес этого компьютера в сети — тоже он сам. Ничего не отправляет: спрашивает систему, с какого адреса
/// она пошла бы к этому.
fn is_own(ip: IpAddr) -> bool {
    let any: IpAddr = if ip.is_ipv4() { [0, 0, 0, 0].into() } else { [0u16; 8].into() };
    let asked = UdpSocket::bind((any, 0)).and_then(|s| s.connect((ip, 9)).and_then(|()| s.local_addr()));
    asked.is_ok_and(|from| from.ip() == ip)
}
pub(crate) fn literal(url: &Url) -> Option<IpAddr> {
    match url.host()? {
        Host::Ipv4(ip) => Some(ip.into()),
        Host::Ipv6(ip) => Some(ip.into()),
        Host::Domain(_) => None,
    }
}
/// То же для сайта, от которого известно только имя.
pub async fn lives_at_home(host: &str) -> bool {
    match Url::parse(&format!("http://{host}/")) {
        Ok(url) => at_home(&url).await,
        Err(_) => false,
    }
}
/// Записан ли в адресе прямо домашний IP. `None` — там имя, и знает о нём только тот, кто его разрешает.
pub fn plainly_home(url: &Url) -> Option<bool> {
    literal(url).map(|ip| !is_public(ip))
}
/// Сам источник живёт в домашней сети: тогда и его ссылки могут вести туда же.
pub async fn at_home(url: &Url) -> bool {
    match (plainly_home(url), url.host_str()) {
        (Some(home), _) => home,
        (None, Some(name)) => tokio::net::lookup_host((name, 0)).await.is_ok_and(|mut all| all.any(|a| !is_public(a.ip()))),
        _ => false,
    }
}

/// Куда можно соединяться.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Reach {
    pub public: bool,
    pub home: bool,
    pub here: bool,
    /// Узнавать среди обычных адресов свои собственные
    pub own: bool,
}
impl Reach {
    /// Только обычные сайты
    pub const OUTER: Self = Self { public: true, home: false, here: false, own: false };

    fn zone(self, ip: IpAddr) -> Zone {
        match zone(ip) {
            Zone::Public | Zone::Home if self.own && is_own(ip) => Zone::Here,
            z => z,
        }
    }
    fn lets(self, zone: Zone) -> bool {
        match zone {
            Zone::Public => self.public,
            Zone::Home => self.home,
            Zone::Here => self.here,
            Zone::Odd => false,
        }
    }
}

/// Имя проверяем там же, где по нему соединяемся: между проверкой и запросом ответ DNS могли бы подменить.
struct Checked<L>(Reach, L);
type Found = std::io::Result<Vec<SocketAddr>>;
async fn lookup(name: String) -> Found {
    Ok(tokio::net::lookup_host((name, 0)).await?.collect())
}
impl<L, F> reqwest::dns::Resolve for Checked<L>
where
    L: Fn(String) -> F + Send + Sync,
    F: Future<Output = Found> + Send + 'static,
{
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let (reach, found) = (self.0, self.1(name.as_str().into()));
        Box::pin(async move {
            let (good, other): (Vec<SocketAddr>, Vec<SocketAddr>) = found.await?.into_iter().partition(|a| reach.lets(reach.zone(a.ip())));
            if let (true, Some(a)) = (good.is_empty(), other.first()) {
                return Err(Fault::Closed { zone: reach.zone(a.ip()) }.into());
            }
            Ok(Box::new(good.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

fn builder() -> ClientBuilder {
    Client::builder()
        .user_agent(concat!("DalyCinema/", env!("CARGO_PKG_VERSION")))
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(10))
}
static ANY: LazyLock<Option<Client>> = LazyLock::new(|| builder().build().ok());
static CHECKED: LazyLock<Mutex<HashMap<Reach, Client>>> = LazyLock::new(Mutex::default);

/// Клиент без переадресаций, который не пойдёт дальше позволенного.
pub fn within(url: &Url, reach: Reach) -> Result<Client> {
    // Записанный цифрами адрес имя не спрашивает, и проверка имени его не увидит
    if let Some(zone) = literal(url).map(|ip| reach.zone(ip)).filter(|z| !reach.lets(*z)) {
        return Err(Fault::Closed { zone }.into());
    }
    let mut all = CHECKED.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(c) = all.get(&reach) {
        return Ok(c.clone());
    }
    // Без прокси из окружения: он ходил бы по имени сам, мимо проверки
    let new = builder().no_proxy().dns_resolver(Arc::new(Checked(reach, lookup))).build().ok().context("нет HTTP-клиента")?;
    all.insert(reach, new.clone());
    Ok(new)
}
/// Клиент сервера для этого адреса: если не `home` — без пути в домашнюю сеть.
pub fn client(url: &Url, home: bool) -> Result<Client> {
    if home { ANY.clone().context("нет HTTP-клиента") } else { within(url, Reach::OUTER) }
}

// ─── Шаг ───

/// Запрос без переадресаций.
#[derive(Clone, Debug)]
pub struct Step {
    pub method: Method,
    pub url: Url,
    pub headers: HeaderMap,
    pub body: Option<Bytes>,
}
/// Ответ на шаг. У переадресации тела нет.
#[derive(Debug, Default)]
pub struct Reply {
    pub status: u16,
    pub headers: HeaderMap,
    pub body: Vec<u8>,
}

/// Почему шаг не удался. Агент присылает причину серверу, поэтому это не текст.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Fault {
    Connect {
        cause: String,
    },
    Broken {
        cause: String,
    },
    TooBig {
        mb: usize,
    },
    Late,
    /// Адрес ведёт туда, куда этому запросу нельзя
    Closed {
        zone: Zone,
    },
    /// Источнику домашняя сеть открыта, а у агента — закрыта
    Shut {
        zone: Zone,
    },
    /// Адреса нет в списке
    Alien,
    Busy,
    #[serde(other)]
    Other,
}
pub const INNER: &str = "ссылка ведёт в домашнюю сеть: такие открывает только администратор";

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Connect { cause } => write!(f, "не получилось соединиться с источником ({cause})"),
            Self::Broken { cause } => write!(f, "связь с источником прервалась ({cause})"),
            Self::TooBig { mb } => write!(f, "ответ источника больше {mb} МБ"),
            Self::Late => f.write_str("источник не ответил вовремя"),
            Self::Closed { zone: Zone::Public } => f.write_str("страница входа без шифрования (http): пароль ушёл бы открытым текстом"),
            Self::Closed { .. } => f.write_str(INNER),
            Self::Shut { zone: Zone::Here } => {
                f.write_str("домашнему агенту нельзя обращаться к своему компьютеру: разрешите это в нём самом")
            }
            Self::Shut { .. } => f.write_str("у домашнего агента закрыта домашняя сеть: откройте её в нём самом"),
            Self::Alien => f.write_str("домашний агент не пустил: этого адреса нет среди разрешённых"),
            Self::Busy => f.write_str("к источнику слишком много запросов: попробуйте через минуту"),
            Self::Other => f.write_str("домашний агент не смог выполнить запрос"),
        }
    }
}
impl Error for Fault {}
impl From<reqwest::Error> for Fault {
    fn from(e: reqwest::Error) -> Self {
        let connect = e.is_connect();
        // В тексте ошибки reqwest бывает адрес, а в нём — ключ
        let e = e.without_url();
        let mut cause: &(dyn Error + 'static) = &e;
        while let Some(next) = cause.source() {
            cause = next;
        }
        if let Some(own) = cause.downcast_ref::<Fault>() {
            return own.clone();
        }
        let cause = cause.to_string();
        if connect { Self::Connect { cause } } else { Self::Broken { cause } }
    }
}

/// Начало ответа: тело дочитывается кусками.
pub struct Opened {
    pub status: u16,
    pub headers: HeaderMap,
    res: Option<reqwest::Response>,
    left: usize,
    max: usize,
}
/// Выполняет шаг. Тело переадресации не читается: важно только, куда она ведёт.
pub async fn open(client: &Client, step: Step, max: usize) -> Result<Opened, Fault> {
    let mut req = client.request(step.method, step.url).headers(step.headers);
    if let Some(b) = step.body {
        req = req.body(b);
    }
    let mut res = req.send().await?;
    let moved = res.status().is_redirection() && res.headers().contains_key(header::LOCATION);
    let (status, headers) = (res.status().as_u16(), std::mem::take(res.headers_mut()));
    Ok(Opened { status, headers, res: (!moved).then_some(res), left: max, max })
}
impl Opened {
    pub async fn chunk(&mut self) -> Result<Option<Bytes>, Fault> {
        let Some(res) = &mut self.res else { return Ok(None) };
        let Some(c) = res.chunk().await? else { return Ok(None) };
        self.left = self.left.checked_sub(c.len()).ok_or(Fault::TooBig { mb: self.max >> 20 })?;
        Ok(Some(c))
    }
    pub async fn whole(mut self) -> Result<Reply, Fault> {
        let mut body = Vec::new();
        while let Some(c) = self.chunk().await? {
            body.extend_from_slice(&c);
        }
        Ok(Reply { status: self.status, headers: self.headers, body })
    }
}

// ─── Чужими руками ───

/// Можно ли этому шагу в домашнюю сеть.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Home {
    No,
    Yes,
    /// Только туда: пароль без шифрования наружу не уходит
    Only,
    /// Только если там же живёт и этот сайт
    Like(String),
}
/// Шаг, который делает другой компьютер. Имя сайта разрешает он сам, поэтому и домашний ли это адрес, решать ему.
#[derive(Clone, Debug)]
pub struct Errand {
    pub step: Step,
    /// Правила из [`crate::hosts`]: другой адрес он откажется открывать
    pub hosts: Vec<String>,
    pub home: Home,
    pub max: usize,
    pub left: Duration,
}
pub trait Carrier: Send + Sync {
    /// Брошенный ответ отменяет и сам запрос.
    fn carry(&self, errand: Errand) -> BoxFuture<'_, Result<Reply>>;
    /// Своя очередь к сайтам, если ходит он только для кого-то одного: тогда и ответ «подождите» касается только его.
    fn lane(&self) -> &str {
        ""
    }
}

/// Тот, через кого ходит источник, не на связи. Сам источник в этом не виноват.
#[derive(Debug)]
pub struct Offline;
impl fmt::Display for Offline {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("домашний агент не на связи")
    }
}
impl Error for Offline {}

// ─── Очередь к сайту ───

/// Когда к сайту можно обратиться снова.
static NEXT: LazyLock<Mutex<HashMap<String, Instant>>> = LazyLock::new(Mutex::default);

/// Пауза между запросами к одному сайту: с чего начать и чаще чего не ходить.
#[derive(Clone, Copy, Debug)]
pub struct Tempo {
    pub usual: Duration,
    pub fastest: Duration,
}
/// Темп, который сайт терпит на деле.
#[derive(Clone, Copy, Debug)]
struct Pace {
    delay: Duration,
    /// Удачных ответов подряд
    calm: u32,
    /// Когда сайт просил реже и при какой паузе: какое-то время к ней не возвращаемся
    tired: Option<(Instant, Duration)>,
    used: Instant,
}
impl Pace {
    /// После стольких удачных ответов подряд пауза становится короче
    const CALM: u32 = 10;
    /// Сайт просит реже: пауза вдвое длиннее, но не меньше и не больше этого
    const SLOWER: (Duration, Duration) = (Duration::from_millis(500), Duration::from_secs(5));
    /// Столько помнится, что быстрее ему тяжело
    const WARY: Duration = Duration::from_secs(3600);

    fn new(t: Tempo) -> Self {
        Self { delay: t.usual, calm: 0, tired: None, used: Instant::now() }
    }
    fn learn(&mut self, t: Tempo, tired: bool) {
        self.used = Instant::now();
        if tired {
            self.tired = Some((self.used, self.delay));
            self.delay = (self.delay * 2).clamp(Self::SLOWER.0, Self::SLOWER.1);
            self.calm = 0;
            return;
        }
        self.calm += 1;
        if self.calm < Self::CALM {
            return;
        }
        self.calm = 0;
        self.tired = self.tired.filter(|(at, _)| at.elapsed() < Self::WARY);
        let limit = self.tired.map_or(Duration::ZERO, |(_, d)| d * 5 / 4);
        self.delay = (self.delay * 4 / 5).max(limit.min(self.delay)).max(t.fastest);
    }
    fn now(&self, t: Tempo) -> Duration {
        // Пока сайт не жаловался, обычная пауза — потолок: её могли и укоротить
        if self.tired.is_none() { self.delay.min(t.usual) } else { self.delay }.max(t.fastest)
    }
}
static PACES: LazyLock<Mutex<HashMap<String, Pace>>> = LazyLock::new(Mutex::default);
/// Сайт, к которому давно не ходили, изучается заново
const FORGET: Duration = Duration::from_secs(24 * 3600);

/// Что показал ответ сайта: `tired` — он просит реже.
pub(crate) fn learn(lane: &str, url: &Url, tempo: Tempo, tired: bool) {
    let mut all = PACES.lock().unwrap_or_else(|e| e.into_inner());
    all.retain(|_, p| p.used.elapsed() < FORGET);
    all.entry(place(lane, url)).or_insert_with(|| Pace::new(tempo)).learn(tempo, tired);
}
/// Пауза, которую этот сайт терпит сейчас.
pub(crate) fn pace(lane: &str, url: &Url, tempo: Tempo) -> Duration {
    let all = PACES.lock().unwrap_or_else(|e| e.into_inner());
    all.get(&place(lane, url)).map_or(tempo.usual, |p| p.now(tempo))
}

/// Встаёт в очередь к сайту: запросы к нему идут не чаще, чем раз в `delay`. `lane` — чья очередь, пусто — общая.
pub async fn queue(lane: &str, url: &Url, delay: Duration) -> Result<()> {
    let wait = {
        let mut next = NEXT.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        next.retain(|_, at| *at > now);
        let site = place(lane, url);
        let at = next.get(&site).copied().unwrap_or(now);
        ensure!(at - now <= MAX_WAIT, Fault::Busy);
        if !delay.is_zero() || at > now {
            next.insert(site, at + delay);
        }
        at - now
    };
    tokio::time::sleep(wait).await;
    Ok(())
}
fn place(lane: &str, url: &Url) -> String {
    format!("{lane} {}", site(url))
}
/// Сайт попросил подождать — ждут все запросы к нему из этой очереди.
pub(crate) fn hold(lane: &str, url: &Url, wait: Duration) {
    let mut next = NEXT.lock().unwrap_or_else(|e| e.into_inner());
    let at = next.entry(place(lane, url)).or_insert_with(Instant::now);
    *at = (*at).max(Instant::now() + wait);
}
/// Имя с портом: другой порт — другая служба.
pub(crate) fn site(url: &Url) -> String {
    format!("{}:{}", url.host_str().unwrap_or_default(), url.port_or_known_default().unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn home_addresses() {
        let of = |ip: &str| zone(ip.parse().unwrap());
        for ip in ["127.0.0.1", "127.8.8.8", "0.0.0.0", "::1", "::", "::ffff:127.0.0.1"] {
            assert_eq!(of(ip), Zone::Here, "{ip}");
        }
        for ip in ["10.0.0.1", "192.168.1.1", "172.20.0.2", "169.254.169.254", "100.64.0.1", "fd00::1", "fe80::1", "::ffff:10.0.0.1"] {
            assert_eq!(of(ip), Zone::Home, "{ip}");
        }
        for ip in ["64:ff9b::7f00:1", "2002:7f00:1::", "2001:0:1::1", "::7f00:1", "224.0.0.1", "255.255.255.255", "ff02::1"] {
            assert_eq!(of(ip), Zone::Odd, "{ip}");
        }
        assert!(is_public("1.1.1.1".parse().unwrap()) && is_public("2606:4700::1111".parse().unwrap()));
    }

    #[test]
    fn own_addresses_are_this_computer() {
        assert!(is_own("127.0.0.1".parse().unwrap()) && !is_own("1.1.1.1".parse().unwrap()));
    }

    #[tokio::test]
    async fn names_are_checked_where_they_are_resolved() {
        let url: Url = "http://localhost:1/x?key=1".parse().unwrap();
        let step = || Step { method: Method::GET, url: url.clone(), headers: HeaderMap::new(), body: None };
        let go = async |reach| open(&within(&url, reach).unwrap(), step(), 10).await.err().unwrap();
        assert_eq!(go(Reach { home: true, ..Reach::OUTER }).await, Fault::Closed { zone: Zone::Here });
        // Дошли до соединения; адреса страницы в причине нет
        let Fault::Connect { cause } = go(Reach { here: true, ..Reach::OUTER }).await else { panic!() };
        assert!(!cause.contains("key"), "{cause}");
    }

    #[test]
    fn every_site_has_its_own_pace() {
        let ms = Duration::from_millis;
        let plugin = Tempo { usual: ms(300), fastest: ms(150) };
        let mut p = Pace::new(plugin);
        let calm = |p: &mut Pace, t: Tempo, n: u32| (0..n * Pace::CALM).for_each(|_| p.learn(t, false));
        calm(&mut p, plugin, 1);
        assert_eq!(p.now(plugin), ms(240));
        calm(&mut p, plugin, 20);
        assert_eq!(p.now(plugin), ms(150));
        // Сайт не выдержал: реже, а потом осторожно назад — но не туда, где ему было тяжело
        p.learn(plugin, true);
        assert_eq!(p.now(plugin), ms(500));
        p.learn(plugin, true);
        assert_eq!(p.now(plugin), ms(1000));
        calm(&mut p, plugin, 50);
        assert_eq!(p.now(plugin), ms(625));
        (0..20).for_each(|_| p.learn(plugin, true));
        assert_eq!(p.now(plugin), ms(5000));
        // Паузу источника задал человек: чаще неё не ходят, а правка действует сразу
        let own = |d| Tempo { usual: ms(d), fastest: ms(d) };
        let mut p = Pace::new(own(1000));
        calm(&mut p, own(1000), 5);
        assert_eq!((p.now(own(1000)), p.now(own(400)), p.now(own(2000))), (ms(1000), ms(400), ms(2000)));
        p.learn(own(1000), true);
        assert_eq!(p.now(own(1000)), ms(2000));
    }

    /// Имя, которое при втором вопросе ведёт уже в другое место.
    #[tokio::test]
    async fn an_answer_that_changes_does_not_help() {
        let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = server.local_addr().unwrap().port();
        tokio::spawn(async move {
            // Соединение закрывается, чтобы следующий запрос спросил имя заново
            while let Ok((mut s, _)) = server.accept().await {
                use tokio::io::{AsyncReadExt, AsyncWriteExt};
                let _ = s.read(&mut [0; 1024]).await;
                let _ = s.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\nok").await;
            }
        });
        let asked = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = asked.clone();
        let turning = move |_: String| {
            let n = count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            std::future::ready(Ok(vec![SocketAddr::from(([[127, 0, 0, 1], [10, 0, 0, 1]][n.min(1)], 0))]))
        };
        let only_here = Reach { public: false, here: true, ..Reach::OUTER };
        let client = builder().no_proxy().dns_resolver(Arc::new(Checked(only_here, turning))).build().unwrap();
        let url: Url = format!("http://turning.example:{port}/").parse().unwrap();
        let go = || open(&client, Step { method: Method::GET, url: url.clone(), headers: HeaderMap::new(), body: None }, 10);
        // Соединились с тем самым адресом, который проверили: второго вопроса между ними нет
        assert_eq!(go().await.unwrap().whole().await.unwrap().body, b"ok");
        assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert_eq!(go().await.err(), Some(Fault::Closed { zone: Zone::Home }));
    }

    #[tokio::test]
    async fn lanes_do_not_wait_for_each_other() {
        let url: Url = "https://lanes.example/".parse().unwrap();
        hold("anna", &url, MAX_WAIT * 2);
        assert!(queue("anna", &url, Duration::ZERO).await.is_err());
        for lane in ["", "boris"] {
            assert!(queue(lane, &url, Duration::ZERO).await.is_ok());
        }
    }

    #[test]
    fn faults_travel_between_versions() {
        let there = |f: Fault| serde_json::from_str::<Fault>(&serde_json::to_string(&f).unwrap()).unwrap();
        for f in [Fault::Late, Fault::Closed { zone: Zone::Home }, Fault::TooBig { mb: 16 }] {
            assert_eq!(there(f.clone()), f);
        }
        assert_eq!(serde_json::from_str::<Fault>(r#"{"kind":"new_one"}"#).unwrap(), Fault::Other);
    }
}
