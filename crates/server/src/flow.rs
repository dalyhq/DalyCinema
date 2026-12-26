//! Журнал передачи: как видео доходит до зрителя.
//!
//! Плеер вместе с отчётом о месте присылает, что было у него за эти секунды: сколько кадров раскодировано и сколько
//! выведено на экран, запас, ожидания, перемотки, скорость сети. Сервер добавляет своё: сколько готовил куски и как идёт
//! раздача. Из двух половин [`blame`] сразу называет виновника. Пишет всё одна задача раз в несколько секунд:
//! просмотр журнала не ждёт.

use std::{
    collections::BTreeMap,
    sync::{Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::types::Json;
use uuid::Uuid;

use crate::AppState;

const EVERY: Duration = Duration::from_secs(5);
pub const KEEP: &str = "14 days";
/// Короче судить не по чему
const SHORT_MS: f64 = 4_000.0;
/// Дольше этого кусок готовиться не должен: запаса у плеера обычно больше, но это уже повод записать
const SLOW_MS: u64 = 3_000;
/// Строк на один сеанс: сутки просмотра. Дальше — только счёт
const MAX_LINES: i32 = 9_000;
/// Столько плохих отрезков подряд — пора подсказать зрителю
const HINT_AFTER: u32 = 3;

/// Что было у зрителя за отрезок между отчётами. Всё — за этот отрезок, кроме запаса, скорости сети и расхождения.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Health {
    /// Длина отрезка и сколько из него видео шло
    pub ms: f64,
    pub played_ms: f64,
    /// Раскодировано, из них выброшено, выведено на экран. Нет — браузер не считает
    pub frames: Option<f64>,
    pub dropped: Option<f64>,
    pub shown: Option<f64>,
    /// Сколько раз в секунду перерисовывался сам экран
    pub screen_hz: Option<f64>,
    /// Самая долгая остановка страницы
    pub freeze_ms: Option<f64>,
    pub ahead_ms: Option<f64>,
    pub stalls: u32,
    pub stall_ms: f64,
    pub seeks: u32,
    pub net_bps: Option<f64>,
    pub rate: Option<f64>,
    /// Расхождение с комнатой
    pub drift_ms: Option<f64>,
    /// Вкладка не видна: кадров на экране и не должно быть
    pub hidden: bool,
    pub error: Option<String>,
}
impl Health {
    /// Числа приходят из браузера: бесконечности и длинные тексты в базе ни к чему.
    fn tidy(mut self) -> Self {
        for n in [&mut self.ms, &mut self.played_ms, &mut self.stall_ms] {
            *n = if n.is_finite() { n.clamp(0.0, 1e9) } else { 0.0 };
        }
        for n in [
            &mut self.frames,
            &mut self.dropped,
            &mut self.shown,
            &mut self.screen_hz,
            &mut self.freeze_ms,
            &mut self.ahead_ms,
            &mut self.net_bps,
            &mut self.rate,
            &mut self.drift_ms,
        ] {
            *n = n.filter(|v| v.is_finite()).map(|v| (v.clamp(-1e12, 1e12) * 100.0).round() / 100.0);
        }
        self.error = self.error.map(|e| crate::logs::clean(&e).chars().take(300).collect());
        self
    }
}

/// Работа сервера за тот же отрезок.
#[derive(Clone, Copy, Debug, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Served {
    pub parts: u32,
    pub bytes: u64,
    /// Самый долгий ответ
    pub wait_ms: u64,
    pub failed: u32,
}

/// Кто виноват.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Trouble {
    /// Плеер то и дело перематывает сам: не может встать вровень с комнатой
    Jumps,
    /// Раздача не успевает отдавать
    Source,
    /// Сервер не успевает готовить
    Server,
    /// Данные не доезжают
    Net,
    /// Устройство не успевает раскодировать
    Decode,
    /// Раскодировано, но на экран не выводится
    Screen,
    /// Страница надолго замирала
    Page,
}

