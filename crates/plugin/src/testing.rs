//! Проверка плагина без сервера: страницы и настройки задаёт тест.
//!
//! ```
//! use dalycinema_plugin::{fetch, testing::Host};
//!
//! let host = Host::new().page("https://films.example/", "<p>привет</p>");
//! let text = host.run(|| fetch("https://films.example/").query("q", "маяк").text()).unwrap();
//! assert_eq!(text, "<p>привет</p>");
//! assert_eq!(host.asked()[0].url, "https://films.example/?q=%D0%BC%D0%B0%D1%8F%D0%BA");
//! ```

use std::{
    cell::RefCell,
    collections::{BTreeMap, HashMap},
    rc::Rc,
};

use serde_json::{Value, json};

use crate::{
    Account, Error, Login, LoginKind, Plugin, Release, Result, TitleCtx, fail, glue,
    wire::{self, Area, Ask, Call, Fetch, Head, Part},
};

#[derive(Clone, Debug, PartialEq)]
pub struct Asked {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub form: Option<Vec<(String, String)>>,
    pub body: Vec<u8>,
}
#[derive(Default)]
struct State {
    pages: Vec<(String, u16, Vec<u8>)>,
    settings: HashMap<String, Value>,
    store: BTreeMap<(Area, String), String>,
    account: Account,
    /// Ключ, который сервер ставит сам: имя заголовка или параметра и значение
    key: Option<(Login, String)>,
    asked: Vec<Asked>,
    logged: Vec<String>,
    titles: Vec<TitleCtx>,
    found: Vec<Vec<Release>>,
}
impl State {
    fn fetch(&mut self, f: Fetch, body: &[u8]) -> Result<(Head, Vec<u8>)> {
        let Fetch { method, mut url, mut headers, form, .. } = f;
        if let Some((way, value)) = &self.key {
            match &way.query {
                Some(name) => url += &format!("{}{name}={value}", if url.contains('?') { '&' } else { '?' }),
                None => headers.push(way.pair(value)),
            }
        }
        self.asked.push(Asked { method, url: url.clone(), headers, form, body: body.to_vec() });
        let page = self.pages.iter().filter(|p| url.starts_with(&p.0)).max_by_key(|p| p.0.len());
        let Some((_, status, body)) = page else { return fail(format!("тест не знает страницы {url}")) };
        Ok((Head { status: *status, url, headers: vec![] }, body.clone()))
    }
}
/// Сервер понарошку.
#[derive(Clone, Default)]
pub struct Host(Rc<RefCell<State>>);

thread_local! {
    static NOW: RefCell<Option<Host>> = const { RefCell::new(None) };
}

