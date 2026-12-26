//! Кодировщик: аппаратный, если он действительно работает на этой машине.

use std::time::Duration;

use tokio::sync::OnceCell;

use super::probe::{command, run};
use crate::{
    error::{AppResult, field},
    settings::{PRESETS, Playback},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoder {
    X264,
    VideoToolbox,
    Nvenc,
    Vaapi,
    Qsv,
}

impl Encoder {
    pub const ALL: [Self; 5] = [Self::VideoToolbox, Self::Nvenc, Self::Qsv, Self::Vaapi, Self::X264];
    pub fn name(self) -> &'static str {
        match self {
            Self::X264 => "software",
            Self::VideoToolbox => "videotoolbox",
            Self::Nvenc => "nvenc",
            Self::Vaapi => "vaapi",
            Self::Qsv => "qsv",
        }
    }
    /// Параметры до `-i`.
    pub fn pre(self) -> &'static [&'static str] {
        match self {
            Self::Vaapi => &["-vaapi_device", "/dev/dri/renderD128"],
            _ => &[],
        }
    }
    /// Хвост цепочки фильтров.
    pub fn filter(self) -> &'static str {
        match self {
            Self::Vaapi => "format=nv12,hwupload",
            Self::Qsv => "format=nv12",
            _ => "format=yuv420p",
        }
    }
    /// Имя кодировщика в ffmpeg.
    fn codec(self, hevc: bool) -> &'static str {
        match (self, hevc) {
            (Self::X264, false) => "libx264",
            (Self::X264, true) => "libx265",
            (Self::VideoToolbox, false) => "h264_videotoolbox",
            (Self::VideoToolbox, true) => "hevc_videotoolbox",
            (Self::Nvenc, false) => "h264_nvenc",
            (Self::Nvenc, true) => "hevc_nvenc",
            (Self::Vaapi, false) => "h264_vaapi",
            (Self::Vaapi, true) => "hevc_vaapi",
            (Self::Qsv, false) => "h264_qsv",
            (Self::Qsv, true) => "hevc_qsv",
        }
    }
    pub fn args(self, kbps: u32, t: &Tune) -> Vec<String> {
        let (b, max, buf) = (format!("{kbps}k"), format!("{}k", kbps * 3 / 2), format!("{}k", kbps * 2));
        let crf = t.crf.to_string();
        // У NVENC свои ступени: p1 — самая быстрая
        let step = ["p1", "p2", "p4", "p4", "p4", "p5", "p6", "p7"][PRESETS.iter().position(|p| *p == t.preset).unwrap_or(2)];
        // QSV не знает двух самых быстрых
        let quick = if ["ultrafast", "superfast"].contains(&t.preset.as_str()) { "veryfast" } else { &t.preset };
        let quick = if quick == "slower" { "veryslow" } else { quick };
        let mut v: Vec<&str> = vec!["-c:v", self.codec(t.hevc)];
        match self {
            Self::X264 => {
                v.extend(["-preset", &t.preset, "-crf", &crf, "-maxrate", &max, "-bufsize", &buf]);
                if t.hevc {
                    v.extend(["-forced-idr", "1", "-x265-params", "log-level=error:scenecut=0:open-gop=0"]);
                } else {
                    v.extend(["-sc_threshold", "0", "-profile:v", "high"]);
                }
            }
            Self::VideoToolbox => {
                v.extend([
                    "-b:v",
                    &b,
                    "-maxrate",
                    &max,
                    "-bufsize",
                    &buf,
                    "-profile:v",
                    if t.hevc { "main" } else { "high" },
                    "-allow_sw",
                    "1",
                ]);
            }
            Self::Nvenc => {
                v.extend(["-preset", step, "-b:v", &b, "-maxrate", &max, "-bufsize", &buf, "-forced-idr", "1", "-no-scenecut", "1"])
            }
            Self::Vaapi => v.extend(["-b:v", &b, "-maxrate", &max, "-bufsize", &buf]),
            Self::Qsv => v.extend(["-preset", quick, "-b:v", &b, "-maxrate", &max, "-bufsize", &buf, "-forced_idr", "1"]),
        }
        if t.hevc {
            // Плееры Apple узнают HEVC только по этой метке
            v.extend(["-tag:v", "hvc1"]);
        }
        let mut v: Vec<String> = v.into_iter().map(String::from).collect();
        if t.threads > 0 {
            v.extend(["-threads".into(), t.threads.to_string()]);
        }
        v
    }
}

/// Чем админ настроил кодировщик. Значения уже проверены по спискам: в ffmpeg чужая строка не попадёт.
#[derive(Clone, Debug)]
pub struct Tune {
    pub preset: String,
    pub crf: i64,
    pub threads: i64,
    pub hevc: bool,
}
impl From<&Playback> for Tune {
    fn from(p: &Playback) -> Self {
        Self { preset: p.preset.clone(), crf: p.crf, threads: p.threads, hevc: p.hevc_output }
    }
}
impl Default for Tune {
    fn default() -> Self {
        (&Playback::default()).into()
    }
}

