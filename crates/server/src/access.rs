//! Кому что видно. Решает только этот модуль: маршруты берут отсюда условие для SQL или проверку по id.
//!
//! Медиатека открывает тайтл целиком: он виден, если хотя бы одно его видео лежит в открытой медиатеке.
//! Тайтл без файлов ни одной медиатеке не принадлежит, и его ограничивает только возраст.

use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    AppState,
    auth::User,
    error::{AppError, AppResult},
    media::play::End,
};

impl User {
    /// Условие для SQL: видит ли человек тайтл `t` (таблица titles). Всегда true или false, не NULL.
    pub fn sees(&self) -> String {
        if self.is_admin() {
            return "true".into();
        }
        let mut all = vec!["true".to_string()];
        if let Some(age) = self.max_age {
            all.push(format!("coalesce(t.age <= {age}, false)"));
        }
        if let Some(ids) = &self.library_ids {
            // Подставлять id в текст безопасно: это разобранные uuid
            let ids = ids.iter().map(Uuid::to_string).collect::<Vec<_>>().join(",");
            let files = "SELECT 1 FROM files af WHERE af.title_id = t.id AND af.kind = 'video'";
            all.push(format!("(EXISTS ({files} AND af.library_id = ANY('{{{ids}}}'::uuid[])) OR NOT EXISTS ({files}))"));
        }
        all.join(" AND ")
    }
    /// То же по сводке `x` (таблица title_facts): без похода в файлы каждого тайтла. Сводка бывает только у того, что лежит на сервере.
    pub fn sees_facts(&self) -> String {
        match (self.is_admin(), &self.library_ids) {
            (true, _) => "true".into(),
            (false, None) => self.sees(),
            (false, Some(ids)) => {
                let ids = ids.iter().map(Uuid::to_string).collect::<Vec<_>>().join(",");
                let age = User { library_ids: None, ..self.clone() }.sees();
                format!("{age} AND x.libraries && '{{{ids}}}'::uuid[]")
            }
        }
    }
    /// Открытые медиатеки для условия `$n::uuid[] IS NULL OR library_id = ANY($n)`: когда важен сам файл, а не тайтл.
    pub fn shelves(&self) -> Option<&[Uuid]> {
        self.library_ids.as_deref().filter(|_| !self.is_admin())
    }
    /// Показывать ли то, чего на сервере нет. `certified` — возраст уже проверил провайдер.
    pub fn sees_unknown(&self, certified: bool) -> bool {
        self.age_limit().is_none() || certified
    }
    pub fn age_limit(&self) -> Option<i32> {
        self.max_age.filter(|_| !self.is_admin())
    }
}

/// Скрытый тайтл отвечает так же, как несуществующий.
pub async fn title(db: &PgPool, u: &User, id: Uuid) -> AppResult<()> {
    let open: bool =
        sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT EXISTS (SELECT 1 FROM titles t WHERE t.id = $1 AND {})", u.sees())))
            .bind(id)
            .fetch_one(db)
            .await?;
    if open { Ok(()) } else { Err(AppError::NotFound) }
}

/// Картинка скрыта, если все тайтлы, где она есть, скрыты. Фото людей и прочее открыто всем.
pub async fn image(db: &PgPool, u: &User, id: Uuid) -> AppResult<()> {
    if u.is_admin() || u.max_age.is_none() && u.library_ids.is_none() {
        return Ok(());
    }
    let open: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT coalesce(bool_or({}), true) FROM titles t WHERE t.poster_id = $1 OR t.backdrop_id = $1 OR t.logo_id = $1
            OR t.id IN (SELECT title_id FROM seasons WHERE poster_id = $1 UNION ALL SELECT title_id FROM episodes WHERE still_id = $1
                UNION ALL SELECT title_id FROM files WHERE still_id = $1 OR chapter_images <> '{{}}' AND chapter_images @> ARRAY[$1])",
        u.sees()
    )))
    .bind(id)
    .fetch_one(db)
    .await?;
    if open { Ok(()) } else { Err(AppError::NotFound) }
}

/// Доступ поменялся — у человека, у тайтла или у входа: участники комнат проверяются заново, а просмотр,
/// который больше нельзя, обрывается.
pub async fn enforce(st: &AppState) -> AppResult<()> {
    st.rooms.recheck();
    st.live.poke();
    crate::agent::enforce(st).await?;
    enforce_playing(st).await
}

