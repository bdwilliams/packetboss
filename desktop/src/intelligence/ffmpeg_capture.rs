//! FFmpeg-based rolling gameplay capture for automatic incident clips.
//!
//! Uses short segmented MP4 files as a bounded ring buffer. Hardware encoders
//! are preferred (AMF / NVENC / QSV). Software libx264 is never used silently
//! when hardware encoding is required.

use super::replay::{CaptureBackend, CaptureHealth, VideoSettings};
use super::types::Stamp;
use chrono::{DateTime, Local};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Live and Settings snapshots ask on every frame; a short cache keeps that off the disk
/// while still noticing an FFmpeg dropped into the tools folder within seconds.
pub fn find_ffmpeg() -> Option<PathBuf> {
    static CACHE: Mutex<Option<(Instant, Option<PathBuf>)>> = Mutex::new(None);
    let mut cache = CACHE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some((checked, path)) = cache.as_ref() {
        if checked.elapsed() < Duration::from_secs(5) {
            return path.clone();
        }
    }
    let path = locate_ffmpeg();
    *cache = Some((Instant::now(), path.clone()));
    path
}

fn locate_ffmpeg() -> Option<PathBuf> {
    crate::readiness::tool_directories()
        .into_iter()
        .map(|dir| dir.join("ffmpeg.exe"))
        .find(|path| path.is_file())
        .or_else(|| which("ffmpeg"))
        .or_else(|| {
            [
                r"C:\ffmpeg\bin\ffmpeg.exe",
                r"C:\Program Files\ffmpeg\bin\ffmpeg.exe",
                r"C:\ProgramData\chocolatey\bin\ffmpeg.exe",
            ]
            .into_iter()
            .map(PathBuf::from)
            .find(|p| p.is_file())
        })
}

fn which(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
        let exe = dir.join(format!("{name}.exe"));
        if exe.is_file() {
            return Some(exe);
        }
    }
    None
}

fn pick_hw_encoder(prefer_hardware: bool) -> Result<&'static str, String> {
    #[cfg(windows)]
    {
        let encoders = super::capture_windows::detect_encoders();
        for enc in &encoders {
            let codec = match enc.id.as_str() {
                "amf" => "h264_amf",
                "nvenc" => "h264_nvenc",
                "qsv" => "h264_qsv",
                _ => continue,
            };
            return Ok(codec);
        }
        if prefer_hardware {
            return Err(
                "No hardware encoder detected (AMF/NVENC/QSV). Enable software encode explicitly or install GPU drivers."
                    .into(),
            );
        }
    }
    #[cfg(not(windows))]
    {
        let _ = prefer_hardware;
    }
    if prefer_hardware {
        return Err("Hardware encoding required but unavailable on this platform.".into());
    }
    Ok("libx264")
}

pub struct FfmpegCaptureBackend {
    health: CaptureHealth,
    ffmpeg: Option<PathBuf>,
    #[cfg(windows)]
    ddagrab: Option<bool>,
    child: Option<Child>,
    ring_dir: Option<PathBuf>,
    segment_secs: u32,
    wrap: u32,
    clip_start: Option<Stamp>,
}

impl Default for FfmpegCaptureBackend {
    fn default() -> Self {
        let ffmpeg = find_ffmpeg();
        Self {
            health: CaptureHealth {
                rolling: false,
                encoder: None,
                dropped_frames: 0,
                last_error: if ffmpeg.is_none() {
                    Some("FFmpeg not found on PATH".into())
                } else {
                    None
                },
                capture_latency_ms: None,
            },
            ffmpeg,
            #[cfg(windows)]
            ddagrab: None,
            child: None,
            ring_dir: None,
            segment_secs: 2,
            wrap: 35,
            clip_start: None,
        }
    }
}

#[cfg(any(windows, test))]
fn filters_include_ddagrab(output: &str) -> bool {
    output
        .lines()
        .any(|line| line.split_whitespace().nth(1) == Some("ddagrab"))
}

