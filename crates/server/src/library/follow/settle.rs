//! Что стало со взятым: застрявшее и негодное — в чёрный список, лучшее — на место прежнего.
//!
//! Трогаем только файлы с отметкой `grab_id`: их принесло слежение. Файлы человека не меняются никогда.

use std::{path::Path, time::Duration};

use chrono::{DateTime, Utc};
use sqlx::types::Json;
use uuid::Uuid;

use super::{Rules, ban, block, hurry, note, standard};
use crate::{
    AppState,
    library::disk,
    library::streaming,
    routes::{downloads, releases},
    torrents, upscale,
};

/// Раздача для просмотра за это время обязана прочитаться: на экране её уже ждут.
const FIRST_LOOK: std::time::Duration = std::time::Duration::from_secs(1800);

pub async fn run(st: &AppState) -> anyhow::Result<()> {
    stalled(st).await?;
    retry(st).await?;
    verify(st).await
}

async fn stalled(st: &AppState) -> anyhow::Result<()> {
    let stall = st.config.follow.stall;
    let rows: Vec<(Uuid, String, bool, DateTime<Utc>)> = sqlx::query_as(
        "SELECT d.id, d.info_hash, d.keep, d.progress_at FROM downloads d WHERE d.grab_id IS NOT NULL AND (
            d.state IN ('queued', 'downloading') AND NOT d.downloaded AND d.progress_at < now() - make_interval(secs => $1)
            OR d.state = 'watch' AND d.progress_at < now() - make_interval(secs => $2) AND NOT EXISTS (SELECT 1 FROM files f WHERE f.torrent_id = d.id AND f.kind = 'video' AND f.probed))",
    )
    .bind(stall.as_secs_f64())
    .bind(stall.min(FIRST_LOOK).as_secs_f64())
    .fetch_all(&st.db)
    .await?;
    for (id, hash, keep, since) in rows {
        if st.sessions.all().iter().any(|s| s.torrent.as_ref().is_some_and(|t| t.hash == hash)) {
            continue;
        }
        // После перезапуска файлы могли просто не успеть прочитать
        let read = async { matches!(tokio::time::timeout(Duration::from_secs(60), streaming::peek_once(st, id, None)).await, Ok(Ok(()))) };
        if !keep && read.await {
            continue;
        }
        // Молчат и источники — значит, нет связи, и раздача не виновата
        if !releases::alive(st, since).await? {
            return Ok(());
        }
        let why = if keep {
            "не качается: участники не отдают данные"
        } else {
            "не открывается: участники не отвечают"
        };
        block(st, id, why).await?;
    }
    Ok(())
}

/// Загрузка споткнулась о сервер, а не о раздачу: кончилось место, отключился диск. Пробуем снова.
async fn retry(st: &AppState) -> anyhow::Result<()> {
    let rows: Vec<(Uuid, Uuid, String, String, String, String)> = sqlx::query_as(
        "SELECT d.id, g.title_id, t.title, g.release, g.indexer, coalesce(d.error, '') FROM downloads d JOIN grabs g ON g.id = d.grab_id JOIN titles t ON t.id = g.title_id
         WHERE d.state = 'error' AND d.progress_at < now() - make_interval(secs => $1)",
    )
    .bind(st.config.follow.every.as_secs_f64() * 2.0)
    .fetch_all(&st.db)
    .await?;
    for (id, title, name, release, indexer, error) in rows {
        note(&st.db, "failed", Some(title), &name, &release, &indexer, &format!("загрузка прервалась: {error}")).await?;
        downloads::again(st, id).await?;
    }
    Ok(())
}

// ─── Проверка полученного ───

#[derive(sqlx::FromRow)]
struct Grab {
    id: Uuid,
    title_id: Uuid,
    title: String,
    info_hash: String,
    release: String,
    size_bytes: i64,
    indexer: String,
    rules: Json<Rules>,
    /// Раздача открыта для просмотра
    download_id: Option<Uuid>,
}

