//! Lag replay bookmarks, telemetry buffers, and gameplay capture interface.

use super::types::{Incident, Stamp};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TelemetrySample {
    pub t_mono_ms: u64,
    pub wall: Stamp,
    pub game_latency_ms: Option<f64>,
    pub game_loss_pct: Option<f64>,
    pub server_latency_ms: Option<f64>,
    pub server_loss_pct: Option<f64>,
    pub router_latency_ms: Option<f64>,
    pub public_latency_ms: Option<f64>,
    pub jitter_ms: Option<f64>,
    pub download_mbps: Option<f64>,
    pub upload_mbps: Option<f64>,
    #[serde(default)]
    pub bandwidth_adapter: Option<String>,
    #[serde(default)]
    pub bandwidth_processes: Vec<super::bandwidth::ProcessBandwidth>,
    pub fps: Option<f64>,
    pub frame_time_ms: Option<f64>,
    #[serde(default)]
    pub frame_source: Option<String>,
    #[serde(default)]
    pub frame_time_max_ms: Option<f64>,
    #[serde(default)]
    pub frame_time_p95_ms: Option<f64>,
    #[serde(default)]
    pub low_1pct_fps: Option<f64>,
    pub cpu_pct: Option<f64>,
    pub gpu_pct: Option<f64>,
    pub vram_pressure_pct: Option<f64>,
    pub ram_used_pct: Option<f64>,
    pub incident_id: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum OverlayPreset {
    #[default]
    Minimal,
    Network,
    System,
    Full,
}

impl OverlayPreset {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Minimal => "minimal",
            Self::Network => "network",
            Self::System => "system",
            Self::Full => "full",
        }
    }
}

/// Supported global replay bookmark hotkeys (Windows virtual-key codes).
pub const HOTKEY_OPTIONS: &[&str] = &[
    "F6",
    "F7",
    "F8",
    "F9",
    "F10",
    "F11",
    "F12",
    "Pause",
    "ScrollLock",
    "Disabled",
];

pub fn normalize_hotkey(raw: &str) -> Option<&'static str> {
    let trimmed = raw.trim();
    HOTKEY_OPTIONS
        .iter()
        .copied()
        .find(|option| option.eq_ignore_ascii_case(trimmed))
}

/// Windows virtual-key code for a configured hotkey, or `None` when disabled/unknown.
#[cfg(any(windows, test))]
pub fn parse_hotkey_vk(raw: &str) -> Option<i32> {
    match normalize_hotkey(raw)? {
        "F6" => Some(0x75),
        "F7" => Some(0x76),
        "F8" => Some(0x77),
        "F9" => Some(0x78),
        "F10" => Some(0x79),
        "F11" => Some(0x7A),
        "F12" => Some(0x7B),
        "Pause" => Some(0x13),
        "ScrollLock" => Some(0x91),
        _ => None,
    }
}

pub fn hotkey_conflict_note(raw: &str) -> Option<&'static str> {
    match normalize_hotkey(raw)? {
        "F9" => Some("F9 is often used by GeForce Experience / ShadowPlay or OBS."),
        "F10" => Some("F10 is used by some overlays and in-game menus."),
        "F11" => Some("F11 often toggles fullscreen in games and browsers."),
        "F12" => Some("F12 is Steam's default screenshot key."),
        "Disabled" => Some("Global hotkey is off. You can still use Save Replay on Live."),
        _ => None,
    }
}

pub fn load_hotkey(workspace: Option<&Path>) -> String {
    workspace
        .and_then(|root| {
            std::fs::read_to_string(root.join("work").join("packetboss-replay-hotkey.txt")).ok()
        })
        .and_then(|raw| normalize_hotkey(&raw))
        .unwrap_or("F8")
        .to_owned()
}

#[derive(Clone, Debug)]
pub struct ReplayConfig {
    pub pre_event: Duration,
    pub post_event: Duration,
    pub buffer: Duration,
    pub hotkey: String,
    pub auto_record_incidents: bool,
    pub video_enabled: bool,
    pub overlay_preset: OverlayPreset,
    /// Also auto-clip Warning-severity diagnosed incidents (not only Impact).
    pub auto_record_warnings: bool,
}

