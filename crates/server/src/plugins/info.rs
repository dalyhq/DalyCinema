//! Плагины информации: ищут и описывают тайтлы наравне с TMDB, AniList и TVmaze.
//!
//! В порядке поставщиков первый заполняет описание, следующие дополняют пустое. Номер у плагина бывает любым,
//! а сервер и приложения знают поставщика и число, поэтому число считается из номера и помнится в `plugin_ids`.

use std::{collections::BTreeMap, time::Duration};

use chrono::{DateTime, NaiveDate, TimeDelta, Utc};
use dalycinema_indexers::{Guard, hosts};
use dalycinema_naming::{normalize, similarity};
use dalycinema_plugin::{
    Ids, Image, ImageKind, Meta, MetaHit, MetaQuery, PersonMeta as About, Rating, fail,
    wire::{Call, Fetch},
};
use futures_util::future::join_all;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::types::Json;
use uuid::Uuid;

use super::{
    Can, Plugin, Result,
    account::Ride,
    broken,
    call::{self, call},
    desk::trip,
    quiet, resting, titles, working,
};
use crate::{
    AppState,
    crypto::sha256,
    metadata::{Ask, EpisodeMeta, Hit, KINDS, Offer, PersonMeta, SeasonMeta, TitleMeta, Trailer, near_year, way::Way},
    routes::live::Asker,
    state::ServerSettings,
};

pub const PREFIX: &str = "plugin:";
pub const BUILT_IN: [(&str, &str); 3] = [("tmdb", "TMDB"), ("anilist", "AniList"), ("tvmaze", "TVmaze")];
/// Ниже — лучше остаться без описания, чем показать чужое
const ENOUGH: f32 = 0.72;
const HITS: usize = 20;
const PEOPLE: usize = 60;
const SEASONS: usize = 60;
const EPISODES: usize = 3000;
/// Поиск для человека медленного плагина не ждёт
const SEARCH: Duration = Duration::from_secs(10);

// ─── Номера ───

/// Одинаков на любом сервере и помещается в число JavaScript.
pub fn number(provider: &str, ext: &str) -> i64 {
    let sum = sha256(format!("{provider}\0{ext}").as_bytes());
    sum[..8].iter().fold(0u64, |n, b| n << 8 | u64::from(*b)) as i64 & ((1 << 53) - 1)
}
async fn remember(st: &AppState, provider: &str, list: &[String]) -> sqlx::Result<()> {
    let ids: Vec<i64> = list.iter().map(|e| number(provider, e)).collect();
    sqlx::query("INSERT INTO plugin_ids (id, provider, ext) SELECT i, $1, e FROM unnest($2::bigint[], $3::text[]) x(i, e) ON CONFLICT (id) DO UPDATE SET at = now()")
        .bind(provider)
        .bind(ids)
        .bind(list)
        .execute(&st.db)
        .await?;
    Ok(())
}
async fn recall(st: &AppState, provider: &str, id: i64) -> sqlx::Result<Option<String>> {
    sqlx::query_scalar("SELECT ext FROM plugin_ids WHERE id = $1 AND provider = $2").bind(id).bind(provider).fetch_optional(&st.db).await
}
/// Тайтл, который уже описан этим номером плагина.
pub async fn owner(st: &AppState, provider: &str, id: i64) -> sqlx::Result<Option<Uuid>> {
    let Some(ext) = recall(st, provider, id).await? else { return Ok(None) };
    let own = json!({ provider: ext });
    sqlx::query_scalar("SELECT id FROM titles WHERE external_ids @> $1 LIMIT 1").bind(own).fetch_optional(&st.db).await
}
/// Номера выдачи, которой никто давно не пользовался.
pub async fn sweep(st: &AppState) -> sqlx::Result<()> {
    sqlx::query("DELETE FROM plugin_ids WHERE at < now() - interval '30 days'").execute(&st.db).await?;
    Ok(())
}

