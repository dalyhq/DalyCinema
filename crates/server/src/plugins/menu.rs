//! То, что плагин добавляет на сайт: пункты в «…» у тайтла и свои страницы.
//!
//! Плагин отдаёт только данные: блоки страницы рисует сайт, и ни разметки, ни скриптов в них быть не может.

use std::time::Duration;

use dalycinema_plugin::{Action, ActionCall, ActionResult, Audience, Block, Can, Page, Press, TitleCtx, Visit, wire::Call};
use futures_util::future::join_all;
use serde::Serialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{Plugin, call::call_as, info, seen, titles, working};
use crate::{
    AppState, access,
    auth::User,
    error::{AppError, AppResult, bad},
    images,
    routes::catalog,
};

/// Меню открывается сразу: кто не успел, того в нём нет
const MENU: Duration = Duration::from_secs(2);
const ACTIONS: usize = 10;
/// Значки, которые сайт умеет рисовать у пункта
const ICONS: [&str; 6] = ["refresh", "link", "download", "star", "bell", "trash"];
const BLOCKS: usize = 100;
const ROWS: usize = 500;
/// Кнопок в строке списка и вкладок на странице
const BUTTONS: usize = 3;
const TABS: usize = 8;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    plugin_id: Uuid,
    /// Название плагина
    plugin: String,
    /// Значок плагина; у самого пункта — имя из `ICONS`
    plugin_icon: Option<String>,
    #[serde(flatten)]
    action: Action,
}
/// Кому пункты видны, решает описание: без ролей — всем.
pub fn open(p: &Plugin, u: &User) -> bool {
    p.about.roles.is_empty() || p.about.roles.iter().any(|r| u.has(r))
}
async fn context(st: &AppState, u: &User, title: Uuid, episode: Option<Uuid>) -> AppResult<TitleCtx> {
    access::title(&st.db, u, title).await?;
    titles::one(&st.db, title, episode).await?.ok_or(AppError::NotFound)
}
pub fn short(s: &str, max: usize) -> String {
    s.trim().chars().take(max).collect()
}
fn inner_key(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}

pub async fn actions(st: &AppState, u: &User, title: Uuid, episode: Option<Uuid>) -> AppResult<Vec<Item>> {
    let of = context(st, u, title, episode).await?;
    let plugins = working(&st.db, Can::Actions, Some(u.id)).await?;
    let ask = |p: Plugin| {
        let of = of.clone();
        async move {
            let found = tokio::time::timeout(MENU, call_as::<Vec<Action>>(st, &p, Some(u.id), Call::Actions(of))).await;
            let list = found.ok().and_then(Result::ok).map(|f| f.0).unwrap_or_default();
            let item = |mut a: Action| {
                a.label = short(&a.label, 60);
                a.icon = a.icon.filter(|i| ICONS.contains(&i.as_str()));
                a.confirm = a.confirm.map(|c| short(&c, 300)).filter(|c| !c.is_empty());
                (inner_key(&a.key) && !a.label.is_empty()).then(|| Item {
                    plugin_id: p.id,
                    plugin: p.about.name.clone(),
                    plugin_icon: p.about.icon.clone(),
                    action: a,
                })
            };
            list.into_iter().take(ACTIONS).filter_map(item).collect::<Vec<_>>()
        }
    };
    Ok(join_all(plugins.into_iter().filter(|p| open(p, u)).map(ask)).await.into_iter().flatten().collect())
}
pub async fn run(st: &AppState, u: &User, plugin: Uuid, key: String, title: Uuid, episode: Option<Uuid>) -> AppResult<ActionResult> {
    let p = seen(&st.db, plugin, Some(u.id)).await?.ok_or(AppError::NotFound)?;
    if !p.enabled || !p.can(Can::Actions) || !open(&p, u) || !inner_key(&key) {
        return Err(AppError::NotFound);
    }
    let title = context(st, u, title, episode).await?;
    let done = call_as::<Option<ActionResult>>(st, &p, Some(u.id), Call::Run(ActionCall { key, title })).await.map_err(super::failed)?;
    let ActionResult { message, link, refresh } = done.0.unwrap_or_default();
    // Своя страница сайта или https. «//чужой.сайт» — это тоже чужой адрес
    let good =
        |l: &String| l.len() <= 2000 && (l.starts_with("https://") || l.starts_with('/') && !l.starts_with("//") && !l.contains('\\'));
    Ok(ActionResult { message: message.map(|m| short(&m, 500)), link: link.filter(good), refresh })
}

// ─── Страницы ───

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Door {
    plugin_id: Uuid,
    plugin: String,
    title: String,
    icon: Option<String>,
    audience: Audience,
}
fn enters(p: &Plugin, u: &User) -> bool {
    p.enabled && p.about.page.as_ref().is_some_and(|d| d.audience == Audience::Everyone || u.is_admin())
}
/// Страницы, которые этот человек может открыть.
pub async fn doors(st: &AppState, u: &User) -> sqlx::Result<Vec<Door>> {
    let door = |p: Plugin| {
        let d = p.about.0.page?;
        Some(Door { plugin_id: p.id, plugin: p.about.0.name, title: d.title, icon: p.about.0.icon, audience: d.audience })
    };
    Ok(working(&st.db, Can::Pages, Some(u.id)).await?.into_iter().filter(|p| enters(p, u)).filter_map(door).collect())
}

