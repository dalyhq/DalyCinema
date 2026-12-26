//! TVmaze: сериалы без ключа (описания на английском).

use serde_json::Value;

use super::{Ask, EpisodeMeta, Hit, Offer, PersonMeta, SeasonMeta, TitleMeta, strip_html};
use crate::AppState;

const API: &str = "https://api.tvmaze.com";

fn s(v: &Value) -> Option<String> {
    v.as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
}
fn year(v: &Value) -> Option<i32> {
    v.as_str()?.get(..4)?.parse().ok()
}

pub async fn search(st: &AppState, ask: &Ask<'_>) -> anyhow::Result<Vec<Hit>> {
    st.may_ask_catalogs()?;
    let mut url = url::Url::parse(&format!("{API}/search/shows"))?;
    url.query_pairs_mut().append_pair("q", ask.q);
    let v: Value = st.http.get(url).send().await?.error_for_status()?.json().await?;
    Ok(v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let x = &r["show"];
            Some(Hit {
                provider: "tvmaze".into(),
                id: x["id"].as_i64()?,
                kind: "series".into(),
                title: s(&x["name"])?,
                year: year(&x["premiered"]),
                overview: s(&x["summary"]).map(|t| strip_html(&t)),
                poster_url: s(&x["image"]["original"]).or_else(|| s(&x["image"]["medium"])),
                anime: x["genres"].as_array().is_some_and(|g| g.iter().any(|g| g == "Anime")),
                genres: x["genres"].as_array().into_iter().flatten().filter_map(Value::as_str).map(genre).collect(),
                rating: x["rating"]["average"].as_f64().map(|r| r as f32),
                votes: x["weight"].as_i64().unwrap_or(0),
                ..Hit::default()
            })
        })
        .collect())
}

fn genre(g: &str) -> String {
    crate::tell::genre(g, crate::say::Lang::RU)
}

pub async fn fetch(st: &AppState, id: i64) -> anyhow::Result<TitleMeta> {
    st.may_ask_catalogs()?;
    let x: Value = st
        .http
        .get(format!("{API}/shows/{id}?embed[]=episodes&embed[]=cast&embed[]=seasons&embed[]=images"))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let e = &x["_embedded"];
    let network = [&x["network"], &x["webChannel"]].into_iter().find(|n| !n.is_null());
    Ok(TitleMeta {
        title: s(&x["name"]),
        original_title: s(&x["name"]),
        overview: s(&x["summary"]).map(|t| strip_html(&t)),
        year: year(&x["premiered"]),
        end_year: year(&x["ended"]),
        rating: x["rating"]["average"].as_f64().map(|r| r as f32),
        status: s(&x["status"]),
        runtime_ms: x["averageRuntime"].as_i64().map(|r| r * 60_000),
        genres: x["genres"].as_array().into_iter().flatten().filter_map(Value::as_str).map(genre).collect(),
        countries: network.and_then(|n| s(&n["country"]["name"])).into_iter().collect(),
        studios: network.and_then(|n| s(&n["name"])).into_iter().collect(),
        people: e["cast"]
            .as_array()
            .into_iter()
            .flatten()
            .take(30)
            .filter_map(|c| {
                Some(PersonMeta {
                    key: format!("tvmaze:{}", c["person"]["id"].as_i64()?),
                    name: s(&c["person"]["name"])?,
                    job: "Актёр".into(),
                    role: s(&c["character"]["name"]),
                    photo: s(&c["person"]["image"]["original"]),
                })
            })
            .collect(),
        seasons: e["seasons"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|n| {
                Some(SeasonMeta {
                    number: n["number"].as_i64()? as i32,
                    name: s(&n["name"]),
                    overview: s(&n["summary"]).map(|t| strip_html(&t)),
                    year: year(&n["premiereDate"]),
                    poster: s(&n["image"]["original"]),
                    episode_count: n["episodeOrder"].as_i64().unwrap_or(0) as i32,
                })
            })
            .collect(),
        episodes: e["episodes"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|p| {
                Some(EpisodeMeta {
                    season: p["season"].as_i64()? as i32,
                    number: p["number"].as_i64()? as i32,
                    title: s(&p["name"]),
                    overview: s(&p["summary"]).map(|t| strip_html(&t)),
                    air_date: p["airdate"].as_str().and_then(|d| d.parse().ok()),
                    runtime_ms: p["runtime"].as_i64().map(|r| r * 60_000),
                    still: s(&p["image"]["original"]),
                })
            })
            .collect(),
        poster: s(&x["image"]["original"]),
        backdrop: e["images"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|i| i["type"] == "background")
            .and_then(|i| s(&i["resolutions"]["original"]["url"])),
        imdb: s(&x["externals"]["imdb"]),
        tvmaze: Some(id),
        ..TitleMeta::default()
    })
}

pub async fn offers(st: &AppState, id: i64, kind: &str) -> anyhow::Result<Vec<Offer>> {
    st.may_ask_catalogs()?;
    let all: Value = st.http.get(format!("{API}/shows/{id}/images")).send().await?.error_for_status()?.json().await?;
    let wanted = if kind == "poster" { "poster" } else { "background" };
    let offer = |i: &Value| {
        let o = &i["resolutions"]["original"];
        let side = |k: &str| o[k].as_i64().unwrap_or(0);
        Some(Offer { url: s(&o["url"])?, width: side("width"), height: side("height"), lang: None, rating: None, source: "tvmaze".into() })
    };
    Ok(all.as_array().into_iter().flatten().filter(|i| i["type"] == wanted).filter_map(offer).collect())
}