// ─── Поставщики ───

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Provider {
    id: String,
    name: String,
    icon: Option<String>,
    kinds: [&'static str; 2],
    plugin_id: Option<Uuid>,
    ready: bool,
    note: Option<String>,
}
/// Все, кого можно поставить в порядок, включая выключенных.
pub async fn providers(st: &AppState) -> anyhow::Result<Vec<Provider>> {
    let s = st.settings().await?;
    let kinds = ["info", "images"];
    let built_in = BUILT_IN.into_iter().map(|(id, name)| {
        let ready = id != "tmdb" || s.tmdb().is_some();
        let note = match id {
            "tmdb" if !ready => "нужен ключ TMDB",
            "anilist" => "аниме",
            "tvmaze" => "сериалы",
            _ => "фильмы и сериалы",
        };
        Provider { id: id.into(), name: name.into(), icon: None, kinds, plugin_id: None, ready, note: Some(crate::tell::say(note)) }
    });
    let plugins = super::all(&st.db).await?;
    let plugins = plugins.iter().filter(|p| p.can(Can::Metadata)).map(|p| {
        let note = match p.missing(st) {
            _ if !p.enabled => Some("плагин выключен".to_string()),
            Some((_, label)) => Some(format!("заполните «{label}»")),
            None => resting(st, p).map(|_| "сбоил несколько раз подряд и отдыхает".into()),
        };
        Provider {
            id: p.name(),
            name: p.about.name.clone(),
            icon: p.about.icon.clone(),
            kinds,
            plugin_id: Some(p.id),
            ready: note.is_none(),
            note,
        }
    });
    let mut all: Vec<Provider> = built_in.chain(plugins).collect();
    let order = &s.metadata_providers;
    all.sort_by_key(|p| order.iter().position(|o| *o == p.id).unwrap_or(usize::MAX));
    Ok(all)
}
/// Место поставщика в порядке. Кого в нём нет — в конце: сначала встроенные, потом плагины.
fn place(order: &[String], provider: &str) -> usize {
    let own = || BUILT_IN.iter().position(|b| b.0 == provider).unwrap_or(BUILT_IN.len());
    order.iter().position(|o| o == provider).unwrap_or_else(|| order.len() + own())
}
/// Порядок сервера целиком: названные в настройках, за ними остальные встроенные и работающие плагины.
pub async fn order(st: &AppState, s: &ServerSettings) -> Vec<String> {
    let plugins = sources(st).await;
    let mut all: Vec<String> = BUILT_IN.iter().map(|b| b.0.to_string()).chain(plugins.iter().map(Plugin::name)).collect();
    all.sort_by_key(|p| place(&s.metadata_providers, p));
    all
}
/// Порядок из настроек: только похожее на поставщиков и без повторов.
pub fn tidy_order(order: &mut Vec<String>) {
    let mut seen = Vec::new();
    order.retain(|p| {
        let known = BUILT_IN.iter().any(|b| b.0 == p) || p.strip_prefix(PREFIX).is_some_and(|k| !k.is_empty() && k.len() <= 64);
        let new = known && !seen.contains(p);
        seen.push(p.clone());
        new
    });
}

async fn sources(st: &AppState) -> Vec<Plugin> {
    let all = working(&st.db, Can::Metadata, None).await.unwrap_or_else(|e| {
        tracing::error!(error = %e, "cannot list information plugins");
        vec![]
    });
    all.into_iter().filter(|p| p.missing(st).is_none()).collect()
}
async fn source(st: &AppState, provider: &str) -> anyhow::Result<Plugin> {
    let found = sources(st).await.into_iter().find(|p| p.name() == provider);
    found.ok_or_else(|| anyhow::anyhow!("плагин {provider} не установлен или выключен"))
}
/// Кто ещё ищет: для живого поиска.
pub async fn askers(st: &AppState) -> Vec<Asker> {
    sources(st).await.into_iter().map(|p| Asker { id: p.name(), icon: p.about.icon.clone(), name: p.about.name.clone() }).collect()
}

// ─── Поиск ───

/// Спрашивает один плагин. `provider` — `plugin:<ключ>`.
pub async fn search(st: &AppState, way: &Way, provider: &str, ask: &Ask<'_>) -> anyhow::Result<Vec<Hit>> {
    // Порядок медиатеки помнит и тех, кого уже удалили или выключили
    let Some(p) = sources(st).await.into_iter().find(|p| p.name() == provider) else { return Ok(vec![]) };
    find(st, way, &p, ask).await.map_err(|e| anyhow::anyhow!(e.text))
}
async fn find(st: &AppState, way: &Way, p: &Plugin, ask: &Ask<'_>) -> Result<Vec<Hit>> {
    let q =
        MetaQuery { kind: ask.kind.into(), title: ask.q.into(), year: ask.year, anime: ask.anime, ids: Ids::new(), lang: way.lang.clone() };
    let found = tokio::time::timeout(SEARCH, call::<Vec<MetaHit>>(st, p, Call::Find(q))).await;
    let (found, _) = found.unwrap_or_else(|_| fail("не ответил вовремя"))?;
    let found: Vec<MetaHit> = found.into_iter().filter(|h| sound(h, ask.kind)).take(HITS).collect();
    remember(st, &p.name(), &found.iter().map(|h| h.id.clone()).collect::<Vec<_>>()).await.map_err(broken)?;
    Ok(found.into_iter().map(|h| hit(p, h, ask.kind)).collect())
}
fn sound(h: &MetaHit, kind: &str) -> bool {
    !h.id.is_empty() && h.id.len() <= 200 && !h.title.trim().is_empty() && (h.kind.is_empty() || h.kind == kind)
}
fn hit(p: &Plugin, h: MetaHit, kind: &str) -> Hit {
    let name = p.name();
    Hit {
        id: number(&name, &h.id),
        kind: kind.into(),
        title: short(&h.title, 300),
        original_title: text(h.original_title, 300),
        year: year(h.year),
        overview: text(h.overview, 5000),
        poster_url: address(p, h.poster),
        backdrop_url: address(p, h.backdrop),
        rating: score(h.rating),
        genres: crate::tell::genres(names_of(h.genres, 10)),
        anime: h.anime,
        provider: name,
        ids: h.ids,
        ..Hit::default()
    }
}

// ─── Описание ───

/// Тайтл, о котором спрашивают.
pub struct Subject {
    pub kind: String,
    pub anime: bool,
    pub title: String,
    pub names: Vec<String>,
    pub year: Option<i32>,
    pub ids: Ids,
    /// Номера, которые плагины дали раньше
    pub own: Ids,
}
impl Subject {
    /// Человек сказал, что это другой тайтл: от прежнего ничего не остаётся.
    pub fn become_other(&mut self, m: &TitleMeta) {
        let named = [&m.title, &m.original_title, &m.native_title].into_iter().flatten().chain(&m.aliases);
        self.names = named.map(|n| normalize(n)).filter(|n| !n.is_empty()).collect();
        self.title = m.title.clone().or(m.original_title.clone()).unwrap_or_default();
        (self.year, self.ids, self.own) = (m.year, known(m), m.ext.clone());
    }
}
/// То, что рассказал один плагин.
#[derive(Clone)]
pub struct Layer {
    pub provider: String,
    pub meta: TitleMeta,
}
impl Layer {
    fn art(&self, kind: &str) -> Option<&String> {
        match kind {
            "poster" => self.meta.poster.as_ref(),
            "backdrop" => self.meta.backdrop.as_ref(),
            _ => self.meta.logo.as_ref(),
        }
    }
}

/// Описание по номеру из выдачи.
pub async fn fetch(st: &AppState, way: &Way, provider: &str, id: i64) -> anyhow::Result<TitleMeta> {
    let p = source(st, provider).await?;
    let ext = recall(st, provider, id).await?.ok_or_else(|| anyhow::anyhow!("эта выдача устарела, поищите ещё раз"))?;
    details(st, way, &p, &ext).await.map_err(|e| anyhow::anyhow!(e.text))
}
async fn details(st: &AppState, way: &Way, p: &Plugin, ext: &str) -> Result<TitleMeta> {
    let ask = Call::Details { id: ext.into(), lang: way.lang.clone() };
    let (found, _) = call::<Meta>(st, p, ask).await?;
    let mut m = meta(p, found);
    for (slot, kind) in [&mut m.poster, &mut m.backdrop, &mut m.logo].into_iter().zip(KINDS) {
        if slot.is_none() {
            *slot = images(st, way, p, ext, kind).await.into_iter().next().and_then(|i| picture(p, Some(i.url)));
        }
    }
    let provider = p.name();
    m.ext.insert(provider.clone(), ext.into());
    mark(&mut m, &provider, &p.about.name, link(p, ext));
    Ok(m)
}
/// Картинки на выбор у плагина, который знает тайтл.
pub async fn offers(st: &AppState, way: &Way, provider: &str, own: &Ids, kind: &str) -> Vec<Offer> {
    let Some(ext) = own.get(provider) else { return vec![] };
    let Some(p) = sources(st).await.into_iter().find(|p| p.name() == provider) else { return vec![] };
    let found = images(st, way, &p, ext, kind).await;
    let offer = |i: Image| Offer {
        url: i.url,
        width: i.width.max(0).into(),
        height: i.height.max(0).into(),
        lang: i.lang,
        rating: i.rating.map(f64::from),
        source: provider.into(),
    };
    found.into_iter().map(offer).collect()
}
/// Лучшие первыми: на нужных языках по порядку, потом остальные.
async fn images(st: &AppState, way: &Way, p: &Plugin, ext: &str, name: &str) -> Vec<Image> {
    let kind = match name {
        "poster" => ImageKind::Poster,
        "backdrop" => ImageKind::Backdrop,
        _ => ImageKind::Logo,
    };
    let found = call::<Vec<Image>>(st, p, Call::Images { id: ext.into(), kind }).await;
    let mut all: Vec<Image> = found.map(|f| f.0).unwrap_or_default();
    all.retain_mut(|i| match address(p, Some(std::mem::take(&mut i.url))) {
        Some(url) => {
            i.url = url;
            i.kind == kind
        }
        None => false,
    });
    let langs = way.picture_langs(name);
    all.sort_by_key(|i| langs.iter().position(|l| *l == i.lang.as_deref()).unwrap_or(langs.len()));
    all.truncate(100);
    all
}

/// Спрашивает о тайтле сразу все плагины, которые выбраны для него.
pub async fn gather(st: &AppState, way: &Way, of: &Subject) -> Vec<Layer> {
    let one = |p: Plugin| async move {
        let name = p.name();
        let done = layer(st, way, &p, of).await;
        let mut meta = done.unwrap_or_else(|e| {
            tracing::warn!(provider = name, error = e.text, "metadata plugin failed");
            None
        })?;
        if !way.providers.contains(&name) {
            meta = only_pictures(meta);
        }
        Some(Layer { provider: name, meta })
    };
    let asked = sources(st).await.into_iter().filter(|p| way.providers.contains(&p.name()) || way.pictures.contains(&p.name()));
    join_all(asked.map(one)).await.into_iter().flatten().collect()
}
/// Плагин выбран только для картинок: описания его не берём.
fn only_pictures(m: TitleMeta) -> TitleMeta {
    let sources = m.sources.into_iter().filter(|(f, _)| f.starts_with("images.")).collect();
    TitleMeta { poster: m.poster, backdrop: m.backdrop, logo: m.logo, ext: m.ext, sources, ..TitleMeta::default() }
}
async fn layer(st: &AppState, way: &Way, p: &Plugin, of: &Subject) -> Result<Option<TitleMeta>> {
    let name = p.name();
    let ext = match of.own.get(&name) {
        Some(ext) => Some(ext.clone()),
        None => identify(st, way, p, of).await?,
    };
    let mut m = match &ext {
        Some(ext) => Some(details(st, way, p, ext).await?),
        None => None,
    };
    // Оценку плагин бывает и сам не описывает, но знает по чужому номеру
    let mut ids = of.ids.clone();
    ids.extend(m.iter().flat_map(known));
    ids.extend(ext.map(|e| (p.about.key.clone(), e)));
    let ratings = if ids.is_empty() { Ok(vec![]) } else { quiet(call::<Vec<Rating>>(st, p, Call::Ratings(ids)).await) }?;
    let ratings: Vec<Score> = ratings.into_iter().filter_map(|r| rating(p, r)).take(10).collect();
    if !ratings.is_empty() {
        let scores = &mut m.get_or_insert_default().scores;
        scores.retain(|s| !ratings.iter().any(|r| r.source == s.source));
        scores.extend(ratings);
    }
    Ok(m)
}
async fn identify(st: &AppState, way: &Way, p: &Plugin, of: &Subject) -> Result<Option<String>> {
    let q = MetaQuery {
        kind: of.kind.clone(),
        title: of.title.clone(),
        year: of.year,
        anime: of.anime,
        ids: of.ids.clone(),
        lang: way.lang.clone(),
    };
    let found: Vec<MetaHit> = quiet(call(st, p, Call::Find(q)).await)?;
    let best =
        found.into_iter().filter(|h| sound(h, &of.kind)).take(HITS).enumerate().map(|(n, h)| (likeness(of, &h) - n as f32 * 0.002, h));
    let best = best.max_by(|a, b| a.0.total_cmp(&b.0)).filter(|(s, _)| *s >= ENOUGH);
    Ok(best.map(|(_, h)| h.id))
}
/// Насколько находка похожа на тайтл. Общий номер в чужой базе решает всё — и в ту, и в другую сторону.
fn likeness(of: &Subject, h: &MetaHit) -> f32 {
    let same: Vec<bool> = of.ids.iter().filter_map(|(k, v)| Some(h.ids.get(k)? == v)).collect();
    if !same.is_empty() {
        return if same.contains(&true) { 2.0 } else { 0.0 };
    }
    let named = std::iter::once(h.title.as_str()).chain(h.original_title.as_deref());
    let name = named.flat_map(|a| of.names.iter().map(move |b| similarity(a, b))).fold(0.0, f32::max);
    let year = match (of.year, h.year) {
        (Some(a), Some(b)) if a == b => 0.08,
        (Some(_), Some(_)) if near_year(of.year, h.year) => 0.0,
        (Some(_), Some(_)) => -0.3,
        _ => 0.0,
    };
    name + year
}

/// Номера в общеизвестных базах.
pub fn known(m: &TitleMeta) -> Ids {
    titles::ids(m.tmdb, m.imdb.clone(), m.anilist, m.tvmaze, Ids::new())
}

/// Складывает описания по порядку поставщиков: первый заполняет, следующие дополняют пустое.
/// У картинок порядок свой. `first` — выбранное человеком: оно важнее порядка.
pub fn merge(base: Option<(&str, TitleMeta)>, layers: &[Layer], order: &[String], pictures: &[String], first: Option<&str>) -> TitleMeta {
    let at = |order: &[String], p: &str| if first == Some(p) { 0 } else { 1 + place(order, p) };
    let mut all: Vec<Layer> = layers.to_vec();
    all.extend(base.map(|(p, meta)| Layer { provider: p.into(), meta }));
    all.sort_by_key(|l| at(order, &l.provider));
    let art = KINDS.map(|kind| {
        let field = format!("images.{kind}");
        let have = all.iter().filter_map(|l| Some((l.art(kind)?.clone(), l.meta.sources.get(&field).unwrap_or(&l.provider).clone())));
        let best = have.min_by_key(|(_, from)| at(pictures, from));
        (field, best)
    });
    let mut all = all.into_iter().map(|l| l.meta);
    let mut out = all.next().unwrap_or_default();
    for m in all {
        add(&mut out, m);
    }
    for (slot, (field, best)) in [&mut out.poster, &mut out.backdrop, &mut out.logo].into_iter().zip(art) {
        if let Some((url, from)) = best {
            *slot = Some(url);
            out.sources.insert(field, from);
        }
    }
    out
}
fn add(to: &mut TitleMeta, m: TitleMeta) {
    macro_rules! fill {
        ($($field:ident)*) => { $(if to.$field.is_none() { to.$field = m.$field; })* };
    }
    macro_rules! fill_list {
        ($($field:ident)*) => { $(if to.$field.is_empty() { to.$field = m.$field; })* };
    }
    // Оценка и число голосов — одно целое
    if to.rating.is_none() {
        (to.rating, to.votes) = (m.rating, m.votes);
    }
    to.aliases.extend([&m.title, &m.original_title, &m.native_title].into_iter().flatten().cloned());
    to.aliases.extend(m.aliases);
    fill!(title original_title native_title overview tagline year end_year release_date premiere age_rating status original_lang runtime_ms
        franchise critic anime tmdb imdb anilist tvmaze);
    fill_list!(genres keywords countries studios people trailers);
    // Сезоны делит первый, кто о них знает: у остальных счёт бывает другим, и берутся только их тексты и кадры
    if to.seasons.is_empty() && to.episodes.is_empty() {
        (to.seasons, to.episodes) = (m.seasons, m.episodes);
    } else {
        for s in m.seasons {
            let Some(have) = to.seasons.iter_mut().find(|x| x.number == s.number) else { continue };
            have.name = have.name.take().or(s.name);
            have.overview = have.overview.take().or(s.overview);
            have.year = have.year.or(s.year);
            have.poster = have.poster.take().or(s.poster);
        }
        let mut at: BTreeMap<(i32, i32), EpisodeMeta> = m.episodes.into_iter().map(|e| ((e.season, e.number), e)).collect();
        for have in &mut to.episodes {
            let Some(e) = at.remove(&(have.season, have.number)) else { continue };
            have.title = have.title.take().or(e.title);
            have.overview = have.overview.take().or(e.overview);
            have.air_date = have.air_date.or(e.air_date);
            have.runtime_ms = have.runtime_ms.or(e.runtime_ms);
            have.still = have.still.take().or(e.still);
        }
    }
    to.ext.extend(m.ext);
    for (field, from) in m.sources {
        to.sources.entry(field).or_insert(from);
    }
    for s in m.scores {
        if !to.scores.iter().any(|x| x.source == s.source) {
            to.scores.push(s);
        }
    }
}

/// Оценка с одного места: в базе и в ответе.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Score {
    pub source: String,
    pub name: String,
    pub value: f32,
    pub max: f32,
    pub votes: Option<i64>,
    pub url: Option<String>,
    /// Кто рассказал
    #[serde(default)]
    pub provider: String,
}
/// Оценки со значками тех, кто их дал.
pub async fn scores(st: &AppState, scores: &[Score]) -> sqlx::Result<Vec<Value>> {
    let plugins = if scores.iter().any(|s| s.provider.starts_with(PREFIX)) { super::all(&st.db).await? } else { vec![] };
    let icon = |s: &Score| plugins.iter().find(|p| p.name() == s.provider).and_then(|p| p.about.icon.clone());
    Ok(scores
        .iter()
        .map(|s| json!({"source": s.source, "name": s.name, "value": s.value, "max": s.max, "votes": s.votes, "url": s.url, "icon": icon(s)}))
        .collect())
}
fn rating(p: &Plugin, r: Rating) -> Option<Score> {
    let key: String = r.source.trim().to_lowercase().chars().take(40).collect();
    let good = !key.is_empty() && r.max > 0.0 && r.max <= 1000.0 && r.value > 0.0 && r.value <= r.max;
    let name = if r.name.trim().is_empty() { key.clone() } else { short(&r.name, 60) };
    let url = r.url.filter(|u| (u.starts_with("https://") || u.starts_with("http://")) && u.len() <= 1000);
    good.then_some(Score { source: key, name, value: r.value, max: r.max, votes: r.votes.filter(|v| *v >= 0), url, provider: p.name() })
}

