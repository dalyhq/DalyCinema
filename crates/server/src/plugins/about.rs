//! Описание плагина и его настройки: проверка того, что он рассказал о себе, и того, что ввёл администратор.

use std::{cmp::Ordering, collections::HashSet};

use dalycinema_indexers::hosts;
use dalycinema_plugin::{About, Can, Setting, SettingKind, Whose};
use serde_json::{Map, Value, json};

use super::account;
use crate::auth::merge;

const MAX_VALUE: usize = 4000;
const MAX_LONG: usize = 100_000;
/// Строк в списке
const MAX_LINES: usize = 500;
const MAX_README: usize = 50_000;
/// Чаще расписание не бывает
pub const EVERY: u32 = 5;
pub const SCREENSHOTS: usize = 4;

/// `home` — годятся ли адреса http: так бывает только в проверках.
pub fn check(a: &About, home: bool) -> Result<(), String> {
    let sure = |ok: bool, text: &str| if ok { Ok(()) } else { Err(format!("описание плагина: {text}")) };
    let slug = |s: &str| (2..=64).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    let line = |s: &str, max: usize| s.chars().count() <= max && !s.chars().any(char::is_control);
    sure(slug(&a.key), "ключ — от 2 до 64 латинских букв, цифр и дефисов")?;
    sure(!a.name.trim().is_empty() && line(&a.name, 80), "нужно название до 80 знаков")?;
    sure(!a.version.is_empty() && line(&a.version, 40), "нужна версия, например 1.0.0")?;
    sure(line(&a.author, 80) && a.description.chars().count() <= 1000, "слишком длинный автор или текст")?;
    let link = |h: &String| h.parse::<url::Url>().is_ok_and(|u| matches!(u.scheme(), "http" | "https"));
    sure(a.homepage.as_ref().is_none_or(link), "неверный адрес страницы плагина")?;
    let safe = |l: &String| l.len() <= 500 && l.parse::<url::Url>().is_ok_and(|u| u.scheme() == "https");
    sure([&a.links.site, &a.links.source, &a.links.support].into_iter().flatten().all(safe), "ссылки — только https")?;
    sure(a.screenshots.len() <= SCREENSHOTS, "снимков — не больше четырёх")?;
    sure(!a.provides.is_empty(), "не сказано, что он умеет")?;
    sure(a.hosts.len() <= 50, "слишком много адресов")?;
    if let Some(h) = a.hosts.iter().find(|h| !hosts::valid(h)) {
        return Err(format!("описание плагина: неверный или слишком широкий адрес «{h}»"));
    }
    sure(a.settings.len() <= 50, "слишком много настроек")?;
    let mut seen = HashSet::new();
    sure([&a.readme, &a.changelog].iter().all(|t| t.as_ref().is_none_or(|t| t.len() <= MAX_README)), "рассказ — до 50 КБ")?;
    sure(a.categories.len() <= 5 && a.categories.iter().all(|c| !c.trim().is_empty() && line(c, 40)), "до пяти разделов по 40 знаков")?;
    let roles = ["viewer", "finder", "downloader", "approver", "admin"];
    sure(a.roles.iter().all(|r| roles.contains(&r.as_str())), "роли — viewer, finder, downloader, approver и admin")?;
    let id = |s: &str| !s.is_empty() && s.len() <= 64 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b));
    let mut keys = HashSet::new();
    let ticks = a.schedule.iter().all(|t| id(&t.key) && keys.insert(&t.key) && !t.name.trim().is_empty() && line(&t.name, 80));
    sure(a.schedule.len() <= 10 && ticks, "у дел по расписанию разные ключи и есть названия")?;
    sure(a.schedule.iter().all(|t| t.every >= EVERY), "расписание — не чаще раза в пять минут")?;
    let has = |c: Can| a.provides.contains(&c);
    sure(has(Can::Schedule) != a.schedule.is_empty(), "умеет schedule — нужны дела по расписанию, и наоборот")?;
    sure(has(Can::Pages) == a.page.is_some(), "умеет pages — нужна страница, и наоборот")?;
    sure(a.page.as_ref().is_none_or(|p| !p.title.trim().is_empty() && line(&p.title, 60)), "нужно название страницы до 60 знаков")?;
    let template = |l: &String| l.contains("{id}") && link(&l.replace("{id}", "1"));
    sure(a.link.as_ref().is_none_or(template), "ссылка на тайтл — адрес с {id}")?;
    sure(a.license.as_ref().is_none_or(|l| line(l, 300)), "слишком длинные условия данных")?;
    for s in &a.settings {
        let name = !s.key.is_empty() && s.key.len() <= 64 && s.key.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b));
        sure(name && seen.insert(&s.key), "ключи настроек — разные, латиницей")?;
        sure(line(&s.label, 200), "слишком длинная подпись настройки")?;
        sure((s.kind == SettingKind::Choice) != s.options.is_empty(), "варианты бывают только у выбора, и там они обязательны")?;
        sure(!s.many || s.kind == SettingKind::Choice, "несколько значений бывает только у выбора")?;
        let bounds = s.min.is_none() && s.max.is_none() && s.step.is_none();
        sure(bounds || s.kind == SettingKind::Number, "пределы бывают только у числа")?;
        sure(s.min.zip(s.max).is_none_or(|(a, b)| a <= b), "нижний предел больше верхнего")?;
        let other = |w: &dalycinema_plugin::When| w.key != s.key && a.settings.iter().any(|x| x.key == w.key);
        sure(s.when.as_ref().is_none_or(other), "условие ссылается на настройку, которой нет")?;
        sure(s.default.is_none() || s.kind != SettingKind::Secret, "у секрета не бывает значения по умолчанию")?;
        if let Some(d) = &s.default {
            value(s, d).map_err(|e| format!("описание плагина: {e}"))?;
        }
    }
    sure(account::check_personal(a), "условие личной настройки — тоже личная настройка")?;
    account::check(a, home)
}