impl Host {
    pub fn new() -> Self {
        Self::default()
    }
    /// Так отвечают адреса с этим началом. Подходят несколько — берётся самое длинное.
    pub fn page(self, url: &str, body: impl Into<Vec<u8>>) -> Self {
        self.answer(url, 200, body)
    }
    pub fn answer(self, url: &str, status: u16, body: impl Into<Vec<u8>>) -> Self {
        self.0.borrow_mut().pages.push((url.into(), status, body.into()));
        self
    }
    pub fn setting(self, key: &str, value: impl Into<Value>) -> Self {
        self.0.borrow_mut().settings.insert(key.into(), value.into());
        self
    }
    /// Вход с именем и паролем: их увидит `login`. Проверить его целиком — [`Host::login`].
    pub fn password(self, login: &str, password: &str) -> Self {
        let account = Account { way: LoginKind::Password, login: login.into(), password: password.into(), ..Account::default() };
        self.account(account)
    }
    /// Под каким входом идут вызовы.
    pub fn account(self, a: Account) -> Self {
        self.0.borrow_mut().account = a;
        self
    }
    /// Человек подключил ключ или прошёл OAuth плагина `P`: сервер ставит `value` в каждый запрос, это видно в [`Host::asked`].
    pub fn signed<P: Plugin>(self, kind: LoginKind, value: &str) -> Self {
        let way = P::about().sign_in.and_then(|s| s.way(kind).cloned());
        {
            let mut st = self.0.borrow_mut();
            st.account.way = kind;
            st.key = Some((way.expect("в описании плагина нет такого входа"), value.into()));
        }
        self
    }
    /// Проходит вход `P`, как это сделал бы сервер. `code` — то, что введёт человек, если сайт попросит второй фактор.
    pub fn login<P: Plugin>(&self, code: Option<&str>) -> Result<()> {
        let once = || self.run(|| wire::reply(&glue::call::<P>(&wire::pack(&Call::Login, &[]))).map(drop));
        let done = once();
        match (&done, code) {
            (Err(Error { code: Some(crate::Code::Code), .. }), Some(code)) => {
                self.0.borrow_mut().account.code = Some(code.into());
                once()
            }
            _ => done,
        }
    }
    /// Тайтл каталога: его увидят [`titles`](crate::titles) и [`title`](crate::title).
    pub fn title(self, t: TitleCtx) -> Self {
        self.0.borrow_mut().titles.push(t);
        self
    }
    /// Всё внутри обращается к этому серверу.
    pub fn run<T>(&self, f: impl FnOnce() -> T) -> T {
        let before = NOW.replace(Some(self.clone()));
        let out = f();
        NOW.set(before);
        out
    }
    /// Что плагин запрашивал.
    pub fn asked(&self) -> Vec<Asked> {
        self.0.borrow().asked.clone()
    }
    /// Что плагин показал до конца поиска: по одному списку на каждый [`found`](crate::found).
    pub fn shown(&self) -> Vec<Vec<Release>> {
        self.0.borrow().found.clone()
    }
    pub fn logged(&self) -> Vec<String> {
        self.0.borrow().logged.clone()
    }

    fn reply(&self, ask: Ask, tail: &[u8]) -> Result<(Value, Vec<u8>)> {
        let mut st = self.0.borrow_mut();
        let v = match ask {
            Ask::Fetch(f) => return st.fetch(f, tail).map(|(head, body)| (json!(head), body)),
            Ask::FetchAll { list } => {
                let (mut parts, mut bodies, mut rest) = (Vec::new(), Vec::new(), tail);
                for (f, len) in list {
                    let (body, next) = rest.split_at_checked(len as usize).ok_or_else(|| Error::new("тела короче обещанного"))?;
                    rest = next;
                    parts.push(match st.fetch(f, body) {
                        Ok((head, body)) => {
                            let len = body.len() as u32;
                            bodies.extend(body);
                            Part::Ok { head, len }
                        }
                        Err(e) => Part::Err(e),
                    });
                }
                return Ok((json!(parts), bodies));
            }
            Ask::Titles { q } => json!(st.titles.iter().filter(|t| t.title.to_lowercase().contains(&q.to_lowercase())).collect::<Vec<_>>()),
            Ask::Title { id } => json!(st.titles.iter().find(|t| t.id == id)),
            Ask::Select(s) => json!(crate::select_here(&s, &String::from_utf8_lossy(tail))?),
            Ask::Setting { key } => st.settings.get(&key).cloned().unwrap_or_default(),
            Ask::StoreGet { key, area } => json!(st.store.get(&(area, key))),
            Ask::Account => json!(st.account),
            Ask::StoreSet { key, value, area } => {
                match value {
                    Some(v) => st.store.insert((area, key), v),
                    None => st.store.remove(&(area, key)),
                };
                Value::Null
            }
            Ask::Log { text, .. } => {
                st.logged.push(text);
                Value::Null
            }
            Ask::Found { list } => {
                st.found.push(list);
                Value::Null
            }
            Ask::Now => json!(0),
        };
        Ok((v, vec![]))
    }
}