/// Помечает, кто заполнил каждое поле, и заводит его оценку.
pub fn mark(m: &mut TitleMeta, provider: &str, name: &str, url: Option<String>) {
    let have = [
        ("title", m.title.is_some()),
        ("originalTitle", m.original_title.is_some()),
        ("nativeTitle", m.native_title.is_some()),
        ("overview", m.overview.is_some()),
        ("tagline", m.tagline.is_some()),
        ("year", m.year.is_some()),
        ("endYear", m.end_year.is_some()),
        ("releaseDate", m.release_date.is_some()),
        ("rating", m.rating.is_some()),
        ("ageRating", m.age_rating.is_some()),
        ("status", m.status.is_some()),
        ("genres", !m.genres.is_empty()),
        ("tags", !m.keywords.is_empty()),
        ("studios", !m.studios.is_empty()),
        ("countries", !m.countries.is_empty()),
        ("people", !m.people.is_empty()),
        ("trailers", !m.trailers.is_empty()),
        ("images.logo", m.logo.is_some()),
        ("images.poster", m.poster.is_some()),
        ("images.backdrop", m.backdrop.is_some()),
    ];
    m.sources = have.into_iter().filter(|h| h.1).map(|h| (h.0.to_string(), provider.to_string())).collect();
    if let Some(value) = m.rating {
        let source = provider.strip_prefix(PREFIX).unwrap_or(provider).to_string();
        m.scores =
            vec![Score { source, name: name.into(), value, max: 10.0, votes: m.votes.map(i64::from), url, provider: provider.into() }];
    }
}
/// То же для встроенных поставщиков.
pub fn mark_built_in(m: &mut TitleMeta, provider: &str, id: i64, kind: &str) {
    let name = BUILT_IN.iter().find(|b| b.0 == provider).map_or(provider, |b| b.1);
    let url = match provider {
        "tmdb" => format!("https://www.themoviedb.org/{}/{id}", if kind == "movie" { "movie" } else { "tv" }),
        "anilist" => format!("https://anilist.co/anime/{id}"),
        _ => format!("https://www.tvmaze.com/shows/{id}"),
    };
    mark(m, provider, name, Some(url));
}
/// То, для чего в `TitleMeta` нет столбцов: номера плагинов, оценки и кто что заполнил.
pub async fn store(st: &AppState, id: Uuid, ext: Ids, sources: BTreeMap<String, String>, scores: Vec<Score>) -> sqlx::Result<()> {
    if ext.is_empty() && sources.is_empty() && scores.is_empty() {
        return Ok(());
    }
    sqlx::query("UPDATE titles SET external_ids = external_ids || $2, sources = sources || $3, ratings = $4 WHERE id = $1")
        .bind(id)
        .bind(Json(ext))
        .bind(Json(sources))
        .bind(Json(scores))
        .execute(&st.db)
        .await?;
    Ok(())
}

