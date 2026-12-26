//! Вход на сайт источника по форме. Проверку «вы не робот» сервер не обходит, а просит войти человека.

use std::{
    fmt,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail, ensure};
use reqwest::{
    Method,
    header::{CONTENT_TYPE, HeaderMap, HeaderValue},
};
use scraper::{ElementRef, Html};
use url::Url;

use crate::{
    Jar, Source,
    http::{self, Access, Answer, HUMAN, Page, Trip},
    net::{self, Fault, Offline, Zone},
    parse::{aside, css},
    source::{Auth, form},
};

const MAX_PAGE: usize = 4 << 20;
/// После двух неудач подряд: сайты блокируют учётную запись за перебор
const REST: Duration = Duration::from_secs(30 * 60);
const PASSWORD: &str = "input[type=password]";
/// Проверка «вы не робот» в самой форме или её виджет где угодно на странице входа
const ROBOT: &str = "form [class*='captcha' i], form img[src*='captcha' i], form input[name*='captcha' i], iframe[src*='captcha' i],
    .cf-turnstile, [data-sitekey], script[src*='challenges.cloudflare.com']";

/// Сайт показал страницу входа или не пустил: сессии нет или она кончилась.
#[derive(Debug)]
pub struct SignedOut(pub String);
impl fmt::Display for SignedOut {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for SignedOut {}

/// Имя, пароль и сессия источника. Живёт дольше одного запроса: иначе вход случался бы при каждом поиске.
#[derive(Default)]
pub struct Login {
    pub(crate) username: String,
    pub(crate) password: String,
    pub jar: Jar,
    turn: Turn,
}

/// Очередь на вход: соседи не входят дважды, а после двух неудач подряд вход отдыхает.
#[derive(Default)]
pub struct Turn {
    /// Сколько раз вошли: по нему опоздавший видит, что войти уже успел сосед
    round: AtomicU64,
    tries: tokio::sync::Mutex<Tries>,
}
#[derive(Default)]
struct Tries {
    failed: u32,
    until: Option<Instant>,
}
impl Turn {
    pub fn round(&self) -> u64 {
        self.round.load(Ordering::Acquire)
    }
    /// `seen` — [`Turn::round`] до неудачного запроса. `None` — пока ждали очереди, войти успел сосед.
    pub async fn begin(&self, seen: u64) -> Result<Option<Attempt<'_>>> {
        let tries = self.tries.lock().await;
        if self.round() != seen {
            return Ok(None);
        }
        if let Some(left) = tries.until.and_then(|t| t.checked_duration_since(Instant::now())) {
            bail!(
                "вход не удался дважды подряд: чтобы сайт не заблокировал запись, следующая попытка через {} мин",
                left.as_secs() / 60 + 1
            );
        }
        Ok(Some(Attempt { turn: self, tries }))
    }
}
/// Своя очередь входить. Если пароль на сайт так и не ушёл, её просто отдают.
pub struct Attempt<'a> {
    turn: &'a Turn,
    tries: tokio::sync::MutexGuard<'a, Tries>,
}
impl Attempt<'_> {
    pub fn done(mut self, inside: bool) {
        if inside {
            *self.tries = Tries::default();
            self.turn.round.fetch_add(1, Ordering::Release);
        } else {
            self.tries.failed += 1;
            self.tries.until = (self.tries.failed >= 2).then(|| Instant::now() + REST);
        }
    }
}
impl Login {
    /// `session` — cookie прошлого входа, см. [`Jar::dump`].
    pub fn new(username: &str, password: &str, session: &str) -> Self {
        Self { username: username.into(), password: password.into(), jar: Jar::load(session), ..Self::default() }
    }
}

/// Под какой сессией шёл запрос и входили ли из-за него заново.
pub(crate) struct Pass {
    seen: u64,
    renewed: bool,
}

impl Source {
    /// Вход по форме. Cookie, которую администратор вставил сам, важнее: значит, форма сервера не пускает.
    pub(crate) fn session(&self) -> Option<&Login> {
        self.login.as_deref().filter(|_| self.config.auth.is_some() && self.cookie.is_none())
    }

    /// Перед запросом: нет сессии — входит.
    pub(crate) async fn pass(&self) -> Result<Pass> {
        let Some(login) = self.session() else { return Ok(Pass { seen: 0, renewed: false }) };
        if login.jar.is_empty() {
            self.enter(login.turn.round()).await?;
        }
        Ok(Pass { seen: login.turn.round(), renewed: false })
    }
    /// После неудачного запроса: сессия кончилась — входит заново, и запрос стоит повторить. Иначе возвращает ошибку.
    pub(crate) async fn again(&self, pass: &mut Pass, e: anyhow::Error) -> Result<()> {
        if self.session().is_none() || !e.is::<SignedOut>() {
            return Err(e);
        }
        if pass.renewed {
            return Err(e.context("вход выполнен, но сайт всё равно не пускает"));
        }
        pass.renewed = true;
        self.enter(pass.seen).await
    }