#[derive(Clone, Debug, sqlx::FromRow)]
struct File {
    id: Uuid,
    path: String,
    /// Привязан к тайтлу. Нечитаемый файл сканер отвязывает
    matched: bool,
    probed: bool,
    probe_error: Option<String>,
    duration_ms: Option<i64>,
    height: Option<i32>,
    picture: bool,
    /// Сколько должны длиться его серии вместе; 0 — неизвестно
    expected_ms: i64,
    langs: Vec<Option<String>>,
    /// Пусто — фильм
    episodes: Vec<Uuid>,
}
const FILES: &str = "SELECT f.id, f.path, f.state = 'matched' AS matched, f.probed, f.probe_error, f.duration_ms, v.height, v.height IS NOT NULL AS picture, x.episodes,
        coalesce(CASE WHEN t.kind = 'movie' THEN t.runtime_ms ELSE x.expected END, 0)::int8 AS expected_ms,
        array(SELECT DISTINCT a.lang FROM tracks a JOIN files af ON af.id = a.file_id WHERE a.kind = 'audio' AND NOT af.missing AND (af.id = f.id OR af.kind = 'audio' AND af.title_id = f.title_id
            AND (t.kind = 'movie' OR EXISTS (SELECT 1 FROM file_episodes fe WHERE fe.file_id = af.id AND fe.episode_id = ANY(x.episodes))))) AS langs
     FROM files f LEFT JOIN titles t ON t.id = f.title_id
     CROSS JOIN LATERAL (SELECT max(greatest(tr.height, tr.width * 9 / 16)) AS height FROM tracks tr WHERE tr.file_id = f.id AND tr.kind = 'video') v
     CROSS JOIN LATERAL (SELECT coalesce(array_agg(e.id), '{}') AS episodes, sum(coalesce(e.runtime_ms, t.runtime_ms)) AS expected FROM file_episodes fe JOIN episodes e ON e.id = fe.episode_id WHERE fe.file_id = f.id) x
     WHERE f.kind = 'video' AND f.state <> 'ignored' AND NOT f.missing";

/// Чем файл негоден.
fn flaw(f: &File, rules: &Rules) -> Option<String> {
    if f.probe_error.is_some() {
        return Some("файл не читается".into());
    }
    // Соседям прочитанного дорожки приписаны заочно: судить по ним рано
    if !f.probed {
        return None;
    }
    if !f.picture {
        return Some("в файле нет видео".into());
    }
    let minutes = |ms: i64| (ms as f64 / 60_000.0).ceil();
    if let Some(ms) = f.duration_ms.filter(|ms| f.expected_ms > 0 && ms * 10 < f.expected_ms * 4) {
        return Some(format!("длится {} мин. вместо {}", minutes(ms), minutes(f.expected_ms)));
    }
    // У многих файлов язык не подписан: это ещё не обман
    let foreign = !f.langs.is_empty() && f.langs.iter().all(|l| l.as_ref().is_some_and(|l| !rules.langs.contains(l)));
    (rules.require_lang && foreign).then(|| "обещанной озвучки внутри нет".into())
}

#[derive(Debug, PartialEq)]
enum Verdict {
    /// Новый лучше: прежний можно убрать
    Replace,
    /// Новый ничем не лучше и ничего не добавляет
    Worse,
    Keep,
}
/// Новый файл против прежнего с теми же сериями. `stream` — оба лежат в открытых раздачах, `langs` — желанные озвучки.
fn compare(new: &File, old: &File, stream: bool, langs: &[String]) -> Verdict {
    let covers = |a: &File, b: &File| b.episodes.iter().all(|e| a.episodes.contains(e));
    let height = |f: &File| f.height.map_or(0, standard);
    let whole = new.duration_ms.zip(old.duration_ms).is_none_or(|(n, o)| n * 10 >= o * 9);
    // Качество ценой озвучки — не улучшение; неподписанной дорожке верим
    let has = |f: &File, l: &String| f.langs.iter().any(|x| x.as_ref() == Some(l));
    let mute = langs.iter().find(|l| has(old, l)).is_some_and(|l| !has(new, l) && new.langs.iter().all(Option::is_some));
    let better = !mute && (height(new) > height(old) || stream && height(new) == height(old));
    match (covers(new, old), covers(old, new)) {
        (true, _) if better && whole => Verdict::Replace,
        (false, true) if better => Verdict::Keep,
        (_, true) => Verdict::Worse,
        _ => Verdict::Keep,
    }
}