/// Ссылка на тайтл у поставщика, если он сказал, как её собрать.
#[derive(Serialize)]
pub struct Link {
    provider: String,
    name: String,
    icon: Option<String>,
    id: String,
    url: String,
}
pub async fn links(st: &AppState, own: &Ids) -> sqlx::Result<Vec<Link>> {
    if own.is_empty() {
        return Ok(vec![]);
    }
    let plugins = super::all(&st.db).await?;
    Ok(own
        .iter()
        .filter_map(|(provider, id)| {
            let p = plugins.iter().find(|p| p.name() == *provider)?;
            Some(Link {
                provider: provider.clone(),
                name: p.about.name.clone(),
                icon: p.about.icon.clone(),
                id: id.clone(),
                url: link(p, id)?,
            })
        })
        .collect())
}
fn link(p: &Plugin, ext: &str) -> Option<String> {
    let quoted: String = url::form_urlencoded::byte_serialize(ext.as_bytes()).collect();
    Some(p.about.link.as_ref()?.replace("{id}", &quoted.replace('+', "%20")))
}

// ─── Картинки ───

/// Картинку плагина скачивает сервер, но по правилам плагина: только его адреса и без спроса не в домашнюю сеть.
/// Поэтому в источнике картинки записано, чья она: `plugin:<ключ>|<адрес>`.
pub fn picture(p: &Plugin, url: Option<String>) -> Option<String> {
    Some(format!("{}|{}", p.name(), address(p, url)?))
}
fn address(p: &Plugin, url: Option<String>) -> Option<String> {
    let url = url.filter(|u| u.len() <= 2000)?;
    let parsed = url::Url::parse(&url).ok()?;
    let good = parsed.scheme() == "https" || p.home && parsed.scheme() == "http";
    (good && hosts::allowed(&p.about.hosts, &parsed)).then_some(url)
}
/// `None` — картинка не от плагина.
pub async fn download(st: &AppState, source: &str, max: usize) -> Option<anyhow::Result<Vec<u8>>> {
    let (provider, url) = source.split_once('|').filter(|(p, _)| p.starts_with(PREFIX))?;
    let get = async {
        let p = source_of(st, provider).await?;
        let who = call::who(st, &p, &Ride::alone(st.plugins.live(st, &p).common.clone()));
        let get = trip(Fetch { url: url.into(), ..Fetch::default() }, b"").map_err(|e| anyhow::anyhow!(e.text))?;
        // Картинки домашнего агента не касаются: они грузили бы домашний канал, а сайтам всё равно, кто их качает
        let page = Guard { via: None, ..who.guard(&who.pass()) }.send(get, max).await.and_then(|a| a.page());
        let page = page.map_err(|e| anyhow::anyhow!(who.hide(&format!("{e:#}"))))?;
        anyhow::ensure!((200..300).contains(&page.status), "сайт ответил {}", page.status);
        Ok(page.body)
    };
    Some(get.await)
}
/// Плагин могли выключить, а картинки его остались.
async fn source_of(st: &AppState, provider: &str) -> anyhow::Result<Plugin> {
    let found = super::all(&st.db).await?.into_iter().find(|p| p.name() == provider);
    found.ok_or_else(|| anyhow::anyhow!("плагин {provider} удалён"))
}

