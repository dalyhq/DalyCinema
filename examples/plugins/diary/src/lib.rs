//! Дневник просмотров: у каждого свой, никуда не отправляется — лежит в памяти плагина на вашем же сервере.
//!
//! Пример сразу нескольких возможностей: рассказ о просмотре, личные настройка и память, страница с вкладками,
//! поиском и кнопками, раздел на странице фильма.
use dalycinema_plugin::*;
use serde::{Deserialize, Serialize};

/// Больше незачем: память плагина не бесконечна
const KEEP: usize = 1000;
const ON_PAGE: usize = 20;

#[derive(Clone, Default, Serialize, Deserialize)]
struct Note {
    /// Номер события: повтор после сбоя записи не удвоит
    id: String,
    title: String,
    name: String,
    /// ГГГГ-ММ-ДД
    day: String,
    score: Option<i32>,
}
fn notes() -> Result<Vec<Note>> {
    Ok(my_get("notes")?.unwrap_or_default())
}

struct Diary;
impl Plugin for Diary {
    fn about() -> About {
        About::new("diary", "Дневник просмотров", env!("CARGO_PKG_VERSION"))
            .description("Записывает, что и когда вы досмотрели. Дневник у каждого свой, с сервера он не уходит")
            .author("DalyCinema")
            .icon(include_bytes!("icon.svg"))
            .categories(&["Просмотр"])
            .provides(&[Can::Watching, Can::Pages, Can::Section])
            .page("Дневник", Audience::Everyone)
            .setting(Setting::number("goal", "Сколько досматривать за месяц").between(1.0, 300.0).default(12).personal())
    }

    fn watched(w: Watched) -> Result<()> {
        let mut list = notes()?;
        match w.kind {
            WatchedKind::Finished if list.iter().all(|n| n.id != w.id) => {
                let place = w.title.season.zip(w.title.episode).map(|(s, e)| format!(", {s} сезон, {e} серия"));
                let name = format!("{}{}", w.title.title, place.unwrap_or_default());
                list.insert(0, Note { id: w.id, title: w.title.id, name, day: w.at.chars().take(10).collect(), score: None });
                list.truncate(KEEP);
            }
            WatchedKind::Rated | WatchedKind::Unrated => {
                list.iter_mut().filter(|n| n.title == w.title.id).for_each(|n| n.score = w.score);
            }
            _ => return Ok(()),
        }
        my_set("notes", &list)
    }

    fn page(v: Visit) -> Result<Page> {
        let mut list = notes()?;
        let mut message = None;
        if let (Some(id), Some(_)) = (v.path.strip_prefix("drop/"), &v.form) {
            list.retain(|n| n.id != id);
            my_set("notes", &list)?;
            message = Some("Запись убрана".to_string());
        }
        let current = if v.path == "months" { "months" } else { "" };
        let mut blocks = vec![Block::Tabs {
            items: vec![Tab::new("Записи", ""), Tab::new("По месяцам", "months")],
            current: current.into(),
        }];
        if list.is_empty() {
            let text = "Пока пусто. Разрешите дневнику знать о просмотре: «Настройки → Плагины → Рассказывать о просмотре».";
            blocks.push(Block::Text { text: text.into() });
        } else if current == "months" {
            blocks.extend(months(&list)?);
        } else {
            blocks.extend(entries(&list, &v));
        }
        Ok(Page { title: "Дневник".into(), blocks, message, ..Page::default() })
    }

    fn section(t: TitleCtx) -> Result<Page> {
        let mine: Vec<Note> = notes()?.into_iter().filter(|n| n.title == t.id).collect();
        // Нет записей — нет и раздела
        let Some(last) = mine.first() else { return Ok(Page::default()) };
        let stat = |label: &str, value: String| Stat { label: label.into(), value, note: None };
        let items = vec![stat("Записей", mine.len().to_string()), stat("В последний раз", day(&last.day))];
        Ok(Page { title: "В вашем дневнике".into(), blocks: vec![Block::Stats { items }], ..Page::default() })
    }
}
export_plugin!(Diary);