#[cfg(windows)]
fn probe_ddagrab(ffmpeg: &Path) -> bool {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    Command::new(ffmpeg)
        .creation_flags(CREATE_NO_WINDOW)
        .args(["-hide_banner", "-filters"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()
        .is_some_and(|out| {
            out.status.success() && filters_include_ddagrab(&String::from_utf8_lossy(&out.stdout))
        })
}

/// Prefer DXGI Desktop Duplication (`ddagrab`) over `gdigrab` to avoid GDI BitBlt CPU overhead
/// and exclusive-fullscreen flicker, falling back to `gdigrab` on older FFmpeg builds.
#[cfg(any(windows, test))]
fn build_capture_args(
    use_ddagrab: bool,
    encoder: &str,
    fps: &str,
    bitrate: &str,
    seg: &str,
    wrap: &str,
    pattern: &str,
) -> Vec<String> {
    let mut args: Vec<String> = ["-hide_banner", "-loglevel", "error", "-nostdin", "-y"]
        .into_iter()
        .map(String::from)
        .collect();
    if use_ddagrab {
        args.extend([
            "-init_hw_device".into(),
            "d3d11va".into(),
            "-filter_complex".into(),
            format!("ddagrab=framerate={fps}:draw_mouse=0,hwdownload,format=bgra,format=yuv420p"),
        ]);
    } else {
        args.extend([
            "-f".into(),
            "gdigrab".into(),
            "-framerate".into(),
            fps.into(),
            "-draw_mouse".into(),
            "0".into(),
            "-i".into(),
            "desktop".into(),
            "-pix_fmt".into(),
            "yuv420p".into(),
        ]);
    }
    args.extend([
        "-an".into(),
        "-c:v".into(),
        encoder.into(),
        "-b:v".into(),
        bitrate.into(),
        "-g".into(),
        fps.into(),
        "-f".into(),
        "segment".into(),
        "-segment_time".into(),
        seg.into(),
        "-segment_wrap".into(),
        wrap.into(),
        "-reset_timestamps".into(),
        "1".into(),
        pattern.into(),
    ]);
    args
}

impl FfmpegCaptureBackend {
    pub fn available() -> bool {
        find_ffmpeg().is_some()
    }

    fn stop_child(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.health.rolling = false;
    }

    fn list_segments(&self) -> Vec<PathBuf> {
        let Some(dir) = &self.ring_dir else {
            return Vec::new();
        };
        let mut files: Vec<_> = fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("mp4"))
            })
            .filter(|p| fs::metadata(p).map(|m| m.len() > 1_024).unwrap_or(false))
            .collect();
        files.sort();
        // Drop the newest segment while rolling — it may still be open for write.
        if self.health.rolling && files.len() > 1 {
            files.pop();
        }
        files
    }
}

