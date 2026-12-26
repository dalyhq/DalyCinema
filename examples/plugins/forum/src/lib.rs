//! Источник с форума или трекера — рабочий пример на своём выдуманном сайте, интернет не нужен:
//! `node examples/plugins/forum/site.mjs`, а серверу — `DALYCINEMA_PLUGINS_HOME=true` и «Доступ к домашней сети» у плагина.
//! Имя — любое, пароль — «маяк»; имя `saito` сайт спросит ещё и о коде — 1234.
//!
//! Свой плагин по этому образцу: `node tools/plugin.mjs new <имя> --forum`.
use dalycinema_plugin::*;

/// Весь сайт — в этом описании: где что лежит. Чего на сайте нет, то не пишите. Подробнее — «Форумы и трекеры» в `docs/plugins.md`.
const SITE: Forum = Forum {
    site: "http://127.0.0.1:4546",
    // В этой кодировке сайт ждёт имя, пароль и слова поиска. Для UTF-8 строка не нужна
    charset: "windows-1251",
    login: Some(ForumLogin {
        path: "login",
        user: "user",
        password: "pass",
        // Скрытые поля формы заготовка возьмёт со страницы сама, а кнопку — нет
        fields: &[("go", "Вход")],
        code: "code",
        wrong: "p.error",
        ..ForumLogin::EMPTY
    }),
    search: ForumSearch { path: "find", words: "nm", ..ForumSearch::EMPTY },
    latest: "new",
    rows: "tr.topic",
    row: ForumRow {
        title: "a.name",
        page: "a.name@href",
        size: "td.size",
        seeders: "td.up",
        leechers: "td.down",
        date: "td.date",
        // Ссылка есть прямо в выдаче? Тогда ещё link: "a.magnet@href"
        ..ForumRow::EMPTY
    },
    empty: "p.none",
    // Десять раздач на странице: start=0, start=10, start=20
    pages: ForumPages::Step { name: "start", first: 0, step: 10 },
    topic: ForumTopic { link: "a.file@href", files: "ul.files li", file: "span", file_size: "i", studios: ".studio", ..ForumTopic::EMPTY },
    ..Forum::EMPTY
};

struct Board;
impl Plugin for Board {
    fn about() -> About {
        About::new("forum", "Форум", env!("CARGO_PKG_VERSION"))
            .description("Раздачи с форума «Причал»")
            .author("DalyCinema")
            .icon(include_bytes!("icon.svg"))
            .categories(&["Раздачи"])
            .provides(&[Can::Indexer])
            .hosts(&["127.0.0.1:4546"])
            // Сайт просит доказать, что вы человек? Добавьте .login(Login::cookie()): человек войдёт в браузере сам
            .login(Login::password())
    }
    fn login() -> Result<()> {
        SITE.login()
    }
    fn check_settings() -> Result<()> {
        SITE.check()
    }
    fn search(q: Query) -> Result<Vec<Release>> {
        SITE.search(&q)
    }
    fn latest(page: u32) -> Result<Vec<Release>> {
        SITE.latest(page)
    }
    fn resolve(r: Release) -> Result<Link> {
        SITE.resolve(r)
    }
    fn inspect(r: Release) -> Result<Contents> {
        SITE.inspect(r)
    }
}
export_plugin!(Board);

#[cfg(test)]
mod tests {
    use super::*;

    // Сохраните сюда куски настоящих страниц: изменится вёрстка — тесты покажут, что поправить
    const LOGIN: &str = r#"<form action="/enter"><input type="hidden" name="token" value="t1"><input name="user"><input name="pass" type="password"></form>"#;
    const FOUND: &str = r#"<table><tr><th>Раздача</th></tr><tr class="topic"><td><a class="name" href="/topic?id=1&amp;hilit=x">Маяк (2024)</a></td>
        <td class="size">1,50 ГБ</td><td class="up">12</td><td class="down">3</td><td class="date">22-Дек-26 14:05</td></tr></table>"#;
    const TOPIC: &str = r#"<span class="studio">Голос Миры</span><ul class="files"><li><span>Маяк.mkv</span> <i>1,50 ГБ</i></li></ul>
        <a class="file" href="/file?id=1">Скачать</a>"#;

    fn site() -> testing::Host {
        let at = |path: &str| format!("{}/{path}", SITE.site);
        testing::Host::new()
            .password("Мира", "маяк")
            .page(&at("login"), LOGIN)
            .page(&at("enter"), "<a>Выйти</a>")
            .page(&at("find"), FOUND)
            .page(&at("topic"), TOPIC)
            .page(&at("file"), "d4:infodee")
    }

    #[test]
    fn signs_in() {
        let host = site();
        host.login::<Board>(None).unwrap();
        let form = host.asked()[1].form.clone().unwrap();
        assert_eq!(form.iter().map(|f| f.1.as_str()).collect::<Vec<_>>(), ["t1", "Мира", "маяк", "Вход"]);
    }

    #[test]
    fn finds_and_opens() {
        let host = site();
        let found = host.run(|| Board::search(Query { words: vec!["маяк".into()], ..Query::default() })).unwrap();
        // Слова ушли в кодировке сайта, а найденное видно сразу
        assert!(host.asked()[0].url.ends_with("/find?nm=%EC%E0%FF%EA"));
        assert_eq!(host.shown()[0], found);
        let r = &found[0];
        assert_eq!((r.title.as_str(), r.size_bytes, r.seeders, r.leechers), ("Маяк (2024)", 3 << 29, Some(12), Some(3)));
        assert_eq!(r.published.as_deref(), Some("2026-12-22 14:05"));
        assert_eq!(host.run(|| Board::resolve(r.clone())), Ok(Link::Torrent(b"d4:infodee".into())));
        let inside = host.run(|| Board::inspect(r.clone())).unwrap();
        assert_eq!((inside.studios, inside.files[0].path.as_str()), (vec!["Голос Миры".into()], "Маяк.mkv"));
    }

    #[test]
    fn tells_nothing_from_broken() {
        let search = |page: &str| {
            let host = testing::Host::new().page(SITE.site, page);
            host.run(|| Board::search(Query { words: vec!["маяк".into()], ..Query::default() }))
        };
        assert_eq!(search(r#"<p class="none">Ничего не найдено</p>"#), Ok(vec![]));
        assert!(search("<p>Новая вёрстка</p>").unwrap_err().text.contains("tr.topic"));
        assert_eq!(
            testing::Host::new().password("Мира", "маяк").page(SITE.site, LOGIN).run(|| Board::latest(1)).unwrap_err(),
            Error::login()
        );
    }
}