/// Приведение HDR к обычному экрану.
pub async fn tone(algorithm: &str) -> String {
    if has_zscale().await {
        format!("zscale=t=linear:npl=100,format=gbrpf32le,zscale=p=bt709,tonemap={algorithm}:desat=0,zscale=t=bt709:m=bt709:r=tv")
    } else {
        "scale=out_primaries=bt709:out_transfer=bt709:out_color_matrix=bt709:out_range=tv".into()
    }
}
/// Громкость при сведении 5.1 в стерео: пики прижимает ограничитель, иначе они бы хрипели.
pub fn boost(times: f64) -> String {
    format!("aformat=channel_layouts=stereo,volume={times:.2},alimiter=limit=0.95:level=0:latency=1")
}

/// Пробует новые настройки настоящим ffmpeg: негодные не сохранятся и никому не сломают просмотр.
pub async fn check(hwaccel: &str, p: &Playback) -> AppResult<()> {
    let e = pick(hwaccel).await;
    let probe = async |args: Vec<String>| {
        let mut c = command("ffmpeg");
        c.args(["-v", "error"]).args(e.pre()).args(args);
        c.args(["-f", "null", "-"]);
        run(c, Duration::from_secs(20)).await
    };
    let s = |v: &[&str]| v.iter().map(ToString::to_string).collect::<Vec<_>>();
    let picture = s(&["-f", "lavfi", "-i", "testsrc2=s=640x360:r=25:d=0.4", "-vf", e.filter()]);
    let tune = Tune::from(p);
    if let Err(error) = probe([picture.clone(), e.args(1000, &tune)].concat()).await {
        tracing::warn!(error = format!("{error:#}"), encoder = e.name(), "encoder settings do not work");
        let plain = Tune { hevc: false, ..tune };
        // Виноват ли HEVC, видно, если без него всё работает
        let hevc = p.hevc_output && probe([picture, e.args(1000, &plain)].concat()).await.is_ok();
        return Err(if hevc {
            field("playback.hevcOutput", format!("кодировщик «{}» на этом сервере не умеет HEVC", e.name()))
        } else {
            field("playback.preset", format!("кодировщик «{}» с такими настройками не работает", e.name()))
        });
    }
    if p.tone_mapping == "auto" {
        // Кадр помечен как HDR10: иначе zscale не знает, из чего переводить
        let hdr = format!(
            "setparams=color_primaries=bt2020:color_trc=smpte2084:colorspace=bt2020nc,format=yuv420p10le,{}",
            tone(&p.tone_mapping_algorithm).await
        );
        let args = s(&["-f", "lavfi", "-i", "testsrc2=s=320x180:r=25:d=0.2", "-vf", &hdr]);
        if probe(args).await.is_err() {
            return Err(field("playback.toneMappingAlgorithm", "ffmpeg на этом сервере так не умеет"));
        }
    }
    if p.stereo_boost > 1.0
        && probe(s(&["-f", "lavfi", "-i", "sine=d=0.2,aformat=channel_layouts=5.1", "-af", &boost(p.stereo_boost)])).await.is_err()
    {
        return Err(field("playback.stereoBoost", "ffmpeg на этом сервере так не умеет"));
    }
    Ok(())
}

static AVAILABLE: OnceCell<Vec<Encoder>> = OnceCell::const_new();

/// Список из `ffmpeg -encoders` ничего не гарантирует, поэтому каждый кодировщик пробуется делом.
pub async fn available() -> &'static [Encoder] {
    AVAILABLE
        .get_or_init(|| async {
            let mut ok = Vec::new();
            for e in Encoder::ALL {
                let mut c = command("ffmpeg");
                c.args(["-v", "error"]).args(e.pre());
                c.args(["-f", "lavfi", "-i", "color=black:s=640x360:r=25:d=0.4", "-vf", e.filter()]);
                c.args(e.args(1000, &Tune::default())).args(["-f", "null", "-"]);
                if run(c, Duration::from_secs(15)).await.is_ok() {
                    ok.push(e);
                }
            }
            tracing::info!(encoders = ?ok, "video encoders");
            ok
        })
        .await
}

/// `auto` — первый рабочий, иначе названный (если работает) или программный.
pub async fn pick(setting: &str) -> Encoder {
    let all = available().await;
    match setting {
        "auto" | "" => all.first().copied(),
        name => all.iter().copied().find(|e| e.name() == name),
    }
    .unwrap_or(Encoder::X264)
}

static FILTERS: OnceCell<bool> = OnceCell::const_new();
/// Есть ли zscale: точное приведение HDR к обычному экрану.
pub async fn has_zscale() -> bool {
    *FILTERS
        .get_or_init(|| async {
            let mut c = command("ffmpeg");
            c.args(["-hide_banner", "-filters"]);
            run(c, Duration::from_secs(10)).await.is_ok_and(|o| String::from_utf8_lossy(&o).contains(" zscale "))
        })
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::TONES;

    /// Каждое значение из списков проверено делом: список и ffmpeg не должны разойтись.
    #[tokio::test]
    async fn every_allowed_value_works() {
        for preset in PRESETS {
            check("software", &Playback { preset: preset.into(), crf: 14, threads: 2, ..Playback::default() }).await.unwrap();
        }
        for t in TONES {
            check("software", &Playback { tone_mapping_algorithm: t.into(), stereo_boost: 3.0, ..Playback::default() }).await.unwrap();
        }
        check("auto", &Playback { hevc_output: true, ..Playback::default() }).await.unwrap();
        check("software", &Playback { hevc_output: true, ..Playback::default() }).await.unwrap();
    }
}
