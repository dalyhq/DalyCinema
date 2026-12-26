//! Чего медиатека просит сверх каталога: свежие описания, субтитры на нужных языках, кадры к главам.
//! Спрашивается при каждом обходе, понемногу: большая медиатека догонит за несколько обходов.

use serde_json::json;
use sqlx::{PgPool, types::Json};
use uuid::Uuid;

use super::{file_name, options::Options, queue_metadata};
use crate::{
    AppState,
    jobs::{self, New},
    plugins,
    routes::subtitles as subs,
};

const PASS: i64 = 500;

/// Языки из `$2`, которых нет ни в самом файле, ни рядом и которых не спрашивали неделю.
const MISSING: &str = "SELECT w FROM unnest($2::text[]) WITH ORDINALITY x(w, n)
    WHERE NOT EXISTS (SELECT 1 FROM subtitle_tries s WHERE s.file_id = $1 AND s.lang = w AND s.at > now() - interval '7 days')
        AND NOT EXISTS (SELECT 1 FROM tracks t JOIN files o ON o.id = t.file_id JOIN files f ON f.id = $1
            WHERE t.kind = 'subtitle' AND NOT t.forced AND t.lang = w AND NOT o.missing AND (o.id = f.id OR o.kind = 'subtitle' AND o.title_id = f.title_id
                AND (NOT EXISTS (SELECT 1 FROM file_episodes WHERE file_id = f.id)
                    OR EXISTS (SELECT 1 FROM file_episodes a JOIN file_episodes b USING (episode_id) WHERE a.file_id = f.id AND b.file_id = o.id)))) ORDER BY n";

async fn missing(db: &PgPool, file: Uuid, langs: &[String]) -> sqlx::Result<Vec<String>> {
    sqlx::query_scalar(MISSING).bind(file).bind(langs).fetch_all(db).await
}

async fn queue(db: &PgPool, kind: &str, file: Uuid, label: String) -> sqlx::Result<()> {
    jobs::enqueue(db, New { kind, key: file.to_string(), label, priority: 1, payload: json!({}) }).await
}

/// Подготовленный файл: что ещё ему нужно.
pub async fn file(st: &AppState, id: Uuid) -> anyhow::Result<()> {
    let row: Option<(Json<Options>, String, bool)> = sqlx::query_as(
        "SELECT l.options, f.path, jsonb_array_length(f.chapters) > cardinality(f.chapter_images) FROM files f JOIN libraries l ON l.id = f.library_id
         WHERE f.id = $1 AND f.kind = 'video' AND f.torrent_id IS NULL AND f.state = 'matched'",
    )
    .bind(id)
    .fetch_optional(&st.db)
    .await?;
    let Some((Json(o), path, bare)) = row else { return Ok(()) };
    if o.chapter_images && bare {
        queue(&st.db, "chapters", id, format!("Кадры к главам: {}", file_name(&path))).await?;
    }
    if !o.subtitle_langs.is_empty() && plugins::finds_subtitles(&st.db).await? && !missing(&st.db, id, &o.subtitle_langs).await?.is_empty()
    {
        queue(&st.db, "subtitles", id, format!("Поиск субтитров: {}", file_name(&path))).await?;
    }
    Ok(())
}

pub async fn library(st: &AppState, id: Uuid) -> anyhow::Result<()> {
    let Json(o): Json<Options> = sqlx::query_scalar("SELECT options FROM libraries WHERE id = $1").bind(id).fetch_one(&st.db).await?;
    if let Some(days) = o.refresh_days {
        let old: Vec<Uuid> = sqlx::query_scalar(
            "SELECT t.id FROM titles t WHERE t.metadata_at < now() - make_interval(days => $2)
                AND EXISTS (SELECT 1 FROM files f WHERE f.title_id = t.id AND f.library_id = $1 AND f.kind = 'video' AND NOT f.missing) ORDER BY t.metadata_at LIMIT $3",
        )
        .bind(id)
        .bind(days)
        .bind(PASS)
        .fetch_all(&st.db)
        .await?;
        for t in old {
            queue_metadata(&st.db, t, json!({})).await?;
        }
    }
    let ask = !o.subtitle_langs.is_empty() && plugins::finds_subtitles(&st.db).await?;
    if !o.chapter_images && !ask {
        return Ok(());
    }
    // Неготовые файлы спросят сами, когда подготовятся
    let files: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM files f WHERE library_id = $1 AND kind = 'video' AND state = 'matched' AND NOT missing AND torrent_id IS NULL AND analyzed_at IS NOT NULL
            AND ($2 AND jsonb_array_length(chapters) > cardinality(chapter_images)
                OR $3 AND (SELECT count(*) FROM subtitle_tries s WHERE s.file_id = f.id AND s.lang = ANY($4) AND s.at > now() - interval '7 days') < cardinality($4))
         ORDER BY id DESC LIMIT $5",
    )
    .bind(id)
    .bind(o.chapter_images)
    .bind(ask)
    .bind(&o.subtitle_langs)
    .bind(PASS)
    .fetch_all(&st.db)
    .await?;
    for f in files {
        file(st, f).await?;
    }
    Ok(())
}

/// Ищет плагинами недостающие субтитры и берёт первые подходящие.
pub async fn subtitles(st: &AppState, id: Uuid) -> anyhow::Result<()> {
    let row: Option<Json<Options>> =
        sqlx::query_scalar("SELECT l.options FROM files f JOIN libraries l ON l.id = f.library_id WHERE f.id = $1 AND f.title_id IS NOT NULL AND NOT f.missing")
            .bind(id)
            .fetch_optional(&st.db)
            .await?;
    let Some(Json(o)) = row else { return Ok(()) };
    for lang in missing(&st.db, id, &o.subtitle_langs).await? {
        let code = dalycinema_naming::lang_code(&lang).unwrap_or(&lang);
        let found = plugins::find_subtitles(st, None, &subs::query(st, id, Some(code)).await?).await?;
        // Плагин ответил — неделю об этом языке не спрашиваем, нашлось что-нибудь или нет
        sqlx::query("INSERT INTO subtitle_tries (file_id, lang) VALUES ($1, $2) ON CONFLICT (file_id, lang) DO UPDATE SET at = now()")
            .bind(id)
            .bind(&lang)
            .execute(&st.db)
            .await?;
        let fit: Vec<_> = found.into_iter().filter(|s| s.lang == code).take(3).collect();
        for s in &fit {
            let taken = async {
                let (raw, name, _) = plugins::take_subtitles(st, s.plugin_id, None, &s.id).await?;
                anyhow::ensure!(raw.len() <= subs::MAX, "subtitles are too large");
                subs::save(st, id, &raw, Some(code.to_string()), Some(name)).await?;
                anyhow::Ok(())
            };
            match taken.await {
                Ok(()) => break,
                Err(e) => tracing::info!(file = %id, lang, error = format!("{e:#}"), "found subtitles do not fit"),
            }
        }
    }
    Ok(())
}
