//! Объёмное ли видео: 3D двумя кадрами рядом или друг над другом, полусфера и сфера.
//!
//! В самом файле об этом обычно ничего нет — говорит только имя. Размер кадра сверяет уже приложение, которое показывает.

use std::sync::LazyLock;

use regex::Regex;

/// Как лежат кадры для двух глаз.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stereo {
    /// Слева и справа
    Sbs,
    /// Сверху и снизу
    Ou,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Volume {
    pub stereo: Option<Stereo>,
    /// Кадр каждого глаза сжат вдвое; `None` — имя не говорит
    pub half: Option<bool>,
    /// 180 или 360 градусов
    pub sphere: Option<u16>,
}

macro_rules! re {
    ($s:expr) => {{
        static R: LazyLock<Regex> = LazyLock::new(|| Regex::new($s).expect("regex"));
        &*R
    }};
}

/// `None` — обычное плоское видео. Смотрим на имя файла и на папку раздачи, в которой он лежит.
pub fn volume(path: &str) -> Option<Volume> {
    let parts: Vec<&str> = path.rsplit(['/', '\\']).take(2).collect();
    let name = parts.into_iter().rev().collect::<Vec<_>>().join(" ").replace(['_', '.', '(', ')', '[', ']', ','], " ");
    let has = |r: &Regex| r.is_match(&name);
    let sphere = if has(re!(r"(?i)\bvr[- ]?180\b|\b180[- ]?vr\b|\b180 ?(°|x ?180\b)|\b180[- ]?(3d|lr|sbs|tb|ou|mono)\b|\b180 3d[hv]\b")) {
        Some(180)
    } else if has(re!(r"(?i)\bvr[- ]?360\b|\b360[- ]?vr\b|\b360 ?(°|x ?180\b)|\b360[- ]?(3d|lr|sbs|tb|ou|mono)\b|\b360 3d[hv]\b")) {
        Some(360)
    } else {
        None
    };
    // «SBS» — ещё и корейский телеканал, «TAB» и «OU» — обычные слова: без «3D» или сферы рядом им не верим
    let solid = sphere.is_some() || has(re!(r"(?i)\b3d\b"));
    let (stereo, half) = if has(re!(r"(?i)\b(h|half)[- ]?sbs\b")) {
        (Some(Stereo::Sbs), Some(true))
    } else if has(re!(r"(?i)\b(f|full)[- ]?sbs\b")) {
        (Some(Stereo::Sbs), Some(false))
    } else if has(re!(r"(?i)\b(h|half)[- ]?(ou|tab|tb)\b")) {
        (Some(Stereo::Ou), Some(true))
    } else if has(re!(r"(?i)\b(f|full)[- ]?(ou|tab|tb)\b")) {
        (Some(Stereo::Ou), Some(false))
    } else if solid && has(re!(r"(?i)\b(sbs|side[- ]by[- ]side|lr|3dh)\b")) {
        (Some(Stereo::Sbs), None)
    } else if solid && has(re!(r"(?i)\b(ou|over[- ]?under|tab|tb|top[- ]?(and[- ]?)?bottom|3dv)\b")) {
        (Some(Stereo::Ou), None)
    } else {
        (None, None)
    };
    (stereo.is_some() || sphere.is_some()).then_some(Volume { stereo, half, sphere })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(path: &str) -> String {
        let Some(v) = volume(path) else { return "—".into() };
        let eyes = v.stereo.map_or("mono", |s| if s == Stereo::Sbs { "sbs" } else { "ou" });
        format!("{eyes}{}{}", v.half.map_or("", |h| if h { " half" } else { " full" }), v.sphere.map_or(String::new(), |s| format!(" {s}")))
    }

    #[test]
    fn names_tell_the_volume() {
        for (path, want) in [
            ("Quiet.Beacon.2019.3D.1080p.BluRay.H-SBS.x264.mkv", "sbs half"),
            ("Quiet Beacon (2019) 3D Half-OU.mkv", "ou half"),
            ("Quiet.Beacon.2019.HSBS.1080p.mkv", "sbs half"),
            ("Quiet.Beacon.2019.3D.Full-SBS.mkv", "sbs full"),
            ("Quiet Beacon 3D SBS.mkv", "sbs"),
            ("Quiet Beacon 3D Over-Under.mp4", "ou"),
            ("Quiet.Beacon.3D.HTAB.mkv", "ou half"),
            ("Маяк.2019.3D.HOU/Маяк.mkv", "ou half"),
            ("beacon_180x180_3dh_LR.mp4", "sbs 180"),
            ("beacon_VR180_SBS.mp4", "sbs 180"),
            ("beacon_180_LR.mp4", "sbs 180"),
            ("beacon_360_TB.mp4", "ou 360"),
            ("Маяк 360°.mp4", "mono 360"),
            ("beacon_vr360.mp4", "mono 360"),
        ] {
            assert_eq!(line(path), want, "{path}");
        }
    }

    #[test]
    fn flat_stays_flat() {
        for path in [
            "Quiet.Beacon.2019.1080p.BluRay.mkv",
            // Корейский канал, а не 3D
            "Beacon.Man.E360.180101.SBS.HDTV.720p.mkv",
            "Quiet Beacon 360p.mp4",
            "180 градусов/01. Начало.mkv",
            "Marseille OU Paris.mkv",
            "Quiet.Beacon.3D.mkv",
        ] {
            assert_eq!(line(path), "—", "{path}");
        }
    }
}
