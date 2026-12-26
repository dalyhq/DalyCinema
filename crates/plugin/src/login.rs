//! Вход плагина на чужой сайт. Плагин перечисляет, какие способы сайт понимает, а хранит и подставляет всё сервер:
//! cookie, ключей и токенов плагин не видит.

use serde::{Deserialize, Serialize};

use crate::About;

/// Все способы входа и то, чей он. Собирается из описания: [`About::login`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SignIn {
    #[serde(rename = "for")]
    pub whose: Whose,
    pub ways: Vec<Login>,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Whose {
    /// У каждого человека свой вход, общего не бывает
    Own,
    /// Один на всех: его вводит администратор
    Shared,
    /// Есть общий, но человек может подключить свой
    #[default]
    Any,
}
impl SignIn {
    pub fn way(&self, kind: LoginKind) -> Option<&Login> {
        self.ways.iter().find(|w| w.kind == kind)
    }
}

/// Способы складываются, человек выберет сам.
///
/// ```
/// use dalycinema_plugin::*;
///
/// let about = About::new("films", "Фильмы", "1.0.0")
///     .hosts(&["films.example"])
///     .login(Login::oauth("https://films.example/authorize", "https://films.example/token").scopes(&["search"]).client("id"))
///     .login(Login::password())
///     .login(Login::cookie())
///     .login(Login::token("Ключ из профиля"));
/// assert_eq!(about.sign_in.unwrap().ways.len(), 4);
/// ```
impl About {
    pub fn login(mut self, way: Login) -> Self {
        self.sign_in.get_or_insert_default().ways.push(way);
        self
    }
    /// У каждого только свой аккаунт: отметкам о просмотре на общем не место.
    pub fn own_accounts(self) -> Self {
        self.whose(Whose::Own)
    }
    /// Аккаунт один на всех, его вводит администратор.
    pub fn shared_account(self) -> Self {
        self.whose(Whose::Shared)
    }
    fn whose(mut self, whose: Whose) -> Self {
        self.sign_in.get_or_insert_default().whose = whose;
        self
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LoginKind {
    /// Без входа: сайт пускает и так
    #[default]
    None,
    /// Имя и пароль: сервер зовёт `login`, а тот берёт их из [`account`](crate::account)
    Password,
    /// Cookie из браузера
    Cookie,
    /// Ключ или токен: сервер сам ставит его в каждый запрос
    Token,
    /// OAuth 2: сервер сам получает, ставит и обновляет токен
    OAuth,
}
impl LoginKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Password => "password",
            Self::Cookie => "cookie",
            Self::Token => "token",
            Self::OAuth => "oauth",
        }
    }
}

