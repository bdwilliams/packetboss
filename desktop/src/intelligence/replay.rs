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
    pub fps: Option<f64>,
    pub frame_time_ms: Option<f64>,
    pub cpu_pct: Option<f64>,
    pub gpu_pct: Option<f64>,
    pub vram_pressure_pct: Option<f64>,
    pub ram_used_pct: Option<f64>,
    pub incident_id: Option<String>,
}

#[derive(Clone, Debug)]
pub struct ReplayConfig {
    pub pre_event: Duration,
    pub post_event: Duration,
    pub buffer: Duration,
    pub hotkey: String,
    pub auto_record_incidents: bool,
    pub video_enabled: bool,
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
        let origin = *self
            .mono_origin
            .get_or_insert_with(std::time::Instant::now);
        sample.t_mono_ms = origin.elapsed().as_millis() as u64;
        self.samples.push_back(sample);
        let cutoff = self
            .samples
            .back()
            .map(|s| s.t_mono_ms.saturating_sub(self.capacity_ms))
            .unwrap_or(0);
        while self
            .samples
            .front()
            .is_some_and(|s| s.t_mono_ms < cutoff)
        {
            self.samples.pop_front();
        }
    }

    pub fn slice_around(&self, center_mono_ms: u64, pre: Duration, post: Duration) -> Vec<TelemetrySample> {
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
}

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
        self.health.last_error =
            Some("Gameplay capture is not enabled. Enable recording in Settings when a backend is available.".into());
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

#[derive(Default)]
pub struct ReplayController {
    pub config: ReplayConfig,
    pub video: VideoSettings,
    pub ring: TelemetryRing,
    pub clips: Vec<ReplayClipMeta>,
    pub pending_post_until: Option<Stamp>,
    pub last_auto_clip: Option<Stamp>,
    capture: NullCaptureBackend,
    hotkey_armed: bool,
}

impl ReplayController {
    pub fn new(config: ReplayConfig) -> Self {
        let ring = TelemetryRing::new(config.buffer);
        Self {
            config,
            ring,
            hotkey_armed: true,
            ..Self::default()
        }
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

    pub fn capture_health(&self) -> CaptureHealth {
        let mut health = self.capture.health();
        #[cfg(windows)]
        {
            if health.encoder.is_none() {
                health.encoder = super::capture_windows::detect_encoders()
                    .into_iter()
                    .next()
                    .map(|e| e.label);
            }
        }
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
        // Post-event samples continue via pending_post_until; start with pre buffer.
        self.pending_post_until = Some(now + chrono::Duration::from_std(self.config.post_event).unwrap_or_default());

        let id = format!("replay-{}", now.format("%Y%m%d-%H%M%S-%3f"));
        let dir = workspace
            .join("replays")
            .join(incident.session_id.as_deref().unwrap_or("manual"))
            .join(&id);
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;

        let meta = ReplayClipMeta {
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
        };

        let bundle = ReplayBundle {
            meta: meta.clone(),
            telemetry,
            incident: Some(incident.clone()),
        };
        write_bundle(&dir, &bundle)?;
        self.clips.insert(0, meta);
        let _ = self.save_index(workspace);
        Ok(bundle)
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
        if incident.severity != super::types::IncidentSeverity::Impact {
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
                fps: None,
                frame_time_ms: None,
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
        assert!(backend
            .start_rolling(&VideoSettings::default())
            .is_err());
    }

    #[test]
    fn bookmark_writes_telemetry_without_video() {
        let dir = std::env::temp_dir().join(format!(
            "packetboss-replay-test-{}",
            std::process::id()
        ));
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
                fps: None,
                frame_time_ms: None,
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
        assert!(PathBuf::from(&bundle.meta.path).join("telemetry.json").is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
