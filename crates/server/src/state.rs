//! Общее состояние сервера.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use axum_extra::extract::cookie::Key;
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, types::Json};

use crate::{
    Config, access,
    agent::Hub,
    auth::RateLimiter,
    config,
    crypto::Vault,
    error::AppResult,
    library::streaming,
    limits::Turns,
    live::Live,
    media::play::Sessions,
    notices,
    oidc::Oidc,
    plugins::Plugins,
    push::Push,
    releases::Releases,
    rooms::Rooms,
    routes::{
        downloads::Downloads,
        releases::{self, Hunts, Logins},
        title_search,
    },
    schedule::Schedule,
    secrets,
    settings::{Branding, Playback, Trickplay},
    torrents::Torrents,
};

#[derive(Clone)]
pub struct AppState {
    pub db: PgPool,
    pub config: Arc<Config>,
    pub http: reqwest::Client,
    /// Провайдер входа из окружения. Действующий — в [`AppState::oidc`]
    pub provider: Option<Arc<Oidc>>,
    pub hub: Arc<crate::hub::Hub>,
    pub cookie_key: Key,
    pub limiter: Arc<RateLimiter>,
    pub sessions: Arc<Sessions>,
    pub rooms: Arc<Rooms>,
    pub live: Arc<Live>,
    pub friends: Arc<crate::friends::Circle>,
    pub downloads: Arc<Downloads>,
    pub torrents: Arc<Torrents>,
    pub taste: Arc<crate::library::taste::Cache>,
    pub network: Arc<crate::library::network::Cache>,
    pub meanings: Arc<crate::library::meaning::Meanings>,
    pub recommend: Arc<crate::library::recommend::Cache>,
    pub feeds: Arc<crate::metadata::feed::Feeds>,
    pub vault: Arc<Vault>,
    pub plugins: Arc<Plugins>,
    pub agent: Arc<Hub>,
    pub agent_codes: Arc<crate::routes::own_agents::Codes>,
    pub push: Arc<Push>,
    pub logins: Arc<Logins>,
    pub hunts: Arc<Hunts>,
    pub opened: Arc<releases::Opened>,
    /// Раздачи, найденные для тайтлов: соседней серии пригодятся те же
    pub found: Arc<title_search::Pool>,
    /// Чтение заголовков файлов из раздач
    pub reads: Arc<streaming::Reads>,
    /// Осмотры раздач, которые идут сейчас
    pub looks: Arc<crate::library::looks::Looks>,
    pub turns: Arc<Turns>,
    pub schedule: Arc<Schedule>,
    pub releases: Arc<Releases>,
    pub started: Instant,
}

/// Настройки сервера из базы: их меняет админ в интерфейсе.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ServerSettings {
    pub server_name: String,
    pub metadata_lang: String,
    pub tmdb_key: Option<String>,
    /// Ключ KLIPY: без него гифок в стикерах нет
    pub gif_key: Option<String>,
    /// Порядок поставщиков описаний: tmdb, anilist, tvmaze, plugin:<ключ>. Кого в нём нет — в конце
    pub metadata_providers: Vec<String>,
    pub hwaccel: String,
    pub max_transcodes: usize,
    pub markers_enabled: bool,
    pub storyboards_enabled: bool,
    /// Нет субтитров на языке зрителя — искать плагинами, пока он смотрит
    pub auto_subtitles: bool,
    pub download_limit_bps: Option<u32>,
    pub upload_limit_bps: Option<u32>,
    /// Место под раздачи, которые только смотрят
    pub cache_limit_gb: u32,
    /// Заглядывать внутрь раздач: какие там озвучки, качество и серии
    pub look_inside: bool,
    pub playback: Playback,
    pub branding: Branding,
    pub trickplay: Trickplay,
    /// Видят ли администраторы, что смотрят люди. История — личное, поэтому по умолчанию нет
    pub admins_see_history: bool,
    /// «Сообщить о проблеме» уходит и разработчикам. Выключено — остаётся на этом сервере у всех
    pub problems_to_developers: bool,
    /// Ошибки программы уходят разработчикам сами. Человек об этом не просил, поэтому включает администратор
    pub errors_to_developers: bool,
    /// К сообщениям и ошибкам добавляется адрес сервера. Он говорит, чей это сервер, поэтому — только с согласия администратора
    pub address_to_developers: bool,
    /// Слова, которые в чате комнаты заменяются звёздочками: по одному в строке. Пусто — чат не трогаем
    pub chat_words: String,
    /// Первые шаги в обзоре спрятаны
    pub setup_hidden: bool,
    /// Модель смысла: решает кнопка в управлении, а не форма настроек. Пусто — ещё не решали
    pub meaning: Option<bool>,
}
impl Default for ServerSettings {
    fn default() -> Self {
        Self {
            server_name: "DalyCinema".into(),
            metadata_lang: "ru".into(),
            tmdb_key: None,
            gif_key: None,
            metadata_providers: vec![],
            hwaccel: "auto".into(),
            max_transcodes: 2,
            markers_enabled: true,
            storyboards_enabled: true,
            auto_subtitles: true,
            download_limit_bps: None,
            upload_limit_bps: None,
            cache_limit_gb: 20,
            look_inside: true,
            playback: Playback::default(),
            branding: Branding::default(),
            trickplay: Trickplay::default(),
            admins_see_history: false,
            problems_to_developers: true,
            errors_to_developers: false,
            address_to_developers: false,
            chat_words: crate::words::DEFAULT.trim().into(),
            setup_hidden: false,
            meaning: None,
        }
    }
}

