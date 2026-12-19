//! Shareable short clips cut from a saved replay, optionally with telemetry burned in.
//!
//! Stream copy is fast but starts on the keyframe at or before the requested time (up
//! to about one second early). Burn-in re-encodes with libx264 and seeks accurately.

use super::replay::{OverlayPreset, ReplayClipMeta, TelemetrySample};
use super::types::Stamp;
use chrono::Duration as ChronoDuration;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

/// Telemetry further than this from a second of video is treated as missing.
const MAX_TELEMETRY_GAP_MS: i64 = 3_000;

#[derive(Clone, Debug)]
pub struct ExportJob {
    pub ffmpeg: PathBuf,
    pub dir: PathBuf,
    pub source_name: String,
    pub start_secs: f64,
    pub duration_secs: f64,
    pub clip_wall_start: Stamp,
    pub telemetry: Vec<TelemetrySample>,
    pub overlay: OverlayPreset,
    pub burn_in: bool,
}

/// Build an export job from a saved clip. The window is the bookmark plus whatever
/// post-event video was captured, so a pre-only clip is exported without invented tail.
pub fn plan(
    clip: &ReplayClipMeta,
    ffmpeg: PathBuf,
    telemetry: Vec<TelemetrySample>,
    pre: Duration,
    post: Duration,
    burn_in: bool,
) -> Result<ExportJob, String> {
    if !clip.has_video {
        return Err("This bookmark has no gameplay video to export.".into());
    }
    let video_start = clip
        .video_start
        .ok_or("Video alignment is unknown for this clip, so it cannot be exported.")?;
    let bookmark_offset = clip
        .bookmark_offset_secs
        .ok_or("Bookmark position in the video is unknown for this clip.")?;
    let pre_part = pre.as_secs_f64().min(bookmark_offset);
    let post_part = if clip.video_post_complete {
        post.as_secs_f64()
    } else {
        0.0
    };
    let start_secs = bookmark_offset - pre_part;
    let clip_wall_start: Stamp =
        video_start + ChronoDuration::milliseconds((start_secs * 1000.0).round() as i64);
    let dir = PathBuf::from(&clip.path);
    Ok(ExportJob {
        ffmpeg,
        dir,
        source_name: "gameplay.mp4".into(),
        start_secs,
        duration_secs: pre_part + post_part,
        clip_wall_start,
        telemetry,
        overlay: clip.overlay_preset,
        burn_in,
    })
}

/// Run an export job and return the written file.
pub fn run(job: ExportJob) -> Result<PathBuf, String> {
    let source = job.dir.join(&job.source_name);
    if !source.is_file() {
        return Err("Gameplay video file is missing from this replay folder.".into());
    }
    let start = format!("{:.3}", job.start_secs);
    let duration = format!("{:.3}", job.duration_secs);
    let mut cmd = Command::new(&job.ffmpeg);
    cmd.current_dir(&job.dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.args(["-hide_banner", "-loglevel", "error", "-y"]);

    let out_name = if job.burn_in {
        let ass_name = "burn-in.ass";
        std::fs::write(
            job.dir.join(ass_name),
            build_ass(
                &job.telemetry,
                job.clip_wall_start,
                job.duration_secs,
                job.overlay,
            ),
        )
        .map_err(|e| format!("Could not write burn-in subtitles: {e}"))?;
        cmd.args([
            "-ss",
            &start,
            "-i",
            &job.source_name,
            "-t",
            &duration,
            "-vf",
            &format!("ass={ass_name}"),
            "-an",
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-crf",
            "20",
            "-pix_fmt",
            "yuv420p",
        ]);
        "shareable-burned-in.mp4"
    } else {
        cmd.args([
            "-ss",
            &start,
            "-i",
            &job.source_name,
            "-t",
            &duration,
            "-c",
            "copy",
            "-avoid_negative_ts",
            "make_zero",
        ]);
        "shareable.mp4"
    };
    let out = job.dir.join(out_name);
    cmd.arg(out_name);

    let output = cmd
        .output()
        .map_err(|e| format!("Failed to start FFmpeg: {e}"))?;
    if !output.status.success() || !out.is_file() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail: String = stderr.trim().chars().take(200).collect();
        return Err(if detail.is_empty() {
            "FFmpeg could not write the shareable clip.".into()
        } else {
            format!("FFmpeg could not write the shareable clip: {detail}")
        });
    }
    Ok(out)
}

