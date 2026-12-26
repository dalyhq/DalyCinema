//! «Попробовать»: один вызов одной возможности, и видно, что ушло плагину и что он ответил.

use std::time::Instant;

use chrono::{SecondsFormat, Utc};
use dalycinema_plugin::{
    Can, Code, EpisodeCtx, Error, Event, MetaQuery, Query, Result, SubQuery, TitleCtx, Visit, Watched, fail, wire::Call,
};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{Plugin, broken, call, titles, wake};
use crate::AppState;

/// Ответ больше этого на экране всё равно не прочесть
const SHOWN: usize = 20_000;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Ask {
    ability: Can,
    q: Option<String>,
    title_id: Option<Uuid>,
    #[serde(default)]
    path: String,
}

/// Тайтл для пробы: выбранный или последний добавленный, у которого есть файл.
async fn title(st: &AppState, id: Option<Uuid>, series: bool) -> Result<TitleCtx> {
    let found: Option<(Uuid, Option<Uuid>)> = sqlx::query_as(
        "SELECT t.id, (SELECT e.id FROM episodes e JOIN file_episodes fe ON fe.episode_id = e.id WHERE e.title_id = t.id ORDER BY e.season, e.number LIMIT 1)
         FROM titles t WHERE t.id = $1 OR $1 IS NULL AND EXISTS (SELECT 1 FROM files f WHERE f.title_id = t.id AND NOT f.missing) ORDER BY t.added_at DESC LIMIT 1",
    )
    .bind(id)
    .fetch_optional(&st.db)
    .await
    .map_err(broken)?;
    let Some((id, episode)) = found else {
        return fail("на сервере ещё нет ни одного тайтла: пробовать не на чем");
    };
    let title = titles::one(&st.db, id, episode.filter(|_| series)).await.map_err(broken)?;
    title.ok_or_else(|| Error::new("такого тайтла нет"))
}
async fn asked(st: &AppState, p: &Plugin, a: &Ask) -> Result<Call> {
    let word = a.q.as_deref().map(str::trim).filter(|q| !q.is_empty()).unwrap_or("film").to_string();
    let now = Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true);
    Ok(match a.ability {
        Can::Indexer => Call::Search(Query { words: vec![word.trim().to_string()], ..Query::default() }),
        Can::Subtitles => Call::FindSubtitles(SubQuery { title: word.clone(), file: format!("{word}.mkv"), ..SubQuery::default() }),
        Can::Metadata => {
            let lang = st.settings().await.map_err(broken)?.metadata_lang.clone();
            Call::Find(MetaQuery { kind: "movie".into(), title: word, lang, ..MetaQuery::default() })
        }
        Can::Shelves => Call::Shelves,
        Can::Events => Call::Event(Event {
            kind: "test".into(),
            title: "DalyCinema".into(),
            text: "Проверка связи".into(),
            url: st.config.public_url.clone(),
            at: now,
            ..Event::default()
        }),
        // Сами пункты не нажимаются: меню — это только вопрос
        Can::Actions => Call::Actions(title(st, a.title_id, true).await?),
        Can::Schedule => match p.about.schedule.first() {
            Some(t) => Call::Tick(t.key.clone()),
            None => return fail("у плагина нет дел по расписанию"),
        },
        Can::Markers => Call::Markers(EpisodeCtx { title: title(st, a.title_id, true).await?, duration_ms: 24 * 60_000 }),
        Can::Pages => Call::Page(Visit { path: a.path.clone(), ..Visit::default() }),
        Can::Section => Call::Section(title(st, a.title_id, false).await?),
        Can::Watching => Call::Watched(Watched {
            id: Uuid::now_v7().to_string(),
            title: title(st, a.title_id, true).await?,
            at: now,
            ..Watched::default()
        }),
    })
}

pub async fn run(st: &AppState, p: &Plugin, a: Ask) -> Value {
    let started = Instant::now();
    let what = match (p.can(a.ability), p.missing(st)) {
        (false, _) => fail("плагин этого не умеет"),
        (_, Some((_, label))) => fail(format!("сначала заполните «{label}»")),
        _ => asked(st, p, &a).await,
    };
    let sent = what.as_ref().ok().map(|w| json!(w)["arg"].take());
    // Просмотра на самом деле не было: дальше сервера выдуманное не уходит
    let dry = a.ability == Can::Watching;
    let answer = match what {
        Ok(_) if dry => Ok(Value::Null),
        Ok(what) => {
            wake(st, p).await;
            match call::call::<Value>(st, p, what).await {
                // Искать не умеет — отдаёт ленту
                Err(Error { code: Some(Code::Unsupported), .. }) if a.ability == Can::Indexer => call::call(st, p, Call::Latest(1)).await,
                done => done,
            }
            .map(|d| d.0)
        }
        Err(e) => Err(e),
    };
    let count = answer.as_ref().ok().and_then(|v| v.as_array()).map(Vec::len);
    let text = |v: &Value| {
        let who = call::who(st, p, &super::account::Ride::alone(st.plugins.live(st, p).common.clone()));
        let s = who.hide(&serde_json::to_string_pretty(v).unwrap_or_default());
        if s.len() > SHOWN { s.chars().take(SHOWN).chain("\n…".chars()).collect() } else { s }
    };
    json!({
        "ok": answer.is_ok(), "error": answer.as_ref().err().map(|e| &e.text), "code": answer.as_ref().err().and_then(code),
        "tookMs": started.elapsed().as_millis() as u64, "sent": sent.filter(|v| !v.is_null()).as_ref().map(text), "dry": dry,
        "got": answer.as_ref().ok().filter(|v| !v.is_null()).map(text), "count": count,
    })
}
pub fn code(e: &Error) -> Option<&'static str> {
    match e.code {
        Some(Code::Offline) => Some(crate::agent::OFFLINE),
        Some(Code::Login) => Some("plugin_login"),
        Some(Code::Account) => Some("plugin_account"),
        _ => None,
    }
}
