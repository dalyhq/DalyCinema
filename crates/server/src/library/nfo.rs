//! Локальные описания и картинки: `.nfo` в формате Kodi и Jellyfin, `poster.jpg`, `fanart.jpg`, `<файл>-thumb.jpg`.

use std::path::{Path, PathBuf};

use roxmltree::{Document, Node};
use sqlx::{PgPool, types::Json};
use uuid::Uuid;

use super::{nfo_write as write, options::Options, scan};
use crate::{
    AppState, images,
    metadata::{self, EpisodeMeta, PersonMeta, TitleMeta, Trailer},
};

/// Больше не бывает: это не описание
const MAX: u64 = 4 << 20;

pub fn text(n: Node, tag: &str) -> Option<String> {
    n.children().find(|c| c.has_tag_name(tag)).and_then(|c| c.text()).map(str::trim).filter(|t| !t.is_empty()).map(str::to_string)
}
fn all(n: Node, tag: &str) -> Vec<String> {
    n.children().filter(|c| c.has_tag_name(tag)).filter_map(|c| c.text()).map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect()
}
/// В одном файле бывает несколько описаний подряд (двойная серия) или адрес после описания. С обёрткой это снова XML.
pub fn wrapped(xml: &str) -> String {
    let xml = xml.trim_start_matches('\u{feff}').trim_start();
    let body = xml.strip_prefix("<?xml").and_then(|x| x.split_once("?>")).map_or(xml, |x| x.1);
    format!("<nfo>{body}</nfo>")
}
/// `.nfo` целиком. Нет, не читается или это вовсе не текст — None.
pub async fn load(path: &Path) -> Option<String> {
    tokio::fs::metadata(path).await.ok().filter(|m| m.is_file() && m.len() <= MAX)?;
    tokio::fs::read_to_string(path).await.ok()
}

pub fn parse_title(xml: &str) -> Option<TitleMeta> {
    let xml = wrapped(xml);
    let doc = Document::parse(&xml).ok()?;
    let n = doc.root_element().children().find(|c| matches!(c.tag_name().name(), "movie" | "tvshow"))?;
    let uid = |kind: &str| {
        n.children()
            .find(|c| c.has_tag_name("uniqueid") && c.attribute("type").is_some_and(|t| t.eq_ignore_ascii_case(kind)))
            .and_then(|c| c.text())
            .map(|t| t.trim().to_string())
    };
    let person = |name: String, job: &str, role: Option<String>| PersonMeta {
        key: format!("name:{}", name.to_lowercase()),
        name,
        job: job.into(),
        role,
        photo: None,
    };
    let mut people: Vec<PersonMeta> =
        n.children().filter(|c| c.has_tag_name("actor")).filter_map(|a| Some(person(text(a, "name")?, "Актёр", text(a, "role")))).collect();
    people.extend(all(n, "director").into_iter().map(|p| person(p, "Режиссёр", None)));
    people.extend(all(n, "credits").into_iter().map(|p| person(p, "Сценарист", None)));
    people.extend(all(n, "composer").into_iter().map(|p| person(p, "Композитор", None)));
    let year = |tag: &str| text(n, tag).and_then(|y| y.get(..4)?.parse().ok());
    // Первая из оценок, приведённая к десяти
    let rating = text(n, "rating").and_then(|r| r.parse().ok()).or_else(|| {
        let r = n.children().find(|c| c.has_tag_name("ratings"))?.children().find(|c| c.has_tag_name("rating"))?;
        let max: f32 = r.attribute("max").and_then(|m| m.parse().ok()).filter(|m| *m > 0.0).unwrap_or(10.0);
        Some(text(r, "value")?.parse::<f32>().ok()? * 10.0 / max)
    });
    let imdb = |v: &String| v.starts_with("tt") && v[2..].chars().all(|c| c.is_ascii_digit());
    Some(TitleMeta {
        title: text(n, "title"),
        original_title: text(n, "originaltitle"),
        native_title: text(n, "nativetitle"),
        sort_title: text(n, "sorttitle"),
        overview: text(n, "plot"),
        tagline: text(n, "tagline"),
        year: year("year").or_else(|| year("premiered")),
        end_year: year("enddate"),
        release_date: text(n, "premiered")
            .or_else(|| text(n, "releasedate"))
            .filter(|_| n.has_tag_name("movie"))
            .and_then(|d| d.parse().ok()),
        rating: rating.filter(|r| (0.0..=10.0).contains(r)),
        critic: text(n, "criticrating").and_then(|r| r.parse().ok()).filter(|r| (0.0..=100.0).contains(r)),
        age_rating: text(n, "mpaa"),
        status: text(n, "status"),
        runtime_ms: text(n, "runtime").and_then(|r| r.parse::<i64>().ok()).filter(|m| (1..10_000).contains(m)).map(|m| m * 60_000),
        genres: all(n, "genre"),
        keywords: all(n, "tag"),
        countries: all(n, "country"),
        studios: all(n, "studio"),
        people,
        franchise: n
            .children()
            .find(|c| c.has_tag_name("set"))
            .and_then(|s| text(s, "name").or_else(|| s.text().map(|t| t.trim().to_string())))
            .filter(|s| !s.is_empty())
            .map(|name| (format!("set:{}", name.to_lowercase()), name)),
        trailers: all(n, "trailer").iter().filter_map(|t| youtube(t)).collect(),
        tmdb: uid("tmdb").or_else(|| text(n, "tmdbid")).and_then(|v| v.parse().ok()),
        imdb: uid("imdb").or_else(|| text(n, "imdbid")).or_else(|| text(n, "imdb_id")).or_else(|| text(n, "id")).filter(imdb),
        anilist: uid("anilist").and_then(|v| v.parse().ok()),
        tvmaze: uid("tvmaze").and_then(|v| v.parse().ok()),
        ..TitleMeta::default()
    })
}
/// Kodi пишет трейлер адресом своего дополнения, другие — обычной ссылкой.
fn youtube(address: &str) -> Option<Trailer> {
    let after = ["videoid=", "video_id=", "watch?v=", "youtu.be/"].iter().find_map(|m| Some(address.split_once(m)?.1))?;
    let id: String = after.chars().take_while(|c| c.is_ascii_alphanumeric() || "-_".contains(*c)).collect();
    (id.len() == 11).then(|| Trailer { name: "Трейлер".into(), id, lang: None })
}

