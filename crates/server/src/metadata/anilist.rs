//! AniList: аниме без ключа. Каждый сезон там — отдельная запись, поэтому сезоны собираются
//! по цепочке «продолжение».

use anyhow::Context;
use serde_json::{Value, json};

use super::{Ask, EpisodeMeta, Hit, Offer, PersonMeta, SeasonMeta, TitleMeta, gate::Gate, strip_html};
use crate::AppState;

/// Лимит — 30–90 запросов в минуту на всех
static GATE: Gate = Gate::new(2);

/// То, что нужно карточке.
const CARD: &str =
    "id format title { romaji english native } synonyms popularity averageScore genres startDate { year month day } description
 coverImage { extraLarge large } bannerImage relations { edges { relationType node { id format } } }";
/// Чего нет в карточке, но по чему отбирают
const SIFT: &str = "duration status countryOfOrigin";

const FIELDS: &str = "id idMal format episodes nextAiringEpisode { episode } duration status seasonYear averageScore popularity countryOfOrigin isAdult
 title { romaji english native } synonyms description startDate { year } endDate { year } genres tags { name rank }
 coverImage { extraLarge } bannerImage studios(isMain: true) { nodes { name } }
 streamingEpisodes { title thumbnail }
 staff(perPage: 12, sort: RELEVANCE) { edges { role node { id name { full } image { large } } } }
 characters(perPage: 16, sort: ROLE) { edges { node { name { full } } voiceActors(language: JAPANESE) { id name { full } image { large } } } }
 relations { edges { relationType node { id format } } }";

/// Описание без разметки и приписки «(Source: …)» в конце.
fn blurb(raw: &str) -> String {
    let text = strip_html(raw);
    let cut = text.rfind("(Source:").filter(|i| text[*i..].len() < 80).unwrap_or(text.len());
    text[..cut].trim_end().to_string()
}

fn s(v: &Value) -> Option<String> {
    v.as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
}

async fn query(st: &AppState, q: &str, vars: Value) -> anyhow::Result<Value> {
    st.may_ask_catalogs()?;
    let res = GATE.send(st.http.post(&st.config.hosts.anilist).json(&json!({"query": q, "variables": vars}))).await?;
    let status = res.status();
    let v: Value = res.json().await?;
    anyhow::ensure!(status.is_success(), "AniList answered {status}: {}", v["errors"][0]["message"]);
    Ok(v["data"].clone())
}

pub async fn search(st: &AppState, ask: &Ask<'_>) -> anyhow::Result<Vec<Hit>> {
    let formats = if ask.kind == "movie" { json!(["MOVIE"]) } else { json!(["TV", "TV_SHORT", "ONA", "OVA", "SPECIAL"]) };
    let q = format!(
        "query($s: String, $f: [MediaFormat]) {{ Page(perPage: 12) {{ media(search: $s, type: ANIME, format_in: $f) {{ {CARD} }} }} }}"
    );
    let d = query(st, &q, json!({"s": ask.q, "f": formats})).await?;
    Ok(d["Page"]["media"].as_array().into_iter().flatten().filter_map(|m| hit(m, ask.kind)).collect())
}

pub fn hit(m: &Value, kind: &str) -> Option<Hit> {
    let started = &m["startDate"];
    let part = |f: &str| started[f].as_i64().map(|n| n as u32);
    let popularity = m["popularity"].as_i64().unwrap_or(0);
    Some(Hit {
        provider: "anilist".into(),
        id: m["id"].as_i64()?,
        kind: kind.into(),
        title: s(&m["title"]["english"]).or_else(|| s(&m["title"]["romaji"]))?,
        original_title: s(&m["title"]["romaji"]),
        year: started["year"].as_i64().map(|y| y as i32),
        overview: s(&m["description"]).map(|d| blurb(&d)),
        poster_url: s(&m["coverImage"]["extraLarge"]).or_else(|| s(&m["coverImage"]["large"])),
        backdrop_url: s(&m["bannerImage"]),
        rating: m["averageScore"].as_f64().map(|r| (r / 10.0) as f32),
        genres: m["genres"].as_array().into_iter().flatten().filter_map(Value::as_str).map(genre).collect(),
        anime: true,
        ids: Default::default(),
        names: s(&m["title"]["native"]).into_iter().chain(m["synonyms"].as_array().into_iter().flatten().filter_map(s)).collect(),
        certified: false,
        sequel: related(m, "PREQUEL").is_some(),
        // Отметки «смотрю» ставят в десятки раз чаще, чем оценки в TMDB
        votes: popularity / 20,
        popularity: popularity as f64,
        date: started["year"]
            .as_i64()
            .and_then(|y| chrono::NaiveDate::from_ymd_opt(y as i32, part("month").unwrap_or(1), part("day").unwrap_or(1))),
        whole: None,
    })
}

