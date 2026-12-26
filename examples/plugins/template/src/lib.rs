//! Заготовка: `node tools/plugin.mjs new <имя>` копирует её, а дальше — ваш код.
//!
//! Отладка без ручных шагов: `node tools/plugin.mjs watch <папка>` собирает плагин и ставит его на ваш сервер при каждом
//! сохранении. Остальное — в `docs/plugins.md`.
use dalycinema_plugin::*;

struct Template;
impl Plugin for Template {
    fn about() -> About {
        About::new("template", "Заготовка", env!("CARGO_PKG_VERSION"))
            .description("Одна строка о пользе: её видно в каталоге")
            .author("DalyCinema")
            .icon(include_bytes!("icon.svg"))
            // Что умеет. Лишнее уберите: сервер спрашивает плагин обо всём, что здесь названо
            .provides(&[Can::Indexer])
            // Сюда и только сюда плагин сможет ходить
            .hosts(&["films.example"])
            // Сайту нужен вход? Ещё одна строка: .login(Login::cookie()), Login::token("Ключ из профиля"), Login::password().
            // Вход через сам сайт (OAuth): node tools/plugin.mjs new <имя> --oauth
            .setting(Setting::text("quality", "Качество").note("Добавляется к запросу").default("1080p"))
    }

    fn search(q: Query) -> Result<Vec<Release>> {
        let quality: String = setting("quality")?.unwrap_or_default();
        let page = fetch("https://films.example/search").query("q", format!("{} {quality}", q.words.join(" "))).send()?.ok()?;
        let rows =
            page.select("tr.film", &[("title", "a.name"), ("link", "a.torrent@href"), ("size", "td.size"), ("seeds", "td.seeds")])?;
        Ok(rows
            .into_iter()
            .map(|r| Release {
                title: r.text("title"),
                link: r.get("link"),
                size_bytes: size(&r.text("size")),
                seeders: r.number("seeds"),
                ..Release::default()
            })
            .collect())
    }
}
export_plugin!(Template);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_films() {
        let page = r#"<table><tr class="film"><td><a class="name" href="/1">Маяк (2024)</a> <a class="torrent" href="/1.torrent">файл</a></td>
            <td class="size">1,5 ГБ</td><td class="seeds">12</td></tr></table>"#;
        let host = testing::Host::new().page("https://films.example/search", page).setting("quality", "720p");
        let found = host.run(|| Template::search(Query { words: vec!["маяк".into()], ..Query::default() })).unwrap();
        assert_eq!((found[0].title.as_str(), found[0].size_bytes, found[0].seeders), ("Маяк (2024)", 3 << 29, Some(12)));
        assert_eq!(found[0].link.as_deref(), Some("https://films.example/1.torrent"));
        assert!(host.asked()[0].url.contains("720p"));
    }
}
