//! Вход через чужой сайт (OAuth 2) — рабочий пример на своём маленьком сайте, интернет не нужен:
//! `node examples/plugins/club/site.mjs`, а серверу — `DALYCINEMA_PLUGINS_HOME=true` и «Доступ к домашней сети» у плагина.
//!
//! Токен плагин не видит: его получает, ставит в запросы, обновляет и отзывает сервер. От автора — только адреса.
use dalycinema_plugin::*;
use serde::Deserialize;

const SITE: &str = "http://127.0.0.1:4545";

#[derive(Deserialize)]
struct Me {
    name: String,
    marks: Vec<String>,
}

struct Club;
impl Plugin for Club {
    fn about() -> About {
        About::new("club", "Киноклуб", env!("CARGO_PKG_VERSION"))
            .description("Отмечает досмотренное в вашем профиле киноклуба")
            .author("DalyCinema")
            .icon(include_bytes!("icon.svg"))
            .provides(&[Can::Watching, Can::Pages])
            .hosts(&["127.0.0.1:4545"])
            .page("Киноклуб", Audience::Everyone)
            .login(
                Login::oauth(&format!("{SITE}/authorize"), &format!("{SITE}/token"))
                    // Открытый номер приложения: с ним администратору вводить нечего. Секрет сюда не кладут
                    .client("dalycinema")
                    .scopes(&["marks"])
                    .device(&format!("{SITE}/device"))
                    .revoke(&format!("{SITE}/revoke")),
            )
            // Отметкам на общем аккаунте не место
            .own_accounts()
    }

    fn watched(w: Watched) -> Result<()> {
        if w.kind == WatchedKind::Finished {
            // Номер события сайт помнит: повтор после сбоя второй отметки не поставит
            post(format!("{SITE}/api/marks")).send_json(&json!({"id": w.id, "title": w.title.title})).send()?.ok()?;
        }
        Ok(())
    }

    fn page(_: Visit) -> Result<Page> {
        let me: Me = fetch(format!("{SITE}/api/me")).json()?;
        let items = me.marks.into_iter().map(|title| Line { title, ..Line::default() }).collect();
        let blocks = vec![Block::Text { text: format!("Вы вошли как **{}**", me.name) }, Block::List { items }];
        Ok(Page { title: "Киноклуб".into(), blocks, ..Page::default() })
    }

    /// Её зовут сразу после входа: удачный ответ значит, что сайт пускает.
    fn check_settings() -> Result<()> {
        fetch(format!("{SITE}/api/me")).send()?.ok()?;
        Ok(())
    }
}
export_plugin!(Club);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_token_comes_by_itself() {
        let host = testing::Host::new()
            .page(&format!("{SITE}/api"), r#"{"name":"Мира","marks":["Маяк"]}"#)
            .signed::<Club>(LoginKind::OAuth, "тайна");
        let page = host.run(|| Club::page(Visit::default())).unwrap();
        assert_eq!(page.blocks[0], Block::Text { text: "Вы вошли как **Мира**".into() });
        assert_eq!(host.asked()[0].headers, [("authorization".to_string(), "Bearer тайна".to_string())]);
    }
}