/// Описание целиком: чего плагин не сказал — null или пусто.
pub fn whole(a: &About) -> Value {
    let mut v = json!({
        "homepage": null, "icon": null, "changelog": null, "readme": null, "page": null, "link": null, "license": null,
        "categories": [], "access": [], "roles": [], "schedule": [], "screenshots": [], "signIn": null,
    });
    merge(&mut v, json!(a));
    if a.links.site.is_none() {
        v["links"]["site"] = json!(a.homepage.as_ref().filter(|h| h.starts_with("https://")));
    }
    v
}

/// Своё у каждого. У плагина с хозяином — всё: кроме него, настраивать некому. Общий плагин личное называет сам, а собранный
/// по прежнему договору этого не умел: у источника это вход на сайт — секреты, их условие и то, что от него зависит.
pub fn personalize(a: &mut About, abi: u32, owned: bool) {
    if owned {
        a.settings.iter_mut().for_each(|s| s.personal = true);
        if let Some(s) = &mut a.sign_in {
            s.whose = Whose::Own;
        }
        return;
    }
    if abi >= 3 || !a.provides.contains(&Can::Indexer) || !a.settings.iter().any(|s| s.kind == SettingKind::Secret) {
        return;
    }
    const NAMES: [&str; 9] = ["username", "user", "login", "email", "nick", "user_agent", "useragent", "user-agent", "ua"];
    let named = |s: &Setting| s.kind == SettingKind::Text && NAMES.contains(&s.key.to_lowercase().as_str());
    let mut mine: HashSet<String> =
        a.settings.iter().filter(|s| s.kind == SettingKind::Secret || named(s)).map(|s| s.key.clone()).collect();
    loop {
        let was = mine.len();
        for s in &a.settings {
            let Some(w) = &s.when else { continue };
            if mine.contains(&s.key) {
                mine.insert(w.key.clone());
            } else if mine.contains(&w.key) {
                mine.insert(s.key.clone());
            }
        }
        if mine.len() == was {
            break;
        }
    }
    a.settings.iter_mut().for_each(|s| s.personal = mine.contains(&s.key));
}

