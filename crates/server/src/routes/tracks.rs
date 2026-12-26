//! Версии видео, дорожки и выбор между ними.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgPool, types::Json as Db};
use uuid::Uuid;

use crate::{
    auth::{Settings, User},
    error::{AppError, AppResult},
    media::decide::{self, Caps, VideoIn},
};

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Audio {
    pub id: Uuid,
    pub lang: Option<String>,
    pub lang_name: String,
    pub studio_id: Option<Uuid>,
    pub studio: Option<String>,
    pub dub_type: String,
    pub title: Option<String>,
    pub codec: String,
    pub channels: i32,
    pub bitrate: Option<i64>,
    pub external: bool,
    pub offset_ms: i64,
    pub default: bool,
    #[serde(skip)]
    pub commentary: bool,
    #[serde(skip)]
    pub idx: i32,
    #[serde(skip)]
    pub start_ms: i64,
    #[serde(skip)]
    pub path: String,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Subtitle {
    pub id: Uuid,
    pub lang: Option<String>,
    pub lang_name: String,
    pub title: Option<String>,
    pub format: &'static str,
    pub forced: bool,
    pub sdh: bool,
    pub external: bool,
    /// Загружены человеком: их можно удалить
    pub uploaded: bool,
    /// Нашёл сам сервер: загруженные человеком важнее
    pub found: bool,
    pub default: bool,
    pub offset_ms: i64,
    #[serde(skip)]
    pub idx: i32,
    /// Чья папка хранит текст: файла, а у загруженных — самой дорожки
    #[serde(skip)]
    pub file_id: Uuid,
}
/// Подробности о картинке — для сведений о файле.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Picture {
    pub fps: Option<f32>,
    pub bit_depth: Option<i32>,
    pub profile: Option<String>,
    pub pixel_format: Option<String>,
    pub color_space: Option<String>,
    /// Два кадра для двух глаз: «sbs» — рядом, «ou» — друг над другом. Известно только из имени файла
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stereo: Option<&'static str>,
    /// Кадр каждого глаза сжат вдвое
    #[serde(skip_serializing_if = "Option::is_none")]
    pub half: Option<bool>,
    /// Видео вокруг: 180 или 360 градусов
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sphere: Option<u16>,
}
/// Глубина цвета из названия формата: `yuv420p10le` → 10, `yuv420p` → 8.
fn bit_depth(pix_fmt: &str) -> i32 {
    let deep = pix_fmt.split_once('p').map(|(_, d)| d.trim_start_matches('0').chars().take_while(char::is_ascii_digit).collect::<String>());
    deep.and_then(|d| d.parse().ok()).filter(|d| (9..=16).contains(d)).unwrap_or(8)
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Version {
    pub id: Uuid,
    pub label: String,
    pub width: i32,
    pub height: i32,
    /// Ступень качества: 1920×804 — это 1080
    pub quality: i32,
    pub codec: String,
    pub hdr: Option<String>,
    pub bitrate: Option<i64>,
    pub size_bytes: i64,
    pub duration_ms: i64,
    pub container: String,
    pub audio: Vec<Audio>,
    pub subtitles: Vec<Subtitle>,
    pub path: Option<String>,
    /// Из какой раздачи: по ней выбор версии переходит на другие серии
    pub release: Option<Uuid>,
    /// Лежит в раздаче, а не в медиатеке
    pub streaming: bool,
    /// Можно сохранить файл себе
    pub can_save: bool,
    pub video: Picture,
    #[serde(skip)]
    pub start_ms: i64,
    #[serde(skip)]
    pub fps: Option<f32>,
    #[serde(skip)]
    pub input: VideoIn,
    /// Готовый 4K, который сделал сервер
    #[serde(skip)]
    pub made: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Prefs {
    pub audio_lang: Option<String>,
    pub audio_studio_id: Option<Uuid>,
    pub dub_type: Option<String>,
    /// Подпись дорожки: студию по ней узнаём не всегда, а две русские озвучки различать надо
    pub audio_name: Option<String>,
    /// Которая по счёту: у дорожек без подписей больше ничего нет. Есть только у явного выбора
    pub audio_index: Option<i32>,
    pub subtitle_lang: Option<String>,
    pub subtitle_mode: Option<String>,
    pub version_height: Option<i32>,
    /// Раздача, которую человек выбрал сам: другие серии берём из неё же
    pub release: Option<Uuid>,
    pub skip: Option<Value>,
    /// «Следующая» и автопереход перешагивают филлеры и пересказы
    pub skip_fillers: Option<bool>,
}
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Selection {
    pub version_id: Option<Uuid>,
    pub audio_track_id: Option<Uuid>,
    pub subtitle_track_id: Option<Uuid>,
}

pub struct Set {
    pub versions: Vec<Version>,
    pub prefs: Prefs,
    pub original_lang: Option<String>,
    /// Предел битрейта для всего сервера
    pub limit: Option<i64>,
}

pub fn lang_name(code: Option<&str>) -> String {
    match code {
        None | Some("" | "und") => "Неизвестный язык",
        Some("ru") => "Русский",
        Some("en") => "Английский",
        Some("ja") => "Японский",
        Some("uk") => "Украинский",
        Some("be") => "Белорусский",
        Some("kk") => "Казахский",
        Some("de") => "Немецкий",
        Some("fr") => "Французский",
        Some("es") => "Испанский",
        Some("it") => "Итальянский",
        Some("pt") => "Португальский",
        Some("pl") => "Польский",
        Some("ko") => "Корейский",
        Some("zh") => "Китайский",
        Some("tr") => "Турецкий",
        Some("ar") => "Арабский",
        Some("nl") => "Нидерландский",
        Some("sv") => "Шведский",
        Some("no" | "nb") => "Норвежский",
        Some("da") => "Датский",
        Some("fi") => "Финский",
        Some("cs") => "Чешский",
        Some("hu") => "Венгерский",
        Some("ro") => "Румынский",
        Some("el") => "Греческий",
        Some("he") => "Иврит",
        Some("hi") => "Хинди",
        Some("th") => "Тайский",
        Some("vi") => "Вьетнамский",
        Some("id") => "Индонезийский",
        Some("ka") => "Грузинский",
        Some("hy") => "Армянский",
        Some("az") => "Азербайджанский",
        Some("lt") => "Литовский",
        Some("lv") => "Латышский",
        Some("et") => "Эстонский",
        Some("bg") => "Болгарский",
        Some("sr") => "Сербский",
        Some("hr") => "Хорватский",
        Some("sk") => "Словацкий",
        Some(other) => return other.to_uppercase(),
    }
    .into()
}

#[derive(sqlx::FromRow)]
struct FileRow {
    id: Uuid,
    path: String,
    kind: String,
    size_bytes: i64,
    label: Option<String>,
    container: Option<String>,
    duration_ms: Option<i64>,
    start_ms: i64,
    bitrate: Option<i64>,
    torrent_id: Option<Uuid>,
    made_from: Option<Uuid>,
    made: bool,
}
impl FileRow {
    /// Улучшенная версия и та, из которой её сделали, — одно видео.
    fn root(&self) -> Uuid {
        self.made_from.unwrap_or(self.id)
    }
}
#[derive(sqlx::FromRow)]
struct TrackRow {
    id: Uuid,
    file_id: Uuid,
    idx: i32,
    kind: String,
    codec: String,
    profile: Option<String>,
    lang: Option<String>,
    title: Option<String>,
    studio_id: Option<Uuid>,
    studio: Option<String>,
    dub_type: String,
    channels: i32,
    bitrate: Option<i64>,
    start_ms: i64,
    width: Option<i32>,
    height: Option<i32>,
    fps: Option<f32>,
    pix_fmt: Option<String>,
    color: Option<String>,
    hdr: Option<String>,
    is_default: bool,
    forced: bool,
    sdh: bool,
    commentary: bool,
    uploaded: bool,
    found: bool,
}

pub async fn load(db: &PgPool, u: &User, title: Uuid, episode: Option<Uuid>) -> AppResult<Set> {
    let (kind, original_lang): (String, Option<String>) =
        sqlx::query_as("SELECT kind, coalesce(original_lang, CASE WHEN anime THEN 'ja' END) FROM titles WHERE id = $1")
            .bind(title)
            .fetch_one(db)
            .await?;
    if kind == "series" && episode.is_none() {
        return Err(crate::error::bad("не указана серия"));
    }
    let files = sqlx::query_as(
        "SELECT id, path, kind, size_bytes, label, container, duration_ms, start_ms, bitrate, torrent_id, made_from, upscaled IS NOT NULL AS made FROM files f
         WHERE f.title_id = $1 AND f.kind <> 'extra' AND f.state = 'matched' AND NOT f.missing AND f.probe_error IS NULL AND ($2::uuid IS NULL OR EXISTS (SELECT 1 FROM file_episodes fe WHERE fe.file_id = f.id AND fe.episode_id = $2)) ORDER BY f.path",
    ).bind(title).bind(episode).fetch_all(db).await?;
    assemble(db, u, title, original_lang, files).await
}
/// Трейлер или другой бонус тайтла — единственная версия самой себя.
pub async fn of_extra(db: &PgPool, u: &User, title: Uuid, extra: Uuid) -> AppResult<Set> {
    let files: Vec<FileRow> = sqlx::query_as(
        "SELECT id, path, kind, size_bytes, label, container, duration_ms, start_ms, bitrate, torrent_id, made_from, upscaled IS NOT NULL AS made FROM files
         WHERE id = $1 AND title_id = $2 AND kind = 'extra' AND state = 'matched' AND NOT missing AND probe_error IS NULL AND ($3::uuid[] IS NULL OR library_id = ANY($3))",
    )
    .bind(extra)
    .bind(title)
    .bind(u.shelves())
    .fetch_all(db)
    .await?;
    if files.is_empty() {
        return Err(AppError::NotFound);
    }
    let original_lang = sqlx::query_scalar("SELECT original_lang FROM titles WHERE id = $1").bind(title).fetch_one(db).await?;
    let set = assemble(db, u, title, original_lang, files).await?;
    if set.versions.is_empty() { Err(AppError::NotFound) } else { Ok(set) }
}
async fn assemble(db: &PgPool, u: &User, title: Uuid, original_lang: Option<String>, files: Vec<FileRow>) -> AppResult<Set> {
    let ids: Vec<Uuid> = files.iter().map(|f| f.id).collect();
    let tracks: Vec<TrackRow> = sqlx::query_as(
        "SELECT t.id, t.file_id, t.idx, t.kind, t.codec, t.profile, t.lang, t.title, t.studio_id, s.name AS studio, t.dub_type, t.channels, t.bitrate, t.start_ms, t.width, t.height, t.fps, t.pix_fmt, t.color, t.hdr, t.is_default, t.forced, t.sdh, t.commentary, t.uploaded, t.found
         FROM tracks t LEFT JOIN studios s ON s.id = t.studio_id WHERE t.file_id = ANY($1) AND t.kind <> 'attachment' ORDER BY t.idx",
    ).bind(&ids).fetch_all(db).await?;
    let offsets: HashMap<(Uuid, Uuid), i32> = sqlx::query_as::<_, (Uuid, Uuid, i32)>(
        "SELECT video_file_id, track_id, offset_ms FROM audio_offsets WHERE video_file_id = ANY($1)",
    )
    .bind(&ids)
    .fetch_all(db)
    .await?
    .into_iter()
    .map(|(v, t, o)| ((v, t), o))
    .collect();
    let shifts: HashMap<(Uuid, Uuid), i32> = sqlx::query_as::<_, (Uuid, Uuid, i32)>(
        "SELECT video_file_id, track_id, offset_ms FROM subtitle_offsets WHERE user_id = $1 AND video_file_id = ANY($2)",
    )
    .bind(u.id)
    .bind(&ids)
    .fetch_all(db)
    .await?
    .into_iter()
    .map(|(v, t, o)| ((v, t), o))
    .collect();
    let prefs = sqlx::query_scalar::<_, Db<Prefs>>("SELECT prefs FROM user_titles WHERE user_id = $1 AND title_id = $2")
        .bind(u.id)
        .bind(title)
        .fetch_optional(db)
        .await?
        .map(|p| p.0)
        .unwrap_or_default();

    let limit = if files.iter().any(|f| f.made) {
        sqlx::query_scalar("SELECT (data->'playback'->>'maxBitrate')::bigint FROM server_settings").fetch_one(db).await?
    } else {
        None
    };

    let path_of: HashMap<Uuid, &FileRow> = files.iter().map(|f| (f.id, f)).collect();
    let versions = files
        .iter()
        .filter(|f| matches!(f.kind.as_str(), "video" | "extra"))
        .filter_map(|f| {
            let v = tracks.iter().find(|t| t.file_id == f.id && t.kind == "video")?;
            // Своё — раньше внешнего: порядок дорожек в плеере предсказуем
            let mine = |kind: &'static str| {
                let inner = tracks.iter().filter(move |t| t.kind == kind && t.file_id == f.id);
                let outer = tracks.iter().filter(move |t| t.kind == kind && t.file_id != f.id).filter(|t| {
                    // Субтитры, добавленные к одной из двух версий, есть и у другой
                    let twin = |x: &FileRow| t.uploaded && x.root() == f.root();
                    path_of.get(&t.file_id).is_some_and(|x| matches!(x.kind.as_str(), "audio" | "subtitle") || twin(x))
                });
                inner.chain(outer)
            };
            let audio: Vec<Audio> = mine("audio")
                .map(|t| Audio {
                    id: t.id,
                    lang_name: lang_name(t.lang.as_deref()),
                    lang: t.lang.clone(),
                    studio_id: t.studio_id,
                    studio: t.studio.clone(),
                    title: t.title.clone(),
                    // Японская дорожка аниме без подписи — оригинал
                    dub_type: if t.dub_type == "unknown" && t.studio_id.is_none() && t.lang.is_some() && t.lang == original_lang {
                        "original".into()
                    } else {
                        t.dub_type.clone()
                    },
                    codec: t.codec.clone(),
                    channels: t.channels,
                    bitrate: t.bitrate,
                    external: t.file_id != f.id,
                    offset_ms: offsets.get(&(f.id, t.id)).or_else(|| offsets.get(&(f.root(), t.id))).copied().unwrap_or(0).into(),
                    default: t.is_default,
                    commentary: t.commentary,
                    idx: t.idx,
                    path: path_of[&t.file_id].path.clone(),
                    // У своей дорожки часы общие с видео, у внешней — свои: ноль там, где начинается её файл
                    start_ms: if t.file_id == f.id { f.start_ms } else { path_of[&t.file_id].start_ms.min(t.start_ms) },
                })
                .collect();
            let subtitles = mine("subtitle")
                .map(|t| Subtitle {
                    id: t.id,
                    lang_name: lang_name(t.lang.as_deref()),
                    lang: t.lang.clone(),
                    title: t.title.clone(),
                    format: match t.codec.as_str() {
                        "ass" | "ssa" => "ass",
                        "webvtt" => "vtt",
                        c if crate::media::probe::is_text_sub(c) => "srt",
                        _ => "bitmap",
                    },
                    forced: t.forced,
                    sdh: t.sdh,
                    external: t.file_id != f.id || t.uploaded,
                    uploaded: t.uploaded,
                    found: t.found,
                    default: t.is_default,
                    offset_ms: shifts.get(&(f.id, t.id)).or_else(|| shifts.get(&(f.root(), t.id))).copied().unwrap_or(0).into(),
                    idx: t.idx,
                    file_id: if t.uploaded { t.id } else { t.file_id },
                })
                .collect();
            let (width, height) = (v.width.unwrap_or(0), v.height.unwrap_or(0));
            let quality = decide::step(decide::frame(width, height));
            let container = f.container.clone().unwrap_or_default();
            let solid = dalycinema_naming::volume(&f.path).unwrap_or_default();
            Some(Version {
                id: f.id,
                label: f.label.clone().filter(|l| !l.is_empty()).unwrap_or_else(|| format!("{quality}p")),
                width,
                height,
                quality,
                codec: v.codec.clone(),
                hdr: v.hdr.clone(),
                bitrate: f.bitrate,
                size_bytes: f.size_bytes,
                duration_ms: f.duration_ms.unwrap_or(0),
                start_ms: f.start_ms,
                fps: v.fps,
                path: Some(f.path.clone()),
                release: f.torrent_id,
                streaming: crate::torrents::is_torrent(f.path.as_ref()),
                can_save: u.can_save(quality) && !crate::torrents::is_torrent(f.path.as_ref()),
                video: Picture {
                    fps: v.fps,
                    bit_depth: v.pix_fmt.as_deref().map(bit_depth),
                    profile: v.profile.clone(),
                    pixel_format: v.pix_fmt.clone(),
                    color_space: v.color.clone(),
                    stereo: solid.stereo.map(|s| match s {
                        dalycinema_naming::Stereo::Sbs => "sbs",
                        dalycinema_naming::Stereo::Ou => "ou",
                    }),
                    half: solid.half,
                    sphere: solid.sphere,
                },
                input: VideoIn {
                    codec: v.codec.clone(),
                    profile: v.profile.clone().unwrap_or_default(),
                    pix_fmt: v.pix_fmt.clone().unwrap_or_default(),
                    height: quality,
                    hdr: v.hdr.clone(),
                    container: container.clone(),
                    audio_tracks: audio.len(),
                },
                container,
                audio,
                subtitles,
                made: f.made,
            })
        })
        .collect();
    Ok(Set { versions, prefs, original_lang, limit })
}

/// Путь на диске видит только админ.
pub fn for_user(mut versions: Vec<Version>, u: &User) -> Vec<Version> {
    if !u.is_admin() {
        versions.iter_mut().for_each(|v| v.path = None);
    }
    versions
}

impl Set {
    pub fn version(&self, id: Uuid) -> AppResult<&Version> {
        self.versions.iter().find(|v| v.id == id).ok_or(AppError::NotFound)
    }

    pub fn select(&self, u: &User, caps: Option<&Caps>) -> Selection {
        let s = u.settings();
        let Some(v) = self.pick_version(u, caps) else { return Selection::default() };
        let audio = pick_audio(v, &s, &self.prefs, self.original_lang.as_deref());
        Selection {
            version_id: Some(v.id),
            audio_track_id: audio.map(|a| a.id),
            subtitle_track_id: pick_subtitle(v, &s, &self.prefs, audio),
        }
    }

    /// Готовый 4K сам собой включается только там, где устройство назвало 4K своим, а пределы его пускают: иначе сервер
    /// ужимал бы его обратно. Кто не назвал — браузер — включает его сам, и выбор помнится.
    fn suits(&self, v: &Version, u: &User, caps: Option<&Caps>) -> bool {
        if u.limits().height.is_some_and(|h| h < v.quality)
            || caps.is_some_and(|c| decide::video_blocker(&v.input, c, None, false).is_some())
        {
            return false;
        }
        if let Some(h) = self.prefs.version_height {
            return h * 10 >= v.height * 9;
        }
        let s = u.settings();
        let own = &s.player.max_bitrate;
        let limit = [own.home, own.away, self.limit].into_iter().flatten().min();
        let light = limit.is_none_or(|l| v.bitrate.is_some_and(|b| b <= l));
        let whole = decide::quality_height(&s.quality).is_none_or(|h| h >= v.quality);
        light && whole && caps.and_then(|c| c.max_height).is_some_and(|m| m >= v.quality)
    }

    fn pick_version(&self, u: &User, caps: Option<&Caps>) -> Option<&Version> {
        let alone = self.versions.iter().all(|v| v.made);
        self.versions.iter().filter(|v| !v.made || alone || self.suits(v, u, caps)).max_by_key(|v| {
            // Версия, которую устройство играет само, лучше той, что крупнее, но требует перекодирования
            let native = caps.is_none_or(|c| decide::video_blocker(&v.input, c, None, false).is_none());
            let close = self.prefs.version_height.map_or(0, |h| -(v.height - h).abs());
            // Прежний выбор крупной версии не важнее того, что устройство или предел её не пускает
            let fits = caps.and_then(|c| c.max_height).is_none_or(|m| v.quality <= m);
            let chosen = v.release.is_some() && v.release == self.prefs.release;
            (fits, chosen, self.prefs.version_height.is_some().then_some(close), native, v.height, v.bitrate)
        })
    }
}

/// Что запомнить, когда озвучку выбрал сам человек.
pub fn audio_prefs(v: &Version, a: &Audio) -> Value {
    let index = v.audio.iter().position(|x| x.id == a.id);
    json!({"audioLang": a.lang, "audioStudioId": a.studio_id, "dubType": a.dub_type, "audioName": a.title, "audioIndex": index})
}

/// Та ли это озвучка, что выбрана для тайтла, а не похожая вместо неё.
pub fn is_kept(p: &Prefs, a: &Audio) -> bool {
    p.audio_lang == a.lang
        && (p.audio_studio_id.is_some() && p.audio_studio_id == a.studio_id
            || same_name(p.audio_name.as_deref(), a) > 0
            || p.audio_name.is_none() && p.audio_studio_id.is_none())
}

/// Буквы, которые в подписях пишут и по-русски, и по-английски: «ТВ3» и «TV3» — одна озвучка.
fn plain(name: &str) -> String {
    let mut out = String::from(" ");
    for c in name.chars().flat_map(char::to_lowercase) {
        let c = match c {
            'а' => 'a',
            'в' => 'v',
            'е' | 'ё' => 'e',
            'к' => 'k',
            'м' => 'm',
            'о' => 'o',
            'р' => 'p',
            'с' => 'c',
            'т' => 't',
            'х' => 'x',
            c => c,
        };
        if c.is_alphanumeric() {
            out.push(c);
        } else if !out.ends_with(' ') {
            out.push(' ');
        }
    }
    if !out.ends_with(' ') {
        out.push(' ');
    }
    out
}
/// 2 — подпись та же, 1 — одна входит в другую целыми словами, 0 — разные или сравнивать нечего.
fn same_name(want: Option<&str>, a: &Audio) -> u8 {
    let Some(want) = want.map(plain).filter(|w| w.len() > 1) else { return 0 };
    let names = [a.title.as_deref(), a.studio.as_deref()].into_iter().flatten().map(plain).filter(|n| n.len() > 1);
    names.map(|n| if n == want { 2 } else { u8::from(n.contains(&want) || want.contains(&n)) }).max().unwrap_or(0)
}

fn is_original(a: &Audio, original: Option<&str>) -> bool {
    a.dub_type == "original" || (a.lang.is_some() && a.lang.as_deref() == original && a.dub_type == "unknown")
}

pub fn pick_audio<'a>(v: &'a Version, s: &Settings, p: &Prefs, original: Option<&str>) -> Option<&'a Audio> {
    v.audio
        .iter()
        .enumerate()
        .max_by_key(|(i, a)| {
            let lang = a.lang.as_deref();
            let wanted_lang = p.audio_lang.is_some() && p.audio_lang.as_deref() == lang;
            let by_lang = s
                .audio_langs
                .iter()
                .position(|l| {
                    if l == "orig" {
                        is_original(a, original)
                    } else {
                        Some(l.as_str()) == lang && (!is_original(a, original) || original == lang)
                    }
                })
                .map_or(0, |n| 100 - n);
            let by_studio = s.audio_studios.iter().position(|x| Some(*x) == a.studio_id).map_or(0, |n| 200 - n);
            let by_type = match a.dub_type.as_str() {
                "dub" => 5,
                "multi" => 4,
                "original" => 3,
                "two" => 2,
                "unknown" => 1,
                _ => 0,
            };
            (
                !a.commentary,
                p.audio_studio_id.is_some() && p.audio_studio_id == a.studio_id && wanted_lang,
                if wanted_lang || lang.is_none() || p.audio_lang.is_none() { same_name(p.audio_name.as_deref(), a) } else { 0 },
                wanted_lang && p.dub_type.as_deref().is_none_or(|t| t == a.dub_type),
                wanted_lang,
                // Подписи и язык совпали или их нет — остаётся место в файле: у серий одной раздачи оно одно
                p.audio_index == Some(*i as i32) && p.audio_lang.as_deref() == lang && p.audio_name == a.title,
                by_lang,
                by_studio,
                a.default,
                by_type,
                a.channels,
                // При полном равенстве — та, что стоит раньше
                usize::MAX - i,
            )
        })
        .map(|(_, a)| a)
}

