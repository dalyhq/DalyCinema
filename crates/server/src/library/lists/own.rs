//! Свой файл: JSON, который другой сервер DalyCinema читает без потерь.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use super::{Entry, Ids, Mark, Marks, Seen};
use crate::error::{AppResult, bad};

const FORMAT: &str = "dalycinema-list";
const VERSION: u32 = 1;

#[derive(Deserialize)]
struct File {
    #[serde(default)]
    format: String,
    #[serde(default)]
    version: u32,
    #[serde(default)]
    titles: Vec<Item>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Item {
    pub kind: String,
    pub anime: bool,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub original_title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub native_title: Option<String>,
    pub year: Option<i32>,
    pub ids: Ids,
    /// Каким тайтл виден в «Моём списке». Обратно не читается: следует из остального
    pub status: Option<Mark>,
    pub in_list: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub listed_at: Option<DateTime<Utc>>,
    /// Статус, который человек поставил сам или перенёс
    #[serde(skip_serializing_if = "Option::is_none")]
    pub own_status: Option<Said<Option<Mark>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub score: Option<Said<i16>>,
    /// 1 — нравится, -1 — нет
    #[serde(skip_serializing_if = "Option::is_none")]
    pub liked: Option<Said<i16>>,
    pub hidden: bool,
    pub history: Vec<Seen>,
}
/// Сказанное человеком: что и когда. `by_hand` — здесь, а не перенесено.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Said<T> {
    pub value: T,
    #[serde(default)]
    pub at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub by_hand: bool,
}

pub fn read(text: &str) -> AppResult<Vec<Entry>> {
    let file: File = serde_json::from_str(text).map_err(|e| {
        if e.is_eof() {
            bad("файл обрывается: скачайте его ещё раз")
        } else {
            bad("файл повреждён, или это не список DalyCinema")
        }
    })?;
    if file.format != FORMAT {
        return Err(bad("это не список DalyCinema: нужен файл из «Импорта и экспорта»"));
    }
    if file.version > VERSION {
        return Err(bad("файл сделан более новым DalyCinema: обновите сервер"));
    }
    Ok(file.titles.into_iter().map(entry).collect())
}
fn entry(i: Item) -> Entry {
    let said = i.own_status;
    let marks = Marks {
        mark: said.as_ref().and_then(|s| s.value),
        mark_at: said.as_ref().and_then(|s| s.at),
        by_hand: said.is_some_and(|s| s.by_hand),
        listed: i.in_list,
        listed_at: i.listed_at,
        score: i.score.as_ref().map(|s| s.value),
        score_at: i.score.as_ref().and_then(|s| s.at),
        score_by_hand: i.score.is_some_and(|s| s.by_hand),
        liked: i.liked.as_ref().map_or(0, |s| s.value),
        liked_at: i.liked.and_then(|s| s.at),
        hidden: i.hidden,
        seen: i.history,
    };
    Entry {
        ids: i.ids,
        title: i.title,
        names: i.original_title.into_iter().chain(i.native_title).collect(),
        kind: Some(i.kind),
        anime: i.anime,
        year: i.year,
        marks,
        media: None,
    }
}

pub fn head(now: DateTime<Utc>) -> String {
    format!("{{\"format\":\"{FORMAT}\",\"version\":{VERSION},\"exportedAt\":{},\"titles\":[\n", serde_json::json!(now))
}
pub const TAIL: &str = "\n]}\n";