/// Видна ли настройка при таких значениях остальных.
pub fn shown(a: &About, values: &Map<String, Value>, s: &Setting) -> bool {
    let Some(w) = &s.when else { return true };
    let now = |x: &Setting| {
        values.get(&w.key).cloned().or_else(|| x.default.clone()).unwrap_or(match x.kind {
            SettingKind::Switch => Value::Bool(false),
            _ => Value::Null,
        })
    };
    a.settings.iter().find(|x| x.key == w.key).is_some_and(|x| now(x) == w.is)
}

/// Значение настройки по её виду. `None` — убрать.
pub fn value(s: &Setting, v: &Value) -> Result<Option<Value>, String> {
    let wrong = |what: &str| Err(format!("«{}»: нужно {what}", s.label));
    if v.is_null() || v.as_str().is_some_and(|t| t.trim().is_empty()) {
        return Ok(None);
    }
    let lines = |v: &Value| -> Option<Vec<String>> {
        let list = match v {
            Value::Array(l) => l.iter().map(|x| x.as_str().map(|x| x.trim().to_string())).collect::<Option<Vec<_>>>()?,
            // Поле ввода отдаёт список и текстом
            Value::String(t) => t.lines().map(|l| l.trim().to_string()).collect(),
            _ => return None,
        };
        let list: Vec<String> = list.into_iter().filter(|l| !l.is_empty()).collect();
        (list.len() <= MAX_LINES && list.iter().all(|l| l.len() <= MAX_VALUE)).then_some(list)
    };
    let known = |t: &str| s.options.iter().any(|o| o.value == t);
    match (s.kind, v) {
        (SettingKind::Text | SettingKind::Secret, Value::String(t)) if t.len() <= MAX_VALUE => Ok(Some(t.trim().into())),
        (SettingKind::Text | SettingKind::Secret, _) => wrong("текст не длиннее 4000 знаков"),
        (SettingKind::TextLong, Value::String(t)) if t.len() <= MAX_LONG => Ok(Some(t.trim_end().into())),
        (SettingKind::TextLong, _) => wrong("текст не длиннее 100 КБ"),
        (SettingKind::List, v) => match lines(v) {
            Some(list) => Ok((!list.is_empty()).then(|| list.into())),
            None => wrong("список: не больше 500 строк по 4000 знаков"),
        },
        (SettingKind::Number, _) => {
            let n: Option<serde_json::Number> = match v {
                Value::Number(n) => Some(n.clone()),
                // Поле ввода в браузере отдаёт и число строкой
                Value::String(t) => t.trim().parse().ok(),
                _ => None,
            };
            let Some(n) = n else { return wrong("число") };
            let x = n.as_f64().unwrap_or(f64::NAN);
            match (s.min, s.max) {
                (Some(a), _) if x < a => wrong(&format!("число не меньше {a}")),
                (_, Some(b)) if x > b => wrong(&format!("число не больше {b}")),
                _ => Ok(Some(n.into())),
            }
        }
        (SettingKind::Switch, Value::Bool(_)) => Ok(Some(v.clone())),
        (SettingKind::Switch, _) => wrong("да или нет"),
        (SettingKind::Choice, Value::Array(l)) if s.many => {
            let all = l.iter().all(|x| x.as_str().is_some_and(known));
            if all { Ok((!l.is_empty()).then(|| v.clone())) } else { wrong("значения из предложенных") }
        }
        (SettingKind::Choice, Value::String(t)) if !s.many && known(t) => Ok(Some(v.clone())),
        (SettingKind::Choice, _) if s.many => wrong("список из предложенных значений"),
        (SettingKind::Choice, _) => wrong("одно из предложенных значений"),
    }
}

/// Прежние значения, которые новой версии плагина ещё подходят.
pub fn keep(about: &About, old: Map<String, Value>, secret: bool) -> Map<String, Value> {
    let fits = |k: &String, v: &Value| {
        about.settings.iter().any(|s| s.key == *k && (s.kind == SettingKind::Secret) == secret && matches!(value(s, v), Ok(Some(_))))
    };
    old.into_iter().filter(|(k, v)| fits(k, v)).collect()
}