pub fn parse_episodes(xml: &str) -> Vec<EpisodeMeta> {
    let xml = wrapped(xml);
    let Ok(doc) = Document::parse(&xml) else { return vec![] };
    let one = |n: Node| {
        Some(EpisodeMeta {
            season: text(n, "season")?.parse().ok()?,
            number: text(n, "episode")?.parse().ok()?,
            title: text(n, "title"),
            overview: text(n, "plot"),
            air_date: text(n, "aired").and_then(|d| d.parse().ok()),
            runtime_ms: None,
            still: None,
        })
    };
    doc.root_element().children().filter(|c| c.has_tag_name("episodedetails")).filter_map(one).collect()
}

/// Номера из ссылок: Kodi позволяет положить в `.nfo` один адрес страницы фильма, без всякого XML.
fn links(text: &str, m: &mut TitleMeta) {
    let after = |mark: &str| text.split_once(mark).map(|(_, t)| t);
    let digits = |t: &str| t.chars().take_while(char::is_ascii_digit).collect::<String>();
    if m.tmdb.is_none() {
        m.tmdb = ["themoviedb.org/movie/", "themoviedb.org/tv/"].iter().find_map(|k| digits(after(k)?).parse().ok());
    }
    if m.imdb.is_none() {
        m.imdb = after("imdb.com/title/tt").map(digits).filter(|d| !d.is_empty()).map(|d| format!("tt{d}"));
    }
}
/// Что `.nfo` говорит о ещё не узнанном видео: названию файла после этого верить не обязательно.
pub async fn about(file: &Path, root: &Path, series: bool) -> Option<(TitleMeta, PathBuf)> {
    let dirs = || file.ancestors().skip(1).take_while(|d| *d != root && d.starts_with(root));
    let path = if series {
        first(&dirs().map(Path::to_path_buf).collect::<Vec<_>>(), &["tvshow.nfo"]).await?
    } else {
        let named = file.with_extension("nfo");
        match tokio::fs::try_exists(&named).await {
            Ok(true) => named,
            _ => first(&[dirs().next()?.to_path_buf()], &["movie.nfo"]).await?,
        }
    };
    let text = load(&path).await?;
    let mut m = parse_title(&text).unwrap_or_default();
    links(&text, &mut m);
    (m.title.is_some() || m.tmdb.is_some() || m.imdb.is_some() || m.anilist.is_some()).then_some((m, path))
}