/// Overlay lines for one telemetry sample, matching the in-app HUD presets.
pub fn overlay_lines(sample: &TelemetrySample, preset: OverlayPreset) -> Vec<String> {
    let show_net = preset != OverlayPreset::System;
    let show_min = preset == OverlayPreset::Minimal;
    let show_sys = matches!(preset, OverlayPreset::System | OverlayPreset::Full);
    let fmt = |value: Option<f64>, digits: usize| match value {
        Some(v) => format!("{v:.digits$}"),
        None => "—".into(),
    };
    let mut lines = Vec::new();
    if show_net || show_min {
        lines.push(format!(
            "Game {} ms · loss {}%",
            fmt(sample.game_latency_ms, 0),
            fmt(sample.game_loss_pct, 1)
        ));
    }
    if show_net && !show_min {
        lines.push(format!(
            "Server {} ms · router {} ms",
            fmt(sample.server_latency_ms, 0),
            fmt(sample.router_latency_ms, 0)
        ));
        if let Some(jitter) = sample.jitter_ms {
            lines.push(format!("Jitter {jitter:.1} ms"));
        }
    }
    if show_sys {
        lines.push(format!(
            "CPU {}% · GPU {}% · FPS {}",
            fmt(sample.cpu_pct, 0),
            fmt(sample.gpu_pct, 0),
            fmt(sample.fps, 0)
        ));
    }
    lines
}

/// ASS subtitle script with one overlay entry per second of the clip.
pub fn build_ass(
    telemetry: &[TelemetrySample],
    clip_wall_start: Stamp,
    duration_secs: f64,
    preset: OverlayPreset,
) -> String {
    let mut script = String::from(
        "[Script Info]\n\
         ScriptType: v4.00+\n\
         PlayResX: 1280\n\
         PlayResY: 720\n\
         WrapStyle: 2\n\
         \n\
         [V4+ Styles]\n\
         Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n\
         Style: Default,Arial,22,&H00FFFFFF,&H000000FF,&H00000000,&H80000000,-1,0,0,0,100,100,0,0,3,2,0,1,24,24,24,1\n\
         \n\
         [Events]\n\
         Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n",
    );
    let seconds = duration_secs.ceil().max(1.0) as usize;
    for second in 0..seconds {
        let at = clip_wall_start + ChronoDuration::milliseconds(second as i64 * 1000 + 500);
        let lines = match nearest_sample(telemetry, at) {
            Some(sample) => overlay_lines(sample, preset),
            None => vec!["No telemetry at this moment".into()],
        };
        let text: String = lines.join("\\N").replace('{', "(").replace('}', ")");
        script.push_str(&format!(
            "Dialogue: 0,{},{},Default,,0,0,0,,{text}\n",
            ass_time(second as f64),
            ass_time((second + 1) as f64),
        ));
    }
    script
}

fn nearest_sample(telemetry: &[TelemetrySample], at: Stamp) -> Option<&TelemetrySample> {
    telemetry
        .iter()
        .map(|sample| ((sample.wall - at).num_milliseconds().abs(), sample))
        .filter(|(gap, _)| *gap <= MAX_TELEMETRY_GAP_MS)
        .min_by_key(|(gap, _)| *gap)
        .map(|(_, sample)| sample)
}