pub const GENRES: [&str; 18] = [
    "Action",
    "Adventure",
    "Comedy",
    "Drama",
    "Ecchi",
    "Fantasy",
    "Horror",
    "Mahou Shoujo",
    "Mecha",
    "Music",
    "Mystery",
    "Psychological",
    "Romance",
    "Sci-Fi",
    "Slice of Life",
    "Sports",
    "Supernatural",
    "Thriller",
];

/// Что показать из каталога AniList.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Choice {
    /// Пусто — по популярности
    pub sort: &'static str,
    /// WINTER, SPRING, SUMMER или FALL и год
    pub season: Option<(&'static str, i32)>,
    pub studio: Option<i64>,
    pub genre: Option<String>,
    pub without: Vec<String>,
    /// С какого и по какой год
    pub years: (Option<i32>, Option<i32>),
    /// Не ниже, из ста
    pub score: Option<i64>,
    pub country: Option<String>,
    /// Минуты серии или фильма: от и до
    pub minutes: (Option<i32>, Option<i32>),
    /// Завершено или ещё выходит
    pub ended: Option<bool>,
    /// `None` — и фильмы, и сериалы
    pub movies: Option<bool>,
    /// Только эти форматы AniList; пусто — решает `movies`
    pub formats: &'static str,
    pub page: i64,
}