/// Версии по числам: 1.10 новее 1.9, а 1.0.0-beta старше 1.0.0.
pub fn compare(a: &str, b: &str) -> Ordering {
    let split = |v: &str| {
        let v = v.trim_start_matches('v').split('+').next().unwrap_or_default().to_string();
        let (main, pre) = v.split_once('-').map_or((v.clone(), None), |(m, p)| (m.to_string(), Some(p.to_string())));
        let mut main: Vec<u64> = main.split('.').map(|n| n.parse().unwrap_or(0)).collect();
        while main.last() == Some(&0) {
            main.pop();
        }
        let pre = pre.map(|p| p.split('.').map(|n| (n.parse::<u64>().unwrap_or(u64::MAX), n.to_string())).collect::<Vec<_>>());
        (main, pre.is_none(), pre)
    };
    split(a).cmp(&split(b))
}

#[cfg(test)]
mod tests {
    use dalycinema_plugin::{Audience, Login};
    use serde_json::json;

    use super::*;

    fn about() -> About {
        About::new("demo-films", "Демо", "1.0.0").provides(&[Can::Indexer]).hosts(&["films.example"])
    }

    #[test]
    fn descriptions_are_checked() {
        let bad = |a: About| check(&a, false).unwrap_err();
        assert!(check(&about(), false).is_ok());
        assert!(bad(About { key: "Демо".into(), ..about() }).contains("ключ"));
        assert!(bad(About { provides: vec![], ..about() }).contains("умеет"));
        assert!(bad(about().hosts(&["*"])).contains("«*»"));
        assert!(bad(about().homepage("javascript:alert(1)")).contains("страницы"));
        assert!(bad(about().setting(Setting::text("a", "А")).setting(Setting::text("a", "Б"))).contains("разные"));
        assert!(bad(about().setting(Setting::secret("a", "А").default("x"))).contains("секрета"));
        assert!(bad(about().setting(Setting::choice("a", "А", &[("1", "один")]).default("2"))).contains("предложенных"));
    }

    #[test]
    fn old_sources_open_their_sign_in_to_people() {
        let old = about()
            .setting(Setting::choice("mirror", "Зеркало", &[("a", "А"), ("b", "Б")]))
            .setting(Setting::choice("auth", "Вход", &[("password", "Пароль"), ("cookie", "Cookie")]).default("password"))
            .setting(Setting::text("username", "Имя").when("auth", "password"))
            .setting(Setting::secret("password", "Пароль").when("auth", "password"))
            .setting(Setting::secret("cookie", "Cookie").when("auth", "cookie"))
            .setting(Setting::text("agent", "Браузер").when("auth", "cookie"));
        let mine = |a: &About| a.settings.iter().filter(|s| s.personal).map(|s| s.key.clone()).collect::<Vec<_>>();
        let with = |mut a: About, abi, owned| {
            personalize(&mut a, abi, owned);
            a
        };
        let now = with(old.clone(), 2, false);
        assert_eq!(mine(&now), ["auth", "username", "password", "cookie", "agent"]);
        assert_eq!(check(&now, false), Ok(()));
        // Новый договор называет личное сам, а ключ плагина без поиска — дело администратора
        assert!(mine(&with(old.clone(), 3, false)).is_empty());
        assert!(mine(&with(old.clone().provides(&[Can::Events]), 2, false)).is_empty() || old.provides.contains(&Can::Indexer));
        assert_eq!(mine(&with(old, 3, true)).len(), 6);
    }

    #[test]
    fn values_follow_their_kind() {
        let number = Setting::number("n", "Число");
        assert_eq!(value(&number, &json!("12")), Ok(Some(json!(12))));
        assert_eq!(value(&number, &json!("")), Ok(None));
        assert!(value(&number, &json!("много")).is_err() && value(&Setting::switch("s", "Да"), &json!("true")).is_err());
        let a = about().setting(number).setting(Setting::secret("key", "Ключ"));
        let old = json!({"n": 5, "gone": 1, "key": "x"}).as_object().unwrap().clone();
        assert_eq!(Value::from(keep(&a, old.clone(), false)), json!({"n": 5}));
        assert_eq!(Value::from(keep(&a, old, true)), json!({"key": "x"}));
    }

