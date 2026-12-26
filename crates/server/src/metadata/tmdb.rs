//! TMDB API v3.

use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::Context;
use chrono::{NaiveDate, TimeDelta, Utc};
use futures_util::{StreamExt, TryStreamExt, stream};
use serde_json::{Value, json};

use super::{Ask, EpisodeMeta, Hit, Offer, PersonMeta, Premiere, SeasonMeta, TitleMeta, Trailer, gate::Gate};
use crate::AppState;

const IMG: &str = "https://image.tmdb.org/t/p";
/// TMDB терпит около сорока запросов в секунду
static GATE: Gate = Gate::new(12);

/// Жанры на одном языке: номера у фильмов и сериалов частью общие, частью свои.
#[derive(Default)]
pub struct Genres {
    pub movies: Vec<(i64, String)>,
    pub series: Vec<(i64, String)>,
}
impl Genres {
    fn names(&self, ids: &Value) -> Vec<String> {
        let name = |id: &Value| self.movies.iter().chain(&self.series).find(|g| Some(g.0) == id.as_i64()).map(|g| g.1.clone());
        ids.as_array().into_iter().flatten().filter_map(name).collect()
    }
}

pub struct Tmdb<'a> {
    st: &'a AppState,
    key: &'a str,
    lang: String,
    /// Язык надписей на картинках, если он не тот же
    pub image_lang: Option<String>,
    /// Чьи возрастные метки брать первыми
    pub country: Option<String>,
}

fn s(v: &Value) -> Option<String> {
    v.as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
}
fn year(v: &Value) -> Option<i32> {
    v.as_str()?.get(..4)?.parse().ok()
}
fn img(v: &Value, size: &str) -> Option<String> {
    s(v).map(|p| format!("{IMG}/{size}{p}"))
}
fn list(v: &Value, field: &str) -> Vec<String> {
    v.as_array().into_iter().flatten().filter_map(|x| s(&x[field])).collect()
}

impl<'a> Tmdb<'a> {
    pub fn new(st: &'a AppState, key: &'a str, lang: &str) -> Self {
        let lang = match lang {
            "ru" => "ru-RU",
            "uk" => "uk-UA",
            "en" => "en-US",
            other => other,
        };
        Self { st, key, lang: lang.to_string(), image_lang: None, country: None }
    }

    async fn get(&self, path: &str, query: &[(&str, &str)]) -> anyhow::Result<Value> {
        let query: Vec<(&str, &str)> = std::iter::once(("language", self.lang.as_str())).chain(query.iter().copied()).collect();
        self.ask(path, &query).await
    }
    async fn ask(&self, path: &str, query: &[(&str, &str)]) -> anyhow::Result<Value> {
        self.st.may_ask_catalogs()?;
        let mut url = url::Url::parse(&format!("{}{path}", self.st.config.hosts.tmdb))?;
        url.query_pairs_mut().extend_pairs(query);
        // Ключ v4 — длинный токен для заголовка, v3 — параметр адреса
        let req = if self.key.len() > 60 {
            self.st.http.get(url).bearer_auth(self.key)
        } else {
            url.query_pairs_mut().append_pair("api_key", self.key);
            self.st.http.get(url)
        };
        // Адрес с ключом не должен попасть в журнал вместе с ошибкой
        let res = GATE.send(req).await?;
        let status = res.status();
        anyhow::ensure!(status.is_success(), "TMDB {path} answered {status}");
        Ok(res.json().await.map_err(reqwest::Error::without_url)?)
    }

    pub async fn search(&self, ask: &Ask<'_>) -> anyhow::Result<Vec<Hit>> {
        let (path, year_key) =
            if ask.kind == "movie" { ("/search/movie", "primary_release_year") } else { ("/search/tv", "first_air_date_year") };
        let y = ask.year.map(|y| y.to_string()).unwrap_or_default();
        let mut found = Value::Null;
        // Год в имени файла бывает неточным: если с ним пусто — ищем без него
        for with_year in [!y.is_empty(), false] {
            let mut q = vec![("query", ask.q), ("include_adult", "false")];
            if with_year {
                q.push((year_key, &y));
            }
            found = self.get(path, &q).await?;
            if found["results"].as_array().is_some_and(|r| !r.is_empty()) {
                break;
            }
        }
        Ok(hits(&found, ask.kind, &*self.genres().await))
    }