async fn first(dirs: &[PathBuf], names: &[&str]) -> Option<PathBuf> {
    let all: Vec<PathBuf> = dirs.iter().flat_map(|d| names.iter().map(move |n| d.join(n))).collect();
    for p in all {
        if tokio::fs::try_exists(&p).await.unwrap_or(false) {
            return Some(p);
        }
    }
    None
}
async fn picture(st: &AppState, path: Option<PathBuf>) -> Option<Uuid> {
    let path = path?;
    let version = tokio::fs::metadata(&path).await.ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs().to_string();
    images::import(st, &path, &version).await.inspect_err(|e| tracing::warn!(path = %path.display(), error = %e, "bad local image")).ok()
}

/// Серия файла: номер в базе, сезон, серия.
type Placed = (Uuid, i32, i32);
/// Где лежит тайтл и что можно с его `.nfo`.
pub struct Place {
    pub kind: String,
    pub options: Options,
    /// Папки медиатеки с первым из файлов
    pub folders: Vec<String>,
    pub files: Vec<(PathBuf, Vec<Placed>)>,
    /// Папки только этого тайтла, от ближней к верхней. Пусто — файлы россыпью вместе с чужими
    pub own: Vec<PathBuf>,
    /// Описание ещё ни разу не искали
    pub first: bool,
}
impl Place {
    pub fn is_series(&self) -> bool {
        self.kind == "series"
    }
    fn stem(&self) -> (&Path, &str) {
        let p = self.files[0].0.as_path();
        (p.parent().unwrap_or(p), p.file_stem().and_then(|s| s.to_str()).unwrap_or(""))
    }
    /// Описание тайтла: то, что уже есть, иначе — где ему быть.
    pub async fn nfo(&self) -> Option<PathBuf> {
        if self.is_series() {
            return first(&self.own, &["tvshow.nfo"]).await.or_else(|| Some(self.own.first()?.join("tvshow.nfo")));
        }
        let (dir, stem) = self.stem();
        let named = dir.join(format!("{stem}.nfo"));
        if tokio::fs::try_exists(&named).await.unwrap_or(false) {
            return Some(named);
        }
        first(&self.own, &["movie.nfo"]).await.or(Some(named))
    }
}

type FileRow = (String, String, bool, Json<Options>, Vec<String>, Json<Vec<Placed>>);
pub async fn place(db: &PgPool, title: Uuid) -> anyhow::Result<Option<Place>> {
    let rows: Vec<FileRow> = sqlx::query_as(
        "SELECT f.path, t.kind, t.metadata_at IS NULL, l.options, ARRAY[l.path] || l.extra_paths,
            (SELECT coalesce(jsonb_agg(jsonb_build_array(e.id, e.season, e.number) ORDER BY e.season, e.number), '[]') FROM file_episodes x JOIN episodes e ON e.id = x.episode_id WHERE x.file_id = f.id)
         FROM files f JOIN libraries l ON l.id = f.library_id JOIN titles t ON t.id = f.title_id
         WHERE f.title_id = $1 AND f.kind = 'video' AND f.torrent_id IS NULL AND NOT f.missing ORDER BY l.created_at, f.path",
    )
    .bind(title)
    .fetch_all(db)
    .await?;
    let Some((path, kind, fresh, Json(options), folders, _)) = rows.first().cloned() else { return Ok(None) };
    let root = scan::inner(&folders, &path).0.to_string();
    // Общая папка всех файлов; если это папка сезона, сериал — над ней
    let mut dir = Path::new(&path).parent().map(Path::to_path_buf).unwrap_or_default();
    if kind == "series" {
        for r in rows.iter().filter(|r| scan::inner(&folders, &r.0).0 == root) {
            while !Path::new(&r.0).starts_with(&dir) {
                dir.pop();
            }
        }
        while dir.file_name().and_then(|n| n.to_str()).is_some_and(dalycinema_naming::is_season_dir)
            && dir.parent() != Some(Path::new(&root))
        {
            dir.pop();
        }
    }
    let mut own = Vec::new();
    while dir.starts_with(&root) && dir != Path::new(&root) && !root.is_empty() {
        let shared: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM files WHERE starts_with(path, $2) AND title_id <> $1 AND kind = 'video' AND NOT missing)",
        )
        .bind(title)
        .bind(format!("{}/", dir.display()))
        .fetch_one(db)
        .await?;
        if shared {
            break;
        }
        own.push(dir.clone());
        // Папка фильма — та, где он лежит, а не вся полка с ним одним
        if kind == "movie" || !dir.pop() {
            break;
        }
    }
    let files = rows.into_iter().map(|r| (PathBuf::from(r.0), r.5.0)).collect();
    Ok(Some(Place { kind, options, folders, files, own, first: fresh }))
}