// ─── Люди и похожее ───

/// Рассказ о человеке приходит, когда его страницу открыли, и не чаще раза в месяц.
pub async fn person(st: &AppState, id: Uuid) -> anyhow::Result<()> {
    type Row = (String, Option<String>, Option<DateTime<Utc>>);
    let row: Option<Row> = sqlx::query_as("SELECT key, bio, asked_at FROM people WHERE id = $1").bind(id).fetch_optional(&st.db).await?;
    let Some((key, None, asked)) = row else { return Ok(()) };
    let Some((name, ext)) = key.strip_prefix(PREFIX).and_then(|k| k.split_once(':')) else { return Ok(()) };
    if asked.is_some_and(|at| Utc::now() - at < TimeDelta::days(30)) {
        return Ok(());
    }
    let Ok(p) = source(st, &format!("{PREFIX}{name}")).await else { return Ok(()) };
    let lang = st.settings().await?.metadata_lang;
    let found: About = quiet(call(st, &p, Call::Person { id: ext.into(), lang }).await).map_err(|e| anyhow::anyhow!(e.text))?;
    let photo = match picture(&p, found.photo) {
        Some(url) => crate::images::reserve(st, &url).await.ok(),
        None => None,
    };
    sqlx::query("UPDATE people SET bio = $2, photo_id = coalesce(photo_id, $3), asked_at = now() WHERE id = $1")
        .bind(id)
        .bind(text(found.bio, 10_000))
        .bind(photo)
        .execute(&st.db)
        .await?;
    Ok(())
}

