//! Уведомления: кому сообщить и какими словами. Наружу то же самое уносят вебхуки, см. [`crate::webhooks`].
//!
//! Сбой уведомления не мешает делу, о котором оно: ошибка остаётся в журнале.

use std::{collections::BTreeMap, path::PathBuf};

use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, PgPool, types::Json};
use uuid::Uuid;

use crate::{
    AppState, access,
    auth::User,
    error::{AppError, AppResult},
    library::{self, anime::dubs, follow::choice},
    say::Lang,
    webhooks,
};

/// Меньше — пора сказать админу
pub const LOW_SPACE: u64 = 5 << 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "text", rename_all = "lowercase")]
pub enum Kind {
    Episode,
    Available,
    Request,
    Approved,
    Declined,
    Problem,
    /// Запрос в друзья или согласие на него
    Friend,
    /// Друг зовёт смотреть вместе
    Invite,
    /// Друг советует кино
    Advice,
    /// Фильм, о котором просили сказать, вышел в хорошем качестве
    Released,
    /// Человек жалуется на человека
    Report,
}
impl Kind {
    /// Касается только самих людей: вебхукам сервера об этом знать незачем.
    pub fn personal(self) -> bool {
        matches!(self, Self::Friend | Self::Invite | Self::Advice | Self::Released | Self::Report)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Trouble {
    /// Источник раздач не отвечает
    Source { name: String },
    /// Источник отвечает, но не находит того, что находил: сайт изменился. `own` — плагин личный, чинить его хозяину
    Changed { name: String, plugin: Option<Uuid>, own: bool },
    /// Мало места на диске
    Space,
    /// Вышло давно, а подходящей раздачи нет
    Lost,
}

/// Из чего складывается фраза.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Data {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub episodes: Vec<choice::Ep>,
    /// В чьей озвучке вышли серии; об этом говорят тому, кто её ждёт
    #[serde(skip_serializing_if = "Option::is_none")]
    pub studio: Option<String>,
    /// Серии есть только в раздачах
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub release: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trouble: Option<Trouble>,
    /// Кто просит
    #[serde(skip_serializing_if = "Option::is_none")]
    pub who: Option<String>,
    /// Он же: когда человек удалит аккаунт, уйдёт и то, что здесь о нём сказано
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by: Option<Uuid>,
    /// На кого жалуются
    #[serde(skip_serializing_if = "Option::is_none")]
    pub about: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub report: Option<Uuid>,
    /// Слова просящего или причина отказа
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request: Option<Uuid>,
    /// Комната, куда зовут
    #[serde(skip_serializing_if = "Option::is_none")]
    pub room: Option<Uuid>,
    /// Согласился дружить; иначе только просит
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub agreed: bool,
    /// Дня выхода никто не назвал, но с премьеры прошло полгода
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub overdue: bool,
}

#[derive(Clone, Debug)]
pub struct Event {
    pub kind: Kind,
    pub title: Option<Uuid>,
    pub data: Data,
}

// ─── Слова ───

fn episodes(eps: &[choice::Ep], lang: Lang) -> String {
    let one = |(season, a, b): (i32, i32, i32)| {
        let n = if a == b { a.to_string() } else { format!("{a}–{b}") };
        match (season, a == b) {
            (0, true) => lang.fill("notice.episodes.special", &[("n", &n)]),
            (0, false) => lang.fill("notice.episodes.specials", &[("n", &n)]),
            (_, true) => lang.fill("notice.episodes.one", &[("season", &season), ("n", &n)]),
            (_, false) => lang.fill("notice.episodes.many", &[("season", &season), ("n", &n)]),
        }
    };
    choice::runs(eps.iter().copied()).into_iter().map(one).collect::<Vec<_>>().join("; ")
}

/// Заголовок и текст. `name` — название тайтла.
pub fn words(kind: Kind, name: Option<String>, d: &Data, lang: Lang) -> (String, String) {
    let after =
        |text: &str, more: &str| if more.is_empty() { text.into() } else { lang.fill("format.more", &[("text", &text), ("more", &more)]) };
    let note = d.note.as_deref().unwrap_or_default();
    let who = d.who.as_deref().unwrap_or("—");
    let one = d.episodes.len() == 1;
    let episodes = episodes(&d.episodes, lang);
    let text = match kind {
        Kind::Friend => {
            let text = if d.agreed { lang.say("notice.friend.agreed") } else { lang.say("notice.friend.asks") };
            return (who.into(), text.into());
        }
        Kind::Report => {
            let about = d.about.as_deref().unwrap_or("—");
            let said = lang.fill("notice.report.text", &[("who", &who), ("about", &about)]);
            return (lang.say("notice.report.title").into(), after(&said, note));
        }
        Kind::Invite => lang.fill("notice.invite", &[("who", &who)]),
        Kind::Advice => after(&lang.fill("notice.advice", &[("who", &who)]), note),
        Kind::Episode if let Some(studio) = &d.studio => {
            let text = if one {
                lang.fill("notice.dub.one", &[("studio", studio), ("episodes", &episodes)])
            } else {
                lang.fill("notice.dub.many", &[("studio", studio), ("episodes", &episodes)])
            };
            if d.release { lang.fill("notice.dub.release", &[("text", &text)]) } else { text }
        }
        Kind::Episode if one => after(lang.say("notice.new.one"), &episodes),
        Kind::Episode => after(lang.say("notice.new.many"), &episodes),
        Kind::Available => lang.say("notice.available").into(),
        Kind::Released if d.overdue => lang.say("notice.overdue").into(),
        Kind::Released => lang.say("notice.released").into(),
        Kind::Approved => lang.say("notice.approved").into(),
        Kind::Declined => after(lang.say("notice.declined"), note),
        Kind::Request => after(&lang.fill("notice.request", &[("who", &who)]), note),
        Kind::Problem => match &d.trouble {
            Some(Trouble::Source { name }) => return (name.clone(), lang.say("notice.source").into()),
            Some(Trouble::Changed { name, .. }) => return (name.clone(), lang.say("notice.changed").into()),
            Some(Trouble::Space) => return (lang.say("notice.space.title").into(), lang.say("notice.space.text").into()),
            _ => after(lang.say("notice.lost"), &episodes),
        },
    };
    (name.unwrap_or_default(), text)
}

/// Куда ведёт уведомление.
pub fn href(title: Option<Uuid>, d: &Data) -> String {
    match (title, &d.trouble) {
        _ if d.request.is_some() => "/requests".into(),
        _ if d.report.is_some() => "/admin/reports".into(),
        (Some(id), _) if d.room.is_some() => format!("/watch/{id}?room={}", d.room.unwrap_or_default()),
        (Some(id), _) => format!("/title/{id}"),
        (None, Some(Trouble::Source { .. } | Trouble::Changed { plugin: None, .. })) => "/admin/sources".into(),
        (None, Some(Trouble::Changed { own: true, .. })) => "/settings/plugins".into(),
        (None, Some(Trouble::Changed { plugin: Some(id), .. })) => format!("/admin/plugins/{id}"),
        _ if d.who.is_some() => "/friends".into(),
        _ => "/admin/system".into(),
    }
}

// ─── Кому ───

const ADMIN: &str = "(idp_admin OR 'admin' = ANY(roles))";

async fn people(db: &PgPool, which: &str) -> sqlx::Result<Vec<Uuid>> {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT id FROM users WHERE {which}"))).fetch_all(db).await
}

/// Кому из них виден тайтл.
async fn allowed(db: &PgPool, title: Option<Uuid>, to: &[Uuid]) -> AppResult<Vec<Uuid>> {
    let Some(title) = title else { return Ok(to.to_vec()) };
    let mut seen = Vec::new();
    for u in User::load(db, to).await? {
        match access::title(db, &u, title).await {
            Ok(()) => seen.push(u.id),
            Err(AppError::NotFound) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(seen)
}

/// Сообщает этим людям и вебхукам.
pub async fn tell(st: &AppState, to: &[Uuid], e: Event) {
    let sent = async {
        let to = allowed(&st.db, e.title, to).await?;
        sqlx::query("INSERT INTO notifications (user_id, kind, title_id, data) SELECT u, $2, $3, $4 FROM unnest($1::uuid[]) u")
            .bind(&to)
            .bind(e.kind)
            .bind(e.title)
            .bind(Json(&e.data))
            .execute(&st.db)
            .await?;
        st.live.poke();
        crate::hub::outbox::notice(st, &to, &e).await;
        AppResult::Ok(())
    };
    match sent.await {
        Ok(()) if e.kind.personal() => {}
        Ok(()) => webhooks::fire(st, e),
        Err(error) => tracing::error!(%error, "cannot notify"),
    }
}

/// Новая заявка — тем, кто её решает.
pub async fn requested(st: &AppState, by: &User, request: Uuid, title: Uuid, note: Option<String>) {
    match people(&st.db, &format!("{ADMIN} OR 'approver' = ANY(roles)")).await {
        Ok(mut to) => {
            to.retain(|id| *id != by.id);
            let data = Data { who: Some(by.name.clone()), by: Some(by.id), note, request: Some(request), ..Data::default() };
            tell(st, &to, Event { kind: Kind::Request, title: Some(title), data }).await;
        }
        Err(e) => tracing::error!(error = %e, "cannot notify"),
    }
}

/// Жалоба — администраторам, кроме того, кто пожаловался.
pub async fn reported(st: &AppState, by: Uuid, data: Data) {
    match people(&st.db, ADMIN).await {
        Ok(mut to) => {
            to.retain(|id| *id != by);
            tell(st, &to, Event { kind: Kind::Report, title: None, data }).await;
        }
        Err(e) => tracing::error!(error = %e, "cannot notify"),
    }
}

/// Заявка решена: звать к ней больше незачем.
pub async fn resolved(db: &PgPool, request: Uuid) -> sqlx::Result<()> {
    sqlx::query("UPDATE notifications SET read = true WHERE kind = 'request' AND NOT read AND data->>'request' = $1::text")
        .bind(request)
        .execute(db)
        .await?;
    Ok(())
}

// ─── Беды ───

/// Говорит админам о беде один раз: повторы молчат, пока её не снимет [`mended`].
pub async fn trouble(st: &AppState, key: &str, title: Option<Uuid>, data: Data) {
    trouble_for(st, None, key, title, data).await;
}
/// То же, но беда не общая: `to` — чья она. Вебхукам сервера о чужом личном знать незачем.
pub async fn trouble_for(st: &AppState, to: Option<Uuid>, key: &str, title: Option<Uuid>, data: Data) {
    let sent = sqlx::query(sqlx::AssertSqlSafe(format!(
        "INSERT INTO notifications (user_id, kind, title_id, data, key) SELECT id, 'problem', $1, $2, $3 FROM users WHERE CASE WHEN $4::uuid IS NULL THEN {ADMIN} ELSE id = $4 END ON CONFLICT (user_id, key) DO NOTHING"
    )))
    .bind(title)
    .bind(Json(&data))
    .bind(key)
    .bind(to)
    .execute(&st.db)
    .await;
    match sent {
        Ok(r) if r.rows_affected() > 0 => {
            st.live.poke();
            if to.is_none() {
                webhooks::fire(st, Event { kind: Kind::Problem, title, data });
            }
        }
        Ok(_) => {}
        Err(e) => tracing::error!(error = %e, "cannot notify"),
    }
}
/// Беда прошла. Мигающая не должна напоминать о себе чаще раза в сутки.
pub async fn mended(db: &PgPool, key: &str) {
    let done = sqlx::query("UPDATE notifications SET key = NULL WHERE key = $1 AND at < now() - interval '1 day'").bind(key).execute(db);
    if let Err(e) = done.await {
        tracing::error!(error = %e, "cannot update notifications");
    }
}

/// Беда точно прошла: случится снова — скажем снова.
pub async fn healed(db: &PgPool, key: &str) {
    if let Err(e) = sqlx::query("UPDATE notifications SET key = NULL WHERE key = $1").bind(key).execute(db).await {
        tracing::error!(error = %e, "cannot update notifications");
    }
}

/// Хватает ли места там, где лежат медиа и данные.
pub async fn check_space(st: &AppState) -> anyhow::Result<()> {
    let mut paths: Vec<PathBuf> = sqlx::query_scalar::<_, String>("SELECT unnest(ARRAY[path] || extra_paths) FROM libraries WHERE enabled")
        .fetch_all(&st.db)
        .await?
        .into_iter()
        .map(Into::into)
        .collect();
    paths.push(st.config.data_dir.clone());
    match library::free_space(paths).await? {
        Some(free) if free < LOW_SPACE => trouble(st, "space", None, Data { trouble: Some(Trouble::Space), ..Data::default() }).await,
        _ => mended(&st.db, "space").await,
    }
    Ok(())
}

// ─── Новые серии ───

/// Появилось видео — но не из медиатеки, которую обходят впервые: там новое всё, и это не новости.
/// Взятое слежением сперва проверяется, см. `follow::settle`.
const ARRIVED: &str =
    "NOT e.announced AND EXISTS (SELECT 1 FROM file_episodes fe JOIN files f ON f.id = fe.file_id JOIN libraries l ON l.id = f.library_id
        WHERE fe.episode_id = e.id AND f.kind = 'video' AND f.state = 'matched' AND NOT f.missing AND l.last_scan_at IS NOT NULL
            AND NOT EXISTS (SELECT 1 FROM grabs g WHERE g.id = f.grab_id AND g.checked_at IS NULL))";

/// Кто ждёт новых серий тайтла: смотрит, держит в списке, следит. Просившему скажет исполненная заявка.
pub const WAITING: &str = "SELECT u.id FROM users u WHERE (u.idp_admin OR u.roles <> '{}')
        AND NOT EXISTS (SELECT 1 FROM requests r WHERE r.user_id = u.id AND r.title_id = $1 AND r.state = 'approved')
        AND (EXISTS (SELECT 1 FROM user_titles x WHERE x.user_id = u.id AND x.title_id = $1 AND x.in_list)
            OR EXISTS (SELECT 1 FROM follows w WHERE w.user_id = u.id AND w.title_id = $1)
            OR EXISTS (SELECT 1 FROM watch_state w WHERE w.user_id = u.id AND w.title_id = $1 AND w.updated_at > now() - interval '180 days')
                AND NOT EXISTS (SELECT 1 FROM user_titles x WHERE x.user_id = u.id AND x.title_id = $1 AND x.hidden))";

/// Кладёт уведомление о сериях. Вышедшие в один день дополняют то, которое ещё не прочли.
async fn put(db: &mut PgConnection, to: &[Uuid], title: Uuid, data: &Data) -> sqlx::Result<()> {
    let told: Vec<Uuid> = sqlx::query_scalar(
        "UPDATE notifications SET at = now(), data = jsonb_set(data, '{episodes}', data->'episodes' || $3)
         WHERE user_id = ANY($1) AND title_id = $2 AND kind = 'episode' AND NOT read AND at > now() - interval '1 day'
            AND data->>'studio' IS NOT DISTINCT FROM $4 AND coalesce((data->>'release')::boolean, false) = $5 RETURNING user_id",
    )
    .bind(to)
    .bind(title)
    .bind(Json(&data.episodes))
    .bind(&data.studio)
    .bind(data.release)
    .fetch_all(&mut *db)
    .await?;
    sqlx::query("INSERT INTO notifications (user_id, kind, title_id, data) SELECT u, 'episode', $2, $3 FROM unnest($1::uuid[]) u WHERE u <> ALL($4)")
        .bind(to)
        .bind(title)
        .bind(Json(data))
        .bind(&told)
        .execute(db)
        .await?;
    Ok(())
}

/// Сообщает о сериях, которые появились с прошлого раза.
pub async fn new_episodes(st: &AppState) -> AppResult<()> {
    let mut tx = st.db.begin().await?;
    // Обход папки и часы зовут сюда одновременно: соседние серии не должны разойтись по двум уведомлениям
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('new_episodes'))").execute(&mut *tx).await?;
    // Озвучка — первой: кому сказали о ней, тому просто «новая серия» уже не нужна
    let news = dubs::news(&mut tx).await?;
    // Уходят в DalyHub, когда всё сохранено
    let mut letters = Vec::new();
    for n in &news {
        let to = allowed(&st.db, Some(n.title_id), &[n.user_id]).await?;
        let data = Data { episodes: n.episodes(), studio: Some(n.studio.clone()), release: !n.here, ..Data::default() };
        put(&mut tx, &to, n.title_id, &data).await?;
        letters.push((to, Event { kind: Kind::Episode, title: Some(n.title_id), data }));
    }
    let fresh: Vec<(Uuid, bool, Vec<i32>, Vec<i32>)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "WITH new AS (UPDATE episodes e SET announced = true WHERE {ARRIVED} RETURNING title_id, season, number)
         SELECT title_id, EXISTS (SELECT 1 FROM episodes o WHERE o.title_id = new.title_id AND o.announced),
                array_agg(season ORDER BY season, number), array_agg(number ORDER BY season, number) FROM new GROUP BY title_id"
    )))
    .fetch_all(&mut *tx)
    .await?;
    let mut events = Vec::new();
    for (title, known, seasons, numbers) in fresh {
        let to: Vec<Uuid> = sqlx::query_scalar(WAITING).bind(title).fetch_all(&mut *tx).await?;
        let to = allowed(&st.db, Some(title), &to).await?;
        let data = Data { episodes: seasons.into_iter().zip(numbers).collect(), ..Data::default() };
        let told: Vec<(Uuid, i32, i32)> = sqlx::query_as(
            "SELECT d.user_id, e.season, e.number FROM dub_told d JOIN episodes e ON e.id = d.episode_id WHERE e.title_id = $1 AND d.user_id = ANY($2)",
        )
        .bind(title)
        .bind(&to)
        .fetch_all(&mut *tx)
        .await?;
        // О каких сериях сказать: тем, кому уже сказали о части, — об остальных
        let mut left: BTreeMap<Vec<choice::Ep>, Vec<Uuid>> = BTreeMap::new();
        for u in &to {
            let rest = data.episodes.iter().filter(|e| !told.contains(&(*u, e.0, e.1))).copied().collect();
            left.entry(rest).or_default().push(*u);
        }
        for (episodes, to) in left.into_iter().filter(|l| !l.0.is_empty()) {
            let data = Data { episodes, ..Data::default() };
            put(&mut tx, &to, title, &data).await?;
            letters.push((to, Event { kind: Kind::Episode, title: Some(title), data }));
        }
        // Положили целый сериал, которого никто не ждал, — вебхукам это тоже не новость
        if known || !to.is_empty() {
            events.push(Event { kind: Kind::Episode, title: Some(title), data });
        }
    }
    tx.commit().await?;
    if !events.is_empty() || !news.is_empty() {
        st.live.poke();
    }
    for (to, e) in &letters {
        st.hub.shelves(to);
        crate::hub::outbox::notice(st, to, e).await;
    }
    for e in events {
        webhooks::fire(st, e);
    }
    Ok(())
}

