//! Файл целиком одним MP4: для просмотра на устройстве без сети. План — тот же, что у обычного просмотра.

use std::path::Path;

use super::{
    dovi,
    hw::{self, Encoder},
    play::{Plan, VideoPlan},
    probe::{command, input},
};

fn secs(ms: i64) -> String {
    format!("{:.3}", ms as f64 / 1000.0)
}

/// Ход работы ffmpeg пишет в stdout: строки `out_time_us=…`.
pub async fn make(p: &Plan, to: &Path) -> anyhow::Result<tokio::process::Command> {
    let mut c = command("ffmpeg");
    c.args(["-v", "error", "-nostdin", "-y", "-progress", "pipe:1", "-copyts"]);
    if let VideoPlan::Transcode { encoder, .. } = &p.video {
        c.args(encoder.pre());
        if *encoder == Encoder::VideoToolbox {
            c.args(["-hwaccel", "videotoolbox"]);
        }
    }
    c.arg("-i").arg(input(&p.path));
    let audio = p.audio.iter().find(|a| Some(a.track_id) == p.selected_audio);
    let beside = audio.filter(|a| a.path != p.path);
    if let Some(a) = beside {
        c.arg("-i").arg(input(&a.path));
    }
    match &p.video {
        VideoPlan::Copy { hevc, .. } => {
            c.args(["-map", "0:V:0", "-c:v", "copy"]);
            if *hevc {
                c.args(super::play::hevc_tag(p.hdr.as_deref()));
            }
        }
        VideoPlan::Transcode { height, source_height, tone, burn, encoder, kbps, tune } => {
            let (base, mut f) = super::play::colors(
                &mut c,
                1 + usize::from(beside.is_some()),
                p,
                0,
                tone.as_deref(),
                (*height, *source_height),
                burn.is_some(),
            )
            .await?;
            f.push(encoder.filter().into());
            let f = f.join(",");
            match burn {
                Some(sub) => {
                    let video = if base.is_empty() { "[0:V:0]" } else { "[base]" };
                    let over = format!("{base}[0:{sub}]scale={}:{}[s];{video}[s]overlay=eof_action=pass[o];[o]{f}[v]", p.width, p.height);
                    c.args(["-filter_complex", &over, "-map", "[v]"]);
                }
                None => {
                    dovi::picture(&mut c, &f);
                }
            }
            c.args(encoder.args(*kbps, tune));
            // Чем чаще ключевые кадры, тем быстрее перемотка
            c.args(["-force_key_frames", "expr:gte(t,n_forced*4)"]);
        }
    }
    if let Some(a) = audio {
        c.args(["-map", &format!("{}:{}", i32::from(beside.is_some()), a.stream)]);
        if a.copy && a.offset_ms == 0 {
            c.args(["-c:a", "copy"]);
        } else {
            // Время — по часам видео, дыры и начало — тишина: как в обычном просмотре
            let shift = secs(a.start_ms - a.offset_ms - p.start_ms);
            let louder = if a.boost > 1.0 { format!("{},", hw::boost(a.boost)) } else { String::new() };
            let first = p.start_ms * 48;
            c.args([
                "-af",
                &format!(
                    "asetpts=PTS-({shift})/TB,{louder}aresample=48000:async=1:min_hard_comp=0.1:first_pts={first},apad=whole_dur={}",
                    secs(p.duration_ms)
                ),
            ]);
            // Пять каналов нужны тем, кто скачал оригинал
            let bitrate = if a.channels > 2 { "448k" } else { "192k" };
            c.args(["-c:a", "aac", "-b:a", bitrate, "-ac", &a.channels.to_string()]);
        }
    }
    c.args(["-sn", "-dn", "-map_metadata", "-1", "-map_chapters", "-1", "-max_muxing_queue_size", "4096"]);
    if p.start_ms != 0 {
        c.args(["-output_ts_offset", &secs(-p.start_ms)]);
    }
    c.args(["-f", "mp4"]).arg(to);
    Ok(c)
}