/// Один способ входа.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Login {
    pub kind: LoginKind,
    /// У ключа — название поля, у OAuth — сайта: «Войти через …»
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Подсказка: где взять ключ, какая нужна подписка
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// На какие адреса из `hosts` ставить ключ, а у cookie — чьи они, если в них самих этого нет. Пусто — первый из `hosts`
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub hosts: Vec<String>,
    /// Ключ — в этом заголовке, целиком. Ни заголовка, ни параметра — `Authorization: Bearer`
    #[serde(skip_serializing_if = "Option::is_none")]
    pub header: Option<String>,
    /// Слово перед ключом вместо `Bearer`
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prefix: Option<String>,
    /// Ключ — в этом параметре адреса
    #[serde(skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,

    // Дальше — только OAuth
    /// Куда отправить человека
    #[serde(skip_serializing_if = "Option::is_none")]
    pub authorize: Option<String>,
    /// Где код меняют на токен и токен обновляют
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    /// Где взять код для экрана телевизора
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
    /// Где токен отзывают
    #[serde(skip_serializing_if = "Option::is_none")]
    pub revoke: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub scopes: Vec<String>,
    /// Открытый номер приложения. Нет — номер и секрет спросят у администратора
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client: Option<String>,
    /// Лишнее, чего сайт хочет в адресе входа
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub params: Vec<(String, String)>,
    /// Как сайт называет токен в ответе, если не `access_token`
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token_field: Option<String>,
}
impl Login {
    fn new(kind: LoginKind) -> Self {
        Self { kind, ..Self::default() }
    }
    /// Сайт пускает и без входа.
    pub fn none() -> Self {
        Self::new(LoginKind::None)
    }
    /// Имя и пароль. Плагину нужен [`login`](crate::Plugin::login).
    pub fn password() -> Self {
        Self::new(LoginKind::Password)
    }
    pub fn cookie() -> Self {
        Self::new(LoginKind::Cookie)
    }
    /// Ключ уходит как `Authorization: Bearer …`; иначе — [`Login::header`] или [`Login::query`].
    pub fn token(label: &str) -> Self {
        Self { label: Some(label.into()), ..Self::new(LoginKind::Token) }
    }
    /// OAuth 2 с PKCE. С [`Login::client`] администратору вводить нечего.
    pub fn oauth(authorize: &str, token: &str) -> Self {
        Self { authorize: Some(authorize.into()), token: Some(token.into()), ..Self::new(LoginKind::OAuth) }
    }

    /// Ключ — в своём заголовке: `X-Api-Key`.
    pub fn header(self, name: &str) -> Self {
        Self { header: Some(name.into()), ..self }
    }
    /// `Authorization: Token …` вместо `Bearer`.
    pub fn prefix(self, word: &str) -> Self {
        Self { prefix: Some(word.into()), ..self }
    }
    /// Ключ — в адресе: `?apikey=…`.
    pub fn query(self, name: &str) -> Self {
        Self { query: Some(name.into()), ..self }
    }
    pub fn label(self, text: &str) -> Self {
        Self { label: Some(text.into()), ..self }
    }
    pub fn note(self, text: &str) -> Self {
        Self { note: Some(text.into()), ..self }
    }
    pub fn hosts(self, hosts: &[&str]) -> Self {
        Self { hosts: hosts.iter().map(|h| h.to_string()).collect(), ..self }
    }

    pub fn scopes(self, scopes: &[&str]) -> Self {
        Self { scopes: scopes.iter().map(|s| s.to_string()).collect(), ..self }
    }
    pub fn client(self, id: &str) -> Self {
        Self { client: Some(id.into()), ..self }
    }
    /// Вход по коду с экрана: для телевизора и сайтов без обратного адреса.
    pub fn device(self, url: &str) -> Self {
        Self { device: Some(url.into()), ..self }
    }
    pub fn revoke(self, url: &str) -> Self {
        Self { revoke: Some(url.into()), ..self }
    }
    pub fn param(mut self, name: &str, value: &str) -> Self {
        self.params.push((name.into(), value.into()));
        self
    }
    pub fn token_field(self, name: &str) -> Self {
        Self { token_field: Some(name.into()), ..self }
    }

    /// Заголовок с ключом: имя строчными и значение целиком. В заголовке со своим именем ключ стоит один.
    #[doc(hidden)]
    pub fn pair(&self, key: &str) -> (String, String) {
        let word = self.prefix.as_deref().or(self.header.is_none().then_some("Bearer"));
        let name = self.header.as_deref().unwrap_or("authorization").to_lowercase();
        (name, word.map_or_else(|| key.to_string(), |w| format!("{w} {key}")))
    }
}

/// Под каким входом идёт вызов. Имя и пароль есть только в `login`: остальным вызовам они ни к чему.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Account {
    pub way: LoginKind,
    pub login: String,
    pub password: String,
    /// Одноразовый код: человек ввёл его, когда `login` ответил [`Error::code`](crate::Error::code)
    pub code: Option<String>,
    /// Вызов идёт от имени человека с его собственным входом или настройками
    pub own: bool,
}