pub fn blame(h: &Health, s: &Served, fps: f64, torrent: bool) -> Option<Trouble> {
    if h.seeks >= 3 && h.ms < 60_000.0 {
        return Some(Trouble::Jumps);
    }
    if h.stall_ms >= 1_000.0 || h.stalls >= 3 {
        return Some(match s.wait_ms >= SLOW_MS || s.failed > 0 {
            true if torrent => Trouble::Source,
            true => Trouble::Server,
            false => Trouble::Net,
        });
    }
    if h.hidden || h.played_ms < SHORT_MS {
        return None;
    }
    // Чаще экрана кадры не показать, сколько бы их ни было в файле
    let want = fps.clamp(10.0, 60.0) * h.rate.unwrap_or(1.0).clamp(0.25, 4.0) * h.played_ms / 1000.0;
    let frames = h.frames.unwrap_or(want);
    if h.dropped.is_some_and(|d| d > want * 0.15) || frames < want * 0.6 {
        return Some(Trouble::Decode);
    }
    // Долгие остановки страницы портят и счёт кадров, поэтому сначала они
    if h.freeze_ms.is_some_and(|f| f >= 1_500.0) {
        return Some(Trouble::Page);
    }
    (h.shown.is_some_and(|n| n < want * 0.6)).then_some(Trouble::Screen)
}

struct Line {
    at: DateTime<Utc>,
    position_ms: i64,
    data: Value,
}
#[derive(Default)]
struct Pending {
    lines: Vec<Line>,
    served: Served,
    about: Option<Value>,
    smooth: i32,
    trouble: BTreeMap<String, i32>,
    /// Номер следующей строки
    next: i32,
    dirty: bool,
    /// Чем и сколько отрезков подряд недоволен
    streak: Option<(Trouble, u32)>,
}

/// Журнал одного сеанса, пока он не записан.
pub struct Trace {
    pub id: Uuid,
    pub user_id: Uuid,
    pub title_id: Uuid,
    pub login: Uuid,
    pub episode: Option<String>,
    pub platform: String,
    pub way: Value,
    pub fps: f64,
    pub torrent: bool,
    started: DateTime<Utc>,
    now: Mutex<Pending>,
}
impl Trace {
    pub fn new(
        who: (Uuid, Uuid, Uuid, Uuid),
        episode: Option<String>,
        platform: String,
        way: Value,
        fps: Option<f32>,
        torrent: bool,
    ) -> Self {
        let (id, user_id, title_id, login) = who;
        Self {
            id,
            user_id,
            title_id,
            login,
            episode,
            platform,
            way,
            fps: fps.map_or(24.0, f64::from),
            torrent,
            started: Utc::now(),
            now: Mutex::default(),
        }
    }
    fn lock(&self) -> MutexGuard<'_, Pending> {
        self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn push(p: &mut Pending, position_ms: i64, data: Value) {
        p.dirty = true;
        if p.next + (p.lines.len() as i32) < MAX_LINES {
            p.lines.push(Line { at: Utc::now(), position_ms, data });
        }
    }
    /// Сервер ответил куском видео или звука.
    pub fn part(&self, part: &str, took: Duration, sent: Result<usize, String>, position_ms: i64) {
        let ms = took.as_millis() as u64;
        let mut p = self.lock();
        p.served.wait_ms = p.served.wait_ms.max(ms);
        match sent {
            Ok(n) => {
                p.served.parts += 1;
                p.served.bytes += n as u64;
                if ms >= SLOW_MS {
                    Self::push(&mut p, position_ms, json!({"note": "slowPart", "part": part, "ms": ms}));
                }
            }
            Err(e) => {
                p.served.failed += 1;
                Self::push(&mut p, position_ms, json!({"note": "failedPart", "part": part, "ms": ms, "text": crate::logs::clean(&e)}));
            }
        }
    }
    pub fn note(&self, note: &str, position_ms: i64) {
        Self::push(&mut self.lock(), position_ms, json!({"note": note}));
    }
    pub fn about(&self, mut about: Value) {
        if let Value::Object(m) = &mut about {
            m.retain(|k, v| k.len() <= 20 && !v.is_object() && !v.is_array() && v.as_str().is_none_or(|s| s.len() <= 400));
            if !m.is_empty() && m.len() <= 20 {
                let mut p = self.lock();
                (p.about, p.dirty) = (Some(about), true);
            }
        }
    }
    /// Отчёт плеера. Беда, повторившаяся несколько раз подряд, возвращается один раз — чтобы подсказать зрителю.
    pub fn health(&self, h: Health, position_ms: i64, torrent: Option<Value>) -> Option<Trouble> {
        let h = h.tidy();
        let mut p = self.lock();
        let served = std::mem::take(&mut p.served);
        let bad = blame(&h, &served, self.fps, self.torrent);
        match bad {
            Some(t) => *p.trouble.entry(name(t)).or_default() += 1,
            None if h.played_ms >= SHORT_MS => p.smooth += 1,
            None => {}
        }
        Self::push(&mut p, position_ms, json!({"health": h, "served": served, "torrent": torrent, "trouble": bad}));
        p.streak = bad.map(|t| (t, p.streak.filter(|s| s.0 == t).map_or(1, |s| s.1 + 1)));
        p.streak.filter(|s| s.1 == HINT_AFTER).map(|s| s.0)
    }

