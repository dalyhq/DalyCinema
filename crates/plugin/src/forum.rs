//! Заготовка для форумов и трекеров: вход, поиск, страницы и кодировка готовы, автор описывает, где что лежит на сайте.
//! Проверку «вы не робот» заготовка не обходит, а говорит о ней человеку.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::{
    Account, Contents, Error, Level, Link, LoginKind, OrFail, Query, Release, ReleaseFile, Request, Response, Result, Row, account, encode,
    fail, fetch, fetch_all, found, log, now, post, size, store_get, store_remove, store_set,
};

/// Больше вариантов названия не спрашиваем: дальше идут почти одни повторы
const WORDS: usize = 8;
/// Обращений за один поиск: сервер ходит на один сайт с паузами, и больше в отведённое время не уложиться
const MOST: usize = 40;
/// Где лежит форма, на которой сайт ждёт код
const WAITING: &str = "forum.code";
const ROBOT: &str = "form [class*='captcha' i], form img[src*='captcha' i], form input[name*='captcha' i], iframe[src*='captcha' i],
    .cf-turnstile, [data-sitekey], script[src*='challenges.cloudflare.com']";

/// Описание форума. Поля с селекторами — как в [`select`](crate::select()): `a.name`, `a.name@href`; пустое поле — «на сайте
/// этого нет». Обязательны `site`, `search.path`, `search.words`, `rows`, `row.title` и хотя бы одно из `row.page` и `row.link`.
///
/// ```
/// use dalycinema_plugin::*;
///
/// const SITE: Forum = Forum {
///     site: "https://forum.example",
///     search: ForumSearch { path: "search", words: "q", ..ForumSearch::EMPTY },
///     rows: "tr.topic",
///     row: ForumRow { title: "a.name", link: "a.magnet@href", size: "td.size", ..ForumRow::EMPTY },
///     ..Forum::EMPTY
/// };
///
/// let page = "<table><tr class=topic><td><a class=name>Маяк</a> <a class=magnet href='magnet:?xt=1'></a><td class=size>1,5 ГБ</table>";
/// let host = testing::Host::new().page("https://forum.example/search", page);
/// let found = host.run(|| SITE.search(&Query { words: vec!["маяк".into()], ..Query::default() })).unwrap();
/// assert_eq!((found[0].title.as_str(), found[0].size_bytes), ("Маяк", 3 << 29));
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Forum<'a> {
    /// Адрес форума; остальные пути — от него
    pub site: &'a str,
    /// В какой кодировке сайт ждёт формы и запросы: `windows-1251`. Пусто — UTF-8. Страницы сервер переводит сам
    pub charset: &'a str,
    pub login: Option<ForumLogin<'a>>,
    /// Что видно только тому, кто не вошёл. Пусто — поле пароля из `login`
    pub signed_out: &'a str,
    pub search: ForumSearch<'a>,
    /// Страница со свежим. Пусто — поиск без слов
    pub latest: &'a str,
    /// Строка выдачи
    pub rows: &'a str,
    pub row: ForumRow<'a>,
    /// Что видно, когда ничего не нашлось. Без этого пустую выдачу не отличить от изменившейся вёрстки
    pub empty: &'a str,
    pub pages: ForumPages<'a>,
    /// Сколько страниц выдачи читать на каждое название
    pub limit: u32,
    pub topic: ForumTopic<'a>,
}
/// Вход формой. Адрес, на который она уходит, и скрытые поля берутся с самой страницы входа.
#[derive(Clone, Copy, Debug)]
pub struct ForumLogin<'a> {
    /// Страница с формой
    pub path: &'a str,
    /// Имена полей
    pub user: &'a str,
    pub password: &'a str,
    /// Что ещё сайт ждёт в форме: кнопка, «запомнить меня»
    pub fields: &'a [(&'a str, &'a str)],
    /// Поле одноразового кода, если сайт его спрашивает: на этой же странице или на следующей
    pub code: &'a str,
    /// Где сайт пишет, почему не пустил
    pub wrong: &'a str,
    /// Страницы с формой нет: поля уходят прямо на `path`
    pub direct: bool,
}
#[derive(Clone, Copy, Debug)]
pub struct ForumSearch<'a> {
    pub path: &'a str,
    /// Поле, куда пишут название
    pub words: &'a str,
    /// Что отправить ещё: разделы, порядок
    pub fields: &'a [(&'a str, &'a str)],
    /// Поиск — форма POST, а не адрес
    pub post: bool,
}
/// Где что лежит в строке выдачи.
#[derive(Clone, Copy, Debug)]
pub struct ForumRow<'a> {
    pub title: &'a str,
    /// magnet или файл .torrent
    pub link: &'a str,
    /// Страница раздачи
    pub page: &'a str,
    pub size: &'a str,
    pub seeders: &'a str,
    pub leechers: &'a str,
    /// «22.12.2026 14:05», «22-Дек-26», «сегодня, 14:05», секунды с 1970 года
    pub date: &'a str,
}
/// Как выдача делится на страницы.
#[derive(Clone, Copy, Debug)]
pub enum ForumPages<'a> {
    One,
    /// Поле `name`: на первой странице в нём `first`, на каждой следующей — на `step` больше. `start` = 0, 50, 100 — сдвиг,
    /// `page` = 1, 2, 3 — номер
    Step {
        name: &'a str,
        first: u32,
        step: u32,
    },
    /// Селектор ссылки «дальше»
    Next(&'a str),
}
/// Страница раздачи.
#[derive(Clone, Copy, Debug)]
pub struct ForumTopic<'a> {
    /// magnet или файл .torrent. Нужно, если в выдаче ссылки нет
    pub link: &'a str,
    /// Строка списка файлов, а внутри неё — путь и размер
    pub files: &'a str,
    pub file: &'a str,
    pub file_size: &'a str,
    /// По элементу на озвучку, на язык звука и на язык субтитров
    pub studios: &'a str,
    pub langs: &'a str,
    pub subs: &'a str,
}
impl ForumLogin<'_> {
    pub const EMPTY: Self = Self { path: "", user: "", password: "", fields: &[], code: "", wrong: "", direct: false };
}
impl ForumSearch<'_> {
    pub const EMPTY: Self = Self { path: "", words: "", fields: &[], post: false };
}
impl ForumRow<'_> {
    pub const EMPTY: Self = Self { title: "", link: "", page: "", size: "", seeders: "", leechers: "", date: "" };
}
impl ForumTopic<'_> {
    pub const EMPTY: Self = Self { link: "a[href^='magnet:']@href", files: "", file: "", file_size: "", studios: "", langs: "", subs: "" };
}