fn entries(list: &[Note], v: &Visit) -> Vec<Block> {
    let q = v.q.to_lowercase();
    let found: Vec<&Note> = list.iter().filter(|n| n.name.to_lowercase().contains(&q)).collect();
    let pages = found.len().div_ceil(ON_PAGE).max(1);
    let page = (v.page.max(1) as usize).min(pages);
    let line = |n: &&Note| Line {
        title: n.name.clone(),
        note: Some(n.score.map_or_else(|| day(&n.day), |s| format!("{} · оценка {s}", day(&n.day)))),
        buttons: vec![Press {
            label: "Убрать".into(),
            path: format!("drop/{}", n.id),
            icon: Some("trash".into()),
            confirm: Some("Убрать запись из дневника?".into()),
        }],
        ..Line::default()
    };
    let rows = found.iter().skip((page - 1) * ON_PAGE).take(ON_PAGE).map(line).collect();
    let mut out = vec![
        Block::Search { path: String::new(), value: v.q.clone(), label: Some("Найти в дневнике".into()) },
        Block::List { items: rows },
    ];
    if pages > 1 {
        out.push(Block::Pager { path: String::new(), page: page as u32, pages: pages as u32, q: v.q.clone() });
    }
    out
}

/// Год по месяцам и цель на последний из них.
fn months(list: &[Note]) -> Result<Vec<Block>> {
    let mut by: Vec<(&str, f64)> = vec![];
    for n in list {
        let month = n.day.get(..7).unwrap_or_default();
        match by.iter_mut().find(|b| b.0 == month) {
            Some(b) => b.1 += 1.0,
            None => by.push((month, 1.0)),
        }
    }
    by.sort_by(|a, b| b.0.cmp(a.0));
    by.truncate(12);
    let points = by.iter().rev().map(|(m, n)| Point { label: m.replace('-', "."), value: *n }).collect();
    let goal = setting::<f64>("goal")?.unwrap_or(12.0);
    let label = format!("Цель, {}", by[0].0.replace('-', "."));
    Ok(vec![
        Block::Progress { label, value: by[0].1, max: goal, note: None },
        Block::Chart { title: "Досмотрено по месяцам".into(), unit: None, points },
    ])
}
/// 2026-12-23 → 23.12.2026
fn day(d: &str) -> String {
    d.split('-').rev().collect::<Vec<_>>().join(".")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(id: &str, title: &str, at: &str) -> Watched {
        let title = TitleCtx { id: title.into(), title: format!("Фильм {title}"), ..TitleCtx::default() };
        Watched { id: id.into(), kind: WatchedKind::Finished, title, at: at.into(), ..Watched::default() }
    }

    #[test]
    fn keeps_a_diary() {
        testing::Host::new().setting("goal", 2).run(|| {
            for w in [seen("1", "а", "2026-11-02T10:00:00Z"), seen("2", "б", "2026-12-23T10:00:00Z")] {
                Diary::watched(w.clone()).unwrap();
                // После сбоя событие приходит ещё раз
                Diary::watched(w).unwrap();
            }
            let rated = Watched { kind: WatchedKind::Rated, score: Some(9), ..seen("3", "б", "2026-12-23T10:05:00Z") };
            Diary::watched(rated).unwrap();
            let Block::List { items } = &Diary::page(Visit::default()).unwrap().blocks[2] else { panic!() };
            assert_eq!(items.iter().map(|l| l.note.as_deref().unwrap()).collect::<Vec<_>>(), ["23.12.2026 · оценка 9", "02.11.2026"]);

            let Block::List { items } = &Diary::page(Visit { q: "ФИЛЬМ А".into(), ..Visit::default() }).unwrap().blocks[2] else {
                panic!()
            };
            assert_eq!(items.len(), 1);
            let blocks = Diary::page(Visit { path: "months".into(), ..Visit::default() }).unwrap().blocks;
            assert!(matches!(&blocks[1], Block::Progress { value: 1.0, max: 2.0, label, .. } if label.ends_with("2026.12")));

            assert_eq!(Diary::section(seen("", "б", "").title).unwrap().title, "В вашем дневнике");
            let drop = Visit { path: "drop/2".into(), form: Some(Default::default()), ..Visit::default() };
            assert!(Diary::page(drop).unwrap().message.is_some());
            assert!(Diary::section(seen("", "б", "").title).unwrap().blocks.is_empty());
        });
    }
}
