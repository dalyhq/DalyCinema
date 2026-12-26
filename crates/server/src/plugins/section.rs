//! Блок плагина на странице тайтла: оценки, ссылки, справка. Страница его не ждёт, а ответ помнится.

use std::time::Duration;

use dalycinema_plugin::{Block, Can, Page, wire::Call};
use futures_util::{FutureExt, future::join_all};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{call, menu, quiet, titles, working};
use crate::{
    AppState, access,
    auth::User,
    error::{AppError, AppResult},
};

/// Кто не успел, того сейчас не будет, но к следующему разу он доделает
const WAIT: Duration = Duration::from_secs(5);
const BLOCKS: usize = 12;

pub async fn all(st: &AppState, u: &User, title: Uuid) -> AppResult<Vec<Value>> {
    access::title(&st.db, u, title).await?;
    let plugins: Vec<_> = working(&st.db, Can::Section, Some(u.id)).await?.into_iter().filter(|p| menu::open(p, u)).collect();
    if plugins.is_empty() {
        return Ok(vec![]);
    }
    let of = titles::one(&st.db, title, None).await?.ok_or(AppError::NotFound)?;
    let pages = join_all(plugins.iter().map(|p| {
        let of = of.clone();
        async move {
            // Своего аккаунта нет, а без него нельзя — раздела просто нет: на странице фильма это не новость
            let ride = st.plugins.live(st, p).ride(st, p, Some(u.id), false).await.ok()?;
            let (later, plugin, asked) = (st.clone(), p.clone(), ride.clone());
            let work = async move {
                let done = call::trying::<Page>(&later, &plugin, asked, Call::Section(of)).await;
                quiet(done).map_err(|e| e.text)
            };
            let mut ticket = ride.account.sections.ask(title.to_string(), move || work.boxed());
            match tokio::time::timeout(WAIT, ticket.get()).await {
                Ok(done) => done.ok(),
                Err(_) => {
                    ticket.leave();
                    None
                }
            }
        }
    }))
    .await;
    let mut out = Vec::new();
    for (p, page) in plugins.iter().zip(pages) {
        let Some(page) = page else { continue };
        let calm = |b: &Block| {
            !matches!(b, Block::Form { .. } | Block::Button { .. } | Block::Tabs { .. } | Block::Search { .. } | Block::Pager { .. })
        };
        let mut blocks = Vec::new();
        for b in page.blocks.iter().filter(|b| calm(b)).take(BLOCKS) {
            blocks.extend(menu::block(st, u, p, b.clone(), false).await?);
        }
        if blocks.is_empty() {
            continue;
        }
        let name = if page.title.trim().is_empty() { p.about.name.clone() } else { menu::short(&page.title, 100) };
        out.push(json!({"pluginId": p.id, "plugin": p.about.name, "icon": p.about.icon, "title": name, "blocks": blocks}));
    }
    Ok(out)
}
