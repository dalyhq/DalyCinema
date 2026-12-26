//! Субтитры, которых не хватило человеку: ищутся, пока он уже смотрит, и появляются в плеере сами.

use std::sync::Arc;

use serde_json::{Value, json};

use crate::{
    AppState,
    auth::{User, merge},
    media::play::Session,
    plugins,
    routes::subtitles,
};

/// Дольше искать смысла нет: человек уже привык без них
const WAIT: std::time::Duration = std::time::Duration::from_secs(90);

/// `lang` — язык, которого человеку не хватает.
pub fn look(st: &AppState, u: &User, s: Arc<Session>, lang: String) {
    let (st, user) = (st.clone(), u.id);
    tokio::spawn(async move {
        match tokio::time::timeout(WAIT, find(&st, user, &s, &lang)).await {
            Ok(Ok(())) => {}
            Ok(Err(e)) => tracing::info!(file = %s.file_id, lang, error = format!("{e:#}"), "no subtitles were found by itself"),
            Err(_) => tracing::info!(file = %s.file_id, lang, "plugins are too slow with subtitles"),
        }
    });
}
async fn find(st: &AppState, user: uuid::Uuid, s: &Session, lang: &str) -> anyhow::Result<()> {
    // Второй зритель того же файла поиска не повторяет: итог — и удачный, и нет — помнится неделю
    let first = sqlx::query(
        "INSERT INTO subtitle_tries (file_id, lang) VALUES ($1, $2)
         ON CONFLICT (file_id, lang) DO UPDATE SET at = now() WHERE subtitle_tries.at < now() - interval '7 days'",
    )
    .bind(s.file_id)
    .bind(lang)
    .execute(&st.db)
    .await?;
    if first.rows_affected() == 0 {
        return Ok(());
    }
    let q = subtitles::query(st, s.file_id, Some(lang)).await?;
    let found = match plugins::find_subtitles(st, Some(user), &q).await {
        Ok(found) => found,
        Err(e) => {
            // Не ответил ни один: это не «не нашлось», и завтра стоит спросить снова
            sqlx::query("UPDATE subtitle_tries SET at = now() - interval '6 days' WHERE file_id = $1 AND lang = $2")
                .bind(s.file_id)
                .bind(lang)
                .execute(&st.db)
                .await?;
            return Err(e.into());
        }
    };
    for x in found.into_iter().filter(|x| x.sure && x.lang == lang).take(3) {
        let taken = async {
            let (raw, name, _) = plugins::take_subtitles(st, x.plugin_id, Some(user), &x.id).await?;
            anyhow::ensure!(raw.len() <= subtitles::MAX, "subtitles are too large");
            Ok(subtitles::add(st, s.file_id, &raw, Some(lang.into()), Some(name), true).await?)
        };
        match taken.await {
            Ok(Some(track)) => {
                s.found(track);
                return Ok(());
            }
            // Пока искали, субтитры загрузил человек: его и останутся
            Ok(None) => return Ok(()),
            Err(e) => tracing::info!(file = %s.file_id, lang, error = format!("{e:#}"), "found subtitles do not fit"),
        }
    }
    Ok(())
}
/// Дорожка такой, какой её ждёт плеер.
pub fn shown(s: &Session, track: &crate::routes::tracks::Subtitle) -> Value {
    let (base, mut v) = (format!("/api/playback/{}", s.id), json!(track));
    let ass = (track.format == "ass").then(|| format!("{base}/subs/{}.ass", track.id));
    merge(&mut v, json!({"partMs": null, "vttUrl": format!("{base}/subs/{}.vtt", track.id), "assUrl": ass}));
    v
}
