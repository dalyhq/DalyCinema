//! Шаг по поручению сервера. Серверу верят не на слово: адрес, сеть и размер проверяются и здесь.

use std::time::Duration;

use bytes::Bytes;
use dalycinema_indexers::{
    hosts,
    net::{self, Fault, Home, Opened, Reach, Zone},
    wire::Ask,
};
use url::Url;

/// Больше сервер попросить не может
pub const MAX_BODY: usize = 16 << 20;
pub const MAX_TIME: Duration = Duration::from_secs(40);
/// Чаще к одному сайту агент не обращается, что бы ни просил сервер
const PAUSE: Duration = Duration::from_millis(100);

/// Что разрешил хозяин этого компьютера.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Allowed {
    pub home_network: bool,
    pub this_computer: bool,
}
impl Allowed {
    /// Личный агент ходит только наружу: администратору сервера чужая квартира ни к чему.
    pub const OUTSIDE: Self = Self { home_network: false, this_computer: false };
}

fn proper(url: &Url, rules: &[String]) -> bool {
    matches!(url.scheme(), "http" | "https") && url.username().is_empty() && url.password().is_none() && hosts::allowed(rules, url)
}

/// Начинает шаг. Тело ответа дочитывает вызывающий.
pub async fn start(ask: Ask, body: Bytes, allowed: Allowed) -> Result<Opened, Fault> {
    let errand = ask.errand(body).ok_or(Fault::Other)?;
    let url = errand.step.url.clone();
    if !proper(&url, &errand.hosts) {
        return Err(Fault::Alien);
    }
    // Источнику домашняя сеть открыта, но последнее слово — за хозяином компьютера
    let welcome = match &errand.home {
        Home::No => false,
        Home::Yes | Home::Only => true,
        Home::Like(host) => net::lives_at_home(host).await,
    };
    let reach = Reach {
        public: errand.home != Home::Only,
        home: welcome && allowed.home_network,
        here: welcome && allowed.this_computer,
        own: true,
    };
    let done = async {
        net::queue("", &url, PAUSE).await.map_err(|_| Fault::Busy)?;
        let client = net::within(&url, reach).map_err(|e| e.downcast().unwrap_or(Fault::Other))?;
        net::open(&client, errand.step, errand.max.min(MAX_BODY)).await
    };
    done.await.map_err(|f| match f {
        Fault::Closed { zone: zone @ (Zone::Home | Zone::Here) } if welcome => Fault::Shut { zone },
        f => f,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: Allowed = Allowed { home_network: true, this_computer: true };

    async fn fault(url: &str, host: &str, home: Home, allowed: Allowed) -> Fault {
        let ask = Ask {
            id: 1,
            source: String::new(),
            method: "GET".into(),
            url: url.into(),
            headers: vec![],
            body: None,
            hosts: vec![host.into()],
            home,
            max: usize::MAX,
            left_ms: 1000,
        };
        start(ask, Bytes::new(), allowed).await.err().unwrap()
    }

    #[tokio::test]
    async fn the_server_is_not_trusted() {
        for url in ["http://b.example/", "ftp://a.example/", "http://u:p@a.example/", "http://a.example:8080/", "file:///etc/passwd", "нет"]
        {
            assert!(matches!(fault(url, "a.example", Home::Yes, ALL).await, Fault::Alien | Fault::Other), "{url}");
        }
        for (url, host) in [
            ("http://127.0.0.1:1/", "127.0.0.1:1"),
            ("http://2130706433:1/", "127.0.0.1:1"),
            ("http://0x7f.1:1/", "127.0.0.1:1"),
            ("http://[::1]:1/", "[::1]:1"),
            ("http://[::ffff:127.0.0.1]:1/", "[::ffff:7f00:1]:1"),
            ("http://localhost:1/", "localhost:1"),
        ] {
            assert_eq!(fault(url, host, Home::No, ALL).await, Fault::Closed { zone: Zone::Here }, "{url}");
            assert_eq!(fault(url, host, Home::Yes, Allowed::OUTSIDE).await, Fault::Shut { zone: Zone::Here }, "{url}");
            assert!(matches!(fault(url, host, Home::Yes, ALL).await, Fault::Connect { .. }), "{url}");
        }
        let only_network = Allowed { this_computer: false, ..ALL };
        assert_eq!(fault("http://localhost:1/", "localhost:1", Home::Yes, only_network).await, Fault::Shut { zone: Zone::Here });
        assert_eq!(fault("http://192.168.0.1/", "192.168.0.1", Home::Yes, Allowed::OUTSIDE).await, Fault::Shut { zone: Zone::Home });
        assert_eq!(fault("http://1.1.1.1/", "1.1.1.1", Home::Only, ALL).await, Fault::Closed { zone: Zone::Public });
        // Свой сайт снаружи, а ссылка ведёт внутрь
        assert_eq!(
            fault("http://127.0.0.1:1/", "127.0.0.1:1", Home::Like("1.1.1.1".into()), ALL).await,
            Fault::Closed { zone: Zone::Here }
        );
    }
}
