//! Перенос настроек: сервер, профили качества, источники и наборы доступа одним файлом, без секретов.
//!
//! Всё сопоставляется по названию: номера строк на другом сервере другие. Импорт сперва проверяет файл целиком
//! и только потом что-то меняет; с `?dry=true` он на проверке и останавливается.

use std::sync::LazyLock;

use axum::{
    Json, Router,
    extract::{Query, State},
    http::{HeaderMap, HeaderName, HeaderValue, header},
    response::IntoResponse,
    routing::{get, post},
};
use chrono::Utc;
use regex::{Captures, Regex};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{
    admin,
    follow::{self, Profile},
    invites::{self, Preset, PresetBody},
    releases::{self, Indexer, IndexerBody},
};
use crate::{
    AppState,
    audit::{self, Change, diff},
    auth::{Admin, User},
    error::{AppError, AppResult, Body, bad, field},
    logs,
    say::{Lang, lang},
};

pub fn routes() -> Router<AppState> {
    Router::new().route("/api/admin/settings/export", get(export)).route("/api/admin/settings/import", post(import))
}

const FORMAT: &str = "dalycinema-settings";

#[derive(Serialize, Deserialize)]
struct File {
    format: String,
    version: u32,
    #[serde(default)]
    settings: Value,
    #[serde(default)]
    profiles: Vec<Value>,
    #[serde(default)]
    sources: Vec<SourceFile>,
    #[serde(default)]
    presets: Vec<PresetFile>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SourceFile {
    name: String,
    kind: String,
    url: String,
    config: Value,
    enabled: bool,
    priority: i32,
    /// Нет в файлах, выгруженных до появления агента
    #[serde(default, skip_serializing_if = "Option::is_none")]
    via_agent: Option<bool>,
    /// Что вырезано и что надо ввести заново
    #[serde(default)]
    needs: Vec<String>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PresetFile {
    name: String,
    roles: Vec<String>,
    /// Медиатеки по названиям; null — все
    libraries: Option<Vec<String>>,
    max_age: Option<i32>,
    limits: Value,
}

// ─── Секреты прочь ───

static PAIR: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"(^|[?&])([^=&?#/]+)=([^&#]*)").ok());

/// Подстановка вида `{apiKey}` секретом не является: само значение лежит отдельно.
fn literal(name: &str, value: &str) -> bool {
    !value.is_empty() && !value.contains('{') && (audit::secret(name) || logs::clean(value) != value)
}
/// Убирает секреты из адреса или тела формы. Возвращает, было ли что убирать.
fn strip(text: &mut String) -> bool {
    let before = text.clone();
    if let Some(p) = &*PAIR {
        let cut = |c: &Captures| if literal(&c[2], &c[3]) { format!("{}{}=", &c[1], &c[2]) } else { c[0].to_string() };
        *text = p.replace_all(text, cut).into_owned();
    }
    if let Some((scheme, rest)) = text.clone().split_once("://") {
        let (path, query) = rest.split_once('?').map_or((rest, None), |(p, q)| (p, Some(q)));
        let mut parts: Vec<String> = path.split('/').map(str::to_string).collect();
        if let Some((_, host)) = parts[0].clone().split_once('@') {
            parts[0] = host.into();
        }
        for p in parts.iter_mut().skip(1).filter(|p| literal("", p)) {
            p.clear();
        }
        *text = format!("{scheme}://{}{}", parts.join("/"), query.map(|q| format!("?{q}")).unwrap_or_default());
    }
    *text != before
}
fn strip_json(v: &mut Value) -> bool {
    match v {
        Value::Object(o) => {
            let mut cut = false;
            for (k, v) in o {
                match v {
                    Value::String(s) if literal(k, s) => {
                        s.clear();
                        cut = true;
                    }
                    v => cut |= strip_json(v),
                }
            }
            cut
        }
        Value::Array(a) => a.iter_mut().map(strip_json).fold(false, |a, b| a | b),
        Value::String(s) if s.contains("://") => strip(s),
        _ => false,
    }
}
/// Правила разбора — без секретов в заголовках, в форме входа и в теле запроса. Селекторы не трогаем: в них бывает что угодно.
fn strip_config(config: &mut Value) -> bool {
    let mut cut = false;
    for part in ["headers", "auth"] {
        cut |= config.get_mut(part).is_some_and(strip_json);
    }
    if let Some(Value::String(body)) = config.get_mut("body") {
        cut |= match serde_json::from_str::<Value>(body) {
            Ok(mut v) => {
                let cut = strip_json(&mut v);
                if cut {
                    *body = v.to_string();
                }
                cut
            }
            Err(_) => strip(body),
        };
    }
    cut
}