    /// Номер темы по её названию: искать по самому названию TMDB не умеет.
    pub async fn keyword(&self, name: &str) -> anyhow::Result<Option<i64>> {
        let found = self.get("/search/keyword", &[("query", name)]).await?;
        let same = |k: &&Value| k["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(name));
        Ok(found["results"].as_array().and_then(|r| r.iter().find(same)).and_then(|k| k["id"].as_i64()))
    }

    pub async fn by_imdb(&self, imdb: &str, kind: &str) -> anyhow::Result<Option<i64>> {
        let found = self.get(&format!("/find/{imdb}"), &[("external_source", "imdb_id")]).await?;
        Ok(found[if kind == "movie" { "movie_results" } else { "tv_results" }][0]["id"].as_i64())
    }
    /// Карточка тайтла по номеру IMDb.
    pub async fn known_as(&self, imdb: &str, kind: &str) -> anyhow::Result<Option<Hit>> {
        let mut found = self.get(&format!("/find/{imdb}"), &[("external_source", "imdb_id")]).await?;
        let list = found[if kind == "movie" { "movie_results" } else { "tv_results" }].take();
        Ok(hits(&json!({"results": list}), kind, &*self.genres().await).into_iter().next())
    }
    /// Тот же TMDB, но отвечает по-английски.
    pub fn english(&self) -> Self {
        Self::new(self.st, self.key, "en")
    }

    /// Страница списка, сколько их всего и сколько всего тайтлов.
    pub async fn list(&self, path: &str, kind: &str, query: &[(&'static str, String)]) -> anyhow::Result<(Vec<Hit>, i64, Option<i64>)> {
        let query: Vec<(&str, &str)> = query.iter().map(|(k, v)| (*k, v.as_str())).collect();
        let (found, genres) = tokio::join!(self.get(path, &query), self.genres());
        let mut found = found?;
        // Состав саги приходит под другим именем
        if found["parts"].is_array() {
            found["results"] = found["parts"].take();
        }
        // Страниц больше пятисот TMDB обещает, но не отдаёт
        Ok((hits(&found, kind, &genres), found["total_pages"].as_i64().unwrap_or(1).min(500), found["total_results"].as_i64()))
    }

    /// Карточка одного тайтла.
    pub async fn one(&self, id: i64, kind: &str) -> anyhow::Result<Vec<Hit>> {
        let path = if kind == "movie" { format!("/movie/{id}") } else { format!("/tv/{id}") };
        let (found, genres) = tokio::join!(self.get(&path, &[]), self.genres());
        let mut d = found?;
        // В списках жанры приходят номерами, а здесь — вместе с названиями
        d["genre_ids"] = d["genres"].as_array().into_iter().flatten().map(|g| g["id"].clone()).collect();
        let whole = whole(&d, Utc::now().date_naive());
        let mut found = hits(&json!({"results": [d]}), kind, &genres);
        found.iter_mut().for_each(|h| h.whole = whole);
        Ok(found)
    }

    /// Дни выхода и возрастная метка. `released` — день из карточки: дней по странам у малоизвестного фильма бывает и нет.
    pub async fn premiere(&self, id: i64, released: Option<NaiveDate>) -> anyhow::Result<(Option<Premiere>, Option<String>)> {
        let d = json!({"release_dates": self.ask(&format!("/movie/{id}/release_dates"), &[]).await?});
        Ok((premiere(&d, released), age(&d, self.country.as_deref())))
    }

    /// `path` — `/company/{id}` или `/network/{id}`.
    pub async fn logo(&self, path: &str) -> anyhow::Result<Option<String>> {
        Ok(img(&self.get(path, &[]).await?["logo_path"], "w300"))
    }

    /// Название картинкой: на языке описаний, иначе английское, иначе какое есть.
    pub async fn title_logo(&self, id: i64, kind: &str) -> anyhow::Result<Option<String>> {
        let all = self.offers(id, kind, "logo").await?;
        let lang = self.lang.split('-').next().unwrap_or_default();
        let of = |l: &str| all.iter().find(|o| o.lang.as_deref() == Some(l));
        Ok(of(lang).or_else(|| of("en")).or(all.first()).map(|o| o.url.clone()))
    }

    pub async fn genres(&self) -> Arc<Genres> {
        type Kept = HashMap<String, (Instant, Arc<Genres>)>;
        static KEPT: tokio::sync::Mutex<Option<Kept>> = tokio::sync::Mutex::const_new(None);
        // Замок держится и во время запроса: соседи дождутся его, а не повторят
        let mut kept = KEPT.lock().await;
        let kept = kept.get_or_insert_default();
        if let Some((_, g)) = kept.get(&self.lang).filter(|(until, _)| *until > Instant::now()) {
            return g.clone();
        }
        let of = |v: Value| -> Vec<(i64, String)> {
            v["genres"].as_array().into_iter().flatten().filter_map(|g| Some((g["id"].as_i64()?, s(&g["name"])?))).collect()
        };
        let (genres, minutes) = match tokio::try_join!(self.get("/genre/movie/list", &[]), self.get("/genre/tv/list", &[])) {
            Ok((m, t)) => (Arc::new(Genres { movies: of(m), series: of(t) }), 24 * 60),
            Err(e) => {
                tracing::warn!(error = format!("{e:#}"), "cannot load genres");
                (kept.get(&self.lang).map(|g| g.1.clone()).unwrap_or_default(), 1)
            }
        };
        kept.insert(self.lang.clone(), (Instant::now() + Duration::from_secs(minutes * 60), genres.clone()));
        genres
    }

    /// Все картинки одного вида на всех языках.
    pub async fn offers(&self, id: i64, kind: &str, what: &str) -> anyhow::Result<Vec<Offer>> {
        let root = if kind == "movie" { "movie" } else { "tv" };
        let list = match what {
            "poster" => "posters",
            "backdrop" => "backdrops",
            _ => "logos",
        };
        // Без языка TMDB отдаёт всё, что есть
        Ok(images(&self.ask(&format!("/{root}/{id}/images"), &[]).await?[list], what == "logo"))
    }

    pub async fn fetch(&self, id: i64, kind: &str, seasons: &[i32]) -> anyhow::Result<TitleMeta> {
        let movie = kind == "movie";
        let root = if movie { format!("/movie/{id}") } else { format!("/tv/{id}") };
        let extra = if movie {
            "credits,external_ids,keywords,release_dates,alternative_titles,images,videos"
        } else {
            "aggregate_credits,external_ids,keywords,content_ratings,alternative_titles,images,videos"
        };
        let own = short(&self.lang);
        let art = self.image_lang.as_deref().map_or(own, short);
        let langs = format!("{art},en,null");
        let speech = format!("{own},en");
        let d = self
            .get(&root, &[("append_to_response", extra), ("include_image_language", &langs), ("include_video_language", &speech)])
            .await?;
        let images = |list: &str| images(&d["images"][list], list == "logos");
        let first = |list: &str, lang: &str| images(list).into_iter().find(|o| o.lang.as_deref() == Some(lang)).map(|o| o.url);
        let (name, original, date) =
            if movie { ("title", "original_title", "release_date") } else { ("name", "original_name", "first_air_date") };
        let mut people = Vec::new();
        let credits = if movie { &d["credits"] } else { &d["aggregate_credits"] };
        for c in credits["cast"].as_array().into_iter().flatten().take(30) {
            let role = s(&c["character"]).or_else(|| s(&c["roles"][0]["character"]));
            people.extend(person(c, "Актёр", role));
        }
        for c in credits["crew"].as_array().into_iter().flatten() {
            let job = s(&c["job"]).or_else(|| s(&c["jobs"][0]["job"]));
            let job = match job.as_deref() {
                Some("Director") => "Режиссёр",
                Some("Writer" | "Screenplay") => "Сценарист",
                Some("Original Music Composer") => "Композитор",
                Some("Director of Photography") => "Оператор",
                _ => continue,
            };
            people.extend(person(c, job, None));
        }
        for c in d["created_by"].as_array().into_iter().flatten() {
            people.extend(person(c, "Создатель", None));
        }
        let genres = list(&d["genres"], "name");
        let lang = s(&d["original_language"]);
        let animation = d["genres"].as_array().into_iter().flatten().any(|g| g["id"] == 16);
        let mut m = TitleMeta {
            title: s(&d[name]),
            original_title: s(&d[original]),
            aliases: d["alternative_titles"]
                .as_object()
                .into_iter()
                .flat_map(|o| o.values())
                .flat_map(|v| list(v, "title"))
                .take(40)
                .collect(),
            overview: s(&d["overview"]),
            tagline: s(&d["tagline"]),
            year: year(&d[date]),
            release_date: d[date].as_str().filter(|_| movie).and_then(|d| d.parse().ok()),
            end_year: (!movie && d["in_production"] == false).then(|| year(&d["last_air_date"])).flatten(),
            rating: d["vote_average"].as_f64().map(|v| v as f32).filter(|v| *v > 0.0),
            votes: d["vote_count"].as_i64().map(|v| v as i32),
            age_rating: age(&d, self.country.as_deref()),
            status: s(&d["status"]),
            runtime_ms: d["runtime"].as_i64().or_else(|| d["episode_run_time"][0].as_i64()).filter(|r| *r > 0).map(|r| r * 60_000),
            keywords: list(&d["keywords"]["keywords"], "name").into_iter().chain(list(&d["keywords"]["results"], "name")).collect(),
            countries: list(&d["production_countries"], "name"),
            studios: list(&d["production_companies"], "name").into_iter().take(5).collect(),
            people,
            premiere: premiere(&d, d[date].as_str().filter(|_| movie).and_then(|d| d.parse().ok())),
            franchise: d["belongs_to_collection"]["id"]
                .as_i64()
                .and_then(|c| Some((format!("tmdb:{c}"), s(&d["belongs_to_collection"]["name"])?))),
            // Без своего языка картинок верим выбору TMDB: он уже учёл язык описаний
            poster: self.image_lang.as_ref().and_then(|_| first("posters", art)).or_else(|| img(&d["poster_path"], "original")),
            backdrop: img(&d["backdrop_path"], "original"),
            logo: first("logos", art).or_else(|| first("logos", "en")).or_else(|| Some(images("logos").into_iter().next()?.url)),
            trailers: trailers(&d["videos"]["results"], own),
            anime: Some(is_anime(animation, &d["original_language"])),
            original_lang: lang,
            genres,
            tmdb: Some(id),
            imdb: s(&d["external_ids"]["imdb_id"]),
            ..TitleMeta::default()
        };
        for x in d["seasons"].as_array().into_iter().flatten() {
            let Some(number) = x["season_number"].as_i64().map(|n| n as i32) else { continue };
            m.seasons.push(SeasonMeta {
                number,
                name: s(&x["name"]),
                overview: s(&x["overview"]),
                year: year(&x["air_date"]),
                poster: img(&x["poster_path"], "w780"),
                episode_count: x["episode_count"].as_i64().unwrap_or(0) as i32,
            });
        }
        let wanted = m.seasons.iter().map(|s| s.number).filter(|n| seasons.contains(n)).collect::<Vec<_>>();
        let load = |number: i32| {
            let path = format!("{root}/season/{number}");
            async move { anyhow::Ok((number, self.get(&path, &[]).await.context("season")?)) }
        };
        let full: Vec<(i32, Value)> = stream::iter(wanted.into_iter().map(load)).buffered(6).try_collect().await?;
        for (number, full) in full {
            for e in full["episodes"].as_array().into_iter().flatten() {
                m.episodes.push(EpisodeMeta {
                    season: number,
                    number: e["episode_number"].as_i64().unwrap_or(0) as i32,
                    title: s(&e["name"]),
                    overview: s(&e["overview"]),
                    air_date: e["air_date"].as_str().and_then(|d| d.parse().ok()),
                    runtime_ms: e["runtime"].as_i64().map(|r| r * 60_000),
                    still: img(&e["still_path"], "w1280"),
                });
            }
        }
        Ok(m)
    }
}

/// `kind` пуст — вид указан у каждой записи.
fn hits(page: &Value, kind: &str, genres: &Genres) -> Vec<Hit> {
    let hit = |r: &Value| {
        let kind = match (kind, r["media_type"].as_str()) {
            ("", Some("movie")) => "movie",
            ("", Some("tv")) => "series",
            ("", _) => return None,
            (kind, _) => kind,
        };
        if r["adult"] == true || r["softcore"] == true {
            return None;
        }
        let (name, original, date) =
            if kind == "movie" { ("title", "original_title", "release_date") } else { ("name", "original_name", "first_air_date") };
        Some(Hit {
            provider: "tmdb".into(),
            id: r["id"].as_i64()?,
            kind: kind.into(),
            title: s(&r[name])?,
            original_title: s(&r[original]),
            year: year(&r[date]),
            overview: s(&r["overview"]),
            poster_url: img(&r["poster_path"], "w780"),
            backdrop_url: img(&r["backdrop_path"], "w1280"),
            rating: r["vote_average"].as_f64().map(|v| v as f32).filter(|v| *v > 0.0),
            genres: crate::tell::genres(genres.names(&r["genre_ids"])),
            anime: is_anime(r["genre_ids"].as_array().is_some_and(|g| g.iter().any(|g| g == 16)), &r["original_language"]),
            votes: r["vote_count"].as_i64().unwrap_or(0),
            popularity: r["popularity"].as_f64().unwrap_or(0.0),
            date: r[date].as_str().and_then(|d| d.parse().ok()),
            ..Hit::default()
        })
    };
    page["results"].as_array().into_iter().flatten().filter_map(hit).collect()
}

/// Сколько сезонов у сериала, если последний из начатых вышел до конца.
fn whole(d: &Value, today: NaiveDate) -> Option<i32> {
    let (last, next) = (&d["last_episode_to_air"], &d["next_episode_to_air"]);
    let season = last["season_number"].as_i64().filter(|n| *n > 0)?;
    let aired: NaiveDate = last["air_date"].as_str()?.parse().ok().filter(|a| *a <= today)?;
    if next["season_number"] == season {
        return None;
    }
    let count = d["seasons"].as_array()?.iter().find(|s| s["season_number"] == season)?["episode_count"].as_i64()?;
    // Следующую серию TMDB знает не всегда: без пометки «финал» верим тишине в две недели
    let quiet = last["episode_number"].as_i64()? >= count && aired + TimeDelta::days(14) <= today;
    (matches!(d["status"].as_str(), Some("Ended" | "Canceled")) || last["episode_type"] == "finale" || quiet).then_some(season as i32)
}

fn short(lang: &str) -> &str {
    lang.split('-').next().unwrap_or(lang)
}
fn images(list: &Value, logo: bool) -> Vec<Offer> {
    let offer = |i: &Value| {
        let path = s(&i["file_path"])?;
        let (mut width, mut height) = (i["width"].as_i64().unwrap_or(0), i["height"].as_i64().unwrap_or(0));
        // SVG мы не показываем: внутри бывает код. TMDB рисует его и сам, но только в заданном размере
        let url = match path.strip_suffix(".svg") {
            Some(name) if logo => {
                (width, height) = (500, 500 * height / width.max(1));
                format!("{IMG}/w500{name}.png")
            }
            _ => format!("{IMG}/original{path}"),
        };
        let rating = i["vote_average"].as_f64().filter(|v| *v > 0.0);
        Some(Offer { url, width, height, lang: s(&i["iso_639_1"]), rating, source: "tmdb".into() })
    };
    list.as_array().into_iter().flatten().filter_map(offer).collect()
}
/// Трейлеры раньше тизеров, свой язык раньше чужого. Адрес YouTube собирает сайт, поэтому номер строго проверен.
fn trailers(list: &Value, lang: &str) -> Vec<Trailer> {
    let mut all: Vec<(bool, bool, Trailer)> = list
        .as_array()
        .into_iter()
        .flatten()
        .filter(|v| v["site"] == "YouTube" && matches!(v["type"].as_str(), Some("Trailer" | "Teaser")))
        .filter_map(|v| {
            let id =
                s(&v["key"]).filter(|k| (6..=20).contains(&k.len()) && k.chars().all(|c| c.is_ascii_alphanumeric() || "-_".contains(c)))?;
            let own = v["iso_639_1"] == lang;
            Some((!own, v["type"] == "Teaser", Trailer { name: s(&v["name"])?, id, lang: s(&v["iso_639_1"]) }))
        })
        .collect();
    all.sort_by_key(|t| (t.0, t.1));
    all.into_iter().map(|t| t.2).take(8).collect()
}

fn is_anime(animation: bool, lang: &Value) -> bool {
    animation && lang == "ja"
}

fn person(c: &Value, job: &str, role: Option<String>) -> Option<PersonMeta> {
    Some(PersonMeta {
        key: format!("tmdb:{}", c["id"].as_i64()?),
        name: s(&c["name"])?,
        job: job.into(),
        role,
        photo: img(&c["profile_path"], "h632"),
    })
}

/// 1 — фестиваль, 2 и 3 — прокат, 4 — цифровой выпуск, 5 — диск, 6 — телевидение.
fn premiere(d: &Value, released: Option<NaiveDate>) -> Option<Premiere> {
    let all =
        || d["release_dates"]["results"].as_array().into_iter().flatten().flat_map(|r| r["release_dates"].as_array().into_iter().flatten());
    let first = |types: std::ops::RangeInclusive<i64>| {
        let day = |r: &Value| r["release_date"].as_str()?.get(..10)?.parse::<NaiveDate>().ok();
        all().filter(|r| r["type"].as_i64().is_some_and(|t| types.contains(&t))).filter_map(day).min()
    };
    let home = first(4..=6);
    Some(Premiere { cinema: first(2..=3).or(released).or(home)?, home })
}

fn age(d: &Value, country: Option<&str>) -> Option<String> {
    let pick = |rows: &Value, get: &dyn Fn(&Value) -> Option<String>| {
        let rows = rows.as_array()?;
        country.iter().chain(&["RU", "DE", "US"]).find_map(|c| rows.iter().find(|r| r["iso_3166_1"] == *c).and_then(get))
    };
    pick(&d["release_dates"]["results"], &|r| r["release_dates"].as_array()?.iter().find_map(|x| s(&x["certification"])))
        .or_else(|| pick(&d["content_ratings"]["results"], &|r| s(&r["rating"])))
        .map(|a| if a.chars().all(|c| c.is_ascii_digit()) { format!("{a}+") } else { a })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn season_is_whole_only_when_it_is_over() {
        let day = NaiveDate::from_ymd_opt(2026, 12, 23).expect("date");
        let show = |status: &str, number: i64, aired: &str, kind: &str, next: Value| {
            json!({"status": status, "seasons": [{"season_number": 1, "episode_count": 10}, {"season_number": 2, "episode_count": 8}],
                "last_episode_to_air": {"season_number": 2, "episode_number": number, "air_date": aired, "episode_type": kind}, "next_episode_to_air": next})
        };
        let whole = |d: Value| whole(&d, day);
        let going = "Returning Series";
        assert_eq!(whole(show("Ended", 8, "2024-05-01", "finale", Value::Null)), Some(2));
        assert_eq!(whole(show(going, 8, "2026-12-20", "finale", Value::Null)), Some(2));
        assert_eq!(whole(show(going, 8, "2026-12-01", "standard", Value::Null)), Some(2));
        assert_eq!(whole(show(going, 8, "2026-12-20", "standard", Value::Null)), None, "следующую могли ещё не внести");
        assert_eq!(whole(show(going, 5, "2026-10-01", "mid_season", Value::Null)), None, "перерыв посреди сезона");
        assert_eq!(whole(show(going, 5, "2026-12-20", "standard", json!({"season_number": 2}))), None);
        assert_eq!(whole(show(going, 8, "2026-11-20", "finale", json!({"season_number": 3}))), Some(2));
        assert_eq!(whole(json!({"status": "Planned", "last_episode_to_air": null})), None);
    }

    #[test]
    fn earliest_day_of_each_kind() {
        let on = |kind: i64, day: &str| json!({"type": kind, "release_date": format!("{day}T00:00:00.000Z")});
        let d = json!({"release_dates": {"results": [
            {"iso_3166_1": "US", "release_dates": [on(1, "2026-05-01"), on(3, "2026-09-10"), on(5, "2026-12-20")]},
            {"iso_3166_1": "FR", "release_dates": [on(3, "2026-09-02"), on(4, "2026-11-15")]},
        ]}});
        let day = |s: &str| s.parse().ok();
        assert_eq!(premiere(&d, None), Some(Premiere { cinema: day("2026-09-02").unwrap(), home: day("2026-11-15") }));
        assert_eq!(premiere(&json!({}), day("2026-10-01")), Some(Premiere { cinema: day("2026-10-01").unwrap(), home: None }));
        assert_eq!(premiere(&json!({}), None), None);
    }

    #[test]
    fn svg_logo_comes_as_picture() {
        let list = json!([{"file_path": "/a.svg", "width": 1000, "height": 300, "iso_639_1": "ru", "vote_average": 5.2}, {"file_path": "/b.png", "width": 800, "height": 200, "iso_639_1": null}]);
        let found = images(&list, true);
        assert_eq!((found[0].url.as_str(), found[0].width, found[0].height), ("https://image.tmdb.org/t/p/w500/a.png", 500, 150));
        assert_eq!((found[1].url.as_str(), &found[1].lang), ("https://image.tmdb.org/t/p/original/b.png", &None));
    }

    #[test]
    fn trailers_are_ours_first() {
        let v = |key: &str, kind: &str, lang: &str| json!({"site": "YouTube", "key": key, "type": kind, "name": key, "iso_639_1": lang});
        let list = json!([v("en-clip-1", "Clip", "ru"), v("english1", "Trailer", "en"), v("teaser_1", "Teaser", "ru"), v("russian1", "Trailer", "ru"), v("\"onload=", "Trailer", "ru"), {"site": "Vimeo", "key": "12345678", "type": "Trailer", "name": "x"}]);
        assert_eq!(trailers(&list, "ru").into_iter().map(|t| t.id).collect::<Vec<_>>(), ["russian1", "teaser_1", "english1"]);
    }
}