fn ass_time(secs: f64) -> String {
    let centis = (secs * 100.0).round() as u64;
    let hours = centis / 360_000;
    let minutes = (centis / 6000) % 60;
    let seconds = (centis / 100) % 60;
    let hundredths = centis % 100;
    format!("{hours}:{minutes:02}:{seconds:02}.{hundredths:02}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn stamp(secs: i64) -> Stamp {
        chrono::FixedOffset::east_opt(-6 * 3600)
            .unwrap()
            .with_ymd_and_hms(2026, 12, 18, 21, 0, 0)
            .unwrap()
            + ChronoDuration::seconds(secs)
    }

    fn sample(secs: i64, game_ms: f64) -> TelemetrySample {
        TelemetrySample {
            t_mono_ms: 0,
            wall: stamp(secs),
            game_latency_ms: Some(game_ms),
            game_loss_pct: Some(0.0),
            server_latency_ms: Some(30.0),
            server_loss_pct: None,
            router_latency_ms: Some(2.0),
            public_latency_ms: None,
            jitter_ms: Some(1.5),
            download_mbps: None,
            upload_mbps: None,
            bandwidth_adapter: None,
            bandwidth_processes: Vec::new(),
            fps: Some(60.0),
            frame_time_ms: None,
            frame_source: None,
            frame_time_max_ms: None,
            frame_time_p95_ms: None,
            low_1pct_fps: None,
            cpu_pct: Some(40.0),
            gpu_pct: Some(70.0),
            vram_pressure_pct: None,
            ram_used_pct: None,
            incident_id: None,
        }
    }

    fn clip(has_video: bool, offset: Option<f64>, post_complete: bool) -> ReplayClipMeta {
        ReplayClipMeta {
            id: "replay-test".into(),
            session_id: None,
            incident_id: None,
            game: None,
            endpoint: None,
            region: None,
            created: stamp(0),
            duration_secs: 45.0,
            severity: "impact".into(),
            classification: "game_reported_only".into(),
            peak_latency_ms: None,
            peak_loss_pct: None,
            protected: false,
            has_video,
            bytes: 1,
            path: "/tmp/replay-test".into(),
            overlay_preset: OverlayPreset::Network,
            video_url: None,
            video_start: Some(stamp(-30)),
            bookmark_offset_secs: offset,
            post_event_complete: true,
            video_post_complete: post_complete,
        }
    }

    fn plan_for(clip: &ReplayClipMeta) -> Result<ExportJob, String> {
        plan(
            clip,
            PathBuf::from("ffmpeg"),
            Vec::new(),
            Duration::from_secs(30),
            Duration::from_secs(15),
            false,
        )
    }

    #[test]
    fn plan_rejects_clips_without_aligned_video() {
        assert!(plan_for(&clip(false, Some(30.0), true)).is_err());
        assert!(plan_for(&clip(true, None, true)).is_err());
    }

    #[test]
    fn plan_includes_post_window_only_when_captured() {
        let full = plan_for(&clip(true, Some(30.0), true)).expect("full plan");
        assert_eq!(full.start_secs, 0.0);
        assert_eq!(full.duration_secs, 45.0);

        let pre_only = plan_for(&clip(true, Some(30.0), false)).expect("pre-only plan");
        assert_eq!(pre_only.duration_secs, 30.0);
    }

    #[test]
    fn plan_clamps_pre_window_to_available_video() {
        // Bookmark only 10 s into the video: export cannot reach back 30 s.
        let job = plan_for(&clip(true, Some(10.0), true)).expect("clamped plan");
        assert_eq!(job.start_secs, 0.0);
        assert_eq!(job.duration_secs, 25.0);
    }

    #[test]
    fn overlay_presets_match_hud_contents() {
        let s = sample(0, 42.0);
        assert_eq!(
            overlay_lines(&s, OverlayPreset::Minimal),
            vec!["Game 42 ms · loss 0.0%"]
        );
        assert_eq!(
            overlay_lines(&s, OverlayPreset::System),
            vec!["CPU 40% · GPU 70% · FPS 60"]
        );
        let full = overlay_lines(&s, OverlayPreset::Full);
        assert_eq!(full.len(), 4);
        assert!(full[1].starts_with("Server 30 ms"));
    }

    #[test]
    fn ass_script_uses_nearest_telemetry_and_marks_gaps() {
        let telemetry = vec![sample(0, 10.0), sample(1, 20.0)];
        let script = build_ass(&telemetry, stamp(0), 10.0, OverlayPreset::Minimal);
        assert!(script.contains("Dialogue: 0,0:00:00.00,0:00:01.00,Default,,0,0,0,,Game 10 ms"));
        assert!(script.contains("Dialogue: 0,0:00:01.00,0:00:02.00,Default,,0,0,0,,Game 20 ms"));
        assert!(script.contains("No telemetry at this moment"));
    }

    #[test]
    fn ass_time_formats_hours_and_centiseconds() {
        assert_eq!(ass_time(0.0), "0:00:00.00");
        assert_eq!(ass_time(3725.5), "1:02:05.50");
    }
}