// ─── Выгрузка ───

async fn libraries(st: &AppState) -> sqlx::Result<Vec<(Uuid, String)>> {
    sqlx::query_as("SELECT id, name FROM libraries").fetch_all(&st.db).await
}
fn preset_file(p: &Preset, all: &[(Uuid, String)]) -> PresetFile {
    let named = |ids: &Vec<Uuid>| all.iter().filter(|l| ids.contains(&l.0)).map(|l| l.1.clone()).collect();
    PresetFile {
        name: p.name.clone(),
        roles: p.roles.clone(),
        libraries: p.library_ids.as_ref().map(named),
        max_age: p.max_age,
        limits: json!(p.limits),
    }
}
fn profile_file(p: &Profile) -> Value {
    let mut v = p.json();
    if let Value::Object(o) = &mut v {
        o.remove("id");
    }
    v
}
fn source_file(st: &AppState, i: &Indexer) -> SourceFile {
    let v = i.json(st);
    let (mut url, mut config) = (v["url"].as_str().unwrap_or_default().to_string(), v["config"].clone());
    let mut needs: Vec<String> = [("hasKey", "apiKey"), ("hasCookie", "cookie"), ("hasLogin", "login")]
        .iter()
        .filter(|(has, _)| v[has] == true)
        .map(|n| n.1.into())
        .collect();
    if strip(&mut url) {
        needs.push("url".into());
    }
    if strip_config(&mut config) {
        needs.push("config".into());
    }
    let text = |k: &str| v[k].as_str().unwrap_or_default().to_string();
    SourceFile {
        name: text("name"),
        kind: text("kind"),
        url,
        config,
        enabled: v["enabled"] == true,
        priority: v["priority"].as_i64().unwrap_or(25) as i32,
        via_agent: v["viaAgent"].as_bool(),
        needs,
    }
}

async fn export(State(st): State<AppState>, Admin(me): Admin) -> AppResult<impl IntoResponse> {
    let all = libraries(&st).await?;
    let file = File {
        format: FORMAT.into(),
        version: 1,
        settings: admin::portable(&st.settings().await?),
        // Профили качества и источники — часть модуля загрузок
        profiles: if st.config.downloads { follow::all_profiles(&st).await?.iter().map(profile_file).collect() } else { vec![] },
        sources: if st.config.downloads {
            releases::own_indexers(&st).await?.iter().map(|i| source_file(&st, i)).collect()
        } else {
            vec![]
        },
        presets: invites::all_presets(&st).await?.iter().map(|p| preset_file(p, &all)).collect(),
    };
    audit::write(&st.db, &me, "settings.export", None, None, vec![]).await;
    let name = format!("attachment; filename=\"dalycinema-settings-{}.json\"", Utc::now().format("%Y-%m-%d"));
    let headers: [(HeaderName, HeaderValue); 1] =
        [(header::CONTENT_DISPOSITION, HeaderValue::try_from(name).map_err(anyhow::Error::from)?)];
    Ok((headers, Json(file)))
}

// ─── Загрузка ───

#[derive(Serialize)]
struct Item {
    kind: &'static str,
    name: String,
    action: &'static str,
    text: Option<String>,
}
#[derive(Deserialize)]
struct Dry {
    #[serde(default)]
    dry: bool,
}