async fn verify(st: &AppState) -> anyhow::Result<()> {
    let grabs: Vec<Grab> = sqlx::query_as(
        "SELECT g.id, g.title_id, t.title, g.info_hash, g.release, g.size_bytes, g.indexer, d.id AS download_id,
                coalesce((SELECT p.rules FROM follows f JOIN profiles p ON p.id = f.profile_id WHERE f.title_id = g.title_id), (SELECT rules FROM profiles WHERE is_default)) AS rules
         FROM grabs g JOIN titles t ON t.id = g.title_id LEFT JOIN downloads d ON d.grab_id = g.id AND d.state <> 'done'
         WHERE g.checked_at IS NULL AND (d.id IS NULL OR d.state = 'watch' AND EXISTS (SELECT 1 FROM files f WHERE f.torrent_id = d.id AND f.kind = 'video' AND f.probed)) ORDER BY g.at",
    )
    .fetch_all(&st.db)
    .await?;
    for g in grabs {
        if judge(st, &g).await? {
            sqlx::query("UPDATE grabs SET checked_at = now() WHERE id = $1").bind(g.id).execute(&st.db).await?;
        }
    }
    Ok(())
}

/// false — заменить прежний файл пока нельзя: его смотрят.
async fn judge(st: &AppState, g: &Grab) -> anyhow::Result<bool> {
    let mine: Vec<File> =
        sqlx::query_as(sqlx::AssertSqlSafe(format!("{FILES} AND f.grab_id = $1 ORDER BY f.path"))).bind(g.id).fetch_all(&st.db).await?;
    let flaws: Vec<(&File, String)> = mine.iter().filter_map(|f| flaw(f, &g.rules.0).map(|w| (f, w))).collect();
    let why = match flaws.first() {
        Some((_, why)) => Some(why.clone()),
        None => (!mine.iter().any(|f| f.matched)).then(|| "внутри не нашлось нужных серий".to_string()),
    };
    if let Some(why) = why {
        if let Some(d) = g.download_id {
            block(st, d, &why).await?;
            return Ok(true);
        }
        for (f, _) in &flaws {
            erase(st, g.id, f).await?;
        }
        refuse(st, g, &why).await?;
        if flaws.len() == mine.len() || flaws.is_empty() {
            return Ok(true);
        }
    }
    let ids: Vec<Uuid> = mine.iter().flat_map(|f| f.episodes.iter().copied()).collect();
    // Только то, что слежение принесло раньше
    let past: Vec<File> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{FILES} AND f.title_id = $1 AND f.state = 'matched' AND NOT f.manual AND f.grab_id IN (SELECT id FROM grabs WHERE title_id = $1 AND at < (SELECT at FROM grabs WHERE id = $2)) AND (t.kind = 'movie' OR x.episodes && $3)"
    )))
    .bind(g.title_id)
    .bind(g.id)
    .bind(&ids)
    .fetch_all(&st.db)
    .await?;
    let mut settled = true;
    for new in mine.iter().filter(|f| f.matched && flaws.iter().all(|x| x.0.id != f.id)) {
        for old in past.iter().filter(|o| new.episodes.is_empty() || o.episodes.iter().any(|e| new.episodes.contains(e))) {
            let is_torrent = |f: &File| torrents::is_torrent(Path::new(&f.path));
            match compare(new, old, is_torrent(new) && is_torrent(old), &g.rules.0.langs) {
                Verdict::Keep => {}
                Verdict::Worse => {
                    refuse(st, g, "внутри не лучше того, что уже есть").await?;
                    erase(st, g.id, new).await?;
                    break;
                }
                Verdict::Replace if watched(st, old.id).await? => settled = false,
                Verdict::Replace => {
                    let owner: Option<Uuid> =
                        sqlx::query_scalar("SELECT grab_id FROM files WHERE id = $1").bind(old.id).fetch_one(&st.db).await?;
                    if let Some(owner) = owner {
                        erase(st, owner, old).await?;
                    }
                    let sizes = [old, new].map(|f| f.height.map_or(0, standard));
                    let what = if sizes[0] == sizes[1] {
                        "раздачу дополнили, прежняя больше не нужна".to_string()
                    } else {
                        format!("{}p вместо {}p, прежний файл убран", sizes[1], sizes[0])
                    };
                    note(&st.db, "upgraded", Some(g.title_id), &name(st, g, new).await?, &g.release, &g.indexer, &what).await?;
                }
            }
        }
    }
    Ok(settled)
}