/// Страница списка и сколько их всего (точно известно только про следующую).
pub async fn list(st: &AppState, c: &Choice) -> anyhow::Result<(Vec<Hit>, i64)> {
    let sort = if c.sort.is_empty() { "POPULARITY_DESC" } else { c.sort };
    let page = c.page.max(1);
    let info = "pageInfo { hasNextPage }";
    let (q, vars) = if let Some(studio) = c.studio {
        (
            format!(
                "query($id: Int) {{ Studio(id: $id) {{ media(sort: [{sort}], isMain: true, page: {page}, perPage: 30) {{ {info} nodes {{ isAdult {SIFT} {CARD} }} }} }} }}"
            ),
            json!({"id": studio}),
        )
    } else {
        let formats = match c.movies {
            _ if !c.formats.is_empty() => c.formats,
            Some(true) => "MOVIE",
            Some(false) => "TV, TV_SHORT, ONA",
            None => "TV, TV_SHORT, ONA, MOVIE",
        };
        // Пустое условие AniList понимает как «ничего не подходит», поэтому лишних не пишем
        let mut only = String::new();
        if let Some((season, year)) = c.season {
            only += &format!(", season: {season}, seasonYear: {year}");
        }
        // Дата у AniList — число ГГГГММДД, а сравнение строгое
        for (name, limit) in [
            ("startDate_greater", c.years.0.map(|y| i64::from(y) * 10000 - 1)),
            ("startDate_lesser", c.years.1.map(|y| i64::from(y + 1) * 10000)),
            ("averageScore_greater", c.score.map(|s| s - 1)),
            ("duration_greater", c.minutes.0.map(|m| i64::from(m) - 1)),
            ("duration_lesser", c.minutes.1.map(|m| i64::from(m) + 1)),
        ] {
            if let Some(n) = limit {
                only += &format!(", {name}: {n}");
            }
        }
        if let Some(ended) = c.ended {
            only += if ended { ", status: FINISHED" } else { ", status: RELEASING" };
        }
        let mut asked = Vec::new();
        for (on, kind, name) in [
            (c.genre.is_some(), "$genre: String", "genre: $genre"),
            (!c.without.is_empty(), "$without: [String]", "genre_not_in: $without"),
            (c.country.is_some(), "$country: CountryCode", "countryOfOrigin: $country"),
        ] {
            if on {
                asked.push(kind);
                only += &format!(", {name}");
            }
        }
        let head = if asked.is_empty() { "query".to_string() } else { format!("query({})", asked.join(", ")) };
        (
            format!(
                "{head} {{ Page(page: {page}, perPage: 30) {{ {info} media(type: ANIME, isAdult: false, sort: [{sort}], format_in: [{formats}]{only}) {{ isAdult {CARD} }} }} }}"
            ),
            json!({"genre": c.genre, "without": c.without, "country": c.country}),
        )
    };
    let d = query(st, &q, vars).await?;
    let (list, info) = if c.studio.is_some() {
        (&d["Studio"]["media"]["nodes"], &d["Studio"]["media"]["pageInfo"])
    } else {
        (&d["Page"]["media"], &d["Page"]["pageInfo"])
    };
    let wanted = |m: &&Value| {
        let movie = m["format"] == "MOVIE";
        let within = |v: &Value, (from, to): (Option<i32>, Option<i32>)| {
            let v = v.as_i64();
            from.is_none_or(|f| v.is_some_and(|v| v >= f.into())) && to.is_none_or(|t| v.is_some_and(|v| v <= t.into()))
        };
        let genre = |g: &String| m["genres"].as_array().is_some_and(|all| all.iter().any(|x| x == g));
        // Студии AniList отдаёт без условий
        m["isAdult"] != true
            && m["format"] != "MUSIC"
            && c.movies.is_none_or(|w| w == movie)
            && c.genre.as_ref().is_none_or(genre)
            && (c.studio.is_none()
                || within(&m["startDate"]["year"], c.years)
                    && within(&m["duration"], c.minutes)
                    && !c.without.iter().any(genre)
                    && c.score.is_none_or(|s| m["averageScore"].as_i64().is_some_and(|v| v >= s))
                    && c.country.as_ref().is_none_or(|w| m["countryOfOrigin"] == **w)
                    && c.ended.is_none_or(|e| m["status"] == if e { "FINISHED" } else { "RELEASING" }))
    };
    let kind = |m: &Value| if m["format"] == "MOVIE" { "movie" } else { "series" };
    let hits = list.as_array().into_iter().flatten().filter(wanted).filter_map(|m| hit(m, kind(m))).collect();
    Ok((hits, page + i64::from(info["hasNextPage"] == true)))
}

/// Карточка одного тайтла.
pub async fn one(st: &AppState, id: i64) -> anyhow::Result<Vec<Hit>> {
    let d = query(st, &format!("query($id: Int) {{ Media(id: $id, type: ANIME) {{ isAdult {CARD} }} }}"), json!({"id": id})).await?;
    let m = &d["Media"];
    let kind = if m["format"] == "MOVIE" { "movie" } else { "series" };
    Ok(if m["isAdult"] == true { None } else { hit(m, kind) }.into_iter().collect())
}

/// Что советуют к этому тайтлу зрители AniList.
pub async fn recommended(st: &AppState, id: i64) -> anyhow::Result<Vec<Hit>> {
    let q = format!(
        "query($id: Int) {{ Media(id: $id, type: ANIME) {{ recommendations(sort: RATING_DESC, perPage: 20) {{ nodes {{ mediaRecommendation {{ type isAdult {CARD} }} }} }} }} }}"
    );
    let d = query(st, &q, json!({"id": id})).await?;
    let nodes = d["Media"]["recommendations"]["nodes"].as_array().into_iter().flatten().map(|n| &n["mediaRecommendation"]);
    // Советуют и мангу
    let anime = nodes.filter(|m| m["isAdult"] != true && m["type"] != "MANGA" && m["format"] != "MUSIC");
    Ok(anime.filter_map(|m| hit(m, if m["format"] == "MOVIE" { "movie" } else { "series" })).collect())
}