    async fn save(&self, st: &AppState) -> sqlx::Result<()> {
        let (lines, about, smooth, trouble, from) = {
            let mut p = self.lock();
            if !std::mem::take(&mut p.dirty) {
                return Ok(());
            }
            let lines = std::mem::take(&mut p.lines);
            let from = p.next;
            p.next += lines.len() as i32;
            (lines, p.about.clone(), p.smooth, p.trouble.clone(), from)
        };
        let mut tx = st.db.begin().await?;
        // Человека или тайтл могли удалить прямо во время просмотра
        let there = sqlx::query(
            "INSERT INTO flows (id, user_id, title_id, episode, platform, device, way, about, smooth, trouble, started_at, last_at)
             SELECT $1, u.id, t.id, $4, $5, (SELECT name FROM sessions WHERE id = $6), $7, $8, $9, $10, $11, now() FROM users u, titles t WHERE u.id = $2 AND t.id = $3
             ON CONFLICT (id) DO UPDATE SET about = coalesce(excluded.about, flows.about), smooth = excluded.smooth, trouble = excluded.trouble, last_at = now()",
        )
        .bind(self.id)
        .bind(self.user_id)
        .bind(self.title_id)
        .bind(&self.episode)
        .bind(&self.platform)
        .bind(self.login)
        .bind(&self.way)
        .bind(about)
        .bind(smooth)
        .bind(Json(trouble))
        .bind(self.started)
        .execute(&mut *tx)
        .await?;
        if there.rows_affected() == 1 && !lines.is_empty() {
            let n: Vec<i32> = (from..).take(lines.len()).collect();
            let at: Vec<DateTime<Utc>> = lines.iter().map(|l| l.at).collect();
            let position: Vec<i64> = lines.iter().map(|l| l.position_ms).collect();
            let data: Vec<Value> = lines.into_iter().map(|l| l.data).collect();
            sqlx::query("INSERT INTO flow_lines (flow_id, n, at, position_ms, data) SELECT $1, * FROM unnest($2::int[], $3::timestamptz[], $4::bigint[], $5::jsonb[]) ON CONFLICT DO NOTHING")
                .bind(self.id).bind(n).bind(at).bind(position).bind(data).execute(&mut *tx).await?;
        }
        tx.commit().await
    }
}
pub fn name(t: Trouble) -> String {
    json!(t).as_str().unwrap_or_default().to_string()
}