/// Смотрят сам файл или сделанную из него улучшенную версию: она уйдёт вместе с ним.
async fn watched(st: &AppState, file: Uuid) -> sqlx::Result<bool> {
    let made = upscale::made_of(&st.db, file).await?;
    Ok(st.sessions.all().iter().any(|s| s.file_id == file || made.iter().any(|m| m.0 == s.file_id)))
}

async fn name(st: &AppState, g: &Grab, f: &File) -> sqlx::Result<String> {
    let eps: Vec<(i32, i32)> =
        sqlx::query_as("SELECT season, number FROM episodes WHERE id = ANY($1)").bind(&f.episodes).fetch_all(&st.db).await?;
    Ok(format!("{} {}", g.title, super::choice::label(eps)).trim().to_string())
}

async fn refuse(st: &AppState, g: &Grab, why: &str) -> anyhow::Result<()> {
    ban(st, &g.info_hash, &g.release, g.size_bytes, Some(g.title_id), why).await?;
    note(&st.db, "blocked", Some(g.title_id), &g.title, &g.release, &g.indexer, why).await?;
    hurry(&st.db, g.title_id).await?;
    Ok(())
}

/// Убирает файл слежения вместе с озвучками и субтитрами, которые пришли с ним, и с готовым 4K, который сделали из него.
async fn erase(st: &AppState, grab: Uuid, file: &File) -> anyhow::Result<()> {
    upscale::cancel(st, &[file.id]).await?;
    upscale::erase(st, &upscale::made_of(&st.db, file.id).await?).await?;
    type Gone = (Uuid, String, Option<Uuid>, Option<i32>, Vec<String>);
    let gone: Vec<Gone> = sqlx::query_as(
        "SELECT f.id, f.path, f.torrent_id, f.torrent_index, ARRAY[l.path] || l.extra_paths FROM files f JOIN libraries l ON l.id = f.library_id
         WHERE f.grab_id = $1 AND NOT f.manual AND (f.id = $2 OR f.kind <> 'video'
            AND NOT EXISTS (SELECT 1 FROM file_episodes a WHERE a.file_id = f.id AND NOT a.episode_id = ANY($3))
            AND NOT EXISTS (SELECT 1 FROM files v WHERE v.grab_id = $1 AND v.kind = 'video' AND v.id <> $2
                AND (cardinality($3) = 0 OR EXISTS (SELECT 1 FROM file_episodes a JOIN file_episodes b ON b.episode_id = a.episode_id WHERE a.file_id = f.id AND b.file_id = v.id))))",
    )
    .bind(grab)
    .bind(file.id)
    .bind(&file.episodes)
    .fetch_all(&st.db)
    .await?;
    for (id, path, torrent, index, roots) in gone {
        match torrent {
            Some(download) => {
                sqlx::query("UPDATE downloads SET files = array_remove(coalesce(files, array(SELECT torrent_index FROM files WHERE torrent_id = $1)), $2) WHERE id = $1")
                    .bind(download)
                    .bind(index)
                    .execute(&st.db)
                    .await?;
                sqlx::query("DELETE FROM files WHERE id = $1").bind(id).execute(&st.db).await?;
                let left: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM files WHERE torrent_id = $1 AND kind = 'video')")
                    .bind(download)
                    .fetch_one(&st.db)
                    .await?;
                if !left {
                    downloads::discard(st, download).await?;
                    return Ok(());
                }
            }
            None => {
                disk::erase(st, &path, &roots).await?;
            }
        }
    }
    st.taste.reset();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(height: i32, minutes: i64, episodes: &[u128]) -> File {
        File {
            id: Uuid::nil(),
            path: String::new(),
            matched: true,
            probed: true,
            probe_error: None,
            duration_ms: Some(minutes * 60_000),
            height: Some(height),
            picture: true,
            expected_ms: 24 * 60_000,
            langs: vec![Some("ru".into())],
            episodes: episodes.iter().map(|n| Uuid::from_u128(*n)).collect(),
        }
    }

    #[test]
    fn bad_files_are_noticed() {
        let r = Rules { langs: vec!["ru".into()], require_lang: true, ..Rules::default() };
        assert_eq!(flaw(&file(1080, 23, &[1]), &r), None);
        assert_eq!(flaw(&file(1080, 5, &[1]), &r).as_deref(), Some("длится 5 мин. вместо 24"));
        assert_eq!(flaw(&File { expected_ms: 0, ..file(1080, 5, &[1]) }, &r), None);
        assert_eq!(flaw(&File { picture: false, ..file(0, 23, &[1]) }, &r).as_deref(), Some("в файле нет видео"));
        assert!(flaw(&File { probe_error: Some("мусор".into()), ..file(1080, 23, &[1]) }, &r).is_some());
        let langs = |l: &[Option<&str>]| File { langs: l.iter().map(|x| x.map(str::to_string)).collect(), ..file(1080, 23, &[1]) };
        assert!(flaw(&langs(&[Some("en")]), &r).is_some());
        assert_eq!(flaw(&langs(&[Some("en"), None]), &r), None, "неподписанная дорожка — не обман");
        assert_eq!(flaw(&File { probed: false, ..langs(&[Some("en")]) }, &r), None);
    }

    #[test]
    fn old_file_goes_only_for_a_better_one() {
        let verdict = |new: &File, old: &File, stream| compare(new, old, stream, &["ru".to_string()]);
        let (hd, sd) = (file(1080, 24, &[1]), file(720, 24, &[1]));
        assert_eq!(verdict(&hd, &sd, false), Verdict::Replace);
        assert_eq!(verdict(&sd, &hd, false), Verdict::Worse);
        assert_eq!(verdict(&file(1080, 10, &[1]), &sd, false), Verdict::Worse, "короткий огрызок не замена");
        assert_eq!(verdict(&hd, &hd, false), Verdict::Worse);
        assert_eq!(verdict(&hd, &hd, true), Verdict::Replace, "дополненная раздача на смену прежней");
        // В прежнем файле две серии, новый — только первая
        assert_eq!(verdict(&hd, &file(720, 48, &[1, 2]), false), Verdict::Keep);
        // Широкий кадр того же качества улучшением не считается
        assert_eq!(verdict(&file(1080, 24, &[1]), &file(804, 24, &[1]), false), Verdict::Worse);
        let voice = |l: Option<&str>| File { langs: vec![l.map(str::to_string)], ..hd.clone() };
        assert_eq!(verdict(&voice(Some("en")), &sd, false), Verdict::Worse, "озвучка дороже качества");
        assert_eq!(verdict(&voice(None), &sd, false), Verdict::Replace);
    }
}