impl CaptureBackend for FfmpegCaptureBackend {
    fn name(&self) -> &'static str {
        "ffmpeg-segments"
    }

    fn start_rolling(&mut self, settings: &VideoSettings) -> Result<(), String> {
        self.stop_child();
        let ffmpeg = self.ffmpeg.clone().or_else(find_ffmpeg).ok_or_else(|| {
            "FFmpeg not found. Install FFmpeg and ensure it is on PATH.".to_string()
        })?;
        self.ffmpeg = Some(ffmpeg.clone());
        let encoder = pick_hw_encoder(settings.hardware_encode)?;
        self.health.encoder = Some(encoder.into());

        let ring = settings.storage_dir.join("capture-ring");
        let _ = fs::remove_dir_all(&ring);
        fs::create_dir_all(&ring).map_err(|e| e.to_string())?;
        self.ring_dir = Some(ring.clone());
        self.segment_secs = 2;
        self.wrap = (settings.buffer_secs / self.segment_secs).max(15) + 5;

        let pattern = ring.join("seg_%03d.mp4");
        let pattern_s = pattern.to_string_lossy().into_owned();
        // Keep capture light — exclusive-fullscreen titles may still flicker; Stop is in the Live UI.
        let fps = settings.fps.clamp(1, 30).to_string();
        let bitrate = format!("{}k", settings.bitrate_kbps.min(8_000));
        let seg = self.segment_secs.to_string();
        let wrap = self.wrap.to_string();
        let mut cmd = Command::new(&ffmpeg);
        cmd.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
            let use_ddagrab = *self.ddagrab.get_or_insert_with(|| probe_ddagrab(&ffmpeg));
            cmd.args(build_capture_args(
                use_ddagrab,
                encoder,
                &fps,
                &bitrate,
                &seg,
                &wrap,
                &pattern_s,
            ));
        }
        #[cfg(not(windows))]
        {
            let _ = (&pattern_s, encoder, settings, fps, bitrate, seg, wrap);
            return Err("FFmpeg desktop capture is Windows-first for now.".into());
        }

        #[cfg(windows)]
        {
            let child = cmd
                .spawn()
                .map_err(|e| format!("Failed to start FFmpeg: {e}"))?;
            self.child = Some(child);
            self.health.rolling = true;
            self.health.last_error = None;
            Ok(())
        }
    }

    fn stop_rolling(&mut self) -> Result<(), String> {
        self.stop_child();
        Ok(())
    }

    fn save_clip(&mut self, pre: Duration, post: Duration, dest: &Path) -> Result<PathBuf, String> {
        let ffmpeg = self
            .ffmpeg
            .clone()
            .or_else(find_ffmpeg)
            .ok_or_else(|| "FFmpeg not found".to_string())?;
        if !self.health.rolling && self.list_segments().is_empty() {
            return Err("Rolling capture is not running; no video buffer available".into());
        }
        let segments = self.list_segments();
        if segments.is_empty() {
            return Err("No capture segments available yet".into());
        }
        let need =
            ((pre.as_secs() + post.as_secs()) / u64::from(self.segment_secs.max(1)) + 2) as usize;
        let take = segments.len().min(need.max(3));
        let chosen = &segments[segments.len() - take..];

        fs::create_dir_all(dest).map_err(|e| e.to_string())?;
        let list = dest.join("concat.txt");
        let list_s = list.to_string_lossy().into_owned();
        let out = dest.join("gameplay.mp4");
        let out_s = out.to_string_lossy().into_owned();
        let mut body = String::new();
        for path in chosen {
            // ffmpeg concat demuxer needs escaped single quotes on Windows paths.
            let p = path
                .display()
                .to_string()
                .replace('\\', "/")
                .replace('\'', "'\\''");
            body.push_str(&format!("file '{p}'\n"));
        }
        fs::write(&list, body).map_err(|e| e.to_string())?;
        // Never pipe stderr without reading it — a full pipe deadlocks the UI thread.
        let mut cmd = Command::new(&ffmpeg);
        cmd.args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-f",
            "concat",
            "-safe",
            "0",
            "-i",
            &list_s,
            "-c",
            "copy",
            &out_s,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("FFmpeg concat failed: {e}"))?;
        let deadline = std::time::Instant::now() + Duration::from_secs(8);
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if std::time::Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(50));
                }
                Ok(None) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = fs::remove_file(&list);
                    return Err("FFmpeg concat timed out".into());
                }
                Err(e) => {
                    let _ = fs::remove_file(&list);
                    return Err(format!("FFmpeg concat failed: {e}"));
                }
            }
        };
        if !status.success() || !out.is_file() {
            let _ = fs::remove_file(&list);
            return Err("FFmpeg could not assemble the replay clip".into());
        }
        let _ = fs::remove_file(list);
        // Segment files are closed when their mtime stops moving, so the first segment's
        // mtime minus its length approximates when the clip's video begins.
        self.clip_start = chosen
            .first()
            .and_then(|path| fs::metadata(path).ok()?.modified().ok())
            .map(|modified| {
                DateTime::<Local>::from(modified).fixed_offset()
                    - chrono::Duration::seconds(i64::from(self.segment_secs))
            });
        Ok(out)
    }

    fn health(&self) -> CaptureHealth {
        self.health.clone()
    }

    fn last_clip_start(&self) -> Option<Stamp> {
        self.clip_start
    }

    fn encoder_available(&self) -> bool {
        find_ffmpeg().is_some() && pick_hw_encoder(true).is_ok()
    }
}

impl Drop for FfmpegCaptureBackend {
    fn drop(&mut self) {
        self.stop_child();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn find_ffmpeg_does_not_panic() {
        let _ = find_ffmpeg();
    }

    #[test]
    fn detects_ddagrab_filter_in_ffmpeg_output() {
        let sample = "Filters:\n ... ddagrab           |->V       Grab Windows Desktop images using Desktop Duplication API\n";
        assert!(filters_include_ddagrab(sample));
        assert!(!filters_include_ddagrab(" ... gdigrab           |->V\n"));
    }

    #[test]
    fn capture_args_prefer_ddagrab_and_fall_back_to_gdigrab() {
        let dda = build_capture_args(true, "h264_nvenc", "30", "6000k", "2", "35", "seg_%03d.mp4");
        assert!(dda.iter().any(|arg| arg.contains("ddagrab=framerate=30")));
        assert!(!dda.iter().any(|arg| arg == "gdigrab"));
        assert!(dda.windows(2).any(|w| w == ["-c:v", "h264_nvenc"]));

        let gdi = build_capture_args(false, "h264_amf", "30", "6000k", "2", "35", "seg_%03d.mp4");
        assert!(gdi.windows(2).any(|w| w == ["-f", "gdigrab"]));
        assert!(!gdi.iter().any(|arg| arg.contains("ddagrab")));
    }
}
