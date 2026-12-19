//! Shared timestamp, incident, and diagnosis models for gaming intelligence.

use chrono::{DateTime, FixedOffset};
use serde::{Deserialize, Serialize};
use std::time::Duration;

pub type Stamp = DateTime<FixedOffset>;

/// How strongly the engine trusts a classification.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Confidence {
    High,
    Medium,
    Low,
    Insufficient,
}

impl Confidence {
    pub fn label(self) -> &'static str {
        match self {
            Self::High => "High",
            Self::Medium => "Medium",
            Self::Low => "Low",
            Self::Insufficient => "Insufficient",
        }
    }
}

/// UI / product severity for incidents and banners.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IncidentSeverity {
    Healthy,
    Warning,
    Impact,
    Unknown,
}

impl IncidentSeverity {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Healthy => "healthy",
            Self::Warning => "warning",
            Self::Impact => "impact",
            Self::Unknown => "unknown",
        }
    }

    pub fn tone(self) -> &'static str {
        match self {
            Self::Healthy => "green",
            Self::Warning => "amber",
            Self::Impact => "red",
            Self::Unknown => "gray",
        }
    }
}

/// Deterministic classification of a correlated lag incident.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Classification {
    LocalNetwork,
    IspOrUpstream,
    GameServerOrRoute,
    GameReportedOnly,
    BandwidthCongestion,
    CpuBottleneck,
    GpuBottleneck,
    VramPressure,
    MemoryPressure,
    StorageBottleneck,
    ThermalThrottling,
    PowerThrottling,
    BackgroundInterference,
    FramePacing,
    PossibleShaderStutter,
    RecordingDegradation,
    CombinedHardwareNetwork,
    MultipleFactors,
    InsufficientEvidence,
    Healthy,
}

impl Classification {
    pub fn label(self) -> &'static str {
        match self {
            Self::LocalNetwork => "Possible local network issue",
            Self::IspOrUpstream => "Possible ISP or upstream issue",
            Self::GameServerOrRoute => "Possible game server or routing issue",
            Self::GameReportedOnly => "Game-reported issue only",
            Self::BandwidthCongestion => "Possible bandwidth congestion",
            Self::CpuBottleneck => "Possible CPU bottleneck",
            Self::GpuBottleneck => "Possible GPU bottleneck",
            Self::VramPressure => "Possible VRAM pressure",
            Self::MemoryPressure => "Possible system memory pressure",
            Self::StorageBottleneck => "Possible storage bottleneck",
            Self::ThermalThrottling => "Possible thermal throttling",
            Self::PowerThrottling => "Possible power throttling",
            Self::BackgroundInterference => "Possible background process interference",
            Self::FramePacing => "Frame pacing problems",
            Self::PossibleShaderStutter => "Possible shader compilation stutter",
            Self::RecordingDegradation => "Possible recording-related performance degradation",
            Self::CombinedHardwareNetwork => "Combined hardware and network degradation",
            Self::MultipleFactors => "Multiple contributing factors",
            Self::InsufficientEvidence => "Insufficient evidence",
            Self::Healthy => "Healthy",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::LocalNetwork => "Local network",
            Self::IspOrUpstream => "ISP / upstream",
            Self::GameServerOrRoute => "Game route / server",
            Self::GameReportedOnly => "Game-reported only",
            Self::BandwidthCongestion => "Bandwidth congestion",
            Self::CpuBottleneck => "CPU bottleneck",
            Self::GpuBottleneck => "GPU bottleneck",
            Self::VramPressure => "VRAM pressure",
            Self::MemoryPressure => "Memory pressure",
            Self::StorageBottleneck => "Storage bottleneck",
            Self::ThermalThrottling => "Thermal throttling",
            Self::PowerThrottling => "Power throttling",
            Self::BackgroundInterference => "Background interference",
            Self::FramePacing => "Frame pacing",
            Self::PossibleShaderStutter => "Shader stutter?",
            Self::RecordingDegradation => "Recording overhead",
            Self::CombinedHardwareNetwork => "Hardware + network",
            Self::MultipleFactors => "Multiple factors",
            Self::InsufficientEvidence => "Insufficient evidence",
            Self::Healthy => "Healthy",
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::LocalNetwork => "local_network",
            Self::IspOrUpstream => "isp_or_upstream",
            Self::GameServerOrRoute => "game_server_or_route",
            Self::GameReportedOnly => "game_reported_only",
            Self::BandwidthCongestion => "bandwidth_congestion",
            Self::CpuBottleneck => "cpu_bottleneck",
            Self::GpuBottleneck => "gpu_bottleneck",
            Self::VramPressure => "vram_pressure",
            Self::MemoryPressure => "memory_pressure",
            Self::StorageBottleneck => "storage_bottleneck",
            Self::ThermalThrottling => "thermal_throttling",
            Self::PowerThrottling => "power_throttling",
            Self::BackgroundInterference => "background_interference",
            Self::FramePacing => "frame_pacing",
            Self::PossibleShaderStutter => "possible_shader_stutter",
            Self::RecordingDegradation => "recording_degradation",
            Self::CombinedHardwareNetwork => "combined_hardware_network",
            Self::MultipleFactors => "multiple_factors",
            Self::InsufficientEvidence => "insufficient_evidence",
            Self::Healthy => "healthy",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EvidenceItem {
    pub source: String,
    pub detail: String,
    pub measured: bool,
}

impl EvidenceItem {
    pub fn measured(source: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            source: source.into(),
            detail: detail.into(),
            measured: true,
        }
    }

    pub fn inferred(source: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            source: source.into(),
            detail: detail.into(),
            measured: false,
        }
    }