/// Тайтлы, к которым относятся эти `.nfo`.
pub async fn owners(db: &PgPool, folders: &[String], notes: &[PathBuf]) -> sqlx::Result<Vec<Uuid>> {
    let mut out = Vec::new();
    for p in notes {
        let (Some(dir), Some(stem)) = (p.parent(), p.file_stem().and_then(|s| s.to_str())) else { continue };
        let whole = matches!(stem, "movie" | "tvshow");
        if whole && folders.iter().any(|f| Path::new(f) == dir) {
            continue;
        }
        let start = if whole { format!("{}/", dir.display()) } else { format!("{}/{stem}.", dir.display()) };
        let found: Vec<Uuid> = sqlx::query_scalar(
            "SELECT DISTINCT title_id FROM files WHERE starts_with(path, $1) AND kind = 'video' AND title_id IS NOT NULL AND NOT missing LIMIT 50",
        )
        .bind(start)
        .fetch_all(db)
        .await?;
        out.extend(found);
    }
    Ok(out)
}

#[derive(Clone, Copy, PartialEq)]
pub enum When {
    /// Файлы появились или `.nfo` поправили
    Seen,
    /// Описание пришло от поставщиков
    Refreshed,
}

/// Локальное сильнее поставщиков: поля из `.nfo` запираются от обновления. Своё же `.nfo`, которое никто не правил,
/// нового не скажет, а в поправленном нужны только правки: остальное там — прошлое описание от поставщика.
pub async fn apply(st: &AppState, title: Uuid, when: When) -> anyhow::Result<()> {
    let Some(place) = place(&st.db, title).await? else { return Ok(()) };
    if place.options.read_nfo {
        read(st, title, &place, when).await?;
    }
    let (dir, stem) = place.stem();
    let near = [dir.to_path_buf()];
    for (column, named, common) in [
        ("poster", vec!["-poster.jpg", "-poster.png"], vec!["poster.jpg", "poster.png", "folder.jpg", "cover.jpg"]),
        ("backdrop", vec!["-fanart.jpg", "-backdrop.jpg"], vec!["fanart.jpg", "backdrop.jpg", "fanart.png", "background.jpg"]),
        ("logo", vec!["-logo.png", "-clearlogo.png"], vec!["logo.png", "clearlogo.png"]),
    ] {
        let named: Vec<String> = named.iter().map(|n| format!("{stem}{n}")).collect();
        let found = match first(&near, &named.iter().map(String::as_str).collect::<Vec<_>>()).await {
            None => first(&place.own, &common).await,
            found => found,
        };
        if let Some(id) = picture(st, found).await {
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "UPDATE titles SET {column}_id = $2, nfo_locked = array(SELECT DISTINCT unnest(nfo_locked || $3)) WHERE id = $1 AND NOT locked && $3"
            )))
            .bind(title)
            .bind(id)
            .bind(vec![format!("images.{column}")])
            .execute(&st.db)
            .await?;
        }
    }
    for (p, episodes) in place.files.iter().filter(|f| !f.1.is_empty()) {
        let (Some(dir), Some(stem)) = (p.parent(), p.file_stem().and_then(|s| s.to_str())) else { continue };
        if let Some(id) = picture(st, first(&[dir.to_path_buf()], &[&format!("{stem}-thumb.jpg")]).await).await {
            let ids: Vec<Uuid> = episodes.iter().map(|e| e.0).collect();
            sqlx::query("UPDATE episodes SET still_id = $2 WHERE id = ANY($1)").bind(ids).bind(id).execute(&st.db).await?;
        }
    }
    Ok(())
}