struct Words(Lang);
impl Words {
    fn changes(&self, all: &[Change]) -> String {
        let show = |v: &Value| match v {
            Value::Null => "—".to_string(),
            Value::String(s) => s.clone(),
            v => v.to_string(),
        };
        let one = |c: &Change| if c.is_hidden() { c.field.clone() } else { format!("{}: {} → {}", c.field, show(&c.from), show(&c.to)) };
        all.iter().map(one).collect::<Vec<_>>().join(", ")
    }
    fn needs(&self, needs: &[String]) -> Option<String> {
        let name = |n: &String| match n.as_str() {
            "apiKey" => self.0.say("transfer.secret.apiKey").into(),
            "login" => self.0.say("transfer.secret.login").into(),
            "url" => self.0.say("transfer.secret.url").into(),
            "config" => self.0.say("transfer.secret.config").into(),
            n => n.to_string(),
        };
        let list = needs.iter().map(name).collect::<Vec<_>>().join(", ");
        (!needs.is_empty()).then(|| self.0.fill("transfer.needs", &[("list", &list)]))
    }
}

/// Имя раздела и записи в файле — чтобы по ошибке было видно, что поправить.
fn at(what: &str, name: &str, e: AppError) -> AppError {
    field(what, format!("«{name}»: {e}"))
}
fn same(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

async fn import(
    State(st): State<AppState>,
    Admin(me): Admin,
    Query(q): Query<Dry>,
    h: HeaderMap,
    Body(file): Body<File>,
) -> AppResult<Json<Value>> {
    if file.format != FORMAT {
        return Err(bad("это не файл настроек DalyCinema"));
    }
    if file.version != 1 {
        return Err(bad("файл сделан более новой версией: сначала обновите сервер"));
    }
    let words = Words(lang(&h));
    let mut plan = Vec::new();
    let settings = plan_settings(&st, &file, &words, &mut plan).await?;
    let profiles = plan_profiles(&st, &file, &words, &mut plan).await?;
    let sources = plan_sources(&st, &file, &words, &mut plan).await?;
    let presets = plan_presets(&st, &file, &words, &mut plan).await?;
    if !q.dry {
        apply(&st, &me, settings, profiles, sources, presets).await?;
        let done: Vec<Change> = plan.iter().filter(|p| p.action != "skip").map(|p| Change::new(p.kind, Value::Null, &p.name)).collect();
        audit::write(&st.db, &me, "settings.import", None, None, done).await;
    }
    Ok(Json(json!({"changes": plan})))
}

async fn plan_settings(st: &AppState, file: &File, words: &Words, plan: &mut Vec<Item>) -> AppResult<Option<Value>> {
    let Value::Object(given) = &file.settings else {
        return if file.settings.is_null() {
            Ok(None)
        } else {
            Err(field("settings", "настройки — это набор полей"))
        };
    };
    let was = admin::portable(&st.settings().await?);
    // Поля другой версии и ключи, если их вписали руками, не переносим
    let patch: Value = given
        .iter()
        .filter(|(k, _)| was.get(k.as_str()).is_some())
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect::<serde_json::Map<_, _>>()
        .into();
    let now = admin::portable(&admin::settled(st, patch.clone()).await?);
    let changes = diff(&was, &now, &[]);
    for c in &changes {
        plan.push(Item { kind: "settings", name: c.field.clone(), action: "change", text: Some(words.changes(std::slice::from_ref(c))) });
    }
    Ok((!changes.is_empty()).then_some(patch))
}

async fn plan_profiles(st: &AppState, file: &File, words: &Words, plan: &mut Vec<Item>) -> AppResult<Vec<(Profile, Value)>> {
    if !st.config.downloads {
        return Ok(vec![]);
    }
    let all = follow::all_profiles(st).await?;
    let mut todo = Vec::new();
    for given in &file.profiles {
        let name = given["name"].as_str().unwrap_or_default().trim().to_string();
        let old = all.iter().find(|p| same(&p.name, &name)).cloned();
        let mut body = given.clone();
        if let Value::Object(o) = &mut body {
            o.remove("id");
            // Основным профиль назначают, а «не основным» он становится сам
            if o.get("isDefault") != Some(&Value::Bool(true)) {
                o.remove("isDefault");
            }
            // Название уже совпало; различие в регистре — не повод переименовывать
            if let Some(p) = &old {
                o.insert("name".into(), p.name.clone().into());
            }
        }
        let was = old.as_ref().map(profile_file);
        let next =
            follow::checked_profile(old.clone().unwrap_or_else(follow::new_profile), body.clone()).map_err(|e| at("profiles", &name, e))?;
        let now = profile_file(&next);
        let changes = was.map(|w| diff(&w, &now, &[]));
        plan.push(item(words, "profile", &name, changes.as_deref(), None));
        if changes.is_none_or(|c| !c.is_empty()) {
            todo.push((old.unwrap_or_else(follow::new_profile), body));
        }
    }
    Ok(todo)
}

fn item(words: &Words, kind: &'static str, name: &str, changes: Option<&[Change]>, note: Option<String>) -> Item {
    let (action, text) = match changes {
        None => ("add", note),
        Some([]) => ("skip", Some(words.0.say("transfer.same").into())),
        Some(c) => ("change", Some(words.changes(c))),
    };
    Item { kind, name: name.into(), action, text }
}

async fn plan_sources(st: &AppState, file: &File, words: &Words, plan: &mut Vec<Item>) -> AppResult<Vec<(Indexer, IndexerBody)>> {
    if !st.config.downloads {
        return Ok(vec![]);
    }
    let all = releases::own_indexers(st).await?;
    let mut todo = Vec::new();
    for s in &file.sources {
        let old = all.iter().find(|i| same(i.name(), &s.name)).cloned();
        let cut = |what: &str| s.needs.iter().any(|n| n == what);
        let mut body = json!({"name": s.name, "kind": s.kind, "url": s.url, "config": s.config, "enabled": s.enabled, "priority": s.priority, "viaAgent": s.via_agent});
        let was = old.as_ref().map(|i| source_file(st, i));
        if let Value::Object(o) = &mut body {
            if let Some(i) = &old {
                o.insert("name".into(), i.name().into());
            } else if !s.needs.is_empty() {
                o.insert("enabled".into(), false.into());
            }
            // Здесь секрет ещё не ввели: файл не должен включить источник, который без него не ответит
            if was.as_ref().is_some_and(|w| s.needs.iter().any(|n| !w.needs.contains(n))) {
                o.remove("enabled");
            }
            // Из этого вырезали секрет. У здешнего источника он на месте: не портим
            for what in ["url", "config"] {
                if old.is_some() && cut(what) {
                    o.remove(what);
                }
            }
        }
        let body: IndexerBody = serde_json::from_value(body).map_err(|e| at("sources", &s.name, bad(e.to_string())))?;
        let mut next = old.clone().unwrap_or_else(releases::blank);
        body.clone().apply(st, &mut next).map_err(|e| at("sources", &s.name, e))?;
        releases::check(st, &next).map_err(|e| at("sources", &s.name, e))?;
        let now = source_file(st, &next);
        let changes = was.map(|w| diff(&json!(w), &json!(now), &["config"]));
        plan.push(item(words, "source", &s.name, changes.as_deref(), words.needs(&s.needs)));
        if changes.is_none_or(|c| !c.is_empty()) {
            todo.push((old.unwrap_or_else(releases::blank), body));
        }
    }
    Ok(todo)
}

async fn plan_presets(st: &AppState, file: &File, words: &Words, plan: &mut Vec<Item>) -> AppResult<Vec<(Preset, PresetBody)>> {
    let (all, shelves) = (invites::all_presets(st).await?, libraries(st).await?);
    let mut todo = Vec::new();
    for p in &file.presets {
        let old = all.iter().find(|o| same(&o.name, &p.name)).cloned();
        let mut missing = Vec::new();
        let library_ids = p.libraries.as_ref().map(|names| {
            let find = |n: &String| {
                let id = shelves.iter().find(|l| same(&l.1, n)).map(|l| l.0);
                if id.is_none() {
                    missing.push(n.clone());
                }
                id
            };
            names.iter().filter_map(find).collect::<Vec<_>>()
        });
        let body = PresetBody {
            name: Some(old.as_ref().map_or_else(|| p.name.clone(), |o| o.name.clone())),
            roles: Some(p.roles.clone()),
            library_ids: Some(library_ids),
            max_age: Some(p.max_age),
            limits: Some(p.limits.clone()),
        };
        let from = old.clone().unwrap_or_else(Preset::blank);
        let next = invites::checked_preset(st, from.clone(), body.clone()).await.map_err(|e| at("presets", &p.name, e))?;
        let shown = |p: &Preset| json!(preset_file(p, &shelves));
        let changes = old.as_ref().map(|o| diff(&shown(o), &shown(&next), &[]));
        let mut line = item(words, "preset", &p.name, changes.as_deref(), None);
        if !missing.is_empty() {
            let note = words.0.fill("transfer.noLibraries", &[("list", &missing.join(", "))]);
            line.text = Some(line.text.filter(|_| line.action == "change").map_or_else(|| note.clone(), |t| format!("{t}; {note}")));
        }
        plan.push(line);
        if changes.is_none_or(|c| !c.is_empty()) {
            todo.push((from, body));
        }
    }
    Ok(todo)
}

async fn apply(
    st: &AppState,
    me: &User,
    settings: Option<Value>,
    profiles: Vec<(Profile, Value)>,
    sources: Vec<(Indexer, IndexerBody)>,
    presets: Vec<(Preset, PresetBody)>,
) -> AppResult<()> {
    if let Some(patch) = settings {
        admin::save_settings(st, patch).await?;
    }
    for (p, body) in profiles {
        drop(follow::save_profile(st, p, body).await?);
    }
    for (mut i, body) in sources {
        body.apply(st, &mut i)?;
        drop(releases::save(st, &i).await?);
    }
    for (p, body) in presets {
        invites::save_preset(st, me, p, body).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_do_not_leave_with_the_settings() {
        let cut = |s: &str| {
            let mut s = s.to_string();
            let was = strip(&mut s);
            (s, was)
        };
        assert_eq!(
            cut("https://a.example/api?t=search&q={query}&apikey=abc"),
            ("https://a.example/api?t=search&q={query}&apikey=".into(), true)
        );
        assert!(!cut("https://a.example/api?q={query}&apikey={apiKey}").1);
        assert_eq!(cut("https://ada:word@a.example/rss").0, "https://a.example/rss");
        assert_eq!(cut("https://a.example/feed/0a1b2c3d4e5f60718293a4b5c6d7e8f9/new").0, "https://a.example/feed//new");
        assert_eq!(cut("q={query}&passkey=zz").0, "q={query}&passkey=");
        let mut c = json!({"rows": "tr.token", "headers": {"Authorization": "Bearer x", "Accept": "text/html"}, "auth": {"url": "https://a.example/login", "fields": {"user": "{username}", "password": "word"}},
            "body": "{\"q\":\"{query}\",\"token\":\"zz\"}"});
        assert!(strip_config(&mut c));
        assert_eq!(c["headers"], json!({"Authorization": "", "Accept": "text/html"}));
        assert_eq!((c["auth"]["fields"]["password"].as_str(), c["auth"]["fields"]["user"].as_str()), (Some(""), Some("{username}")));
        assert!(!c["body"].as_str().unwrap().contains("zz") && c["rows"] == "tr.token");
        assert!(!strip_config(&mut json!({"headers": {"Accept": "a"}, "body": "q={query}"})));
    }
}
