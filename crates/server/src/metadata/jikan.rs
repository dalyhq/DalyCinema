//! Jikan — открытый посредник MyAnimeList. Нужен ради одного: какие серии сняты не по первоисточнику, а какие — пересказ.

use std::time::Duration;

use anyhow::ensure;
use serde_json::{Value, json};
use tokio::sync::Mutex;

use super::gate::Gate;
use crate::AppState;

static GATE: Gate = Gate::new(1);
/// Лимит — 60 запросов в минуту и три в секунду: страницы идут по одной и не чаще раза в секунду
static TURN: Mutex<()> = Mutex::const_new(());
const PAUSE: Duration = Duration::from_millis(1050);
/// По сто серий на странице: длиннее двух тысяч серий аниме не бывает
const PAGES: i64 = 25;

/// `{ total, filler: [номера], recap: [номера] }`. Счёт серий — у записи MyAnimeList, то есть внутри сезона.
pub async fn fillers(st: &AppState, mal: i64) -> anyhow::Result<Value> {
    st.may_ask_catalogs()?;
    let (mut total, mut filler, mut recap) = (0, vec![], vec![]);
    for page in 1..=PAGES {
        let body = {
            let _turn = TURN.lock().await;
            let url = format!("{}/anime/{mal}/episodes?page={page}", st.config.hosts.jikan);
            let res = GATE.send(st.http.get(url)).await;
            tokio::time::sleep(PAUSE).await;
            let res = res?;
            let status = res.status();
            ensure!(status.is_success(), "Jikan answered {status}");
            res.json::<Value>().await?
        };
        for e in body["data"].as_array().into_iter().flatten() {
            let Some(n) = e["mal_id"].as_i64().filter(|n| *n > 0) else { continue };
            total = total.max(n);
            if e["filler"] == true {
                filler.push(n);
            }
            if e["recap"] == true {
                recap.push(n);
            }
        }
        if body["pagination"]["has_next_page"] != true {
            break;
        }
    }
    Ok(json!({"total": total, "filler": filler, "recap": recap}))
}