/// Кто смотрит прямо сейчас, тот должен иметь на это право прямо сейчас.
pub async fn enforce_playing(st: &AppState) -> AppResult<()> {
    let sessions = st.sessions.all();
    if sessions.is_empty() {
        return Ok(());
    }
    let distinct = |mut ids: Vec<Uuid>| {
        ids.sort_unstable();
        ids.dedup();
        ids
    };
    let people = User::load(&st.db, &distinct(sessions.iter().map(|s| s.user_id).collect())).await?;
    let logins: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM sessions WHERE id = ANY($1) AND expires_at > now()")
        .bind(distinct(sessions.iter().map(|s| s.login).collect()))
        .fetch_all(&st.db)
        .await?;
    for s in &sessions {
        let verdict = match people.iter().find(|u| u.id == s.user_id) {
            Some(u) if logins.contains(&s.login) => {
                s.obey(u);
                match u.barred() {
                    Err(e) => Err(e),
                    Ok(()) if !u.is_admin() && u.roles.is_empty() => Err(AppError::NoAccess),
                    Ok(()) => title(&st.db, u, s.title_id).await,
                }
            }
            _ => Err(AppError::Stopped {
                code: "session_closed", message: "вход на этом устройстве закрыт".into()
            }),
        };
        match verdict {
            Ok(()) => {}
            Err(AppError::NotFound) => drop(st.sessions.remove(s.id)),
            Err(AppError::Closed { code, message }) => st.sessions.end(s.id, End::Closed(code, message)),
            Err(AppError::Stopped { code, message }) => st.sessions.end(s.id, End::Stopped(code, message)),
            Err(e @ AppError::NoAccess) => st.sessions.end(s.id, End::Closed("no_access", e.to_string())),
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user(roles: &[&str], max_age: Option<i32>, library_ids: Option<Vec<Uuid>>) -> User {
        User { roles: roles.iter().map(ToString::to_string).collect(), max_age, library_ids, ..User::default() }
    }

    #[test]
    fn barred_people_are_told_why() {
        let code = |u: &User| match u.barred() {
            Err(AppError::Closed { code, .. }) => code,
            _ => "",
        };
        let past = Some(chrono::Utc::now() - chrono::Days::new(1));
        let u = user(&["admin"], None, None);
        assert_eq!(code(&u), "");
        assert_eq!(code(&User { blocked: true, ..u.clone() }), "blocked");
        assert_eq!(code(&User { access_until: past, ..u.clone() }), "access_expired");
        assert_eq!(code(&User { blocked: true, access_until: past, idp_admin: true, ..u }), "");
    }

    #[test]
    fn own_agents_follow_the_right_to_search() {
        let with = |role: &str, own_agent| {
            let own_limits = crate::limits::Limits { own_agent, ..Default::default() };
            User { own_limits, ..user(if role.is_empty() { &[] } else { std::slice::from_ref(&role) }, None, None) }
        };
        for role in ["finder", "downloader"] {
            assert!(with(role, None).may_own_agent() && !with(role, Some(false)).may_own_agent());
        }
        assert!(!with("viewer", None).may_own_agent() && with("viewer", Some(true)).may_own_agent());
        assert!(!with("", Some(true)).may_own_agent() && with("admin", Some(false)).may_own_agent());
        assert!(!User { blocked: true, ..with("finder", None) }.may_own_agent());
    }

    #[test]
    fn own_plugins_are_for_grown_people() {
        let limits = |own_plugins| crate::limits::Limits { own_plugins, ..Default::default() };
        let with = |own_plugins, max_age| User { own_limits: limits(own_plugins), max_age, ..user(&["viewer"], None, None) };
        assert!(with(None, None).may_own_plugins() && !with(Some(false), None).may_own_plugins());
        assert!(!with(None, Some(12)).may_own_plugins() && with(Some(true), Some(12)).may_own_plugins());
        assert!(!User { guest: true, ..with(None, None) }.may_own_plugins());
        assert!(!User { roles: vec![], ..with(Some(true), None) }.may_own_plugins());
    }

    #[test]
    fn limits_are_for_everyone_but_admins() {
        assert_eq!(user(&["viewer"], None, None).sees(), "true");
        assert_eq!(user(&["admin"], Some(0), Some(vec![])).sees(), "true");
        let u = user(&["downloader"], Some(12), Some(vec![Uuid::nil()]));
        assert!(u.sees().contains("t.age <= 12") && u.sees().contains("'{00000000-0000-0000-0000-000000000000}'::uuid[]"), "{}", u.sees());
        assert!(u.sees_facts().contains("t.age <= 12") && u.sees_facts().contains("x.libraries && '{00000000"), "{}", u.sees_facts());
        assert_eq!(user(&["admin"], Some(0), Some(vec![])).sees_facts(), "true");
        assert!(!u.sees_unknown(false) && u.sees_unknown(true));
        assert!(user(&["viewer"], None, Some(vec![])).sees_unknown(false));
        assert!(User { idp_admin: true, ..u }.sees_unknown(false));
    }
}
