//! Файлы медиатеки на диске: удалить названное, перенести тайтл. Наружу из папок медиатеки — никогда, даже по ссылке.

use std::path::{Component, Path, PathBuf};

use anyhow::{Context, bail, ensure};
use uuid::Uuid;

use super::file_name;
use crate::AppState;

const OUTSIDE: &str = "файл лежит вне своей медиатеки";

/// Настоящее место файла и папка медиатеки, в которой он лежит. Ссылка вместо самого файла остаётся ссылкой:
/// удаляется и заменяется она, а не то, на что она указывает.
pub async fn inside(path: &Path, roots: &[String]) -> anyhow::Result<(PathBuf, PathBuf)> {
    ensure!(path.is_absolute() && path.components().all(|c| matches!(c, Component::RootDir | Component::Normal(_))), OUTSIDE);
    let (dir, name) = (path.parent().context(OUTSIDE)?, path.file_name().context(OUTSIDE)?);
    let dir = tokio::fs::canonicalize(dir).await?;
    for root in roots {
        if let Ok(root) = tokio::fs::canonicalize(root).await
            && dir.starts_with(&root)
        {
            return Ok((dir.join(name), root));
        }
    }
    bail!(OUTSIDE)
}

/// Опустевшие папки до корня медиатеки. Непустую система удалить не даст.
async fn sweep(from: Option<&Path>, root: &Path) {
    let mut dir = from;
    while let Some(d) = dir.filter(|d| d.starts_with(root) && *d != root) {
        if tokio::fs::remove_dir(d).await.is_err() {
            break;
        }
        dir = d.parent();
    }
}

/// Удаляет ровно этот файл с диска и из каталога, следом — опустевшие папки.
pub async fn erase(st: &AppState, path: &str, roots: &[String]) -> anyhow::Result<()> {
    let p = Path::new(path);
    ensure!(roots.iter().any(|r| p.starts_with(r)), OUTSIDE);
    match inside(p, roots).await {
        Ok((real, root)) => {
            match tokio::fs::remove_file(&real).await {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e).context("не получилось удалить файл"),
                _ => {}
            }
            sweep(real.parent(), &root).await;
        }
        // Папки уже нет — удалять нечего. А вот отключённый диск — не повод забыть файл
        Err(e) if e.downcast_ref::<std::io::Error>().is_some_and(|e| e.kind() == std::io::ErrorKind::NotFound) => {
            let root = roots.iter().find(|r| p.starts_with(r)).context(OUTSIDE)?;
            ensure!(tokio::fs::try_exists(root).await.unwrap_or(false), "папка медиатеки недоступна: диск подключён?");
        }
        Err(e) => return Err(e),
    }
    sqlx::query("DELETE FROM files WHERE path = $1").bind(path).execute(&st.db).await?;
    Ok(())
}

/// Записывает файл целиком или никак. Ссылка на его месте заменяется самим файлом: туда, куда она ведёт, не пишем.
pub async fn replace(path: &Path, roots: &[String], text: &str) -> anyhow::Result<()> {
    let (real, _) = inside(path, roots).await?;
    let tmp = real.with_file_name(format!(".{}.tmp", Uuid::new_v4()));
    let written = async {
        tokio::fs::write(&tmp, text).await?;
        if let Ok(was) = tokio::fs::metadata(&real).await {
            tokio::fs::set_permissions(&tmp, was.permissions()).await?;
        }
        tokio::fs::rename(&tmp, &real).await
    }
    .await;
    if written.is_err() {
        let _ = tokio::fs::remove_file(&tmp).await;
    }
    written.with_context(|| format!("не получилось записать {}", path.display()))
}

