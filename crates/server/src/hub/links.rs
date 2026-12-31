//! Два адреса одного места: в приложении и на сайте. Виды ссылок — `docs/app-links.md`.

use dalyhub_protocol::{Kind, bridge::Links};
use uuid::Uuid;

fn both(public: &str, app: &str, web: &str) -> Links {
    let server: String = url::form_urlencoded::byte_serialize(public.as_bytes()).collect();
    let mark = if app.contains('?') { '&' } else { '?' };
    let scheme = Kind::Cinema.app_scheme().unwrap_or_default();
    Links { app_url: Some(format!("{scheme}://{app}{mark}server={server}")), web_url: format!("{public}{web}") }
}
pub fn title(public: &str, id: Uuid) -> Links {
    both(public, &format!("title/{id}"), &format!("/title/{id}"))
}
/// Смотреть дальше.
pub fn play(public: &str, id: Uuid, episode: Option<Uuid>) -> Links {
    match episode {
        Some(e) => both(public, &format!("play/{id}?episode={e}"), &format!("/watch/{id}?e={e}")),
        None => both(public, &format!("play/{id}"), &format!("/watch/{id}")),
    }
}
pub fn room(public: &str, id: Uuid, room: Uuid) -> Links {
    both(public, &format!("watch/{id}?room={room}"), &format!("/watch/{id}?room={room}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_name_their_server() {
        let (id, ep) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let l = play("https://cinema.example", id, Some(ep));
        assert_eq!(l.app_url.unwrap(), format!("dalycinema://play/{id}?episode={ep}&server=https%3A%2F%2Fcinema.example"));
        assert_eq!(l.web_url, format!("https://cinema.example/watch/{id}?e={ep}"));
        assert_eq!(title("http://a:1", id).app_url.unwrap(), format!("dalycinema://title/{id}?server=http%3A%2F%2Fa%3A1"));
    }
}