    async fn enter(&self, seen: u64) -> Result<()> {
        let (Some(login), Some(auth)) = (self.session(), &self.config.auth) else { return Ok(()) };
        let Some(attempt) = login.turn.begin(seen).await? else { return Ok(()) };
        login.jar.clear();
        let (trip, robot) = self.form(login, auth).await?;
        ensure!(!robot, HUMAN);
        // Отсюда пароль уже ушёл: любая неудача считается попыткой
        let done = async {
            let page = http::send(Access::Login(self), trip, MAX_PAGE).await?.page().ok().context("сайт ответил на вход не страницей")?;
            ensure!(!page.asks_human(), HUMAN);
            self.inside(login, auth, page).await
        };
        let done = done.await;
        if done.is_err() {
            login.jar.clear();
        }
        // Связи не было: сайт об этой попытке, скорее всего, и не знает
        if !matches!(&done, Err(e) if e.is::<Offline>()) {
            attempt.done(done.is_ok());
        }
        done
    }

    /// Заполненная форма и то, просит ли страница доказать, что пришёл человек.
    async fn form(&self, login: &Login, auth: &Auth) -> Result<(Trip, bool)> {
        let url: Url = auth.url.trim().parse().context("неверный адрес страницы входа")?;
        // Пароль открытым текстом — только внутри дома
        // Где это имя, знает только тот, кто его разрешает: домашний агент наружу и не пойдёт
        let trusted = url.scheme() == "https" || self.via.is_some() && net::plainly_home(&url).is_none();
        ensure!(trusted || net::at_home(&url).await, Fault::Closed { zone: Zone::Public });
        let answer = http::get(Access::Login(self), url.clone(), MAX_PAGE).await?;
        let Answer::Page(page) = answer else { bail!("вместо страницы входа пришла раздача") };
        ensure!(page.status < 500, "страница входа не открылась ({})", page.status);
        let fill = |v: &str| v.replace("{username}", &login.username).replace("{password}", &login.password);
        let mut fields: Vec<(String, String)> = auth.fields.iter().map(|(k, v)| (k.clone(), fill(v))).collect();
        let secret = auth.fields.iter().find(|(_, v)| v.contains("{password}")).map(|(k, _)| k.clone()).unwrap_or_default();
        let charset = match &self.config.charset {
            Some(_) => self.charset()?,
            None => page.encoding(),
        };
        let from = page.url.clone();
        let (action, hidden, robot) = aside(move || {
            let doc = Html::parse_document(&page.text());
            let (inputs, password) = (css("input[name]")?, css(PASSWORD)?);
            let forms: Vec<ElementRef> = doc.select(&css("form")?).collect();
            let form = forms
                .iter()
                .find(|f| f.select(&inputs).any(|i| i.attr("name") == Some(&secret)))
                .or_else(|| forms.iter().find(|f| f.select(&password).next().is_some()));
            let robot = page.asks_human() || doc.select(&css(ROBOT)?).next().is_some();
            // Формы нет: так отвечает вход для программ, туда поля уходят как есть
            let Some(form) = form else { return Ok((None, vec![], robot)) };
            let mut hidden = Vec::new();
            for i in form.select(&css("input[type=hidden i][name]")?) {
                hidden.push((i.attr("name").unwrap_or_default().to_string(), i.attr("value").unwrap_or_default().to_string()));
            }
            let action = page.url.join(form.attr("action").unwrap_or_default()).context("у формы входа неверный адрес")?;
            Ok((Some(action), hidden, robot))
        })
        .await?;
        let action = action.unwrap_or(url);
        ensure!(http::same_site(&from, &action), "форма входа отправляет пароль на другой сайт: {}", action.host_str().unwrap_or_default());
        let own: Vec<String> = fields.iter().map(|f| f.0.clone()).collect();
        fields.splice(0..0, hidden.into_iter().filter(|h| !own.contains(&h.0)));
        let headers = HeaderMap::from_iter([(CONTENT_TYPE, HeaderValue::from_static(http::FORM))]);
        Ok((Trip { method: Method::POST, url: action, headers, body: Some(form(&fields, charset).into()) }, robot))
    }

    /// Вошли ли: по `check`, а без него — по тому, что формы входа больше нет и сайт выдал cookie.
    async fn inside(&self, login: &Login, auth: &Auth, page: Page) -> Result<()> {
        const NO: &str = "вход не удался: проверьте имя, пароль и поля формы";
        ensure!(page.status < 400, "{NO} (сайт ответил {})", page.status);
        let check = auth.check.clone().filter(|c| !c.trim().is_empty());
        let form = self.config.login.clone().filter(|l| !l.trim().is_empty()).unwrap_or(PASSWORD.into());
        let inside = aside(move || {
            let doc = Html::parse_document(&page.text());
            let has = |s: &str| anyhow::Ok(doc.select(&css(s)?).next().is_some());
            match check {
                Some(c) => has(&c),
                None => Ok(!has(&form)?),
            }
        });
        ensure!(inside.await? && !login.jar.is_empty(), NO);
        Ok(())
    }
}