/// Похожее, что советуют плагины: только то, что уже есть в каталоге.
pub async fn recommend(st: &AppState, title: Uuid) -> Vec<Uuid> {
    let of = match titles::one(&st.db, title, None).await {
        Ok(Some(t)) => t,
        _ => return vec![],
    };
    let ask = |p: Plugin| {
        let ids = of.ids.clone();
        async move { (p.name(), quiet(call::<Vec<MetaHit>>(st, &p, Call::Recommend(ids)).await).unwrap_or_default()) }
    };
    let found = join_all(sources(st).await.into_iter().map(ask)).await;
    let rows: Vec<Value> = found
        .iter()
        .flat_map(|(p, hits)| hits.iter().take(HITS * 2).map(move |h| (p, h)))
        .map(|(p, h)| {
            let names: Vec<String> = [Some(&h.title), h.original_title.as_ref()].into_iter().flatten().map(|n| normalize(n)).collect();
            json!({"own": {p: h.id}, "tmdb": h.ids.get("tmdb"), "imdb": h.ids.get("imdb"), "names": names, "kind": h.kind, "year": h.year})
        })
        .collect();
    if rows.is_empty() {
        return vec![];
    }
    let ids = sqlx::query_scalar(
        "SELECT t.id FROM jsonb_array_elements($1) WITH ORDINALITY x(h, n) JOIN titles t ON t.external_ids @> (h->'own')
            OR (h->>'imdb' = t.imdb_id) OR (h->>'tmdb' = t.tmdb_id::text AND h->>'kind' IN ('', t.kind))
            OR (abs(t.year - (h->>'year')::int) <= 1 AND h->>'kind' IN ('', t.kind) AND t.search_names && ARRAY(SELECT jsonb_array_elements_text(h->'names')))
         WHERE t.id <> $2 GROUP BY t.id ORDER BY min(n)",
    );
    ids.bind(Json(rows)).bind(title).fetch_all(&st.db).await.unwrap_or_else(|e| {
        tracing::error!(error = %e, "cannot match recommendations");
        vec![]
    })
}

// ─── Разбор ответа ───