async fn read(st: &AppState, title: Uuid, place: &Place, when: When) -> anyhow::Result<()> {
    // Больше его не пишем — поправленное читается как любое чужое
    let ours = |s: &write::Stamp| s.intact || place.options.write_nfo;
    if let Some(p) = place.nfo().await
        && let Some(xml) = load(&p).await
    {
        let stamp = write::stamp(&xml).filter(ours);
        match (parse_title(&xml), &stamp) {
            (None, _) => tracing::warn!(path = %p.display(), "unreadable .nfo"),
            (Some(meta), None) => metadata::store::title(st, title, meta, true).await?,
            // База новая, а описание прежнее: берём его целиком, но заперто в нём только то, что было заперто
            (Some(meta), Some(s)) if place.first && when == When::Seen => {
                metadata::store::title(st, title, meta, true).await?;
                sqlx::query("UPDATE titles SET nfo_locked = $2 WHERE id = $1").bind(title).bind(&s.locked).execute(&st.db).await?;
            }
            (Some(mut meta), Some(s)) if !s.intact && when == When::Seen => {
                if let Some(was) = write::title_xml(&st.db, title, None).await?.and_then(|x| parse_title(&x)) {
                    only_new(&mut meta, was);
                }
                metadata::store::title(st, title, meta, true).await?;
            }
            _ => {}
        }
    }
    for (p, episodes) in place.files.iter().filter(|f| !f.1.is_empty()) {
        let Some(xml) = load(&p.with_extension("nfo")).await else { continue };
        let stamp = write::stamp(&xml).filter(ours);
        let found = parse_episodes(&xml);
        let edited = stamp.as_ref().is_some_and(|s| !s.intact && when == When::Seen);
        let fresh = stamp.is_some() && place.first && when == When::Seen;
        if stamp.is_some() && !edited && !fresh {
            continue;
        }
        for (id, season, number) in episodes {
            let own = found.iter().find(|e| (e.season, e.number) == (*season, *number));
            // Одна серия — одно описание, даже если считают их по-разному
            let Some(e) = own.or(found.first().filter(|_| found.len() == 1 && episodes.len() == 1)) else { continue };
            // Дальше писать этот файл будем мы, и узнать в нём чужое уже не выйдет: запираем сразу
            let all = stamp.is_none() && place.options.write_nfo;
            let listed = stamp.as_ref().filter(|_| fresh).map(|s| s.locked.clone()).unwrap_or_default();
            sqlx::query(
                "UPDATE episodes SET title = CASE WHEN 'title' = ANY(locked) THEN title ELSE coalesce($2, title) END,
                    overview = CASE WHEN 'overview' = ANY(locked) THEN overview ELSE coalesce($3, overview) END,
                    air_date = CASE WHEN 'airDate' = ANY(locked) THEN air_date ELSE coalesce($4, air_date) END,
                    locked = array(SELECT DISTINCT l FROM unnest(locked || $6 || CASE WHEN $5 OR $7 THEN ARRAY[
                        CASE WHEN $2 IS NOT NULL AND ($7 OR $2 IS DISTINCT FROM title) THEN 'title' END,
                        CASE WHEN $3 IS NOT NULL AND ($7 OR $3 IS DISTINCT FROM overview) THEN 'overview' END,
                        CASE WHEN $4 IS NOT NULL AND ($7 OR $4 IS DISTINCT FROM air_date) THEN 'airDate' END] ELSE '{}' END) l WHERE l IS NOT NULL)
                 WHERE id = $1",
            )
            .bind(id)
            .bind(&e.title)
            .bind(&e.overview)
            .bind(e.air_date)
            .bind(edited)
            .bind(listed)
            .bind(all)
            .execute(&st.db)
            .await?;
        }
    }
    Ok(())
}