/// Самая верхняя папка внутри `root`, где нет чужих файлов; нет такой — сам файл.
fn unit(path: &Path, root: &Path, foreign: &[PathBuf]) -> Option<PathBuf> {
    let rel = path.strip_prefix(root).ok()?;
    let mut at = root.to_path_buf();
    for part in rel.components() {
        at.push(part);
        if at == path || !foreign.iter().any(|f| f.starts_with(&at)) {
            return Some(at);
        }
    }
    None
}
/// Что лежит рядом с фильмом и названо как он: `Фильм.nfo`, `Фильм-poster.jpg`. Видео и дорожки каталог знает и сам.
async fn companions(file: &Path) -> Vec<PathBuf> {
    let (Some(dir), Some(stem)) = (file.parent(), file.file_stem().and_then(|s| s.to_str())) else { return vec![] };
    let Ok(mut read) = tokio::fs::read_dir(dir).await else { return vec![] };
    let mut out = Vec::new();
    while let Ok(Some(e)) = read.next_entry().await {
        let name = e.file_name();
        let tail = name.to_str().and_then(|n| n.strip_prefix(stem));
        if tail.is_some_and(|t| matches!(t, ".nfo") || t.starts_with('-') && [".jpg", ".png"].iter().any(|x| t.ends_with(x))) {
            out.push(e.path());
        }
    }
    out
}