/// Форма со страницы: куда уходит, что в ней скрыто и о чём она спрашивает.
#[derive(Default, Serialize, Deserialize)]
struct Blank {
    to: String,
    hidden: Vec<(String, String)>,
    password: bool,
    code: bool,
}

impl Forum<'_> {
    pub const EMPTY: Self = Self {
        site: "",
        charset: "",
        login: None,
        signed_out: "",
        search: ForumSearch::EMPTY,
        latest: "",
        rows: "",
        row: ForumRow::EMPTY,
        empty: "",
        pages: ForumPages::One,
        limit: 3,
        topic: ForumTopic::EMPTY,
    };

    // ─── Вход ───

    pub fn login(&self) -> Result<()> {
        let Some(door) = &self.login else { return Err(Error::unsupported()) };
        let me = account()?;
        // Сайт уже спросил код: пароль второй раз не отправляем, иначе он пришлёт новый
        let waiting = store_get::<Blank>(WAITING)?;
        if waiting.is_some() {
            store_remove(WAITING)?;
        }
        let mut form = match waiting.filter(|_| me.code.is_some()) {
            Some(form) => form,
            None if door.direct => Blank { to: self.url(door.path)?, password: true, ..Blank::default() },
            None => {
                let page = fetch(self.url(door.path)?).send()?;
                human(&page)?;
                match self.blank(&page, door, door.password)? {
                    Some(form) => form,
                    None => {
                        page.ok()?;
                        return fail(format!("на странице входа нет формы с полем «{}»: проверьте login.password", door.password));
                    }
                }
            }
        };
        loop {
            let sent = form.code && me.code.is_some();
            let page = self.enter(&form, door, &me)?;
            // Место под ошибку бывает на странице всегда, но пустое
            if !door.wrong.is_empty()
                && let Some(said) = page.select(door.wrong, &[("text", "")])?.iter().find_map(|r| r.get("text"))
            {
                return fail(format!("сайт ответил: {said}"));
            }
            match self.blank(&page, door, door.code)? {
                Some(_) if sent => return fail("код не подошёл"),
                Some(next) if me.code.is_some() => form = next,
                Some(next) => {
                    store_set(WAITING, &next)?;
                    return Err(Error::code("Сайт просит одноразовый код"));
                }
                None => {
                    human(&page)?;
                    return if self.outside(&page)? { fail("имя или пароль не подошли") } else { page.ok().map(drop) };
                }
            }
        }
    }
    /// Форма, в которой есть поле `field`.
    fn blank(&self, page: &Response, door: &ForumLogin, field: &str) -> Result<Option<Blank>> {
        if field.is_empty() {
            return Ok(None);
        }
        let form = format!("form:has({})", named(field));
        let has = |name: &str| if name.is_empty() { Ok(false) } else { page.has(&format!("{form} {}", named(name))) };
        let Some(head) = page.select(&form, &[("to", "@action")])?.into_iter().next() else { return Ok(None) };
        let to = head.get("to").unwrap_or_else(|| page.url.clone());
        let (from, there) = (origin(&page.url), origin(&to));
        if there != from && there != from.replacen("http://", "https://", 1) {
            return fail(format!("форма входа отправляет пароль на другой сайт: {there}"));
        }
        let mut hidden: Vec<(String, String)> = vec![];
        for r in page.select(&format!("{form} input[type=hidden i][name]"), &[("name", "@name"), ("value", "@value")])? {
            if !hidden.iter().any(|h| h.0 == r.text("name")) {
                hidden.push((r.text("name"), r.text("value")));
            }
        }
        Ok(Some(Blank { to, hidden, password: has(door.password)?, code: has(door.code)? }))
    }
    fn enter(&self, form: &Blank, door: &ForumLogin, me: &Account) -> Result<Response> {
        let mut own: Vec<(&str, &str)> = vec![];
        if form.password {
            own.extend([(door.user, me.login.as_str()), (door.password, me.password.as_str())]);
            own.extend(door.fields);
        }
        if let Some(code) = me.code.as_deref().filter(|_| form.code) {
            own.push((door.code, code));
        }
        let kept = form.hidden.iter().map(|(k, v)| (k.as_str(), v.as_str())).filter(|h| !own.iter().any(|o| o.0 == h.0));
        let fields: Vec<_> = kept.chain(own.iter().copied()).collect();
        self.form(&form.to, &fields).send()
    }
    /// Страницу видит гость.
    fn outside(&self, page: &Response) -> Result<bool> {
        match (self.signed_out, &self.login) {
            ("", None) => Ok(false),
            ("", Some(door)) => page.has(&named(door.password)),
            (sign, _) => page.has(sign),
        }
    }

    /// Пускает ли сайт под этим входом: для [`check_settings`](crate::Plugin::check_settings).
    pub fn check(&self) -> Result<()> {
        let page = fetch(self.url("")?).send()?.ok()?;
        if self.outside(&page)? && account()?.way != LoginKind::None { Err(Error::login()) } else { Ok(()) }
    }

    // ─── Выдача ───

    /// Спрашивает о каждом названии: первые страницы сразу, потом вторые и так далее. Что нашлось на странице, то сразу
    /// и показывает; повторы складывает.
    pub fn search(&self, q: &Query) -> Result<Vec<Release>> {
        let mut words: Vec<&str> = vec![];
        for w in q.words.iter().map(|w| w.trim()).filter(|w| !w.is_empty()) {
            if !words.iter().any(|x| x.to_lowercase() == w.to_lowercase()) {
                words.push(w);
            }
        }
        words.truncate(WORDS);
        if words.is_empty() {
            return self.latest(1);
        }
        let mut turn = words.into_iter().map(|w| Ok((w, self.ask(Some(w), 1)?))).collect::<Result<Vec<_>>>()?;
        let (mut out, mut seen, mut trouble, mut left) = (vec![], HashSet::new(), None, MOST);
        for number in 1..=self.limit.max(1) {
            turn.truncate(left);
            left -= turn.len();
            if turn.is_empty() {
                break;
            }
            let (words, asks): (Vec<_>, Vec<_>) = std::mem::take(&mut turn).into_iter().unzip();
            for (w, answer) in words.into_iter().zip(fetch_all(asks)?) {
                let read = answer.and_then(Response::ok).and_then(|page| {
                    let (rows, list) = self.read(&page, number == 1, false)?;
                    let new: Vec<Release> = list.into_iter().filter(|r| seen.insert(key(r))).collect();
                    found(&new);
                    // Одни повторы: последнюю страницу сайт показывает снова и снова
                    let last = new.is_empty() || number >= self.limit;
                    out.extend(new);
                    if last { Ok(None) } else { self.next(&page, Some(w), number, rows) }
                });
                match read {
                    Ok(next) => turn.extend(next.map(|r| (w, r))),
                    Err(e) if e.code.is_some() && out.is_empty() => return Err(e),
                    Err(e) => {
                        log(Level::Warn, format_args!("«{w}», страница {number}: {e}"));
                        trouble.get_or_insert(e);
                    }
                }
            }
        }
        match trouble {
            Some(e) if out.is_empty() => Err(e),
            _ => Ok(out),
        }
    }

    pub fn latest(&self, page: u32) -> Result<Vec<Release>> {
        let number = page.max(1);
        let list = match self.pages {
            ForumPages::One if number > 1 => return Ok(vec![]),
            // Адрес страницы знает только предыдущая
            ForumPages::Next(_) if number as usize > MOST => return Ok(vec![]),
            ForumPages::Next(_) => {
                let mut page = self.ask(None, 1)?.send()?.ok()?;
                for n in 1..number {
                    let Some(next) = self.next(&page, None, n, 0)? else { return Ok(vec![]) };
                    page = next.send()?.ok()?;
                }
                self.read(&page, number == 1, true)?.1
            }
            _ => self.read(&self.ask(None, number)?.send()?.ok()?, number == 1, true)?.1,
        };
        let mut seen = HashSet::new();
        Ok(list.into_iter().filter(|r| seen.insert(key(r))).collect())
    }

    /// Запрос страницы выдачи; без слов — свежее.
    fn ask(&self, words: Option<&str>, number: u32) -> Result<Request> {
        let shift = match self.pages {
            ForumPages::Step { name, first, step } if number > 1 => {
                Some((name, first.saturating_add(step.saturating_mul(number - 1)).to_string()))
            }
            _ => None,
        };
        let shift = shift.as_ref().map(|(name, n)| (*name, n.as_str()));
        if words.is_none() && !self.latest.is_empty() {
            return self.get(self.latest, shift);
        }
        let s = &self.search;
        filled(&[("search.path", s.path), ("search.words", s.words)])?;
        let fields = s.fields.iter().copied().chain([(s.words, words.unwrap_or_default())]).chain(shift);
        if s.post { Ok(self.form(&self.url(s.path)?, &fields.collect::<Vec<_>>())) } else { self.get(s.path, fields) }
    }
    fn next(&self, page: &Response, words: Option<&str>, number: u32, rows: usize) -> Result<Option<Request>> {
        match self.pages {
            ForumPages::One => Ok(None),
            // Неполная страница — последняя
            ForumPages::Step { step, .. } if rows < step as usize => Ok(None),
            ForumPages::Step { .. } => self.ask(words, number + 1).map(Some),
            ForumPages::Next(css) => {
                let to = page.select(css, &[("to", "@href")])?.into_iter().find_map(|r| r.get("to"));
                Ok(to.filter(|l| l.starts_with("http")).map(fetch))
            }
        }
    }

    /// Сколько на странице строк и какие в них раздачи. Пустая первая страница — повод проверить описание; `feed` — это
    /// свежее, а оно пустым не бывает.
    fn read(&self, page: &Response, first: bool, feed: bool) -> Result<(usize, Vec<Release>)> {
        let ForumRow { title, link, page: topic, size, seeders, leechers, date } = self.row;
        filled(&[("rows", self.rows), ("row.title", title), ("row.page или row.link", if topic.is_empty() { link } else { topic })])?;
        let all = [("title", title), ("link", link), ("page", topic), ("size", size), ("up", seeders), ("down", leechers), ("date", date)];
        // Пустой селектор взял бы текст всей строки
        let fields: Vec<_> = all.into_iter().filter(|f| !f.1.is_empty()).collect();
        let rows = page.select(self.rows, &fields)?;
        // Форма входа в шапке мешает, только если человек подключил аккаунт
        if self.outside(page)? && (rows.is_empty() || account()?.way != LoginKind::None) {
            return Err(Error::login());
        }
        let list: Vec<Release> = rows.iter().filter_map(|r| self.release(r)).collect();
        if list.is_empty() && first {
            self.barren(page, &rows, feed)?;
        }
        Ok((rows.len(), list))
    }
    fn release(&self, r: &Row) -> Option<Release> {
        let web = |l: &String| l.starts_with("http://") || l.starts_with("https://");
        let link = r.get("link");
        let magnet = link.clone().filter(|l| l.starts_with("magnet:"));
        let page = r.get("page").filter(web).map(|l| tidy(&l));
        let file = link.filter(web).map(|l| tidy(&l));
        // Файл, который отдают только вошедшим, берёт `resolve`: при нужде сервер войдёт заново
        let (link, file) = if magnet.is_some() || self.login.is_none() { (magnet.or(file), None) } else { (None, file) };
        // В адресах пробелов не бывает
        let id = format!("{} {}", page.unwrap_or_default(), file.unwrap_or_default());
        let id = Some(id.trim_end().to_string()).filter(|id| !id.is_empty());
        (link.is_some() || id.is_some()).then_some(())?;
        Some(Release {
            title: r.get("title")?,
            link,
            id,
            size_bytes: size(r.text("size").trim_start_matches(|c: char| !c.is_ascii_digit())),
            seeders: r.number("up"),
            leechers: r.number("down"),
            published: r.get("date").map(|d| date(&d)),
            ..Release::default()
        })
    }
    /// Раздач на странице нет: их и правда нет или изменилась вёрстка?
    fn barren(&self, page: &Response, rows: &[Row], feed: bool) -> Result<()> {
        if !self.empty.is_empty() && page.has(self.empty)? {
            return Ok(());
        }
        human(page)?;
        let css = self.rows;
        if rows.iter().any(|r| r.get("title").is_some()) {
            return fail(format!("в строках «{css}» нет адреса раздачи: проверьте row.page и row.link, в конце нужно @href"));
        }
        let text = if rows.is_empty() {
            format!("на странице нет ни одной строки «{css}»: проверьте селектор rows")
        } else {
            format!("в строках «{css}» нет названия «{}»: проверьте селектор row.title", self.row.title)
        };
        if feed || !self.empty.is_empty() {
            return fail(text);
        }
        log(Level::Warn, format_args!("{text}. Если раздач и правда нет, укажите в empty, как сайт об этом говорит"));
        Ok(())
    }

    // ─── Раздача ───

    /// Ссылка или файл: из выдачи, а если там их не было — со страницы раздачи.
    pub fn resolve(&self, r: Release) -> Result<Link> {
        let (topic, file) = places(&r);
        if let Some(link) = r.link.as_deref().or(file) {
            return self.take(link);
        }
        let page = fetch(topic.or_fail("у раздачи нет ни ссылки, ни страницы")?).send()?.ok()?;
        filled(&[("topic.link", self.topic.link)])?;
        match page.select("html", &[("link", self.topic.link)])?.first().and_then(|r| r.get("link")) {
            Some(link) => self.take(&link),
            None => self.lacking(&page, format!("на странице раздачи нет ссылки «{}»: проверьте селектор topic.link", self.topic.link)),
        }
    }
    fn take(&self, link: &str) -> Result<Link> {
        if link.starts_with("magnet:") {
            return Ok(Link::Magnet(link.into()));
        }
        let file = fetch(link).raw().send()?;
        // Вместо файла сайт переадресовал на magnet
        if file.url.starts_with("magnet:") {
            return Ok(Link::Magnet(file.url));
        }
        let file = file.ok()?;
        match file.body[..] {
            [b'd', b'0'..=b'9', ..] => Ok(Link::Torrent(file.body)),
            _ => self.lacking(&Response { body: file.text().into(), ..file }, "вместо файла .torrent сайт прислал страницу".into()),
        }
    }
    /// На странице нет нужного: гостю его не показывают или ошибка в описании.
    fn lacking<T>(&self, page: &Response, text: String) -> Result<T> {
        if self.outside(page)? {
            return Err(Error::login());
        }
        human(page)?;
        fail(text)
    }

    /// Файлы, озвучки и языки со страницы раздачи — если в `topic` сказано, где они.
    pub fn inspect(&self, r: Release) -> Result<Contents> {
        let t = &self.topic;
        let (Some(topic), true) = (places(&r).0, [t.files, t.studios, t.langs, t.subs].iter().any(|s| !s.is_empty())) else {
            return Err(Error::unsupported());
        };
        let page = fetch(topic).send()?.ok()?;
        let each = |css: &str| -> Result<Vec<String>> {
            Ok(if css.is_empty() { vec![] } else { page.select(css, &[("text", "")])?.iter().filter_map(|r| r.get("text")).collect() })
        };
        let mut files = vec![];
        if !t.files.is_empty() {
            let size_of = Some(("size", t.file_size)).filter(|f| !f.1.is_empty());
            for r in page.select(t.files, &[("path", t.file)].into_iter().chain(size_of).collect::<Vec<_>>())? {
                files.extend(r.get("path").map(|path| ReleaseFile { path, size_bytes: size(&r.text("size")) }));
            }
        }
        let inside = Contents { studios: each(t.studios)?, langs: each(t.langs)?, subs: each(t.subs)?, files, ..Contents::default() };
        if inside == Contents::default() && self.outside(&page)? { Err(Error::login()) } else { Ok(inside) }
    }

    // ─── Запросы ───

    fn url(&self, path: &str) -> Result<String> {
        filled(&[("site", self.site)])?;
        let whole = path.starts_with("http://") || path.starts_with("https://");
        Ok(if whole { path.into() } else { format!("{}/{}", self.site.trim_end_matches('/'), path.trim_start_matches('/')) })
    }
    fn form(&self, url: &str, fields: &[(&str, &str)]) -> Request {
        post(url).form(fields).charset(if self.charset.is_empty() { "utf-8" } else { self.charset })
    }
    /// Параметры — в кодировке сайта: `Request::query` пишет их только в UTF-8.
    fn get<'f>(&self, path: &str, fields: impl IntoIterator<Item = (&'f str, &'f str)>) -> Result<Request> {
        let mut url = self.url(path)?;
        for (name, value) in fields {
            url += if url.contains('?') { "&" } else { "?" };
            url += &format!("{}={}", percent(name, self.charset)?, percent(value, self.charset)?);
        }
        Ok(fetch(url))
    }
}