/// Оставляет в `now` только то, что отличается от `was`.
fn only_new(now: &mut TitleMeta, was: TitleMeta) {
    macro_rules! drop_same {
        ($($f:ident),*) => {$(if now.$f == was.$f { now.$f = Default::default(); })*};
    }
    drop_same!(
        title,
        original_title,
        native_title,
        sort_title,
        overview,
        tagline,
        year,
        end_year,
        release_date,
        rating,
        critic,
        age_rating,
        status,
        runtime_ms,
        genres,
        keywords,
        countries,
        studios,
        franchise,
        trailers,
        tmdb,
        imdb,
        anilist,
        tvmaze
    );
    let who = |m: &TitleMeta| m.people.iter().map(|p| (p.name.clone(), p.job.clone(), p.role.clone())).collect::<Vec<_>>();
    if who(now) == who(&was) {
        now.people.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_kodi_nfo() {
        let m = parse_title("<movie><title>Северный свет</title><year>2025</year><ratings><rating max=\"100\"><value>81</value></rating></ratings><genre>Драма</genre><genre>Триллер</genre><actor><name>Сигрид Хольм</name><role>Анна</role></actor><uniqueid type=\"tmdb\">42</uniqueid><set><name>Север</name></set></movie>").unwrap();
        assert_eq!((m.title.as_deref(), m.year, m.rating, m.tmdb), (Some("Северный свет"), Some(2025), Some(8.1), Some(42)));
        assert_eq!((m.genres.len(), m.people[0].role.as_deref(), m.franchise.unwrap().1.as_str()), (2, Some("Анна"), "Север"));
        assert!(parse_title("<movie><title>").is_none());
        assert!(parse_title("Какой-то релиз · 1080p").is_none());
    }

    #[test]
    fn reads_jellyfin_nfo() {
        let xml = "\u{feff}<?xml version=\"1.0\" encoding=\"utf-8\" standalone=\"yes\"?>\n<tvshow><plot>О маяке</plot><title>Маяк</title><sorttitle>Маяк 1</sorttitle><criticrating>86</criticrating>
            <rating>7.4</rating><premiered>2019-03-01</premiered><enddate>2021-05-02</enddate><imdbid>tt1234567</imdbid><tmdbid>77</tmdbid>
            <trailer>plugin://plugin.video.youtube/play/?video_id=aqz-KE-bpKQ</trailer></tvshow>\nhttps://example.test/title/77";
        let m = parse_title(xml).unwrap();
        assert_eq!((m.sort_title.as_deref(), m.critic, m.rating), (Some("Маяк 1"), Some(86.0), Some(7.4)));
        assert_eq!((m.year, m.end_year, m.release_date), (Some(2019), Some(2021), None));
        assert_eq!((m.imdb.as_deref(), m.tmdb, m.trailers[0].id.as_str()), (Some("tt1234567"), Some(77), "aqz-KE-bpKQ"));
    }

    #[tokio::test]
    async fn unknown_video_is_named_by_its_nfo() {
        let d = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(d.path()).unwrap();
        let put = |p: &str, text: &str| {
            let p = root.join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, text).unwrap();
            p
        };
        let film = put("Без имени/a.mkv", "");
        assert!(about(&film, &root, false).await.is_none());
        put("movie.nfo", "<movie><title>Чужое</title></movie>");
        assert!(about(&film, &root, false).await.is_none(), "описание из корня медиатеки — ничьё");
        put("Без имени/movie.nfo", "https://www.themoviedb.org/movie/42-svet?language=ru");
        assert_eq!(about(&film, &root, false).await.unwrap().0.tmdb, Some(42));
        put("Без имени/a.nfo", "<movie><id>tt0000007</id></movie>\nhttps://www.imdb.com/title/tt0000009/");
        assert_eq!(about(&film, &root, false).await.unwrap().0.imdb.as_deref(), Some("tt0000007"), "именной главнее, поле главнее ссылки");
        let part = put("Сериал/Season 1/S01E01.mkv", "");
        put("Сериал/tvshow.nfo", "<tvshow><title>Маяк</title><year>2020</year></tvshow>");
        assert_eq!(about(&part, &root, true).await.unwrap().0.title.as_deref(), Some("Маяк"));
        assert!(about(&part, &root, false).await.is_none());
    }

    #[test]
    fn reads_two_episodes_from_one_file() {
        let two = "<?xml version=\"1.0\"?><episodedetails><season>2</season><episode>7</episode><title>Прилив</title></episodedetails>
            <episodedetails><season>2</season><episode>8</episode><title>Отлив</title></episodedetails>";
        let found = parse_episodes(two);
        assert_eq!(found.iter().map(|e| (e.number, e.title.as_deref())).collect::<Vec<_>>(), [(7, Some("Прилив")), (8, Some("Отлив"))]);
        assert!(parse_episodes("<episodedetails><title>Без номера</title></episodedetails>").is_empty());
    }

    #[test]
    fn only_edits_are_taken() {
        let was = parse_title("<movie><title>Маяк</title><plot>Старое</plot><genre>Драма</genre></movie>").unwrap();
        let mut now = parse_title("<movie><title>Маяк</title><plot>Новое</plot><genre>Драма</genre></movie>").unwrap();
        only_new(&mut now, was);
        assert_eq!((now.title, now.overview.as_deref(), now.genres.len()), (None, Some("Новое"), 0));
    }
}