    pub fn display_label(&self) -> &str {
        match self.source.as_str() {
            "game_reports" => "Game HUD",
            "router" => "Router",
            "isp" => "ISP hop",
            "public_internet" => "Public internet",
            "game_server_probe" => "Game server probe",
            "bandwidth" => "Bandwidth",
            "frames" => "Frames",
            "cpu" => "CPU",
            "gpu" => "GPU",
            "vram" => "VRAM",
            "memory" => "Memory",
            "thermal" => "Thermal",
            "background" => "Background",
            "recording" => "Recording",
            "system" => "System",
            other => other,
        }
    }

    pub fn display_text(&self) -> String {
        let label = self.display_label();
        let prefix = format!("{}: ", self.source);
        let detail = self.detail.strip_prefix(&prefix).unwrap_or(&self.detail);
        format!("{label}: {detail}")
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct PeakMeasurements {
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
}

/// One correlated lag/incident episode.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Incident {
    pub id: String,
    pub classification: Classification,
    pub severity: IncidentSeverity,
    pub confidence: Confidence,
    pub headline: String,
    pub summary: String,
    pub supporting: Vec<EvidenceItem>,
    pub contradictory: Vec<EvidenceItem>,
    #[serde(default)]
    pub missing_evidence: Vec<EvidenceItem>,
    pub started: Stamp,
    pub ended: Option<Stamp>,
    pub active: bool,
    pub peaks: PeakMeasurements,
    pub recommended_action: Option<String>,
    pub manual_bookmark: bool,
    pub session_id: Option<String>,
    pub endpoint: Option<String>,
    pub game: Option<String>,
    pub replay_id: Option<String>,
}

impl Incident {
    pub fn duration_secs(&self, now: Stamp) -> i64 {
        let end = self.ended.unwrap_or(now);
        (end - self.started).num_seconds().max(0)
    }

    pub fn recovered_sticky(&self, now: Stamp, sticky: Duration) -> bool {
        !self.active
            && self
                .ended
                .is_some_and(|ended| now.signed_duration_since(ended).to_std().ok() <= Some(sticky))
    }
}

/// Rolling measurement window fed into the diagnosis engine.
#[derive(Clone, Debug, Default)]
pub struct PathWindow {
    pub samples: usize,
    pub misses: usize,
    pub median_ms: Option<f64>,
    pub latest_ms: Option<f64>,
    pub fresh: bool,
    /// True when this target normally responds; false for black-hole / non-ICMP hosts.
    pub normally_responsive: bool,
}

impl PathWindow {
    pub fn loss_pct(&self) -> Option<f64> {
        if self.samples == 0 {
            return None;
        }
        Some(100.0 * self.misses as f64 / self.samples as f64)
    }

    pub fn degraded(&self) -> bool {
        if !self.fresh || self.samples < 2 {
            return false;
        }
        if !self.normally_responsive {
            // Do not treat nonresponsive game servers as probe loss.
            return self
                .latest_ms
                .zip(self.median_ms)
                .is_some_and(|(latest, med)| latest >= (med * 2.5).max(80.0));
        }
        self.loss_pct().is_some_and(|pct| pct >= 40.0)
            || self
                .latest_ms
                .zip(self.median_ms)
                .is_some_and(|(latest, med)| latest >= (med * 2.5).max(80.0))
    }

    pub fn healthy(&self) -> bool {
        // A single miss in a small window is not treated as unhealthy.
        self.fresh && self.samples >= 2 && self.loss_pct().unwrap_or(0.0) < 25.0 && !self.degraded()
    }

    pub fn available(&self) -> bool {
        self.fresh && self.samples > 0
    }
}

#[derive(Clone, Debug, Default)]
pub struct DiagnosisInput {
    pub now: Option<Stamp>,
    /// Live MATCH ACTIVE (recording + match evidence). Lobby/waiting stay false.
    pub match_active: bool,
    /// CoD OCR still says lobby / post-match UI (menus hitch; not gameplay).
    pub pregame_ui: bool,
    /// In-match HUD (ping + loss) sustained long enough to trust in-match frame timing.
    pub game_hud_confirmed: bool,
    pub game_latency_ms: Option<f64>,
    pub game_loss_pct: Option<f64>,
    pub game_fresh: bool,
    pub game_latency_baseline_ms: Option<f64>,
    pub server: PathWindow,
    pub router: PathWindow,
    pub isp: PathWindow,
    pub public: PathWindow,
    pub jitter_ms: Option<f64>,
    pub download_mbps: Option<f64>,
    pub upload_mbps: Option<f64>,
    pub capacity_mbps: Option<f64>,
    pub upload_capacity_mbps: Option<f64>,
    pub top_bandwidth_process: Option<String>,
    pub endpoint: Option<String>,
    pub game: Option<String>,
    pub session_id: Option<String>,
    pub system: crate::intelligence::system_perf::SystemSignals,
}

/// Config for correlation windows and sticky recovered banners.
#[derive(Clone, Debug)]
pub struct DiagnosisConfig {
    pub window: Duration,
    pub sticky_after_recovery: Duration,
    pub group_gap: Duration,
    pub cooldown: Duration,
    pub game_loss_impact_pct: f64,
    pub congestion_util_pct: f64,
}

impl Default for DiagnosisConfig {
    fn default() -> Self {
        Self {
            window: Duration::from_secs(15),
            sticky_after_recovery: Duration::from_secs(60),
            group_gap: Duration::from_secs(8),
            cooldown: Duration::from_secs(20),
            game_loss_impact_pct: 2.0,
            congestion_util_pct: 70.0,
        }
    }
}
