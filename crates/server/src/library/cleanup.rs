//! Уборка: тайтлы, которые открыли из любопытства и забыли, старые уведомления, записи журнала действий счёт пределов и показы рекомендаций.

use uuid::Uuid;

use crate::{AppState, images};

/// Видео никогда не было, никто не отметил, не оценил и не открывал месяц.
const FORGOTTEN: &str = "opened_at < now() - interval '30 days'
    AND NOT EXISTS (SELECT 1 FROM files f WHERE f.title_id = t.id)
    AND NOT EXISTS (SELECT 1 FROM downloads d WHERE d.title_id = t.id)
    AND NOT EXISTS (SELECT 1 FROM follows w WHERE w.title_id = t.id)
    AND NOT EXISTS (SELECT 1 FROM requests r WHERE r.title_id = t.id)
    AND NOT EXISTS (SELECT 1 FROM release_waits r WHERE r.title_id = t.id)
    AND NOT EXISTS (SELECT 1 FROM user_titles u WHERE u.title_id = t.id AND (u.in_list OR u.liked <> 0 OR u.status IS NOT NULL OR u.score IS NOT NULL))
    AND NOT EXISTS (SELECT 1 FROM collection_titles c WHERE c.title_id = t.id)
    AND NOT EXISTS (SELECT 1 FROM playlist_items p WHERE p.title_id = t.id)
    AND NOT EXISTS (SELECT 1 FROM watch_state w WHERE w.title_id = t.id)
    AND NOT EXISTS (SELECT 1 FROM watch_log w WHERE w.title_id = t.id)";

pub async fn run(st: &AppState) -> anyhow::Result<()> {
    sqlx::query("DELETE FROM notifications WHERE at < now() - interval '60 days'").execute(&st.db).await?;
    sqlx::query("DELETE FROM audit WHERE at < now() - interval '180 days'").execute(&st.db).await?;
    super::looks::sweep(&st.db).await?;
    sqlx::query("DELETE FROM asked WHERE at < now() - interval '30 days'").execute(&st.db).await?;
    sqlx::query("DELETE FROM impressions WHERE shown_at < now() - interval '180 days'").execute(&st.db).await?;
    sqlx::query("DELETE FROM flows WHERE last_at < now() - $1::interval").bind(crate::flow::KEEP).execute(&st.db).await?;
    sqlx::query("DELETE FROM anime_cache WHERE at < now() - interval '60 days'").execute(&st.db).await?;
    sqlx::query("DELETE FROM anime_imports WHERE at < now() - interval '30 days'").execute(&st.db).await?;
    let mut tx = st.db.begin().await?;
    // Замок не даст отметить тайтл, пока он удаляется
    let titles: Vec<Uuid> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT id FROM titles t WHERE {FORGOTTEN} FOR UPDATE")))
        .fetch_all(&mut *tx)
        .await?;
    if titles.is_empty() {
        return Ok(());
    }
    let people: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT person_id FROM credits c WHERE title_id = ANY($1) AND NOT EXISTS (SELECT 1 FROM credits o WHERE o.person_id = c.person_id AND o.title_id <> ALL($1))
            AND NOT EXISTS (SELECT 1 FROM favorite_people l WHERE l.person_id = c.person_id)",
    )
    .bind(&titles)
    .fetch_all(&mut *tx)
    .await?;
    let pictures: Vec<Uuid> = sqlx::query_scalar(
        "SELECT i FROM titles, unnest(ARRAY[poster_id, backdrop_id, logo_id]) i WHERE id = ANY($1) AND i IS NOT NULL
         UNION SELECT poster_id FROM seasons WHERE title_id = ANY($1) AND poster_id IS NOT NULL
         UNION SELECT still_id FROM episodes WHERE title_id = ANY($1) AND still_id IS NOT NULL
         UNION SELECT photo_id FROM people WHERE id = ANY($2) AND photo_id IS NOT NULL",
    )
    .bind(&titles)
    .bind(&people)
    .fetch_all(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM titles WHERE id = ANY($1)").bind(&titles).execute(&mut *tx).await?;
    sqlx::query("DELETE FROM people WHERE id = ANY($1)").bind(&people).execute(&mut *tx).await?;
    // Ту же картинку мог взять и другой тайтл
    let gone: Vec<(Uuid, Option<String>)> = sqlx::query_as(
        "DELETE FROM images i WHERE id = ANY($1)
            AND NOT EXISTS (SELECT 1 FROM titles WHERE poster_id = i.id OR backdrop_id = i.id OR logo_id = i.id)
            AND NOT EXISTS (SELECT 1 FROM seasons WHERE poster_id = i.id)
            AND NOT EXISTS (SELECT 1 FROM episodes WHERE still_id = i.id)
            AND NOT EXISTS (SELECT 1 FROM people WHERE photo_id = i.id) RETURNING id, ext",
    )
    .bind(&pictures)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    for (id, ext) in &gone {
        images::remove(st, *id, ext.as_deref()).await;
    }
    tracing::info!(titles = titles.len(), images = gone.len(), "forgotten titles removed");
    Ok(())
}