impl ServerSettings {
    pub fn tmdb(&self) -> Option<&str> {
        self.tmdb_key.as_deref().filter(|k| !k.is_empty())
    }
}

impl AppState {
    pub async fn new(db: PgPool, config: Config) -> anyhow::Result<Self> {
        for dir in ["images", "subs", "boards", "play", "downloads", "offline"] {
            tokio::fs::create_dir_all(config.data_dir.join(dir)).await?;
        }
        // Сегменты прошлого запуска никому не нужны: сеансы живут в памяти
        let play = config.data_dir.join("play");
        let _ = tokio::fs::remove_dir_all(&play).await;
        tokio::fs::create_dir_all(&play).await?;
        let http = reqwest::Client::builder()
            .user_agent(concat!("DalyCinema/", env!("CARGO_PKG_VERSION")))
            .timeout(Duration::from_secs(20))
            .connect_timeout(Duration::from_secs(8))
            .build()?;
        config::turn_downloads(config.downloads);
        crate::library::streaming::shown(&db, config.downloads).await?;
        let torrents = Arc::new(Torrents::start(&config).await?);
        Ok(Self {
            torrents,
            hub: Arc::new(crate::hub::Hub::from_env(&config)?),
            provider: config.oidc.clone().map(|c| Arc::new(Oidc::new(c, http.clone()))),
            cookie_key: Key::derive_from(&config.secret_key),
            limiter: Arc::default(),
            sessions: Arc::default(),
            rooms: Arc::default(),
            live: Arc::default(),
            friends: Arc::default(),
            downloads: Arc::default(),
            taste: Arc::default(),
            network: Arc::default(),
            meanings: Arc::default(),
            recommend: Arc::default(),
            feeds: Arc::default(),
            vault: Arc::new(Vault::new(&config.secret_key)?),
            plugins: Arc::new(Plugins::new(&config)?),
            agent: Arc::default(),
            agent_codes: Arc::default(),
            push: Arc::default(),
            logins: Arc::default(),
            hunts: releases::hunts(),
            opened: releases::opened(),
            found: Arc::default(),
            reads: streaming::reads(),
            looks: Arc::default(),
            turns: Arc::default(),
            schedule: Arc::default(),
            releases: Arc::new(Releases::new(&config.data_dir)),
            started: Instant::now(),
            db,
            http,
            config: Arc::new(config),
        })
    }

    /// Стоит перед каждым запросом к внешнему каталогу: выключенные не спрашиваем ниоткуда.
    pub fn may_ask_catalogs(&self) -> anyhow::Result<()> {
        anyhow::ensure!(self.config.catalogs, "external catalogs are turned off");
        Ok(())
    }

    pub async fn settings(&self) -> AppResult<ServerSettings> {
        let Json(mut s): Json<ServerSettings> = sqlx::query_scalar("SELECT data FROM server_settings").fetch_one(&self.db).await?;
        s.tmdb_key = s.tmdb_key.and_then(|k| self.vault.open(secrets::TMDB, &k));
        if s.tmdb_key.as_deref().is_none_or(str::is_empty) {
            s.tmdb_key.clone_from(&self.config.tmdb_key);
        }
        if !self.config.catalogs {
            s.tmdb_key = None;
        }
        s.gif_key = s.gif_key.and_then(|k| self.vault.open(secrets::GIF, &k)).filter(|k| !k.is_empty());
        Ok(s)
    }

    pub fn spawn_sweeper(&self) -> tokio::task::JoinHandle<()> {
        let st = self.clone();
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_secs(30));
            loop {
                tick.tick().await;
                st.sessions.sweep();
                if let Err(e) = crate::guests::sweep(&st).await {
                    tracing::error!(error = %e, "cannot remove expired guests");
                }
                // Срок доступа и входа кончается сам, без чьего-либо действия
                if let Err(e) = access::enforce_playing(&st).await {
                    tracing::error!(error = %e, "cannot check who is watching");
                }
                if let Err(e) = crate::agent::enforce(&st).await {
                    tracing::error!(error = %e, "cannot check own agents");
                }
                st.rooms.sweep();
                // Провайдер может отвечать долго, а остальным ждать его незачем
                tokio::spawn(crate::friends::refresh(st.clone()));
                if st.config.downloads {
                    crate::library::streaming::keep_alive(&st).await;
                }
                if let Err(e) = notices::new_episodes(&st).await {
                    tracing::error!(error = %e, "cannot announce episodes");
                }
            }
        })
    }
}
