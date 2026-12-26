//! Секреты, которые раньше лежали в базе открыто: сервер шифрует их при запуске, один раз.

use uuid::Uuid;

use crate::{AppState, crypto::Vault};

pub const TMDB: &str = "settings:tmdb";
pub const GIF: &str = "settings:gif";

/// Где лежат: таблица, столбец и чей это секрет.
const PLACES: [(&str, &str, &str); 3] =
    [("indexers", "api_key", "indexer"), ("indexers", "cookie", "indexer"), ("webhooks", "url", "webhook")];

pub fn place(owner: &str, id: Uuid, what: &str) -> String {
    format!("{owner}:{id}:{what}")
}

pub async fn seal_old(st: &AppState) -> anyhow::Result<()> {
    let mut tx = st.db.begin().await?;
    let mut n = 0;
    for (table, column, owner) in PLACES {
        let rows: Vec<(Uuid, String)> =
            sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT id, {column} FROM {table} WHERE {column} IS NOT NULL FOR UPDATE")))
                .fetch_all(&mut *tx)
                .await?;
        for (id, open) in rows.into_iter().filter(|(_, text)| !Vault::is_sealed(text)) {
            let sealed = st.vault.seal(&place(owner, id, column), &open)?;
            let set = format!("UPDATE {table} SET {column} = $2 WHERE id = $1");
            sqlx::query(sqlx::AssertSqlSafe(set)).bind(id).bind(sealed).execute(&mut *tx).await?;
            n += 1;
        }
    }
    let key: Option<String> = sqlx::query_scalar("SELECT data->>'tmdbKey' FROM server_settings FOR UPDATE").fetch_one(&mut *tx).await?;
    if let Some(open) = key.filter(|k| !k.is_empty() && !Vault::is_sealed(k)) {
        let set = "UPDATE server_settings SET data = jsonb_set(data, '{tmdbKey}', to_jsonb($1::text))";
        sqlx::query(set).bind(st.vault.seal(TMDB, &open)?).execute(&mut *tx).await?;
        n += 1;
    }
    tx.commit().await?;
    if n > 0 {
        tracing::info!(secrets = n, "old secrets are encrypted");
    }
    Ok(())
}