pub async fn page(st: &AppState, u: &User, plugin: Uuid, visit: Visit) -> AppResult<Value> {
    let p = seen(&st.db, plugin, Some(u.id)).await?.ok_or(AppError::NotFound)?;
    if !enters(&p, u) || visit.path.len() > 500 || visit.q.len() > 500 {
        return Err(AppError::NotFound);
    }
    if let Some((_, label)) = p.missing(st) {
        return Err(bad(format!("сначала заполните «{label}» в настройках плагина")));
    }
    let done = call_as::<Page>(st, &p, Some(u.id), Call::Page(visit)).await;
    let (page, _) = done.map_err(|e| match (&e.code, &e.field) {
        (None, None) => AppError::Unavailable(e.text),
        _ => super::failed(e),
    })?;
    let mut blocks = Vec::new();
    for b in page.blocks.into_iter().take(BLOCKS) {
        blocks.extend(block(st, u, &p, b, true).await?);
    }
    let title = if page.title.trim().is_empty() { p.about.page.as_ref().map(|d| d.title.clone()).unwrap_or_default() } else { page.title };
    Ok(json!({
        "title": short(&title, 100), "blocks": blocks, "message": page.message.map(|m| short(&m, 500)),
        "refreshMs": page.refresh.map(|s| u64::from(s.clamp(5, 3600)) * 1000),
    }))
}
/// Блок для показа. `active` — на своей странице плагина, где у путей и кнопок есть куда вести.
pub async fn block(st: &AppState, u: &User, p: &Plugin, b: Block, active: bool) -> AppResult<Option<Value>> {
    let b = match b {
        // Карточки — обычные карточки каталога: чего человеку не видно, того не будет и здесь
        Block::Cards { title, items } => {
            let mut ids: Vec<Uuid> = Vec::new();
            for i in items.iter().take(60) {
                let id: Option<Uuid> = sqlx::query_scalar(
                    "SELECT id FROM titles WHERE (tmdb_id = $1 AND kind = $3) OR anilist_id = $2 ORDER BY tmdb_id = $1 DESC NULLS LAST LIMIT 1",
                )
                .bind(i.tmdb)
                .bind(i.anilist)
                .bind(&i.kind)
                .fetch_optional(&st.db)
                .await?;
                ids.extend(id.filter(|id| !ids.contains(id)));
            }
            let cards = catalog::cards(&st.db, u, &ids).await?;
            return Ok((active || !cards.is_empty()).then(|| json!({"kind": "cards", "title": title, "items": cards})));
        }
        Block::Table { columns, mut rows } => {
            rows.truncate(ROWS);
            Block::Table { columns, rows }
        }
        Block::List { mut items } => {
            items.truncate(ROWS);
            for l in &mut items {
                l.link = l.link.take().filter(|l| l.len() <= 2000 && l.starts_with("https://"));
                // Из блока на странице тайтла путь ведёт на страницу плагина, если она человеку открыта
                l.path = l.path.take().filter(|_| active || enters(p, u));
                l.buttons.retain(|b| active && !b.label.trim().is_empty());
                l.buttons.truncate(BUTTONS);
                l.buttons.iter_mut().for_each(tidy);
            }
            Block::List { items }
        }
        Block::Chart { title, unit, mut points } => {
            points.truncate(ROWS);
            points.retain(|p| p.value.is_finite());
            Block::Chart { title, unit, points }
        }
        Block::Image { url, note } => {
            // Браузер человека на чужой сайт не ходит: картинку берёт сервер, и только с адресов плагина
            let Some(source) = info::picture(p, Some(url)) else { return Ok(None) };
            let url = images::url(Some(images::reserve(st, &source).await?)).unwrap_or_default();
            Block::Image { url, note: note.map(|n| short(&n, 300)) }
        }
        Block::Progress { label, value, max, note } => {
            if !value.is_finite() || !max.is_finite() || max <= 0.0 {
                return Ok(None);
            }
            Block::Progress { label: short(&label, 200), value: value.clamp(0.0, max), max, note: note.map(|n| short(&n, 200)) }
        }
        Block::Tabs { mut items, current } => {
            items.truncate(TABS);
            Block::Tabs { items, current }
        }
        Block::Pager { path, page, pages, q } if pages > 1 => Block::Pager { path, page: page.clamp(1, pages), pages, q },
        Block::Pager { .. } => return Ok(None),
        b => b,
    };
    Ok(Some(json!(b)))
}
fn tidy(b: &mut Press) {
    b.label = short(&b.label, 60);
    b.icon = b.icon.take().filter(|i| ICONS.contains(&i.as_str()));
    b.confirm = b.confirm.take().map(|c| short(&c, 300)).filter(|c| !c.is_empty());
}