pub(crate) fn send(raw: &[u8]) -> Vec<u8> {
    let host = NOW.with_borrow(Clone::clone);
    wire::answer(match (host, wire::unpack(raw)) {
        (Some(host), Some((ask, tail))) => host.reply(ask, tail),
        (None, _) => Err(Error::new("вне песочницы обращения к серверу работают только внутри testing::Host::run")),
        (_, None) => Err(Error::new("запрос не по договору")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::*;

    struct Demo;
    impl Plugin for Demo {
        fn about() -> About {
            About::new("demo", "Демо", "1.0.0").provides(&[Can::Indexer]).hosts(&["films.example"]).setting(Setting::text("lang", "Язык"))
        }
        fn search(q: Query) -> Result<Vec<Release>> {
            let page = fetch("https://films.example/").query("q", q.words.join(" ")).send()?.ok()?;
            log(Level::Info, format_args!("язык {}", setting::<String>("lang")?.unwrap_or_default()));
            store_set("last", &q.words)?;
            let rows = page.select("li", &[("title", "a"), ("link", "a@href")])?;
            Ok(rows.into_iter().map(|r| Release { title: r.text("title"), link: r.get("link"), ..Release::default() }).collect())
        }
        fn resolve(_: Release) -> Result<Link> {
            Ok(Link::Torrent(b"d1:ai1ee".into()))
        }
    }
    crate::export_plugin!(Demo);

    #[test]
    fn a_call_goes_there_and_back() {
        let host = Host::new().page("https://films.example/", "<li><a href='magnet:?x'>Маяк</a></li>").setting("lang", "ru");
        let call = |c: Call| host.run(|| glue::call::<Demo>(&wire::pack(&c, &[])));
        let raw = call(Call::Search(Query { words: vec!["маяк".into()], ..Query::default() }));
        let (v, _) = wire::reply(&raw).unwrap();
        assert_eq!(v, json!([{"title": "Маяк", "link": "magnet:?x", "sizeBytes": 0}]));
        assert_eq!(host.logged(), ["язык ru"]);
        assert_eq!(host.run(|| store_get::<Vec<String>>("last")).unwrap().unwrap(), ["маяк"]);
        // Байты идут мимо JSON
        let raw = call(Call::Resolve(Release::default()));
        assert_eq!(wire::reply(&raw).unwrap(), (json!({}), &b"d1:ai1ee"[..]));
        assert_eq!(wire::reply(&call(Call::Shelves)).unwrap_err(), Error::unsupported());
        assert!(wire::reply(&glue::call::<Demo>(b"??")).is_err());
        let (about, _) = wire::reply(&glue::describe::<Demo>()).map(|(v, t)| (v, t.len())).unwrap();
        assert_eq!(about["provides"], json!(["indexer"]));
    }

    #[test]
    fn answers_become_errors() {
        let host = Host::new().answer("https://a.example/", 403, "").answer("https://b.example/", 500, "");
        let error = |url: &str| host.run(|| fetch(url).text()).unwrap_err();
        assert_eq!(error("https://a.example/").code, Some(Code::Login));
        assert_eq!(error("https://b.example/").text, "сайт ответил 500");
        assert!(fetch("https://a.example/").text().unwrap_err().text.contains("testing"));
    }

    #[test]
    fn many_pages_at_once() {
        let host = Host::new().page("https://a.example/", "первая").page("https://b.example/", "вторая");
        let list = || vec![fetch("https://a.example/"), post("https://нет.example/").body("тело"), fetch("https://b.example/").raw()];
        let done = host.run(|| fetch_all(list())).unwrap();
        assert_eq!((done[0].as_ref().unwrap().text(), done[2].as_ref().unwrap().text()), ("первая".into(), "вторая".into()));
        assert!(done[1].is_err() && host.asked()[1].body == "тело".as_bytes());
    }

    #[test]
    fn the_catalog_is_seen() {
        let host = Host::new().title(TitleCtx { id: "7".into(), title: "Маяк".into(), ..TitleCtx::default() });
        assert_eq!(host.run(|| titles("мая")).unwrap()[0].id, "7");
        assert_eq!(host.run(|| title("8")).unwrap(), None);
    }

    #[test]
    fn icons_are_addresses() {
        let icon = |b: &[u8]| About::new("a", "А", "1").icon(b).icon.unwrap();
        assert_eq!(icon(b"<svg/>"), "data:image/svg+xml;base64,PHN2Zy8+");
        assert_eq!(icon(b"\x89PNG"), "data:image/png;base64,iVBORw==");
    }

    /// Договор — это JSON: его формы держатся и для уже собранных плагинов.
    #[test]
    fn the_first_contract_still_reads() {
        let old =
            r#"{"key":"a","name":"А","version":"1","provides":["indexer"],"hosts":[],"settings":[{"key":"k","label":"К","kind":"text"}]}"#;
        let about: About = serde_json::from_str(old).unwrap();
        assert_eq!(about.settings[0], Setting::text("k", "К"));
        assert_eq!(json!(Call::Search(Query::default()))["call"], "search");
        assert_eq!(json!(Ask::Fetch(Fetch::default())), json!({"op": "fetch", "method": "", "url": "", "raw": false}));
        assert_eq!(json!(Error::new("x")), json!({"error": "x"}));
    }

    struct Guarded;
    impl Plugin for Guarded {
        fn about() -> About {
            About::new("guarded", "Со входом", "1")
                .hosts(&["films.example"])
                .login(Login::password())
                .login(Login::token("Ключ").query("apikey"))
                .login(Login::oauth("https://films.example/authorize", "https://films.example/token").client("id").prefix("OAuth"))
        }
        fn login() -> Result<()> {
            let Account { login, password, code, .. } = account()?;
            let page = post("https://films.example/login").form(&[("u", &login), ("p", &password), ("c", &code.unwrap_or_default())]);
            if page.text()?.contains("код") && account()?.code.is_none() {
                return Err(Error::code("Код из письма"));
            }
            Ok(())
        }
        fn latest(_: u32) -> Result<Vec<Release>> {
            fetch("https://films.example/new").text().map(|_| vec![])
        }
    }

    #[test]
    fn a_login_is_tried_without_a_site() {
        let host = Host::new().page("https://films.example/login", "введите код").password("маяк", "тайна");
        assert_eq!(host.login::<Guarded>(None).unwrap_err().code, Some(Code::Code));
        host.login::<Guarded>(Some("123")).unwrap();
        assert_eq!(host.asked()[2].form.as_ref().unwrap()[2].1, "123");

        let ask = |kind| {
            let host = Host::new().page("https://films.example/", "").signed::<Guarded>(kind, "тайна");
            host.run(|| Guarded::latest(1)).unwrap();
            host.asked().remove(0)
        };
        assert_eq!(ask(LoginKind::Token).url, "https://films.example/new?apikey=тайна");
        assert_eq!(ask(LoginKind::OAuth).headers, [("authorization".to_string(), "OAuth тайна".to_string())]);
    }

    #[test]
    fn a_page_is_shown_at_once() {
        let host = Host::new();
        let page = |t: &str| vec![Release { title: t.into(), ..Release::default() }];
        host.run(|| (found(&page("Маяк")), found(&[]), found(&page("Станция"))));
        assert_eq!(host.shown(), [page("Маяк"), page("Станция")]);
        assert_eq!(json!(Ask::Found { list: vec![] }), json!({"op": "found", "list": []}));
    }

    #[test]
    fn memories_are_apart() {
        let host = Host::new();
        host.run(|| {
            store_set("a", &1).unwrap();
            my_set("a", &2).unwrap();
            assert_eq!((store_get("a").unwrap(), my_get("a").unwrap(), common_get::<i32>("a").unwrap()), (Some(1), Some(2), None));
        });
    }

    #[test]
    fn the_second_contract_still_reads() {
        let old = r#"{"kind":"list","items":[{"title":"А","note":null,"path":"a"}]}"#;
        assert!(serde_json::from_str::<Block>(old).is_ok());
        assert_eq!(
            serde_json::from_str::<Ask>(r#"{"op":"storeGet","key":"a"}"#).unwrap(),
            Ask::StoreGet { key: "a".into(), area: Area::Account }
        );
        assert_eq!(json!(Shelf::default()), json!({"key": "", "title": "", "items": []}));
        assert_eq!(serde_json::from_str::<Visit>(r#"{"path":"","form":null}"#).unwrap(), Visit::default());
    }

    #[test]
    fn sizes() {
        assert_eq!((size("1,5 ГБ"), size("700 MiB"), size("12"), size("—")), (1536 << 20, 700 << 20, 12, 0));
    }
}