pub fn pick_subtitle(v: &Version, s: &Settings, p: &Prefs, audio: Option<&Audio>) -> Option<Uuid> {
    let lang = p.subtitle_lang.as_deref().or(s.subtitle_lang.as_deref())?;
    let find = |forced: bool| {
        v.subtitles
            .iter()
            .filter(|x| x.lang.as_deref() == Some(lang) && x.forced == forced)
            // Загруженные человеком — раньше всех, обычные — раньше «для слабослышащих», текст — раньше картинок:
            // его не надо впечатывать в кадр
            .min_by_key(|x| (x.format == "bitmap", !x.uploaded || x.found, x.sdh, !x.default))
            .map(|x| x.id)
    };
    match p.subtitle_mode.as_deref().unwrap_or(&s.subtitle_mode) {
        "off" => None,
        "forced" => find(true),
        "always" => find(false).or_else(|| find(true)),
        _ if audio.is_some_and(|a| a.lang.as_deref() == Some(lang)) => find(true),
        _ => find(false).or_else(|| find(true)),
    }
}

/// Язык, на котором человеку нужны субтитры, а их нет: ни полных, ни загруженных.
pub fn lacks_subtitle(v: &Version, s: &Settings, p: &Prefs, audio: Option<&Audio>) -> Option<String> {
    let lang = p.subtitle_lang.as_deref().or(s.subtitle_lang.as_deref())?;
    let wants = match p.subtitle_mode.as_deref().unwrap_or(&s.subtitle_mode) {
        "off" | "forced" => false,
        "always" => true,
        // Знакомая речь без субтитров понятна
        _ => audio.is_some_and(|a| a.lang.as_deref() != Some(lang)),
    };
    let have = v.subtitles.iter().any(|x| x.lang.as_deref() == Some(lang) && !x.forced);
    (wants && !have).then(|| lang.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn audio(lang: &str, kind: &str, studio: Option<Uuid>) -> Audio {
        Audio {
            id: Uuid::new_v4(),
            lang: Some(lang.into()),
            lang_name: String::new(),
            studio_id: studio,
            studio: None,
            dub_type: kind.into(),
            title: None,
            codec: "aac".into(),
            channels: 2,
            bitrate: None,
            external: false,
            offset_ms: 0,
            default: false,
            commentary: false,
            idx: 1,
            start_ms: 0,
            path: String::new(),
        }
    }
    fn sub(lang: &str, forced: bool) -> Subtitle {
        Subtitle {
            id: Uuid::new_v4(),
            lang: Some(lang.into()),
            lang_name: String::new(),
            title: None,
            format: "ass",
            forced,
            sdh: false,
            external: false,
            uploaded: false,
            found: false,
            default: false,
            offset_ms: 0,
            idx: 3,
            file_id: Uuid::nil(),
        }
    }
    fn version(audio: Vec<Audio>, subtitles: Vec<Subtitle>) -> Version {
        Version {
            streaming: false,
            can_save: false,
            video: Picture::default(),
            id: Uuid::new_v4(),
            label: String::new(),
            width: 1920,
            height: 1080,
            quality: 1080,
            codec: "h264".into(),
            hdr: None,
            bitrate: None,
            size_bytes: 0,
            duration_ms: 1,
            container: String::new(),
            audio,
            subtitles,
            path: None,
            release: None,
            start_ms: 0,
            fps: None,
            input: VideoIn::default(),
            made: false,
        }
    }

    #[test]
    fn depth_of_colour() {
        for (f, want) in [("yuv420p10le", 10), ("yuv420p", 8), ("yuv422p12le", 12), ("nv12", 8), ("p010le", 10), ("yuvj420p", 8)] {
            assert_eq!(bit_depth(f), want, "{f}");
        }
    }

    #[test]
    fn studio_and_language_preferences() {
        let (x, y) = (Uuid::new_v4(), Uuid::new_v4());
        let v = version(vec![audio("ja", "original", None), audio("ru", "multi", Some(x)), audio("ru", "two", Some(y))], vec![]);
        let s = Settings::default();
        let pick = |s: &Settings, p: &Prefs| pick_audio(&v, s, p, Some("ja")).unwrap().id;
        assert_eq!(pick(&s, &Prefs::default()), v.audio[1].id, "русская многоголосая");
        assert_eq!(pick(&Settings { audio_studios: vec![y], ..s.clone() }, &Prefs::default()), v.audio[2].id, "любимая студия");
        assert_eq!(
            pick(&Settings { audio_langs: vec!["orig".into(), "ru".into()], ..s.clone() }, &Prefs::default()),
            v.audio[0].id,
            "оригинал"
        );
        let p = Prefs { audio_lang: Some("ru".into()), audio_studio_id: Some(y), ..Prefs::default() };
        assert_eq!(pick(&s, &p), v.audio[2].id, "выбор для тайтла сильнее общего");
    }

    #[test]
    fn nameless_studios_are_told_apart() {
        let named = |lang: &str, title: &str| Audio { title: Some(title.into()), ..audio(lang, "unknown", None) };
        let first = Audio { default: true, ..named("ru", "Северный") };
        let v = version(vec![named("en", "Surround"), first, named("ru", "TV8")], vec![]);
        let s = Settings::default();
        let want = |name: &str| Prefs {
            audio_lang: Some("ru".into()),
            dub_type: Some("unknown".into()),
            audio_name: Some(name.into()),
            ..Prefs::default()
        };
        let pick = |v: &Version, p: &Prefs| pick_audio(v, &s, p, Some("en")).unwrap().id;
        assert_eq!(pick(&v, &want("TV8")), v.audio[2].id);
        assert_eq!(pick(&v, &want("Stereo 2.0 @ 192 kbps |ТВ8|")), v.audio[2].id, "другая раздача пишет подробнее и по-русски");
        assert_eq!(pick(&v, &want("Южный")), v.audio[1].id, "такой нет — русская по умолчанию");
        assert_eq!(pick(&v, &want("Surround")), v.audio[1].id, "чужой язык по имени не берём");

        let blank = || Audio { lang: None, ..audio("", "unknown", None) };
        let v = version(vec![blank(), blank(), blank()], vec![]);
        assert_eq!(pick(&v, &Prefs { audio_index: Some(1), ..Prefs::default() }), v.audio[1].id, "без подписей — по месту");
    }

    #[test]
    fn chosen_release_beats_bigger_picture() {
        let mine = Uuid::new_v4();
        let of = |height, release| Version { height, quality: height, release: Some(release), ..version(vec![], vec![]) };
        let mut set = Set {
            versions: vec![of(352, Uuid::new_v4()), of(720, mine), of(900, Uuid::new_v4())],
            prefs: Prefs::default(),
            original_lang: None,
            limit: None,
        };
        let u = User::default();
        assert_eq!(set.pick_version(&u, None).unwrap().height, 900);
        set.prefs = Prefs { release: Some(mine), version_height: Some(900), ..Prefs::default() };
        assert_eq!(set.pick_version(&u, None).unwrap().height, 720);
        set.prefs.release = Some(Uuid::new_v4());
        assert_eq!(set.pick_version(&u, None).unwrap().height, 900, "в этой серии выбранной раздачи нет");
    }

    #[test]
    fn made_4k_is_only_for_those_who_can() {
        let hevc = |height: i32| VideoIn { codec: "hevc".into(), pix_fmt: "yuv420p10le".into(), height, ..VideoIn::default() };
        let own = version(vec![], vec![]);
        let big =
            Version { height: 2160, quality: 2160, made: true, bitrate: Some(20_000_000), input: hevc(2160), ..version(vec![], vec![]) };
        let mut set = Set { versions: vec![own, big], prefs: Prefs::default(), original_lang: None, limit: None };
        let caps = |height: Option<i32>, video: &[&str]| Caps {
            video: video.iter().map(ToString::to_string).collect(),
            max_height: height,
            ..Caps::default()
        };
        let (tv, phone, web) = (caps(Some(2160), &["h264", "hevc"]), caps(Some(1080), &["h264", "hevc"]), caps(None, &["h264", "hevc"]));
        let old = caps(Some(2160), &["h264"]);
        let u = User::default();
        let got = |set: &Set, u: &User, c: Option<&Caps>| set.pick_version(u, c).unwrap().height;
        assert_eq!(got(&set, &u, Some(&tv)), 2160);
        assert_eq!([&phone, &web, &old].map(|c| got(&set, &u, Some(c))), [1080; 3], "не тянет или не говорит, что тянет");
        assert_eq!(got(&set, &u, None), 1080);
        let slow = User { settings: json!({"player": {"maxBitrate": {"home": null, "away": 8_000_000}}}), ..User::default() };
        let small = User { own_limits: crate::limits::Limits { height: Some(1080), ..Default::default() }, ..User::default() };
        assert_eq!([&slow, &small].map(|u| got(&set, u, Some(&tv))), [1080; 2], "пределы человека");
        set.limit = Some(10_000_000);
        assert_eq!(got(&set, &u, Some(&tv)), 1080, "предел сервера");
        set.prefs.version_height = Some(2160);
        assert_eq!([got(&set, &u, Some(&web)), got(&set, &u, None), got(&set, &u, Some(&old))], [2160, 2160, 1080], "выбрал сам");
        set.prefs.version_height = Some(1080);
        assert_eq!(got(&set, &u, Some(&tv)), 1080);
        set.versions.remove(0);
        assert_eq!(got(&set, &u, Some(&old)), 2160, "другой версии нет");
    }

    #[test]
    fn subtitles_follow_audio() {
        let v = version(
            vec![audio("ja", "original", None), audio("ru", "dub", None)],
            vec![sub("ru", false), sub("ru", true), sub("en", false)],
        );
        let s = Settings::default();
        let pick = |a: usize, mode: &str| {
            pick_subtitle(&v, &Settings { subtitle_mode: mode.into(), ..s.clone() }, &Prefs::default(), Some(&v.audio[a]))
        };
        assert_eq!(pick(0, "auto"), Some(v.subtitles[0].id), "оригинал — полные");
        assert_eq!(pick(1, "auto"), Some(v.subtitles[1].id), "дубляж — только надписи");
        assert_eq!(pick(1, "always"), Some(v.subtitles[0].id));
        assert_eq!(pick(0, "off"), None);
    }
}