pub fn spawn(st: AppState) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(EVERY);
        loop {
            tick.tick().await;
            save_all(&st).await;
        }
    })
}
pub async fn save_all(st: &AppState) {
    for t in st.sessions.traces() {
        if let Err(e) = t.save(st).await {
            tracing::warn!(error = %e, "cannot write the flow log");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fine() -> Health {
        Health {
            ms: 10_000.0,
            played_ms: 10_000.0,
            frames: Some(240.0),
            dropped: Some(0.0),
            shown: Some(238.0),
            ahead_ms: Some(30_000.0),
            rate: Some(1.0),
            ..Health::default()
        }
    }
    fn of(h: Health) -> Option<Trouble> {
        blame(&h, &Served::default(), 23.976, false)
    }

    #[test]
    fn names_the_culprit() {
        assert_eq!(of(fine()), None);
        // Слайд-шоу без единого пропущенного кадра
        assert_eq!(of(Health { shown: Some(31.0), ..fine() }), Some(Trouble::Screen));
        assert_eq!(of(Health { dropped: Some(90.0), ..fine() }), Some(Trouble::Decode));
        assert_eq!(of(Health { frames: Some(60.0), shown: Some(60.0), ..fine() }), Some(Trouble::Decode));
        assert_eq!(of(Health { shown: Some(20.0), freeze_ms: Some(4_000.0), ..fine() }), Some(Trouble::Page));
        assert_eq!(of(Health { seeks: 4, shown: Some(30.0), ..fine() }), Some(Trouble::Jumps));
        assert_eq!(of(Health { stalls: 1, stall_ms: 4_000.0, played_ms: 6_000.0, ..fine() }), Some(Trouble::Net));
    }
    #[test]
    fn waiting_is_blamed_on_who_was_slow() {
        let h = Health { stalls: 1, stall_ms: 5_000.0, ..fine() };
        let slow = Served { wait_ms: 6_000, ..Served::default() };
        assert_eq!(blame(&h, &slow, 24.0, true), Some(Trouble::Source));
        assert_eq!(blame(&h, &slow, 24.0, false), Some(Trouble::Server));
        // Кусок готовился долго, но запаса хватило: зритель ничего не заметил
        assert_eq!(blame(&fine(), &slow, 24.0, true), None);
    }
    #[test]
    fn does_not_judge_without_grounds() {
        assert_eq!(of(Health { hidden: true, shown: Some(0.0), ..fine() }), None);
        assert_eq!(of(Health { played_ms: 900.0, frames: Some(3.0), shown: Some(1.0), ..fine() }), None);
        // Браузер не умеет считать выведенные кадры
        assert_eq!(of(Health { shown: None, frames: None, dropped: None, ..fine() }), None);
        // Файл 120 к/с на экране 60 Гц
        assert_eq!(blame(&Health { frames: Some(1200.0), shown: Some(600.0), ..fine() }, &Served::default(), 120.0, false), None);
        let odd = Health { ms: f64::NAN, shown: Some(f64::INFINITY), error: Some("я".repeat(900)), ..fine() }.tidy();
        assert!(odd.ms == 0.0 && odd.shown.is_none() && odd.error.unwrap().chars().count() == 300);
    }
    #[test]
    fn hint_comes_once_after_a_streak() {
        let t = Trace::new((Uuid::nil(), Uuid::nil(), Uuid::nil(), Uuid::nil()), None, "web".into(), json!({}), Some(24.0), false);
        let bad = || Health { shown: Some(20.0), ..fine() };
        let said: Vec<_> = (0..5).map(|_| t.health(bad(), 0, None)).collect();
        assert_eq!(said, [None, None, Some(Trouble::Screen), None, None]);
        t.health(fine(), 0, None);
        assert_eq!(t.health(bad(), 0, None), None);
        let p = t.lock();
        assert_eq!((p.smooth, p.trouble["screen"], p.lines.len()), (1, 6, 7));
    }
}
