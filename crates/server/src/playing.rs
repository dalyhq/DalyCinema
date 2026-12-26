//! Что играет прямо сейчас — в том виде, в каком это видят администраторы и сам зритель.

use std::sync::{Arc, atomic::Ordering};

use serde::Serialize;
use uuid::Uuid;

use crate::{
    AppState, images,
    media::{
        decide::{self, How},
        play::{Session, VideoPlan},
    },
};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Viewer {
    id: Uuid,
    name: String,
    avatar_url: Option<String>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NowPlaying {
    id: Uuid,
    user: Viewer,
    title_id: Uuid,
    title: String,
    episode: Option<String>,
    poster_url: Option<String>,
    platform: String,
    device: Option<String>,
    position_ms: i64,
    duration_ms: i64,
    paused: bool,
    video: How,
    audio: How,
    why: Option<String>,
    height: i32,
    bitrate: Option<i64>,
}

impl Session {
    /// «Название · S1E2».
    pub fn shown(&self) -> String {
        self.episode.as_ref().map_or_else(|| self.title.clone(), |e| format!("{} · {e}", self.title))
    }
}

pub async fn list(st: &AppState, sessions: Vec<Arc<Session>>) -> sqlx::Result<Vec<NowPlaying>> {
    if sessions.is_empty() {
        return Ok(vec![]);
    }
    let ids = |f: fn(&Session) -> Uuid| sessions.iter().map(|s| f(s)).collect::<Vec<_>>();
    let posters: Vec<(Uuid, Option<Uuid>)> =
        sqlx::query_as("SELECT id, poster_id FROM titles WHERE id = ANY($1)").bind(ids(|s| s.title_id)).fetch_all(&st.db).await?;
    let devices: Vec<(Uuid, String)> =
        sqlx::query_as("SELECT id, name FROM sessions WHERE id = ANY($1)").bind(ids(|s| s.login)).fetch_all(&st.db).await?;
    let avatars: Vec<(Uuid, Option<String>)> =
        sqlx::query_as("SELECT id, avatar_url FROM users WHERE id = ANY($1)").bind(ids(|s| s.user_id)).fetch_all(&st.db).await?;
    fn of<T: Clone>(rows: &[(Uuid, T)], id: Uuid) -> Option<T> {
        rows.iter().find(|r| r.0 == id).map(|r| r.1.clone())
    }
    let mut out: Vec<NowPlaying> = sessions
        .iter()
        .map(|s| {
            let (height, bitrate) = match s.plan.video {
                VideoPlan::Transcode { height, .. } => (height, None),
                VideoPlan::Copy { .. } => (s.plan.height, s.plan.bitrate),
            };
            let height = decide::step(decide::frame(s.plan.width * height / s.plan.height.max(1), height));
            NowPlaying {
                id: s.id,
                user: Viewer { id: s.user_id, name: s.user_name.clone(), avatar_url: of(&avatars, s.user_id).flatten() },
                title_id: s.title_id,
                title: s.title.clone(),
                episode: s.episode.clone(),
                poster_url: images::url(of(&posters, s.title_id).flatten()),
                platform: s.platform.clone(),
                device: of(&devices, s.login),
                position_ms: s.position_ms.load(Ordering::Relaxed),
                duration_ms: s.plan.duration_ms,
                paused: !s.playing.load(Ordering::Relaxed),
                video: s.decision.video,
                audio: s.decision.audio,
                why: s.decision.reason.clone(),
                height,
                bitrate,
            }
        })
        .collect();
    out.sort_by(|a, b| a.user.name.cmp(&b.user.name).then(a.id.cmp(&b.id)));
    Ok(out)
}