fn short(s: &str, max: usize) -> String {
    s.trim().chars().take(max).collect()
}
fn text(s: Option<String>, max: usize) -> Option<String> {
    s.map(|s| short(&s, max)).filter(|s| !s.is_empty())
}
fn names_of(list: Vec<String>, max: usize) -> Vec<String> {
    list.into_iter().filter_map(|s| text(Some(s), 100)).take(max).collect()
}
fn year(y: Option<i32>) -> Option<i32> {
    y.filter(|y| (1870..=2200).contains(y))
}
fn score(r: Option<f32>) -> Option<f32> {
    r.filter(|r| *r > 0.0 && *r <= 10.0)
}
fn day(s: Option<String>) -> Option<NaiveDate> {
    s?.get(..10)?.parse().ok()
}
/// Номер ролика или ссылка на него: сайт показывает трейлеры только с YouTube.
fn youtube(link: &str) -> Option<Trailer> {
    let link = link.trim();
    let id = match url::Url::parse(link) {
        Err(_) => link.to_string(),
        Ok(u) => match u.host_str()?.trim_start_matches("www.").trim_start_matches("m.") {
            "youtu.be" => u.path_segments()?.next()?.to_string(),
            "youtube.com" => u
                .query_pairs()
                .find(|(k, _)| k == "v")
                .map(|(_, v)| v.into_owned())
                .or_else(|| u.path().strip_prefix("/embed/").or(u.path().strip_prefix("/shorts/")).map(String::from))?,
            _ => return None,
        },
    };
    let good = id.len() == 11 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b));
    good.then(|| Trailer { name: "Трейлер".into(), id, lang: None })
}
fn minutes(m: Option<i32>) -> Option<i64> {
    m.filter(|m| (1..10_000).contains(m)).map(|m| i64::from(m) * 60_000)
}
fn meta(p: &Plugin, m: Meta) -> TitleMeta {
    let id = |k: &str| m.ids.get(k).and_then(|v| v.parse::<i64>().ok()).filter(|n| *n > 0);
    let imdb = m.ids.get("imdb").filter(|v| v.starts_with("tt") && v.len() <= 12 && v[2..].bytes().all(|b| b.is_ascii_digit())).cloned();
    let (tmdb, anilist, tvmaze) = (id("tmdb"), id("anilist"), id("tvmaze"));
    let people = m.people.into_iter().take(PEOPLE).filter_map(|x| {
        let name = text(Some(x.name), 200)?;
        let key = if x.id.is_empty() { format!("name:{}", normalize(&name)) } else { format!("{}:{}", p.name(), short(&x.id, 200)) };
        let job = match x.job.as_str() {
            "actor" => "Актёр",
            "director" => "Режиссёр",
            "writer" => "Сценарист",
            "composer" => "Композитор",
            "creator" => "Создатель",
            "producer" => "Продюсер",
            _ => return None,
        };
        Some(PersonMeta { key, name, job: job.into(), role: text(x.role, 200), photo: picture(p, x.photo) })
    });
    let people = people.collect();
    let mut seasons = Vec::new();
    let mut episodes = Vec::new();
    for s in m.seasons.into_iter().filter(|s| (0..1000).contains(&s.number)).take(SEASONS) {
        seasons.push(SeasonMeta {
            number: s.number,
            name: text(s.name, 200),
            overview: text(s.overview, 5000),
            year: year(s.year),
            poster: picture(p, s.poster),
            episode_count: s.episodes.len() as i32,
        });
        episodes.extend(s.episodes.into_iter().filter(|e| (0..10_000).contains(&e.number)).map(|e| EpisodeMeta {
            season: s.number,
            number: e.number,
            title: text(e.title, 300),
            overview: text(e.overview, 5000),
            air_date: day(e.air_date),
            runtime_ms: minutes(e.runtime_min),
            still: picture(p, e.still),
        }));
    }
    episodes.truncate(EPISODES);
    TitleMeta {
        title: text(m.title, 300),
        original_title: text(m.original_title, 300),
        native_title: text(m.native_title, 300),
        aliases: names_of(m.aliases, 40),
        overview: text(m.overview, 10_000),
        tagline: text(m.tagline, 500),
        year: year(m.year),
        end_year: year(m.end_year),
        release_date: day(m.release_date),
        rating: score(m.rating),
        votes: m.votes.filter(|v| *v >= 0),
        age_rating: text(m.age, 10),
        status: match m.status.as_deref() {
            Some("ongoing") => Some("Returning Series".into()),
            Some("ended") => Some("Ended".into()),
            _ => None,
        },
        original_lang: text(m.original_lang, 10),
        runtime_ms: minutes(m.runtime_min),
        genres: names_of(m.genres, 20),
        keywords: names_of(m.tags, 50),
        countries: names_of(m.countries, 20),
        studios: names_of(m.studios, 20),
        people,
        seasons,
        episodes,
        franchise: m
            .franchise
            .filter(|f| !f.id.is_empty() && !f.name.is_empty())
            .map(|f| (format!("{}:{}", p.name(), short(&f.id, 200)), short(&f.name, 200))),
        poster: picture(p, m.poster),
        backdrop: picture(p, m.backdrop),
        logo: picture(p, m.logo),
        trailers: m.trailers.iter().filter_map(|t| youtube(t)).take(10).collect(),
        anime: m.anime,
        tmdb,
        imdb,
        anilist,
        tvmaze,
        ..TitleMeta::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn subject(ids: &[(&str, &str)]) -> Subject {
        Subject {
            kind: "movie".into(),
            anime: false,
            title: "Маяк на краю".into(),
            names: vec![normalize("Маяк на краю"), normalize("The Edge Beacon")],
            year: Some(2024),
            ids: ids.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
            own: Ids::new(),
        }
    }
    fn found(title: &str, year: i32, ids: &[(&str, &str)]) -> MetaHit {
        let ids = ids.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        MetaHit { id: "1".into(), title: title.into(), year: Some(year), ids, ..MetaHit::default() }
    }

    #[test]
    fn numbers_are_stable_and_fit_javascript() {
        let n = number("plugin:films", "б/1");
        assert_eq!(n, number("plugin:films", "б/1"));
        assert!(n > 0 && n < 1 << 53 && n != number("plugin:other", "б/1") && n != number("plugin:films", "б/2"));
    }

    #[test]
    fn a_shared_number_settles_it() {
        let of = subject(&[("imdb", "tt1")]);
        assert!(likeness(&of, &found("Совсем другое", 1950, &[("imdb", "tt1")])) >= ENOUGH);
        assert!(likeness(&of, &found("Маяк на краю", 2024, &[("imdb", "tt2")])) < ENOUGH);
        assert!(likeness(&of, &found("the edge beacon", 2024, &[("tmdb", "5")])) >= ENOUGH);
        assert!(likeness(&of, &found("Маяк на краю", 1950, &[])) < ENOUGH, "тёзка из другого века");
        assert!(likeness(&of, &found("Причал", 2024, &[])) < ENOUGH);
    }

    #[test]
    fn first_fills_and_the_rest_complete() {
        let meta = |title: &str, overview: Option<&str>, rating: f32, provider: &str| {
            let mut m = TitleMeta {
                title: Some(title.into()),
                overview: overview.map(Into::into),
                rating: Some(rating),
                episodes: vec![EpisodeMeta { season: 1, number: 1, title: Some(title.into()), ..EpisodeMeta::default() }],
                ..TitleMeta::default()
            };
            mark(&mut m, provider, provider, None);
            m
        };
        let layers = [
            Layer { provider: "plugin:a".into(), meta: meta("А", Some("от А"), 6.0, "plugin:a") },
            Layer { provider: "plugin:b".into(), meta: meta("Б", Some("от Б"), 7.0, "plugin:b") },
        ];
        let base = || Some(("tmdb", meta("Т", None, 8.0, "tmdb")));
        // Без порядка встроенный первый, но описания у него нет
        let m = merge(base(), &layers, &[], &[], None);
        assert_eq!((m.title.as_deref(), m.overview.as_deref(), m.rating), (Some("Т"), Some("от А"), Some(8.0)));
        assert_eq!((m.sources["title"].as_str(), m.sources["overview"].as_str()), ("tmdb", "plugin:a"));
        assert_eq!(m.scores.iter().map(|s| s.source.as_str()).collect::<Vec<_>>(), ["tmdb", "a", "b"]);
        assert_eq!((m.episodes.len(), m.episodes[0].title.as_deref()), (1, Some("Т")));
        assert!(m.aliases.contains(&"Б".to_string()), "чужие названия помогают узнавать файлы");
        let order = ["plugin:b".to_string(), "tmdb".into()];
        assert_eq!(merge(base(), &layers, &order, &order, None).overview.as_deref(), Some("от Б"));
        assert_eq!(merge(base(), &layers, &order, &order, Some("plugin:a")).title.as_deref(), Some("А"), "выбор человека важнее порядка");
        assert_eq!(merge(None, &[], &order, &order, None).title, None);
    }

    #[test]
    fn pictures_have_their_own_order() {
        let meta = |provider: &str, poster: Option<&str>| {
            let mut m = TitleMeta { title: Some(provider.into()), poster: poster.map(Into::into), ..TitleMeta::default() };
            mark(&mut m, provider, provider, None);
            m
        };
        let layers = [Layer { provider: "plugin:a".into(), meta: meta("plugin:a", Some("а.jpg")) }];
        let of = |own: Option<&str>, pictures: &[&str]| {
            let pictures: Vec<String> = pictures.iter().map(|p| p.to_string()).collect();
            let m = merge(Some(("tmdb", meta("tmdb", own))), &layers, &["tmdb".into()], &pictures, None);
            assert_eq!(m.title.as_deref(), Some("tmdb"), "на описание порядок картинок не влияет");
            (m.poster.unwrap(), m.sources["images.poster"].clone())
        };
        assert_eq!(of(Some("т.jpg"), &["plugin:a", "tmdb"]), ("а.jpg".into(), "plugin:a".into()));
        assert_eq!(of(Some("т.jpg"), &["tmdb"]), ("т.jpg".into(), "tmdb".into()));
        assert_eq!(of(None, &["tmdb"]), ("а.jpg".into(), "plugin:a".into()));
    }

    #[test]
    fn trailers_are_youtube_only() {
        let id = |s: &str| youtube(s).map(|t| t.id);
        for good in [
            "abcdefghi-_",
            "https://youtu.be/abcdefghi-_?t=3",
            "https://www.youtube.com/watch?x=1&v=abcdefghi-_",
            "https://youtube.com/embed/abcdefghi-_",
        ] {
            assert_eq!(id(good).as_deref(), Some("abcdefghi-_"), "{good}");
        }
        for bad in ["", "https://example.org/watch?v=abcdefghi-_", "https://youtu.be/<script>", "javascript:alert(1)"] {
            assert_eq!(id(bad), None, "{bad}");
        }
    }

    #[test]
    fn order_is_tidied() {
        let mut order: Vec<String> = ["plugin:a", "tmdb", "plugin:a", "plugin:", "мусор", "anilist"].map(Into::into).into();
        tidy_order(&mut order);
        assert_eq!(order, ["plugin:a", "tmdb", "anilist"]);
        assert!(place(&order, "plugin:a") < place(&order, "tvmaze") && place(&order, "tvmaze") < place(&order, "plugin:z"));
    }
}