async fn media(st: &AppState, id: i64) -> anyhow::Result<Value> {
    let d = query(st, &format!("query($id: Int) {{ Media(id: $id, type: ANIME) {{ {FIELDS} }} }}"), json!({"id": id})).await?;
    Ok(d["Media"].clone())
}

// ─── Расписание, сведения об аниме и списки людей ───

/// Фильм или сериал — по формату записи.
pub fn kind_of(m: &Value) -> &'static str {
    if m["format"] == "MOVIE" { "movie" } else { "series" }
}

/// Что выходит с одного мига до другого: `[{ at, episode, media }]` по времени. Больше трёхсот серий за день не бывает.
pub async fn airing(st: &AppState, from: i64, to: i64) -> anyhow::Result<Value> {
    let mut out = Vec::new();
    for page in 1..=6 {
        let q = format!(
            "query($from: Int, $to: Int) {{ Page(page: {page}, perPage: 50) {{ pageInfo {{ hasNextPage }}
             airingSchedules(airingAt_greater: $from, airingAt_lesser: $to, sort: TIME) {{ airingAt episode media {{ isAdult type episodes {CARD} }} }} }} }}"
        );
        let d = query(st, &q, json!({"from": from - 1, "to": to})).await?;
        for a in d["Page"]["airingSchedules"].as_array().into_iter().flatten().filter(|a| a["media"]["isAdult"] != true) {
            out.push(json!({"at": a["airingAt"], "episode": a["episode"], "media": a["media"]}));
        }
        if d["Page"]["pageInfo"]["hasNextPage"] != true {
            break;
        }
    }
    Ok(json!(out))
}

/// Сведения для страницы тайтла и ссылка на следующий сезон.
pub async fn about(st: &AppState, id: i64) -> anyhow::Result<(Value, Option<i64>)> {
    let q = "query($id: Int) { Media(id: $id, type: ANIME) { id idMal format status episodes source(version: 3) nextAiringEpisode { airingAt episode }
        studios(isMain: true) { nodes { name } }
        characters(perPage: 18, sort: [ROLE, RELEVANCE]) { edges { role node { name { full } image { large } }
            voiceActors(language: JAPANESE, sort: [RELEVANCE]) { id name { full } image { large } } } }
        relations { edges { relationType node { id format } } } } }";
    let d = query(st, q, json!({"id": id})).await?;
    let m = &d["Media"];
    anyhow::ensure!(m["id"].is_i64(), "AniList knows no such anime");
    let characters: Vec<Value> = m["characters"]["edges"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|e| {
            let a = &e["voiceActors"][0];
            let actor = a["id"].as_i64().zip(s(&a["name"]["full"]));
            Some(json!({
                "name": s(&e["node"]["name"]["full"])?, "imageUrl": s(&e["node"]["image"]["large"]), "main": e["role"] == "MAIN",
                "actor": actor.map(|(id, name)| json!({"key": format!("anilist:{id}"), "name": name, "photoUrl": s(&a["image"]["large"])})),
            }))
        })
        .collect();
    let next = &m["nextAiringEpisode"];
    let about = json!({
        "anilist": id, "mal": m["idMal"], "format": m["format"], "status": m["status"], "episodes": m["episodes"], "source": m["source"],
        "next": next["airingAt"].as_i64().map(|at| json!({"at": at, "episode": next["episode"]})),
        "studios": m["studios"]["nodes"].as_array().into_iter().flatten().filter_map(|n| s(&n["name"])).collect::<Vec<_>>(),
        "characters": characters,
    });
    Ok((about, related(m, "SEQUEL")))
}