impl Default for ReplayConfig {
    fn default() -> Self {
        Self {
            pre_event: Duration::from_secs(30),
            post_event: Duration::from_secs(15),
            buffer: Duration::from_secs(60),
            hotkey: "F8".into(),
            auto_record_incidents: true,
            video_enabled: false,
            overlay_preset: OverlayPreset::Network,
            auto_record_warnings: true,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReplayClipMeta {
    pub id: String,
    pub session_id: Option<String>,
    pub incident_id: Option<String>,
    pub game: Option<String>,
    pub endpoint: Option<String>,
    pub region: Option<String>,
    pub created: Stamp,
    pub duration_secs: f64,
    pub severity: String,
    pub classification: String,
    pub peak_latency_ms: Option<f64>,
    pub peak_loss_pct: Option<f64>,
    pub protected: bool,
    pub has_video: bool,
    pub bytes: u64,
    pub path: String,
    #[serde(default)]
    pub overlay_preset: OverlayPreset,
    #[serde(default)]
    pub video_url: Option<String>,
    /// Wall-clock start of `gameplay.mp4`, estimated from segment timestamps (about ±2 s).
    #[serde(default)]
    pub video_start: Option<Stamp>,
    /// Seconds from `video_start` to the bookmark moment.
    #[serde(default)]
    pub bookmark_offset_secs: Option<f64>,
    /// Telemetry includes the configured post-event window.
    #[serde(default)]
    pub post_event_complete: bool,
    /// Gameplay video includes the configured post-event window.
    #[serde(default)]
    pub video_post_complete: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReplayBundle {
    pub meta: ReplayClipMeta,
    pub telemetry: Vec<TelemetrySample>,
    pub incident: Option<Incident>,
}

#[derive(Default)]
pub struct TelemetryRing {
    samples: VecDeque<TelemetrySample>,
    capacity_ms: u64,
    mono_origin: Option<std::time::Instant>,
}

impl TelemetryRing {
    pub fn new(capacity: Duration) -> Self {
        Self {
            samples: VecDeque::new(),
            capacity_ms: capacity.as_millis().max(1) as u64,
            mono_origin: None,
        }
    }

    pub fn push(&mut self, mut sample: TelemetrySample) {
        let origin = *self.mono_origin.get_or_insert_with(std::time::Instant::now);
        sample.t_mono_ms = origin.elapsed().as_millis() as u64;
        self.samples.push_back(sample);
        let cutoff = self
            .samples
            .back()
            .map(|s| s.t_mono_ms.saturating_sub(self.capacity_ms))
            .unwrap_or(0);
        while self.samples.front().is_some_and(|s| s.t_mono_ms < cutoff) {
            self.samples.pop_front();
        }
    }

    pub fn slice_around(
        &self,
        center_mono_ms: u64,
        pre: Duration,
        post: Duration,
    ) -> Vec<TelemetrySample> {
        let start = center_mono_ms.saturating_sub(pre.as_millis() as u64);
        let end = center_mono_ms.saturating_add(post.as_millis() as u64);
        self.samples
            .iter()
            .filter(|s| (start..=end).contains(&s.t_mono_ms))
            .cloned()
            .collect()
    }

    pub fn latest_mono_ms(&self) -> Option<u64> {
        self.samples.back().map(|s| s.t_mono_ms)
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.samples.len()
    }
}

/// Common interface for gameplay capture backends.
pub trait CaptureBackend: Send {
    fn name(&self) -> &'static str;
    fn start_rolling(&mut self, settings: &VideoSettings) -> Result<(), String>;
    fn stop_rolling(&mut self) -> Result<(), String>;
    fn save_clip(&mut self, pre: Duration, post: Duration, dest: &Path) -> Result<PathBuf, String>;
    fn health(&self) -> CaptureHealth;
    fn encoder_available(&self) -> bool;
    /// Estimated wall-clock start of the most recently saved clip, when known.
    fn last_clip_start(&self) -> Option<Stamp> {
        None
    }
}

/// Bookmark waiting for its post-event window before telemetry and video are finalized.
struct PendingFinalize {
    id: String,
    dir: PathBuf,
    workspace: PathBuf,
    bookmark_mono: u64,
    bookmark_wall: Stamp,
    due: Stamp,
    incident: Incident,
}

/// Segments are about 2 s; wait this long past the post window so the newest segment is closed.
const POST_EVENT_SEGMENT_MARGIN_SECS: i64 = 3;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct VideoSettings {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub bitrate_kbps: u32,
    pub buffer_secs: u32,
    pub hardware_encode: bool,
    pub game_audio: bool,
    pub microphone: bool,
    pub storage_dir: PathBuf,
    pub storage_limit_gb: f64,
}

impl Default for VideoSettings {
    fn default() -> Self {
        Self {
            width: 1920,
            height: 1080,
            fps: 60,
            bitrate_kbps: 15_000,
            buffer_secs: 60,
            hardware_encode: true,
            game_audio: true,
            microphone: false,
            storage_dir: PathBuf::from("replays"),
            storage_limit_gb: 20.0,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct CaptureHealth {
    pub rolling: bool,
    pub encoder: Option<String>,
    pub dropped_frames: u64,
    pub last_error: Option<String>,
    pub capture_latency_ms: Option<f64>,
}

/// Placeholder backend until native WGC/MF lands. Never pretends to record.
#[derive(Default)]
pub struct NullCaptureBackend {
    health: CaptureHealth,
}

impl CaptureBackend for NullCaptureBackend {
    fn name(&self) -> &'static str {
        "null"
    }

    fn start_rolling(&mut self, _settings: &VideoSettings) -> Result<(), String> {
        self.health.rolling = false;
        self.health.last_error = Some(if super::ffmpeg_capture::find_ffmpeg().is_none() {
            "FFmpeg is not installed (or not on PATH). Install FFmpeg, then restart PacketBoss."
                .into()
        } else {
            "Gameplay capture backend unavailable.".into()
        });
        Err(self.health.last_error.clone().unwrap())
    }

    fn stop_rolling(&mut self) -> Result<(), String> {
        self.health.rolling = false;
        Ok(())
    }

    fn save_clip(
        &mut self,
        _pre: Duration,
        _post: Duration,
        _dest: &Path,
    ) -> Result<PathBuf, String> {
        Err("No capture backend available".into())
    }

    fn health(&self) -> CaptureHealth {
        self.health.clone()
    }

    fn encoder_available(&self) -> bool {
        false
    }
}

pub struct ReplayController {
    pub config: ReplayConfig,
    pub video: VideoSettings,
    pub ring: TelemetryRing,
    pub clips: Vec<ReplayClipMeta>,
    pub last_auto_clip: Option<Stamp>,
    /// User pressed Stop on Live — don't auto-restart until match ends or they resume.
    pub user_paused_capture: bool,
    /// Manual test run outside a live match (Settings/Live "Test capture").
    pub test_capture: bool,
    pending: Vec<PendingFinalize>,
    capture: Box<dyn CaptureBackend>,
}

impl Default for ReplayController {
    fn default() -> Self {
        Self {
            config: ReplayConfig::default(),
            video: VideoSettings::default(),
            ring: TelemetryRing::default(),
            clips: Vec::new(),
            last_auto_clip: None,
            user_paused_capture: false,
            test_capture: false,
            pending: Vec::new(),
            capture: Box::new(NullCaptureBackend::default()),
        }
    }
}

impl ReplayController {
    pub fn new(config: ReplayConfig) -> Self {
        let ring = TelemetryRing::new(config.buffer);
        let capture: Box<dyn CaptureBackend> =
            if super::ffmpeg_capture::FfmpegCaptureBackend::available() {
                Box::new(super::ffmpeg_capture::FfmpegCaptureBackend::default())
            } else {
                Box::new(NullCaptureBackend::default())
            };
        Self {
            config,
            ring,
            capture,
            ..Self::default()
        }
    }

    pub fn ensure_backend(&mut self) {
        if self.capture.name() == "null" && super::ffmpeg_capture::FfmpegCaptureBackend::available()
        {
            self.capture = Box::new(super::ffmpeg_capture::FfmpegCaptureBackend::default());
        }
    }

    /// Start/stop rolling desktop capture when match/test state or video preference changes.
    pub fn sync_capture(&mut self, match_active: bool, workspace: &Path) {
        self.ensure_backend();
        self.video.storage_dir = workspace.join("replays");
        self.video.buffer_secs = self.config.buffer.as_secs().max(30) as u32;
        if !self.config.video_enabled {
            self.test_capture = false;
            self.user_paused_capture = false;
        }
        if !match_active && !self.test_capture {
            self.user_paused_capture = false;
        }
        let want = self.config.video_enabled
            && (match_active || self.test_capture)
            && self.encoder_available()
            && !self.user_paused_capture;
        let rolling = self.capture.health().rolling;
        if want && !rolling {
            if let Err(error) = self.capture.start_rolling(&self.video) {
                // Health already records last_error; avoid spamming UI every tick.
                let _ = error;
            }
        } else if !want && rolling {
            let _ = self.capture.stop_rolling();
        }
    }

    pub fn start_test_capture(&mut self, workspace: &Path) -> Result<(), String> {
        if !self.config.video_enabled {
            return Err("Enable gameplay video capture in Settings first".into());
        }
        if super::ffmpeg_capture::find_ffmpeg().is_none() {
            return Err(
                "FFmpeg is not installed (or not on PATH). Install FFmpeg, then restart PacketBoss."
                    .into(),
            );
        }
        self.ensure_backend();
        if !self.encoder_available() {
            return Err(self.capture_health().last_error.unwrap_or_else(|| {
                "No hardware encoder detected (AMF/NVENC/QSV). Update GPU drivers or pick a machine with hardware encode."
                    .into()
            }));
        }
        self.test_capture = true;
        self.user_paused_capture = false;
        self.sync_capture(false, workspace);
        if self.capture.health().rolling {
            Ok(())
        } else {
            Err(self
                .capture
                .health()
                .last_error
                .unwrap_or_else(|| "FFmpeg capture did not start".into()))
        }
    }

    pub fn stop_capture_user(&mut self) {
        self.user_paused_capture = true;
        let _ = self.capture.stop_rolling();
    }

    pub fn resume_capture_user(&mut self, match_active: bool, workspace: &Path) {
        self.user_paused_capture = false;
        if !match_active {
            self.test_capture = true;
        }
        self.sync_capture(match_active, workspace);
    }

    pub fn end_test_capture(&mut self) {
        self.test_capture = false;
        self.user_paused_capture = false;
        let _ = self.capture.stop_rolling();
    }

    pub fn capture_rolling(&self) -> bool {
        self.capture.health().rolling
    }

    pub fn load_index(workspace: &Path) -> Vec<ReplayClipMeta> {
        std::fs::read(workspace.join("work/packetboss-replays.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    pub fn save_index(&self, workspace: &Path) -> Result<(), String> {
        let work = workspace.join("work");
        std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
        let pending = work.join("packetboss-replays.tmp");
        let file = work.join("packetboss-replays.json");
        let data = serde_json::to_vec_pretty(&self.clips).map_err(|e| e.to_string())?;
        std::fs::write(&pending, data).map_err(|e| e.to_string())?;
        std::fs::rename(pending, file).map_err(|e| e.to_string())
    }

    pub fn recording_ready(&self) -> bool {
        self.config.video_enabled && self.encoder_available()
    }

    pub fn encoder_available(&self) -> bool {
        // Hardware alone is not enough — rolling capture needs FFmpeg on PATH.
        if !super::ffmpeg_capture::FfmpegCaptureBackend::available() {
            return false;
        }
        #[cfg(windows)]
        {
            if super::capture_windows::detect_encoders()
                .into_iter()
                .any(|e| e.hardware)
            {
                return true;
            }
        }
        self.capture.encoder_available()
    }

    pub fn ffmpeg_installed(&self) -> bool {
        super::ffmpeg_capture::FfmpegCaptureBackend::available()
    }

    pub fn capture_health(&self) -> CaptureHealth {
        let health = self.capture.health();
        #[cfg(windows)]
        let health = {
            let mut health = health;
            if health.encoder.is_none() {
                health.encoder = super::capture_windows::detect_encoders()
                    .into_iter()
                    .next()
                    .map(|e| e.label);
            }
            health
        };
        health
    }

    pub fn push_sample(&mut self, sample: TelemetrySample) {
        self.ring.push(sample);
    }

    pub fn bookmark(
        &mut self,
        now: Stamp,
        incident: &Incident,
        workspace: &Path,
    ) -> Result<ReplayBundle, String> {
        let mono = self.ring.latest_mono_ms().unwrap_or(0);
        let telemetry = self
            .ring
            .slice_around(mono, self.config.pre_event, Duration::from_secs(0));
        // Save the pre-event buffer now so a bookmark exists even if the app closes early.
        // `finish_pending` later rewrites telemetry and video with the post-event window.

        let id = format!("replay-{}", now.format("%Y%m%d-%H%M%S-%3f"));
        let dir = workspace
            .join("replays")
            .join(incident.session_id.as_deref().unwrap_or("manual"))
            .join(&id);
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;

        // Write telemetry first so Save Replay always produces a bookmark even if
        // video assembly fails or times out.
        let mut meta = ReplayClipMeta {
            id: id.clone(),
            session_id: incident.session_id.clone(),
            incident_id: Some(incident.id.clone()),
            game: incident.game.clone(),
            endpoint: incident.endpoint.clone(),
            region: None,
            created: now,
            duration_secs: self.config.pre_event.as_secs_f64()
                + self.config.post_event.as_secs_f64(),
            severity: incident.severity.as_str().into(),
            classification: incident.classification.as_str().into(),
            peak_latency_ms: incident
                .peaks
                .game_latency_ms
                .or(incident.peaks.server_latency_ms),
            peak_loss_pct: incident.peaks.game_loss_pct,
            protected: false,
            has_video: false,
            bytes: 0,
            path: dir.display().to_string(),
            overlay_preset: self.config.overlay_preset,
            video_url: None,
            video_start: None,
            bookmark_offset_secs: None,
            post_event_complete: self.config.post_event.is_zero(),
            video_post_complete: false,
        };

        let bundle = ReplayBundle {
            meta: meta.clone(),
            telemetry,
            incident: Some(incident.clone()),
        };
        write_bundle(&dir, &bundle)?;
        self.clips.insert(0, meta.clone());
        let _ = self.save_index(workspace);

        if self.config.video_enabled && self.capture.health().rolling {
            if let Ok(path) =
                self.capture
                    .save_clip(self.config.pre_event, Duration::from_secs(0), &dir)
            {
                let bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
                if bytes > 0 {
                    meta.has_video = true;
                    meta.bytes = bytes;
                    meta.video_url = Some(format!("/api/replay/{id}/gameplay.mp4"));
                    meta.video_post_complete = self.config.post_event.is_zero();
                    self.apply_video_anchor(&mut meta, now);
                    if let Some(slot) = self.clips.iter_mut().find(|c| c.id == id) {
                        *slot = meta.clone();
                    }
                    let _ = write_bundle(
                        &dir,
                        &ReplayBundle {
                            meta: meta.clone(),
                            telemetry: bundle.telemetry.clone(),
                            incident: bundle.incident.clone(),
                        },
                    );
                    let _ = self.save_index(workspace);
                }
            }
        }

        if !self.config.post_event.is_zero() {
            self.pending.push(PendingFinalize {
                id,
                dir,
                workspace: workspace.to_path_buf(),
                bookmark_mono: mono,
                bookmark_wall: now,
                due: now
                    + chrono::Duration::from_std(self.config.post_event).unwrap_or_default()
                    + chrono::Duration::seconds(POST_EVENT_SEGMENT_MARGIN_SECS),
                incident: incident.clone(),
            });
        }

        Ok(ReplayBundle {
            meta,
            telemetry: bundle.telemetry,
            incident: bundle.incident,
        })
    }

    fn apply_video_anchor(&self, meta: &mut ReplayClipMeta, bookmark: Stamp) {
        if let Some(start) = self.capture.last_clip_start() {
            meta.video_start = Some(start);
            let offset = (bookmark - start).num_milliseconds() as f64 / 1000.0;
            meta.bookmark_offset_secs = Some(offset.max(0.0));
        }
    }

    /// Finalize bookmarks whose post-event window has elapsed. Returns non-fatal errors.
    pub fn finish_pending(&mut self, now: Stamp) -> Vec<String> {
        let (due, waiting): (Vec<_>, Vec<_>) = std::mem::take(&mut self.pending)
            .into_iter()
            .partition(|item| now >= item.due);
        self.pending = waiting;
        due.into_iter()
            .filter_map(|item| self.finalize(item).err())
            .collect()
    }

    fn finalize(&mut self, item: PendingFinalize) -> Result<(), String> {
        let pre = self.config.pre_event;
        let post = self.config.post_event;
        let Some(mut meta) = self.clips.iter().find(|c| c.id == item.id).cloned() else {
            return Ok(());
        };
        let telemetry = self.ring.slice_around(item.bookmark_mono, pre, post);

        if self.config.video_enabled && self.capture.health().rolling {
            if let Ok(path) = self.capture.save_clip(pre, post, &item.dir) {
                let bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
                if bytes > 0 {
                    meta.has_video = true;
                    meta.bytes = bytes;
                    meta.video_url = Some(format!("/api/replay/{}/gameplay.mp4", item.id));
                    meta.video_post_complete = true;
                    self.apply_video_anchor(&mut meta, item.bookmark_wall);
                }
            }
        }
        meta.post_event_complete = true;

        write_bundle(
            &item.dir,
            &ReplayBundle {
                meta: meta.clone(),
                telemetry,
                incident: Some(item.incident),
            },
        )?;
        if let Some(slot) = self.clips.iter_mut().find(|c| c.id == item.id) {
            *slot = meta;
        }
        self.save_index(&item.workspace)
    }

    pub fn maybe_auto_clip(
        &mut self,
        now: Stamp,
        incident: &Incident,
        workspace: &Path,
    ) -> Option<Result<ReplayBundle, String>> {
        if !self.config.auto_record_incidents || !incident.active {
            return None;
        }
        let severity_ok = match incident.severity {
            super::types::IncidentSeverity::Impact => true,
            super::types::IncidentSeverity::Warning => self.config.auto_record_warnings,
            _ => false,
        };
        // Extra signal: high game loss or sharp latency even if severity enum is soft.
        let loss_spike = incident.peaks.game_loss_pct.unwrap_or(0.0) >= 3.0;
        let latency_spike = incident
            .peaks
            .game_latency_ms
            .or(incident.peaks.server_latency_ms)
            .unwrap_or(0.0)
            >= 120.0;
        if !severity_ok && !(loss_spike || latency_spike) {
            return None;
        }
        if self
            .last_auto_clip
            .is_some_and(|t| (now - t).num_seconds() < 20)
        {
            return None;
        }
        self.last_auto_clip = Some(now);
        Some(self.bookmark(now, incident, workspace))
    }

    pub fn clips_for_session(&self, stamp: &str) -> Vec<&ReplayClipMeta> {
        self.clips
            .iter()
            .filter(|clip| clip_belongs_to_session(clip, stamp))
            .collect()
    }
}

pub fn clip_belongs_to_session(clip: &ReplayClipMeta, stamp: &str) -> bool {
    if clip.session_id.as_deref() == Some(stamp) {
        return true;
    }
    let normalized = clip.path.replace('\\', "/");
    normalized.contains(&format!("/{stamp}/")) || normalized.ends_with(&format!("/{stamp}"))
}

fn write_bundle(dir: &Path, bundle: &ReplayBundle) -> Result<(), String> {
    let telemetry = serde_json::to_vec_pretty(&bundle.telemetry).map_err(|e| e.to_string())?;
    let metadata = serde_json::to_vec_pretty(&bundle.meta).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("telemetry.json"), telemetry).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("metadata.json"), metadata).map_err(|e| e.to_string())?;
    if let Some(incident) = &bundle.incident {
        let data = serde_json::to_vec_pretty(incident).map_err(|e| e.to_string())?;
        std::fs::write(dir.join("incident.json"), data).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hotkey_mapping_and_conflict_notes() {
        assert_eq!(normalize_hotkey("f8"), Some("F8"));
        assert_eq!(normalize_hotkey(" scrolllock "), Some("ScrollLock"));
        assert_eq!(normalize_hotkey("Disabled"), Some("Disabled"));
        assert_eq!(normalize_hotkey("Alt+F4"), None);

        assert_eq!(parse_hotkey_vk("F8"), Some(0x77));
        assert_eq!(parse_hotkey_vk("F12"), Some(0x7B));
        assert_eq!(parse_hotkey_vk("Pause"), Some(0x13));
        assert_eq!(parse_hotkey_vk("Disabled"), None);

        assert!(hotkey_conflict_note("F12").is_some());
        assert!(hotkey_conflict_note("F11").is_some());
        assert!(hotkey_conflict_note("Disabled").is_some());
        assert!(hotkey_conflict_note("F8").is_none());
    }
    use crate::intelligence::types::{
        Classification, Confidence, IncidentSeverity, PeakMeasurements,
    };
    use chrono::TimeZone;

    fn stamp() -> Stamp {
        chrono::FixedOffset::east_opt(-6 * 3600)
            .unwrap()
            .with_ymd_and_hms(2026, 3, 12, 12, 0, 0)
            .unwrap()
    }

    #[test]
    fn ring_bounds_memory() {
        let mut ring = TelemetryRing::new(Duration::from_millis(80));
        for i in 0..40 {
            ring.push(TelemetrySample {
                t_mono_ms: 0,
                wall: stamp() + chrono::Duration::milliseconds(i * 100),
                game_latency_ms: Some(i as f64),
                game_loss_pct: None,
                server_latency_ms: None,
                server_loss_pct: None,
                router_latency_ms: None,
                public_latency_ms: None,
                jitter_ms: None,
                download_mbps: None,
                upload_mbps: None,
                bandwidth_adapter: None,
                bandwidth_processes: Vec::new(),
                fps: None,
                frame_time_ms: None,
                frame_source: None,
                frame_time_max_ms: None,
                frame_time_p95_ms: None,
                low_1pct_fps: None,
                cpu_pct: None,
                gpu_pct: None,
                vram_pressure_pct: None,
                ram_used_pct: None,
                incident_id: None,
            });
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(ring.len() < 40);
        assert!(ring.len() > 0);
    }

    #[test]
    fn null_backend_does_not_fabricate_video() {
        let mut backend = NullCaptureBackend::default();
        assert!(!backend.encoder_available());
        assert!(backend.start_rolling(&VideoSettings::default()).is_err());
    }

    #[test]
    fn bookmark_writes_telemetry_without_video() {
        let dir =
            std::env::temp_dir().join(format!("packetboss-replay-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut ctrl = ReplayController::new(ReplayConfig::default());
        for i in 0..10 {
            ctrl.push_sample(TelemetrySample {
                t_mono_ms: 0,
                wall: stamp(),
                game_latency_ms: Some(40.0 + i as f64),
                game_loss_pct: Some(if i > 7 { 12.0 } else { 0.0 }),
                server_latency_ms: Some(35.0),
                server_loss_pct: Some(0.0),
                router_latency_ms: Some(2.0),
                public_latency_ms: Some(18.0),
                jitter_ms: Some(2.0),
                download_mbps: None,
                upload_mbps: None,
                bandwidth_adapter: None,
                bandwidth_processes: Vec::new(),
                fps: None,
                frame_time_ms: None,
                frame_source: None,
                frame_time_max_ms: None,
                frame_time_p95_ms: None,
                low_1pct_fps: None,
                cpu_pct: None,
                gpu_pct: None,
                vram_pressure_pct: None,
                ram_used_pct: None,
                incident_id: None,
            });
        }
        let incident = Incident {
            id: "inc-test".into(),
            classification: Classification::GameReportedOnly,
            severity: IncidentSeverity::Impact,
            confidence: Confidence::High,
            headline: "GAME IMPACT".into(),
            summary: "test".into(),
            supporting: vec![],
            contradictory: vec![],
            missing_evidence: vec![],
            started: stamp(),
            ended: None,
            active: true,
            peaks: PeakMeasurements {
                game_loss_pct: Some(12.0),
                ..PeakMeasurements::default()
            },
            recommended_action: None,
            manual_bookmark: true,
            session_id: Some("sess".into()),
            endpoint: Some("203.0.113.10:3074".into()),
            game: Some("Call of Duty".into()),
            replay_id: None,
        };
        let bundle = ctrl.bookmark(stamp(), &incident, &dir).unwrap();
        assert!(!bundle.meta.has_video);
        assert!(PathBuf::from(&bundle.meta.path)
            .join("telemetry.json")
            .is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn post_event_finalizes_only_after_window_elapses() {
        let dir =
            std::env::temp_dir().join(format!("packetboss-replay-post-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let cfg = ReplayConfig {
            post_event: Duration::from_secs(15),
            ..ReplayConfig::default()
        };
        let mut ctrl = ReplayController::new(cfg);
        let incident = Incident {
            id: "inc-post".into(),
            classification: Classification::GameReportedOnly,
            severity: IncidentSeverity::Impact,
            confidence: Confidence::High,
            headline: "GAME IMPACT".into(),
            summary: "test".into(),
            supporting: vec![],
            contradictory: vec![],
            missing_evidence: vec![],
            started: stamp(),
            ended: None,
            active: true,
            peaks: PeakMeasurements::default(),
            recommended_action: None,
            manual_bookmark: true,
            session_id: Some("sess-post".into()),
            endpoint: None,
            game: None,
            replay_id: None,
        };
        let bundle = ctrl.bookmark(stamp(), &incident, &dir).unwrap();
        assert!(!bundle.meta.post_event_complete);
        let id = bundle.meta.id.clone();

        assert!(ctrl
            .finish_pending(stamp() + chrono::Duration::seconds(5))
            .is_empty());
        assert!(
            !ctrl
                .clips
                .iter()
                .find(|c| c.id == id)
                .unwrap()
                .post_event_complete
        );

        assert!(ctrl
            .finish_pending(stamp() + chrono::Duration::seconds(30))
            .is_empty());
        let finished = ctrl.clips.iter().find(|c| c.id == id).unwrap();
        assert!(finished.post_event_complete);
        assert!(!finished.video_post_complete);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn auto_clip_fires_on_warning_when_enabled() {
        let dir =
            std::env::temp_dir().join(format!("packetboss-replay-auto-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let cfg = ReplayConfig {
            auto_record_warnings: true,
            ..ReplayConfig::default()
        };
        let mut ctrl = ReplayController::new(cfg);
        let incident = Incident {
            id: "inc-warn".into(),
            classification: Classification::GameReportedOnly,
            severity: IncidentSeverity::Warning,
            confidence: Confidence::Medium,
            headline: "WARNING".into(),
            summary: "test".into(),
            supporting: vec![],
            contradictory: vec![],
            missing_evidence: vec![],
            started: stamp(),
            ended: None,
            active: true,
            peaks: PeakMeasurements {
                game_loss_pct: Some(4.0),
                ..PeakMeasurements::default()
            },
            recommended_action: None,
            manual_bookmark: false,
            session_id: Some("sess".into()),
            endpoint: None,
            game: Some("Call of Duty".into()),
            replay_id: None,
        };
        let result = ctrl.maybe_auto_clip(stamp(), &incident, &dir);
        assert!(result.is_some());
        assert!(result.unwrap().is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
