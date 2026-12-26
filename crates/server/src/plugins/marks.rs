//! Опенинги, эндинги и титры от плагинов: только то, чего сервер не нашёл сам, и никогда — поверх правки человека.

use dalycinema_plugin::{Can, EpisodeCtx, Marker, MarkerKind, wire::Call};
use uuid::Uuid;

use super::{call, titles, working};
use crate::AppState;

const CONFIDENCE: f32 = 0.6;

fn name(kind: MarkerKind) -> &'static str {
    match kind {
        MarkerKind::Recap => "recap",
        MarkerKind::Opening => "opening",
        MarkerKind::Ending => "ending",
        MarkerKind::Preview => "preview",
        MarkerKind::Credits => "credits",
    }
}
/// Отметка внутри файла и правдоподобной длины.
fn sound(m: &Marker, duration: i64) -> bool {
    m.start_ms >= 0 && m.end_ms <= duration && (1000..=20 * 60_000).contains(&(m.end_ms - m.start_ms))
}

pub async fn fill(st: &AppState, file: Uuid) -> anyhow::Result<()> {
    let plugins = working(&st.db, Can::Markers, None).await?;
    if plugins.is_empty() {
        return Ok(());
    }
    type Row = (Uuid, Option<Uuid>, i64, Vec<String>);
    let row: Option<Row> = sqlx::query_as(
        "SELECT f.title_id, (SELECT e.id FROM file_episodes fe JOIN episodes e ON e.id = fe.episode_id WHERE fe.file_id = f.id ORDER BY e.season, e.number LIMIT 1),
            coalesce(f.duration_ms, 0), ARRAY(SELECT DISTINCT type FROM markers WHERE file_id = f.id)
         FROM files f WHERE f.id = $1 AND f.title_id IS NOT NULL AND NOT f.markers_checked",
    )
    .bind(file)
    .fetch_optional(&st.db)
    .await?;
    let Some((title, episode, duration_ms, mut have)) = row.filter(|r| r.2 > 0) else { return Ok(()) };
    let Some(title) = titles::one(&st.db, title, episode).await? else { return Ok(()) };
    for p in plugins {
        // Что пошло не так, уже записано в журнал плагина
        let Ok((found, _)) = call::<Vec<Marker>>(st, &p, Call::Markers(EpisodeCtx { title: title.clone(), duration_ms })).await else {
            continue;
        };
        for m in found.into_iter().filter(|m| sound(m, duration_ms)) {
            let kind = name(m.kind);
            if have.iter().any(|h| h == kind) {
                continue;
            }
            sqlx::query(
                "INSERT INTO markers (file_id, type, start_ms, end_ms, confidence, source)
                 SELECT id, $2, $3, $4, $5, 'plugin' FROM files WHERE id = $1 AND NOT markers_checked",
            )
            .bind(file)
            .bind(kind)
            .bind(m.start_ms)
            .bind(m.end_ms)
            .bind(CONFIDENCE)
            .execute(&st.db)
            .await?;
            have.push(kind.into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strange_marks_are_dropped() {
        let m = |start_ms, end_ms| sound(&Marker { kind: MarkerKind::Opening, start_ms, end_ms }, 1_400_000);
        assert!(m(0, 90_000) && m(1_310_000, 1_400_000));
        assert!(!m(-5, 90_000) && !m(90_000, 90_000) && !m(90_000, 10) && !m(1_350_000, 1_500_000) && !m(0, 1_300_000));
    }
}