/// Записи по номерам AniList или, с `mal`, MyAnimeList — не больше пятидесяти за раз.
pub async fn many(st: &AppState, ids: &[i64], mal: bool) -> anyhow::Result<Vec<Value>> {
    let by = if mal { "idMal_in" } else { "id_in" };
    let q = format!("query($ids: [Int]) {{ Page(perPage: 50) {{ media({by}: $ids, type: ANIME) {{ idMal isAdult {CARD} }} }} }}");
    let d = query(st, &q, json!({"ids": ids})).await?;
    Ok(d["Page"]["media"].as_array().cloned().unwrap_or_default())
}

/// Запись в чужом списке: `{ status, score, media }`.
pub async fn user_list(st: &AppState, name: &str) -> anyhow::Result<Vec<Value>> {
    let mut out = Vec::new();
    for chunk in 1..=20 {
        let q = format!(
            "query($name: String) {{ MediaListCollection(userName: $name, type: ANIME, chunk: {chunk}, perChunk: 500) {{ hasNextChunk
             lists {{ isCustomList entries {{ status score(format: POINT_10) media {{ idMal isAdult {CARD} }} }} }} }} }}"
        );
        let d = query(st, &q, json!({"name": name})).await?;
        let all = &d["MediaListCollection"];
        // Своя подборка человека повторяет то, что уже есть в обычных
        let lists = all["lists"].as_array().into_iter().flatten().filter(|l| l["isCustomList"] != true);
        out.extend(lists.flat_map(|l| l["entries"].as_array().cloned().unwrap_or_default()));
        if all["hasNextChunk"] != true {
            break;
        }
    }
    Ok(out)
}

/// Предыдущий сезон записи.
pub fn prequel(m: &Value) -> Option<i64> {
    related(m, "PREQUEL")
}

fn related(m: &Value, kind: &str) -> Option<i64> {
    m["relations"]["edges"]
        .as_array()?
        .iter()
        .find(|e| e["relationType"] == kind && matches!(e["node"]["format"].as_str(), Some("TV" | "ONA" | "TV_SHORT")))?["node"]["id"]
        .as_i64()
}

pub fn genre(g: &str) -> String {
    crate::tell::genre(g, crate::say::Lang::RU)
}