/// Переносит файлы тайтла в главную папку другой медиатеки — переименованием, то есть в пределах одного диска.
/// Не вышло на полпути — всё возвращается на место.
pub async fn move_title(st: &AppState, title: Uuid, library: Uuid) -> anyhow::Result<()> {
    let kind: String = sqlx::query_scalar("SELECT kind FROM titles WHERE id = $1").bind(title).fetch_one(&st.db).await?;
    let (to, to_kind): (String, String) =
        sqlx::query_as("SELECT path, kind FROM libraries WHERE id = $1").bind(library).fetch_one(&st.db).await?;
    ensure!((kind == "movie") != (to_kind == "series"), "вид медиатеки не подходит");
    let files: Vec<(String, bool, Vec<String>)> = sqlx::query_as(
        "SELECT f.path, f.torrent_id IS NOT NULL, ARRAY[l.path] || l.extra_paths FROM files f JOIN libraries l ON l.id = f.library_id WHERE f.title_id = $1 AND f.library_id <> $2 AND NOT f.missing ORDER BY f.path",
    )
    .bind(title)
    .bind(library)
    .fetch_all(&st.db)
    .await?;
    ensure!(!files.is_empty(), "переносить нечего");
    ensure!(files.iter().all(|f| !f.1), "ещё скачивается");
    let target = tokio::fs::canonicalize(&to).await.context("папка медиатеки недоступна")?;

    // (откуда, куда) — папкой целиком, если в ней только этот тайтл
    let mut moves: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut roots = Vec::new();
    for (path, _, own) in &files {
        let p = Path::new(path);
        if moves.iter().any(|(from, _)| p.starts_with(from)) {
            continue;
        }
        let (_, real_root) = inside(p, own).await?;
        let root = own.iter().map(Path::new).find(|r| p.starts_with(r)).context(OUTSIDE)?;
        let foreign: Vec<String> =
            sqlx::query_scalar("SELECT path FROM files WHERE title_id IS DISTINCT FROM $1 AND starts_with(path, $2 || '/')")
                .bind(title)
                .bind(root.to_string_lossy())
                .fetch_all(&st.db)
                .await?;
        let from = unit(p, root, &foreign.into_iter().map(PathBuf::from).collect::<Vec<_>>()).context(OUTSIDE)?;
        let near = if from == p { companions(p).await } else { vec![] };
        for from in std::iter::once(from).chain(near) {
            let dest = target.join(from.strip_prefix(root)?);
            ensure!(!tokio::fs::try_exists(&dest).await?, "там уже есть «{}»", file_name(&dest.to_string_lossy()));
            moves.push((from, dest));
        }
        roots.push(real_root);
    }
    let mut done: Vec<&(PathBuf, PathBuf)> = Vec::new();
    let mut result = Ok(());
    for m in &moves {
        if let Some(dir) = m.1.parent() {
            tokio::fs::create_dir_all(dir).await?;
        }
        if let Err(e) = tokio::fs::rename(&m.0, &m.1).await {
            result = Err(if e.kind() == std::io::ErrorKind::CrossesDevices {
                anyhow::anyhow!("медиатеки на разных дисках: перенесите файлы сами")
            } else {
                anyhow::Error::from(e).context("не получилось перенести файлы")
            });
            break;
        }
        done.push(m);
    }
    if result.is_ok() {
        result = repoint(st, title, library, &to, &target, &moves, to_kind == "anime").await;
    }
    if let Err(e) = result {
        for (from, dest) in done.into_iter().rev() {
            if let Err(e) = tokio::fs::rename(dest, from).await {
                tracing::error!(from = %dest.display(), to = %from.display(), error = %e, "cannot move files back");
            }
            sweep(dest.parent(), &target).await;
        }
        return Err(e);
    }
    for (from, _) in &moves {
        for root in &roots {
            // Папка могла лежать по ссылке: опустевшее ищем по настоящему пути
            if let Some(Ok(dir)) = from.parent().map(std::fs::canonicalize) {
                sweep(Some(&dir), root).await;
            }
        }
    }
    Ok(())
}
async fn repoint(
    st: &AppState,
    title: Uuid,
    library: Uuid,
    root: &str,
    real: &Path,
    moves: &[(PathBuf, PathBuf)],
    anime: bool,
) -> anyhow::Result<()> {
    let mut tx = st.db.begin().await?;
    for (from, dest) in moves {
        // В каталоге путь начинается так, как записана папка медиатеки, а не с настоящего её места
        let dest = Path::new(root).join(dest.strip_prefix(real)?);
        let (from, dest) = (from.to_string_lossy(), dest.to_string_lossy());
        sqlx::query(
            "UPDATE files SET path = $2 || substr(path, length($1) + 1), library_id = $3 WHERE path = $1 OR starts_with(path, $1 || '/')",
        )
        .bind(&*from)
        .bind(&*dest)
        .bind(library)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "UPDATE downloads SET library_id = $3, placed = array(SELECT CASE WHEN p = $1 OR starts_with(p, $1 || '/') THEN $2 || substr(p, length($1) + 1) ELSE p END
                FROM unnest(placed) WITH ORDINALITY u(p, n) ORDER BY n)
             WHERE EXISTS (SELECT 1 FROM unnest(placed) p WHERE p = $1 OR starts_with(p, $1 || '/'))",
        )
        .bind(&*from)
        .bind(&*dest)
        .bind(library)
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query("UPDATE titles SET anime = $2 WHERE id = $1 AND NOT 'anime' = ANY(locked)")
        .bind(title)
        .bind(anime)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn links_do_not_lead_outside() {
        let d = tempfile::tempdir().unwrap();
        let (lib, out) = (d.path().join("lib"), d.path().join("out"));
        std::fs::create_dir_all(lib.join("Фильм")).unwrap();
        std::fs::create_dir_all(&out).unwrap();
        for f in [lib.join("Фильм/a.mkv"), out.join("secret")] {
            std::fs::write(f, "x").unwrap();
        }
        std::os::unix::fs::symlink(&out, lib.join("ссылка")).unwrap();
        let roots = [lib.to_string_lossy().into_owned()];
        assert!(inside(&lib.join("Фильм/a.mkv"), &roots).await.is_ok());
        for bad in [
            lib.join("ссылка/secret"),
            lib.join("../out/secret"),
            lib.join("Фильм/../../out/secret"),
            out.join("secret"),
            "Фильм/a.mkv".into(),
        ] {
            assert!(inside(&bad, &roots).await.is_err(), "{}", bad.display());
        }
    }

    #[test]
    fn whole_folder_moves_only_when_it_is_own() {
        let root = Path::new("/m");
        let other = |p: &str| vec![PathBuf::from(p)];
        assert_eq!(unit(Path::new("/m/Дюна/1.mkv"), root, &[]).unwrap(), Path::new("/m/Дюна"));
        assert_eq!(unit(Path::new("/m/Серия/Дюна/1.mkv"), root, &other("/m/Серия/Чужая/2.mkv")).unwrap(), Path::new("/m/Серия/Дюна"));
        assert_eq!(unit(Path::new("/m/Серия/1.mkv"), root, &other("/m/Серия/2.mkv")).unwrap(), Path::new("/m/Серия/1.mkv"));
        assert_eq!(unit(Path::new("/m/1.mkv"), root, &[]).unwrap(), Path::new("/m/1.mkv"));
    }
}
