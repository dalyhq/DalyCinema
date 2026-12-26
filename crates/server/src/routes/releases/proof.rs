//! Сайт изменился: источник отвечает без ошибок, но перестал находить то, что находил раньше.
//!
//! Пусто бывает и по делу, поэтому после нескольких пустых ответов подряд источнику повторяют запросы, на которые он
//! раньше отвечал. Молчит и на них — дело не в запросах.

use std::sync::Arc;

use dalycinema_plugin as plugin;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{Indexer, Trouble, Watching, notices};
use crate::{AppState, notices::Data};

/// Столько пустых ответов подряд — повод проверить
const BLANKS: i32 = 3;
/// Запросов в запасе: один мог устареть и сам
const PROOFS: usize = 3;
/// Меньше находок — слишком шаткое доказательство
const SURE: usize = 2;

/// Запрос, на который источник отвечал находками.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Proof {
    q: plugin::Query,
    /// Под чьим аккаунтом: под другим видно может быть меньше
    person: Option<Uuid>,
}

/// Свежий запрос встаёт первым; по одному на тайтл.
fn with(mut list: Vec<Proof>, new: Proof) -> Vec<Proof> {
    let about = |q: &plugin::Query| (q.tmdb, q.anilist, if q.tmdb.or(q.anilist).is_none() { q.words.clone() } else { vec![] });
    list.retain(|p| p.person == new.person && about(&p.q) != about(&new.q));
    list.insert(0, new);
    list.truncate(PROOFS);
    list
}

pub fn key(id: Uuid) -> String {
    format!("changed:{id}")
}

impl Indexer {
    /// Источник ответил без ошибки и нашёл столько-то.
    pub(super) async fn witness(self: &Arc<Self>, st: &AppState, q: &plugin::Query, found: usize) {
        let done = if found > 0 { self.found_some(st, q, found).await } else { self.found_none(st).await };
        if let Err(e) = done {
            tracing::error!(error = %e, "cannot note what a source finds");
        }
    }
    async fn found_some(&self, st: &AppState, q: &plugin::Query, found: usize) -> sqlx::Result<()> {
        let proofs = (found >= SURE).then(|| with(self.proofs.0.clone(), Proof { q: q.clone(), person: self.person }));
        let was: bool = sqlx::query_scalar(
            "WITH was AS (SELECT changed_at IS NOT NULL AS c FROM indexers WHERE id = $1 FOR UPDATE)
             UPDATE indexers SET blanks = 0, changed_at = NULL, proofs = coalesce($2, proofs) FROM was WHERE id = $1 RETURNING was.c",
        )
        .bind(self.id)
        .bind(proofs.map(sqlx::types::Json))
        .fetch_one(&st.db)
        .await?;
        if was {
            notices::healed(&st.db, &key(self.id)).await;
        }
        Ok(())
    }
    async fn found_none(self: &Arc<Self>, st: &AppState) -> sqlx::Result<()> {
        sqlx::query("UPDATE indexers SET blanks = blanks + 1 WHERE id = $1").bind(self.id).execute(&st.db).await?;
        // Проверяет кто-то один и не чаще раза в час
        let due: Option<sqlx::types::Json<Vec<Proof>>> = sqlx::query_scalar(
            "UPDATE indexers SET proved_at = now() WHERE id = $1 AND blanks >= $2 AND changed_at IS NULL
                AND (proved_at IS NULL OR proved_at < now() - interval '1 hour') RETURNING proofs",
        )
        .bind(self.id)
        .bind(BLANKS)
        .fetch_optional(&st.db)
        .await?;
        let mine: Vec<Proof> = due.map(|p| p.0).unwrap_or_default().into_iter().filter(|p| p.person == self.person).collect();
        if !mine.is_empty() {
            let (me, st) = (self.clone(), st.clone());
            tokio::spawn(async move { me.prove(&st, mine).await });
        }
        Ok(())
    }
    /// Повторяет то, что раньше находилось. Ошибка — не доказательство: о ней скажет обычный учёт отказов.
    async fn prove(&self, st: &AppState, proofs: Vec<Proof>) {
        for p in proofs {
            match self.find(st, &p.q, Watching::default(), &|_| {}).await {
                Ok(found) if found.is_empty() => {}
                _ => return,
            }
        }
        let set = sqlx::query("UPDATE indexers SET changed_at = now() WHERE id = $1 AND blanks > 0 AND changed_at IS NULL").bind(self.id);
        match set.execute(&st.db).await {
            Ok(r) if r.rows_affected() > 0 => {
                tracing::warn!(source = self.name, "a source no longer finds what it used to");
                self.tell_changed(st).await;
            }
            Ok(_) => {}
            Err(e) => tracing::error!(error = %e, "cannot note a changed source"),
        }
    }
    async fn tell_changed(&self, st: &AppState) {
        let owner: Option<Uuid> = match self.plugin_id {
            Some(p) => sqlx::query_scalar("SELECT owner_id FROM plugins WHERE id = $1").bind(p).fetch_one(&st.db).await.unwrap_or(None),
            None => None,
        };
        // О личном плагине говорят его хозяину: чинить его ему
        let own = owner.is_some();
        let trouble = Trouble::Changed { name: self.name.clone(), plugin: self.plugin_id, own };
        notices::trouble_for(st, owner, &key(self.id), None, Data { trouble: Some(trouble), ..Data::default() }).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proofs_are_about_different_titles() {
        let ask = |tmdb: Option<i64>, w: &str| plugin::Query { tmdb, words: vec![w.into()], ..plugin::Query::default() };
        let of = |q| Proof { q, person: None };
        let mut list = vec![];
        for q in [ask(Some(1), "Маяк 2024"), ask(Some(1), "Маяк"), ask(Some(2), "Станция"), ask(None, "маяк"), ask(None, "Маяк S01")]
        {
            list = with(list, of(q));
        }
        assert_eq!(list.iter().map(|p| p.q.words[0].as_str()).collect::<Vec<_>>(), ["Маяк S01", "маяк", "Станция"]);
        // Запросы под чужим аккаунтом о своём не говорят
        let other = with(list, Proof { q: ask(Some(3), "Берег"), person: Some(Uuid::nil()) });
        assert_eq!(other.len(), 1);
    }
}