/// Первый обход медиатеки закончен: всё, что в ней нашлось, уже не новость.
pub async fn known_already(db: &PgPool, library: Uuid) -> sqlx::Result<()> {
    sqlx::query("UPDATE episodes e SET announced = true WHERE NOT announced AND EXISTS (SELECT 1 FROM file_episodes fe JOIN files f ON f.id = fe.file_id WHERE fe.episode_id = e.id AND f.library_id = $1)")
        .bind(library)
        .execute(db)
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phrases() {
        let uk = Lang::find("uk").unwrap();
        let say = |kind, d: &Data, lang| words(kind, Some("Demo".into()), d, lang).1;
        let d = Data { episodes: vec![(1, 4), (1, 3), (2, 1)], ..Data::default() };
        assert_eq!(say(Kind::Episode, &d, Lang::RU), "Новые серии: 1 сезон, серии 3–4; 2 сезон, серия 1");
        assert_eq!(say(Kind::Episode, &d, Lang::EN), "New episodes: season 1, episodes 3–4; season 2, episode 1");
        let one = Data { episodes: vec![(0, 2)], ..Data::default() };
        assert_eq!(say(Kind::Episode, &one, uk), "Нова серія: спецвипуск 2");
        let dub = Data { episodes: vec![(1, 5)], studio: Some("Маяк".into()), ..Data::default() };
        assert_eq!(say(Kind::Episode, &dub, Lang::RU), "Новая серия в озвучке Маяк: 1 сезон, серия 5");
        let release = Data { episodes: vec![(1, 5), (1, 6)], release: true, ..dub };
        assert_eq!(say(Kind::Episode, &release, Lang::EN), "New episodes dubbed by Маяк: season 1, episodes 5–6 — found in releases");
        let ask = Data { who: Some("Аня".into()), note: Some("на вечер".into()), ..Data::default() };
        assert_eq!(say(Kind::Request, &ask, Lang::RU), "Аня просит добавить: на вечер");
        let report = Data { about: Some("Боря".into()), report: Some(Uuid::nil()), ..ask };
        assert_eq!(words(Kind::Report, None, &report, Lang::RU), ("Жалоба".into(), "Аня жалуется на Боря: на вечер".into()));
        assert_eq!(href(None, &report), "/admin/reports");
        assert_eq!(say(Kind::Declined, &Data::default(), Lang::RU), "Заявку отклонили");
        // У фильма серий нет
        let lost = Data { trouble: Some(Trouble::Lost), ..Data::default() };
        assert_eq!(words(Kind::Problem, Some("Demo".into()), &lost, Lang::RU), ("Demo".into(), "Подходящей раздачи не нашлось".into()));
        let source = Data { trouble: Some(Trouble::Source { name: "Свой".into() }), ..Data::default() };
        assert_eq!(words(Kind::Problem, None, &source, Lang::RU).0, "Свой");
        assert_eq!(href(None, &source), "/admin/sources");
    }

    #[test]
    fn data_survives_storage() {
        let d = Data { trouble: Some(Trouble::Source { name: "Свой".into() }), ..Data::default() };
        let text = serde_json::to_string(&d).unwrap();
        assert_eq!(text, r#"{"trouble":{"source":{"name":"Свой"}}}"#);
        assert!(matches!(serde_json::from_str::<Data>(&text).unwrap().trouble, Some(Trouble::Source { .. })));
    }
}