    #[test]
    fn second_contract_is_checked() {
        let bad = |a: About| check(&a, false).unwrap_err();
        let full = about()
            .provides(&[Can::Schedule, Can::Pages, Can::Metadata])
            .every(5, "sync", "Сверка")
            .page("Полка", Audience::Everyone)
            .link("https://films.example/{id}")
            .setting(Setting::choice("where", "Где", &[("a", "А"), ("b", "Б")]).many().group("Поиск"))
            .setting(Setting::list("names", "Имена").when("on", true))
            .setting(Setting::switch("on", "Имена"));
        assert_eq!(check(&full, false), Ok(()));
        assert!(bad(about().every(5, "a", "А")).contains("schedule"));
        assert!(bad(about().provides(&[Can::Schedule]).every(1, "a", "А")).contains("пять минут"));
        assert!(bad(about().provides(&[Can::Pages])).contains("нужна страница"));
        assert!(bad(about().roles(&["root"])).contains("роли"));
        assert!(bad(about().link("https://films.example/")).contains("{id}"));
        assert!(bad(about().link("javascript:{id}")).contains("{id}"));
        assert!(bad(about().setting(Setting::text("a", "А").when("b", 1))).contains("условие"));
        assert!(bad(about().setting(Setting::text("a", "А").many())).contains("только у выбора"));

        let of = |key: &str| full.settings.iter().find(|s| s.key == key).unwrap();
        assert_eq!(value(of("names"), &json!("один\n\n два ")), Ok(Some(json!(["один", "два"]))));
        assert_eq!(value(of("names"), &json!([])), Ok(None));
        assert!(value(of("names"), &json!([1])).is_err());
        assert_eq!(value(of("where"), &json!(["a", "b"])), Ok(Some(json!(["a", "b"]))));
        assert!(value(of("where"), &json!(["c"])).is_err() && value(of("where"), &json!("a")).is_err());
        let n = Setting::number("n", "Число").between(1.0, 9.0);
        assert!(value(&n, &json!(0)).unwrap_err().contains("не меньше 1") && value(&n, &json!("10")).unwrap_err().contains("не больше 9"));
        let shows = |v: Value| shown(&full, v.as_object().unwrap(), of("names"));
        assert!(shows(json!({"on": true})) && !shows(json!({"on": false})) && !shows(json!({})) && shown(&full, &Map::new(), of("on")));
    }

    #[test]
    fn ways_to_sign_in_are_checked() {
        let bad = |a: About| check(&a, false).unwrap_err();
        let oauth = || Login::oauth("https://films.example/authorize", "https://films.example/token");
        let full = about()
            .login(oauth().scopes(&["search"]).client("id").param("access_type", "offline"))
            .login(Login::password())
            .login(Login::cookie())
            .login(Login::token("Ключ").header("X-Api-Key"))
            .setting(Setting::secret("own", "Своё").personal());
        assert_eq!(check(&full, false), Ok(()));
        assert!(bad(about().login(Login::cookie()).login(Login::cookie())).contains("один раз"));
        assert!(bad(about().login(Login::oauth("https://films.example/a", "https://evil.example/t"))).contains("из hosts"));
        let plain = about().login(Login::oauth("http://films.example/a", "http://films.example/t"));
        assert!(bad(plain.clone()).contains("https") && check(&plain, true).is_ok());
        assert!(bad(about().login(Login::token("К").hosts(&["other.example"]))).contains("из hosts"));
        assert!(bad(about().login(Login::token("К").header("Cookie"))).contains("заголовок"));
        assert!(bad(about().login(oauth().param("state", "1"))).contains("распоряжается"));
        assert!(bad(about().login(Login::password().client("x"))).contains("только у OAuth"));
        assert!(bad(about().own_accounts()).contains("от одного"));
        let mixed = about().setting(Setting::switch("a", "А")).setting(Setting::text("b", "Б").personal().when("a", true));
        assert!(bad(mixed).contains("личная"));
    }

    #[test]
    fn versions() {
        for (old, new) in [("1.9", "1.10"), ("1.0.0-beta", "1.0.0"), ("1.0.0-beta.2", "1.0.0-beta.10"), ("0.9.9", "v1"), ("1.0", "1.0.1")] {
            assert_eq!(compare(old, new), Ordering::Less, "{old} {new}");
        }
        assert_eq!(compare("1.0", "1.0.0+build"), Ordering::Equal);
    }
}