pub async fn fetch(st: &AppState, id: i64, seasons: &[i32], absolute: i32) -> anyhow::Result<TitleMeta> {
    let first = media(st, id).await?;
    let m = &first;
    let main_title = s(&m["title"]["english"]).or_else(|| s(&m["title"]["romaji"])).context("AniList entry has no title")?;
    let mut people = Vec::new();
    for e in m["characters"]["edges"].as_array().into_iter().flatten() {
        let a = &e["voiceActors"][0];
        if let (Some(id), Some(name)) = (a["id"].as_i64(), s(&a["name"]["full"])) {
            people.push(PersonMeta {
                key: format!("anilist:{id}"),
                name,
                job: "Актёр".into(),
                role: s(&e["node"]["name"]["full"]),
                photo: s(&a["image"]["large"]),
            });
        }
    }
    for e in m["staff"]["edges"].as_array().into_iter().flatten() {
        let job = match e["role"].as_str().unwrap_or("") {
            "Director" => "Режиссёр",
            "Original Creator" | "Original Story" => "Автор оригинала",
            "Series Composition" | "Script" => "Сценарист",
            "Music" => "Композитор",
            "Character Design" => "Дизайн персонажей",
            _ => continue,
        };
        if let (Some(id), Some(name)) = (e["node"]["id"].as_i64(), s(&e["node"]["name"]["full"])) {
            people.push(PersonMeta {
                key: format!("anilist:{id}"),
                name,
                job: job.into(),
                role: None,
                photo: s(&e["node"]["image"]["large"]),
            });
        }
    }
    let series = m["format"] != "MOVIE";
    let mut meta = TitleMeta {
        title: Some(main_title.clone()),
        original_title: s(&m["title"]["romaji"]),
        native_title: s(&m["title"]["native"]),
        aliases: m["synonyms"].as_array().into_iter().flatten().filter_map(s).chain(s(&m["title"]["english"])).collect(),
        overview: s(&m["description"]).map(|d| blurb(&d)),
        year: m["startDate"]["year"].as_i64().map(|y| y as i32),
        rating: m["averageScore"].as_f64().map(|r| (r / 10.0) as f32),
        votes: m["popularity"].as_i64().map(|v| v as i32),
        status: s(&m["status"]),
        original_lang: Some(
            match m["countryOfOrigin"].as_str() {
                Some("CN" | "TW") => "zh",
                Some("KR") => "ko",
                _ => "ja",
            }
            .into(),
        ),
        runtime_ms: m["duration"].as_i64().map(|d| d * 60_000),
        genres: m["genres"].as_array().into_iter().flatten().filter_map(Value::as_str).map(genre).collect(),
        keywords: m["tags"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|t| t["rank"].as_i64().unwrap_or(0) >= 60)
            .filter_map(|t| s(&t["name"]))
            .collect(),
        countries: vec![
            match m["countryOfOrigin"].as_str() {
                Some("CN") => "Китай",
                Some("KR") => "Южная Корея",
                Some("TW") => "Тайвань",
                _ => "Япония",
            }
            .into(),
        ],
        studios: m["studios"]["nodes"].as_array().into_iter().flatten().filter_map(|n| s(&n["name"])).collect(),
        people,
        poster: s(&m["coverImage"]["extraLarge"]),
        backdrop: s(&m["bannerImage"]),
        anime: Some(true),
        anilist: Some(id),
        ..TitleMeta::default()
    };
    if series {
        let want = seasons.iter().copied().max().unwrap_or(1).min(12);
        let mut current = first.clone();
        let mut total = 0;
        for number in 1..=12 {
            add_season(&mut meta, number, &current);
            let count = current["episodes"].as_i64().unwrap_or(0);
            total += count;
            // Идём дальше, пока не покрыт самый дальний сквозной номер. Без числа серий сезон ещё выходит
            if number >= want && (count == 0 || i64::from(absolute) <= total) {
                break;
            }
            match related(&current, "SEQUEL") {
                Some(next) => current = media(st, next).await?,
                None => break,
            }
        }
    }
    Ok(meta)
}

pub async fn offers(st: &AppState, id: i64, kind: &str) -> anyhow::Result<Vec<Offer>> {
    let m = media(st, id).await?;
    let url = if kind == "poster" { s(&m["coverImage"]["extraLarge"]) } else { s(&m["bannerImage"]) };
    // Размеров AniList не говорит
    Ok(url.into_iter().map(|url| Offer { url, width: 0, height: 0, lang: None, rating: None, source: "anilist".into() }).collect())
}

fn add_season(meta: &mut TitleMeta, number: i32, m: &Value) {
    let list: Vec<&Value> = m["streamingEpisodes"].as_array().into_iter().flatten().collect();
    // У выходящего сезона числа серий ещё нет, зато известна следующая
    let aired = m["nextAiringEpisode"]["episode"].as_i64().map(|n| n - 1);
    let count = m["episodes"].as_i64().or(aired).unwrap_or(0) as i32;
    meta.seasons.push(SeasonMeta {
        number,
        name: s(&m["title"]["english"]).or_else(|| s(&m["title"]["romaji"])),
        overview: s(&m["description"]).map(|d| blurb(&d)),
        year: m["startDate"]["year"].as_i64().map(|y| y as i32),
        poster: s(&m["coverImage"]["extraLarge"]),
        episode_count: count,
    });
    for e in list {
        // «Episode 7 - Название»
        let Some((head, title)) = e["title"].as_str().and_then(|t| t.split_once(" - ")) else { continue };
        let Some(n) = head.rsplit(' ').next().and_then(|n| n.parse::<i32>().ok()).filter(|n| *n > 0 && (count == 0 || *n <= count)) else {
            continue;
        };
        if meta.episodes.iter().any(|x| x.season == number && x.number == n) {
            continue;
        }
        meta.episodes.push(EpisodeMeta {
            season: number,
            number: n,
            title: Some(title.trim().into()),
            still: s(&e["thumbnail"]),
            ..EpisodeMeta::default()
        });
    }
}