fn named(field: &str) -> String {
    format!(r#"[name="{field}"]"#)
}
fn filled(fields: &[(&str, &str)]) -> Result<()> {
    match fields.iter().find(|f| f.1.is_empty()) {
        Some((name, _)) => fail(format!("в описании форума не заполнено {name}")),
        None => Ok(()),
    }
}
fn human(page: &Response) -> Result<()> {
    if page.has(ROBOT)? {
        fail("сайт просит подтвердить, что вы человек: войдите в браузере и подключите cookie")
    } else {
        Ok(())
    }
}
/// Страница раздачи и файл из [`Release::id`].
fn places(r: &Release) -> (Option<&str>, Option<&str>) {
    let id = r.id.as_deref().unwrap_or_default();
    let (page, file) = id.split_once(' ').unwrap_or((id, ""));
    (Some(page).filter(|s| !s.is_empty()), Some(file).filter(|s| !s.is_empty()))
}
/// По чему видно, что раздача та же.
fn key(r: &Release) -> String {
    let link = || {
        let link = r.link.as_deref().or(places(r).1).unwrap_or_default();
        let hash = link.split(['?', '&']).find_map(|p| p.strip_prefix("xt=urn:btih:"));
        hash.map_or_else(|| link.into(), str::to_lowercase)
    };
    places(r).0.map_or_else(link, Into::into)
}
fn origin(url: &str) -> &str {
    url.match_indices('/').nth(2).map_or(url, |(at, _)| &url[..at])
}
/// Без номера сессии и искомых слов: с ними у одной страницы каждый раз новый адрес, а старая сессия ещё и мешает новой.
fn tidy(url: &str) -> String {
    let url = url.split('#').next().unwrap_or_default();
    let Some((path, query)) = url.split_once('?') else { return url.into() };
    let extra = |p: &&str| !["sid", "hilit", "highlight"].contains(&p.split('=').next().unwrap_or_default());
    let query = query.split('&').filter(extra).collect::<Vec<_>>().join("&");
    if query.is_empty() { path.into() } else { format!("{path}?{query}") }
}

/// `%XX` в кодировке сайта. Чего в ней нет, уходит как `&#1234;` — так делают и браузеры.
fn percent(text: &str, charset: &str) -> Result<String> {
    // 0x80…0xBF; дальше — буквы от «А» до «я» подряд
    const HIGH: &str = "ЂЃ‚ѓ„…†‡€‰Љ‹ЊЌЋЏђ‘’“”•–—\u{98}™љ›њќћџ\u{a0}ЎўЈ¤Ґ¦§Ё©Є«¬\u{ad}®Ї°±Ііґµ¶·ё№є»јЅѕї";
    match charset.to_lowercase().as_str() {
        "" | "utf-8" | "utf8" => return Ok(encode(text)),
        "windows-1251" | "cp1251" | "x-cp1251" => {}
        _ if text.is_ascii() => return Ok(encode(text)),
        _ => {
            return fail(format!(
                "в адрес набор пишет только в UTF-8 и windows-1251, а не «{charset}»: отправьте поиск формой, post: true"
            ));
        }
    }
    let one = |c: char| match c {
        'А'..='я' => format!("%{:02X}", c as u32 - 'А' as u32 + 0xC0),
        c if c.is_ascii() => encode(c.encode_utf8(&mut [0; 4])),
        c => HIGH.chars().position(|h| h == c).map_or_else(|| encode(&format!("&#{};", c as u32)), |at| format!("%{:02X}", at + 0x80)),
    };
    Ok(text.chars().map(one).collect())
}

/// Дата, как её пишут на форумах, — в том виде, который поймёт сервер. Незнакомое уходит как есть.
fn date(text: &str) -> String {
    const MONTHS: [&str; 12] = [
        "янв jan січ",
        "фев feb лют",
        "мар mar бер",
        "апр apr кві",
        "май мая may тра",
        "июн jun чер",
        "июл jul лип",
        "авг aug сер",
        "сен sep вер",
        "окт oct жов",
        "ноя nov лис",
        "дек dec гру",
    ];
    let low = text.to_lowercase();
    let (clock, words): (Vec<&str>, Vec<&str>) = low.split([' ', ',', '\u{a0}']).partition(|t| t.contains(':'));
    let clock =
        clock.first().and_then(|t| t.split_once(':')).and_then(|(h, m)| Some((h.parse::<i64>().ok()?, m.get(..2)?.parse::<i64>().ok()?)));
    let (h, min) = clock.unwrap_or((0, 0));
    let day = |names: [&str; 3]| names.iter().any(|n| low.starts_with(n));
    let ago = if day(["сегодня", "today", "сьогодні"]) {
        Some(0)
    } else {
        day(["вчера", "yesterday", "вчора"]).then_some(1)
    };
    if let Some(ago) = ago {
        return ((now() / 86_400_000 - ago) * 86_400 + h * 3600 + min * 60).to_string();
    }
    let mut parts = words.iter().flat_map(|w| w.split(|c: char| !c.is_alphanumeric())).filter(|p| !p.is_empty());
    let mut read = || {
        let d: u32 = parts.next()?.parse().ok().filter(|d| (1..=31).contains(d))?;
        let m = parts.next()?;
        let named = || MONTHS.iter().position(|names| names.split(' ').any(|n| m.starts_with(n))).map(|at| at as u32 + 1);
        let m = m.parse().ok().or_else(named).filter(|m| (1..=12).contains(m))?;
        let y: u32 = parts.next()?.parse().ok()?;
        Some(format!("{:04}-{m:02}-{d:02} {h:02}:{min:02}", if y < 100 { y + 2000 } else { y }))
    };
    read().unwrap_or_else(|| text.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{About, Can, Code, Login, Plugin, testing::Host};

    const SITE: Forum = Forum {
        site: "https://forum.example/board/",
        charset: "windows-1251",
        search: ForumSearch { path: "search", words: "nm", fields: &[("o", "1")], post: false },
        latest: "new?f=2",
        rows: "tr.t",
        row: ForumRow { title: "a.n", page: "a.n@href", link: "a.m@href", size: "i", seeders: "b", leechers: "u", date: "s" },
        empty: ".none",
        pages: ForumPages::Step { name: "start", first: 0, step: 2 },
        ..Forum::EMPTY
    };
    const DOOR: ForumLogin = ForumLogin {
        path: "login",
        user: "user",
        password: "pass",
        fields: &[("in", "Вход")],
        code: "code",
        wrong: ".wrong",
        direct: false,
    };
    const CLOSED: Forum = Forum { login: Some(DOOR), ..SITE };

    fn row(id: u32, title: &str) -> String {
        format!(
            "<table><tr class=t><td><a class=n href='t?id={id}&amp;sid=a1&amp;hilit=x#p'>{title}</a> <a class=m href='magnet:?xt=urn:btih:A{id}'></a>
            <i>Размер: 1,5 ГБ</i><b>1 024</b><u>3</u><s>22-Дек-26 14:05</s></table>"
        )
    }
    fn ask(words: &[&str]) -> Query {
        Query { words: words.iter().map(|w| w.to_string()).collect(), ..Query::default() }
    }
    fn titles(list: &[Release]) -> Vec<&str> {
        list.iter().map(|r| r.title.as_str()).collect()
    }

    #[test]
    fn pages_are_shown_as_they_come() {
        let at = |rest: &str| format!("https://forum.example/board/search?o=1&nm={rest}");
        let host = Host::new()
            .page(&at("%CC%E0%FF%EA"), row(1, "Маяк 1") + &row(2, "Маяк 2"))
            .page(&at("%CC%E0%FF%EA&start=2"), row(2, "Маяк 2") + &row(3, "Маяк 3"))
            .page(&at("%CC%E0%FF%EA&start=4"), row(4, "Маяк 4"))
            .page(&at("Beacon"), row(1, "Маяк 1") + &row(5, "Beacon"));
        let found = host.run(|| SITE.search(&ask(&["Маяк", "маяк ", "", "Beacon"]))).unwrap();
        assert_eq!(titles(&found), ["Маяк 1", "Маяк 2", "Beacon", "Маяк 3", "Маяк 4"]);
        assert_eq!(host.shown().iter().map(|l| titles(l).len()).collect::<Vec<_>>(), [2, 1, 1, 1]);
        let first = Release {
            title: "Маяк 1".into(),
            link: Some("magnet:?xt=urn:btih:A1".into()),
            id: Some("https://forum.example/board/t?id=1".into()),
            size_bytes: 3 << 29,
            seeders: Some(1024),
            leechers: Some(3),
            published: Some("2026-12-22 14:05".into()),
            ..Release::default()
        };
        assert_eq!(found[0], first);
        // Вторая страница «Beacon» — такая же, как первая: дальше не ходим
        assert_eq!(host.asked().len(), 5);
    }

    #[test]
    fn a_search_knows_its_limits() {
        // Каждая страница — новая: остановит только предел
        let site = Forum { pages: ForumPages::Next("a.next"), limit: 50, ..SITE };
        let next = |n: u32| format!("https://forum.example/n{n:03}");
        let host = (0..60).fold(Host::new(), |h, n| {
            let from = if n == 0 { "https://forum.example/board/search".into() } else { next(n) };
            h.page(&from, format!("{}<a class=next href='{}'>дальше</a>", row(n, "Маяк"), next(n + 1)))
        });
        assert_eq!(host.run(|| site.search(&ask(&["маяк"]))).unwrap().len(), MOST);
        let many: Vec<String> = (0..30).map(|n| format!("слово {n}")).collect();
        let host = Host::new().page("https://forum.example/", row(1, "Маяк"));
        host.run(|| SITE.search(&Query { words: many, ..Query::default() })).unwrap();
        assert_eq!(host.asked().len(), WORDS);
        // Третья страница по ссылкам «дальше»; за последней — пусто
        let host = Host::new()
            .page("https://forum.example/board/new", row(1, "Маяк") + "<a class=next href='/n2'>2</a>")
            .page("https://forum.example/n2", row(2, "Станция"));
        assert_eq!(titles(&host.run(|| site.latest(2)).unwrap()), ["Станция"]);
        assert!(host.run(|| site.latest(3)).unwrap().is_empty());
        assert_eq!(host.asked()[0].url, "https://forum.example/board/new?f=2");
    }

    #[test]
    fn nothing_found_is_not_a_broken_page() {
        let error = |site: Forum, page: &str| {
            let host = Host::new().page("https://forum.example/", page);
            (host.run(|| site.search(&ask(&["маяк"]))).map(|l| l.len()).map_err(|e| e.text), host.logged().len())
        };
        assert_eq!(error(SITE, "<p class=none>Не нашлось"), (Ok(0), 0));
        let text = "на странице нет ни одной строки «tr.t»: проверьте селектор rows";
        assert_eq!(error(SITE, "<p>Новая вёрстка").0, Err(text.into()));
        // Без признака пустой выдачи остаётся только намекнуть в журнале, но свежее пустым не бывает
        let silent = Forum { empty: "", ..SITE };
        assert_eq!(error(silent, "<p>Что-то"), (Ok(0), 1));
        let host = Host::new().page("https://forum.example/", "<p>Что-то");
        assert_eq!(host.run(|| silent.latest(1)).unwrap_err().text, text);
        assert!(host.run(|| silent.latest(2)).unwrap().is_empty());
        assert!(error(SITE, "<table><tr class=t><td>Маяк</table>").0.unwrap_err().contains("row.title"));
        assert!(error(SITE, "<table><tr class=t><td><a class=n>Маяк</a></table>").0.unwrap_err().contains("@href"));
        assert!(error(SITE, "<form><img src='/captcha.png'></form>").0.unwrap_err().contains("вы человек"));
        assert_eq!(error(Forum { rows: "", ..SITE }, "").0, Err("в описании форума не заполнено rows".into()));
        // Одно название не нашлось из-за сбоя, другое — нашлось
        let host = Host::new().page("https://forum.example/board/search?o=1&nm=a", row(1, "Маяк"));
        assert_eq!(host.run(|| SITE.search(&ask(&["б", "a"]))).unwrap().len(), 1);
        assert_eq!(host.logged().len(), 1);
    }

    struct Closed;
    impl Plugin for Closed {
        fn about() -> About {
            About::new("closed", "Закрытый", "1").provides(&[Can::Indexer]).hosts(&["forum.example"]).login(Login::password())
        }
        fn login() -> Result<()> {
            CLOSED.login()
        }
    }

    const FORM: &str = "<form action=find><input name=q></form><form action='/enter' method=post><input type=hidden name=token value=t1>
        <input type=hidden name=user value=guest><input name=user><input name=pass type=password></form>";

    #[test]
    fn it_signs_in_with_a_code() {
        let code = "<form action='/code'><input type=hidden name=step value=2><input name=code></form>";
        let host = Host::new()
            .page("https://forum.example/board/login", FORM)
            .page("https://forum.example/enter", code)
            .page("https://forum.example/code", "<a>Выйти</a>")
            .password("мира", "тайна");
        assert_eq!(host.login::<Closed>(None).unwrap_err().code, Some(Code::Code));
        let field = |n: usize| host.asked()[n].form.clone().unwrap().into_iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>();
        assert_eq!(field(1), ["token=t1", "user=мира", "pass=тайна", "in=Вход"]);
        // Второй шаг продолжает первый: пароль снова не уходит
        let again = Host::login::<Closed>(&host, Some("123"));
        again.unwrap();
        let asked = host.asked();
        assert_eq!(
            (asked.last().unwrap().url.as_str(), field(asked.len() - 1)),
            ("https://forum.example/code", vec!["step=2".into(), "code=123".into()])
        );
        assert_eq!(asked.iter().filter(|a| a.url.ends_with("/enter")).count(), 2);
    }

    #[test]
    fn a_refusal_is_told_apart() {
        let error = |form: &str, answer: &str| {
            let host = Host::new().page("https://forum.example/board/login", form).page("https://forum.example/enter", answer);
            let e = host.password("мира", "тайна").login::<Closed>(None).unwrap_err();
            assert_eq!(e.code, None);
            e.text
        };
        assert_eq!(error(FORM, &format!("{FORM}<p class=wrong>Пароль неверен</p>")), "сайт ответил: Пароль неверен");
        assert_eq!(error(FORM, &format!("{FORM}<p class=wrong></p>")), "имя или пароль не подошли");
        assert!(error("<form><input name=other></form>", "").contains("«pass»"));
        assert!(error(&FORM.replace("/enter", "https://other.example/"), "").contains("другой сайт: https://other.example"));
        assert!(error(&FORM.replace("<input name=user>", "<div class=g-captcha></div>"), "").contains("вы человек"));
    }

    #[test]
    fn guests_are_asked_to_sign_in() {
        let page = FORM.to_string() + &row(1, "Маяк");
        let host = Host::new().page("https://forum.example/", page.as_str());
        // Без аккаунта форма в шапке ничего не значит
        assert_eq!(host.run(|| CLOSED.search(&ask(&["маяк"]))).unwrap().len(), 1);
        host.run(|| CLOSED.check()).unwrap();
        let host = host.password("мира", "тайна");
        assert_eq!(host.run(|| CLOSED.search(&ask(&["маяк"]))).unwrap_err().code, Some(Code::Login));
        assert_eq!(host.run(|| CLOSED.check()).unwrap_err().code, Some(Code::Login));
        assert_eq!(host.run(|| CLOSED.latest(1)).unwrap_err().code, Some(Code::Login));
    }

    #[test]
    fn a_torrent_is_taken_from_its_page() {
        let site = Forum {
            topic: ForumTopic { link: "a.dl@href", files: "li", file: "span", file_size: "i", studios: ".v", ..ForumTopic::EMPTY },
            ..CLOSED
        };
        let topic = "<a class=dl href='/dl?1'>скачать</a><b class=v>Студия Мира</b><ul><li><span>Маяк.mkv</span> <i>1,5 ГБ</i></ul>";
        let host = Host::new()
            .page("https://forum.example/t?1", topic)
            .page("https://forum.example/t?2", "<p>Раздача закрыта")
            .page("https://forum.example/dl?1", "d8:announce0:e")
            .page("https://forum.example/dl?2", FORM);
        let of = |id: &str| Release { id: Some(id.into()), ..Release::default() };
        let take = |id: &str| host.run(|| site.resolve(of(id)));
        assert_eq!(take("https://forum.example/t?1"), Ok(Link::Torrent(b"d8:announce0:e".into())));
        assert_eq!(take(" https://forum.example/dl?1"), Ok(Link::Torrent(b"d8:announce0:e".into())));
        assert_eq!(take("https://forum.example/t?1 https://forum.example/dl?2").unwrap_err().code, Some(Code::Login));
        assert!(take("https://forum.example/t?2").unwrap_err().text.contains("topic.link"));
        let inside = host.run(|| site.inspect(of("https://forum.example/t?1"))).unwrap();
        assert_eq!((inside.studios, inside.files[0].size_bytes), (vec!["Студия Мира".to_string()], 3 << 29));
        assert_eq!(host.run(|| SITE.inspect(of("https://forum.example/t?1"))).unwrap_err(), Error::unsupported());
        // Файл только для вошедших скачает `resolve`, а не сервер по ссылке
        let row = "<table><tr class=t><td><a class=n href='/t?1'>Маяк</a><a class=m href='/dl?1'>файл</a></table>";
        let host = Host::new().page("https://forum.example/", row);
        let first = |site: Forum| host.run(|| site.latest(1)).unwrap().remove(0);
        assert_eq!((first(CLOSED).link, first(CLOSED).id.unwrap()), (None, "https://forum.example/t?1 https://forum.example/dl?1".into()));
        assert_eq!(first(SITE).link.unwrap(), "https://forum.example/dl?1");
    }

    #[test]
    fn words_go_in_the_charset_of_the_site() {
        assert_eq!(percent("Ёж «Маяк» 1", "windows-1251").unwrap(), "%A8%E6%20%AB%CC%E0%FF%EA%BB%201");
        assert_eq!(percent("ї日", "CP1251").unwrap(), "%BF%26%2326085%3B");
        assert_eq!(percent("я", "").unwrap(), "%D1%8F");
        assert!(percent("я", "koi8-r").unwrap_err().text.contains("post: true") && percent("a b", "koi8-r").unwrap() == "a%20b");
        let site = Forum { search: ForumSearch { post: true, ..SITE.search }, limit: 1, ..SITE };
        let host = Host::new().page("https://forum.example/", row(1, "Маяк"));
        host.run(|| site.search(&ask(&["маяк"]))).unwrap();
        assert_eq!(host.asked()[0].form.as_ref().unwrap()[1], ("nm".to_string(), "маяк".to_string()));
    }

    #[test]
    fn dates_of_forums() {
        let host = Host::new();
        for (from, to) in [
            ("22.12.2026 14:05", "2026-12-22 14:05"),
            ("22-Дек-26", "2026-12-22 00:00"),
            ("14:05, 5 мая 2026", "2026-05-05 14:05"),
            ("1 Mar 2026, 9:07", "2026-03-01 09:07"),
            ("Сегодня, 14:05", "50700"),
            ("вчера", "-86400"),
            ("2026-12-22", "2026-12-22"),
            ("1766412000", "1766412000"),
            ("давно", "давно"),
        ] {
            assert_eq!(host.run(|| date(from)), to, "{from}");
        }
    }
}
