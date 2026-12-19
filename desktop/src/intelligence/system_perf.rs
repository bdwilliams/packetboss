//! System performance and bottleneck collectors (Feature 7).
//!
//! Modular, low-overhead samples for CPU/GPU/memory/storage/FPS/self.
//! Unavailable sensors stay labeled unavailable — other collectors keep running.
//! Never injects into games or inspects game memory.

use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MetricSample {
    pub value: Option<f64>,
    pub unit: String,
    pub available: bool,
    pub source: Option<String>,
    pub detail: Option<String>,
}

impl MetricSample {
    pub fn measured(value: f64, unit: impl Into<String>, source: impl Into<String>) -> Self {
        Self {
            value: Some(value),
            unit: unit.into(),
            available: true,
            source: Some(source.into()),
            detail: None,
        }
    }

    pub fn unavailable(unit: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            value: None,
            unit: unit.into(),
            available: false,
            source: None,
            detail: Some(detail.into()),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct FrameMetrics {
    pub fps: MetricSample,
    pub avg_fps: MetricSample,
    pub low_1pct: MetricSample,
    pub low_01pct: MetricSample,
    pub frame_time_ms: MetricSample,
    pub frame_time_p95_ms: MetricSample,
    pub frame_time_max_ms: MetricSample,
    pub stutter_count: MetricSample,
    pub dropped_frames: MetricSample,
    pub present_latency_ms: MetricSample,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct CpuMetrics {
    pub total_pct: MetricSample,
    pub game_pct: MetricSample,
    pub packetboss_pct: MetricSample,
    pub clock_mhz: MetricSample,
    pub temp_c: MetricSample,
    pub power_w: MetricSample,
    pub throttling: MetricSample,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct GpuMetrics {
    pub engine_pct: MetricSample,
    pub encoder_pct: MetricSample,
    pub clock_mhz: MetricSample,
    pub temp_c: MetricSample,
    pub hotspot_c: MetricSample,
    pub power_w: MetricSample,
    pub throttling: MetricSample,
    pub vram_used_mb: MetricSample,
    pub vram_budget_mb: MetricSample,
    pub vram_pressure_pct: MetricSample,
    pub shared_mb: MetricSample,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MemoryMetrics {
    pub used_pct: MetricSample,
    pub available_mb: MetricSample,
    pub committed_mb: MetricSample,
    pub commit_limit_mb: MetricSample,
    pub game_mb: MetricSample,
    pub packetboss_mb: MetricSample,
    pub hard_faults_per_s: MetricSample,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct StorageMetrics {
    pub active_pct: MetricSample,
    pub read_mbps: MetricSample,
    pub write_mbps: MetricSample,
    pub latency_ms: MetricSample,
    pub queue_depth: MetricSample,
    pub free_gb: MetricSample,
    pub game_drive: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AdapterMetrics {
    pub download_mbps: MetricSample,
    pub upload_mbps: MetricSample,
    pub errors: MetricSample,
    pub drops: MetricSample,
    pub link_mbps: MetricSample,
    pub connection_type: Option<String>,
    pub wifi_signal_pct: MetricSample,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct BackgroundProcess {
    pub name: String,
    pub pid: u32,
    pub cpu_pct: f64,
    pub gpu_pct: Option<f64>,
    pub memory_mb: f64,
    pub disk_mbps: Option<f64>,
    pub net_mbps: Option<f64>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SelfMetrics {
    pub cpu_pct: MetricSample,
    pub memory_mb: MetricSample,
    pub encoder_pct: MetricSample,
    pub dropped_frames: MetricSample,
    pub collector_overhead_ms: MetricSample,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SystemSnapshot {
    pub in_match: bool,
    pub frame_capture_status: String,
    pub frames: FrameMetrics,
    pub cpu: CpuMetrics,
    pub gpu: GpuMetrics,
    pub memory: MemoryMetrics,
    pub storage: StorageMetrics,
    pub adapter: AdapterMetrics,
    pub background: Vec<BackgroundProcess>,
    pub self_metrics: SelfMetrics,
    pub backends: Vec<String>,
    pub notes: Vec<String>,
}

/// Compact Live strip row.
#[derive(Clone, Debug, Serialize)]
pub struct SystemHealthStrip {
    pub fps: String,
    pub frame_time: String,
    pub frame_source: String,
    pub frame_capture_status: String,
    pub frame_time_p95: String,
    pub frame_time_max: String,
    pub low_1pct: String,
    pub cpu: String,
    pub gpu: String,
    pub vram: String,
    pub ram: String,
    pub ssd: String,
    pub tones: SystemHealthTones,
    pub detail: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct SystemHealthTones {
    pub fps: &'static str,
    pub frame_time: &'static str,
    pub cpu: &'static str,
    pub gpu: &'static str,
    pub vram: &'static str,
    pub ram: &'static str,
    pub ssd: &'static str,
}

/// Signals fed into the extended diagnosis engine.
#[derive(Clone, Debug, Default)]
pub struct SystemSignals {
    pub fps: Option<f64>,
    pub frame_time_ms: Option<f64>,
    pub frame_time_p95_ms: Option<f64>,
    pub frame_time_max_ms: Option<f64>,
    pub stutter_spike: bool,
    pub cpu_pct: Option<f64>,
    pub game_cpu_pct: Option<f64>,
    pub gpu_pct: Option<f64>,
    pub vram_pressure_pct: Option<f64>,
    pub ram_used_pct: Option<f64>,
    pub storage_active_pct: Option<f64>,
    pub storage_latency_ms: Option<f64>,
    pub thermal_throttle: bool,
    pub power_throttle: bool,
    pub background_interference: bool,
    pub background_name: Option<String>,
    pub recording_overhead: bool,
    pub any_frame_data: bool,
    pub any_hardware_data: bool,
}

impl SystemSnapshot {
    pub fn signals(&self) -> SystemSignals {
        let stutter = self.frames.stutter_count.value.is_some_and(|v| v >= 1.0)
            || self.frames.frame_time_ms.value.is_some_and(|ft| ft >= 33.0);
        let thermal = self.cpu.throttling.value.is_some_and(|v| v > 0.0)
            || self.gpu.throttling.value.is_some_and(|v| v > 0.0)
            || self.cpu.temp_c.value.is_some_and(|t| t >= 95.0)
            || self.gpu.temp_c.value.is_some_and(|t| t >= 90.0);
        let power = self
            .cpu
            .power_w
            .value
            .is_some_and(|_| self.cpu.throttling.detail.as_deref() == Some("power"))
            || self.gpu.throttling.detail.as_deref() == Some("power");
        let top = self.background.first();
        let interference = top.is_some_and(|p| p.cpu_pct >= 25.0 && p.name != "Idle");
        SystemSignals {
            fps: self.frames.fps.value,
            frame_time_ms: self.frames.frame_time_ms.value,
            frame_time_p95_ms: self.frames.frame_time_p95_ms.value,
            frame_time_max_ms: self.frames.frame_time_max_ms.value,
            stutter_spike: stutter,
            cpu_pct: self.cpu.total_pct.value,
            game_cpu_pct: self.cpu.game_pct.value,
            gpu_pct: self.gpu.engine_pct.value,
            vram_pressure_pct: self.gpu.vram_pressure_pct.value,
            ram_used_pct: self.memory.used_pct.value,
            storage_active_pct: self.storage.active_pct.value,
            storage_latency_ms: self.storage.latency_ms.value,
            thermal_throttle: thermal,
            power_throttle: power,
            background_interference: interference,
            background_name: top.map(|p| p.name.clone()),
            recording_overhead: self
                .self_metrics
                .encoder_pct
                .value
                .is_some_and(|v| v >= 40.0)
                || self
                    .self_metrics
                    .dropped_frames
                    .value
                    .is_some_and(|v| v > 0.0),
            any_frame_data: self.frames.fps.available || self.frames.frame_time_ms.available,
            any_hardware_data: self.cpu.total_pct.available
                || self.gpu.engine_pct.available
                || self.memory.used_pct.available,
        }
    }

    pub fn health_strip(&self) -> SystemHealthStrip {
        let fmt = |m: &MetricSample, digits: usize| {
            if !m.available {
                return "—".into();
            }
            match m.value {
                Some(v) if m.unit == "%" => format!("{v:.0}%"),
                Some(v) if m.unit == "ms" => format!("{v:.1} ms"),
                Some(v) if m.unit == "fps" => format!("{v:.0}"),
                Some(v) => format!("{v:.digits$} {}", m.unit),
                None => "—".into(),
            }
        };
        let tone = |m: &MetricSample, warn: f64, bad: f64, high_bad: bool| -> &'static str {
            if !m.available {
                return "gray";
            }
            let Some(v) = m.value else {
                return "gray";
            };
            if high_bad {
                if v >= bad {
                    "red"
                } else if v >= warn {
                    "amber"
                } else {
                    "green"
                }
            } else if v <= bad {
                "red"
            } else if v <= warn {
                "amber"
            } else {
                "green"
            }
        };
        // Live strip stays glanceable — only surface alert-worthy notes, not GPU attribution.
        let detail = self
            .notes
            .iter()
            .find(|note| {
                let lower = note.to_ascii_lowercase();
                lower.contains("throttl")
                    || lower.contains("thermal")
                    || lower.contains("power limit")
                    || (lower.contains("pressure") && !lower.contains("gpu"))
            })
            .cloned();
        SystemHealthStrip {
            fps: fmt(&self.frames.fps, 0),
            frame_time: fmt(&self.frames.frame_time_ms, 1),
            frame_source: self
                .frames
                .frame_time_ms
                .source
                .clone()
                .unwrap_or_else(|| "No frame telemetry".into()),
            frame_capture_status: self.frame_capture_status.clone(),
            frame_time_p95: fmt(&self.frames.frame_time_p95_ms, 1),
            frame_time_max: fmt(&self.frames.frame_time_max_ms, 1),
            low_1pct: fmt(&self.frames.low_1pct, 0),
            cpu: fmt(&self.cpu.total_pct, 0),
            gpu: fmt(&self.gpu.engine_pct, 0),
            vram: fmt(&self.gpu.vram_pressure_pct, 0),
            ram: fmt(&self.memory.used_pct, 0),
            ssd: fmt(&self.storage.active_pct, 0),
            tones: SystemHealthTones {
                fps: tone(&self.frames.fps, 50.0, 30.0, false),
                frame_time: tone(&self.frames.frame_time_ms, 20.0, 33.0, true),
                cpu: tone(&self.cpu.total_pct, 85.0, 95.0, true),
                gpu: tone(&self.gpu.engine_pct, 95.0, 99.0, true),
                vram: tone(&self.gpu.vram_pressure_pct, 85.0, 95.0, true),
                ram: tone(&self.memory.used_pct, 85.0, 95.0, true),
                ssd: tone(&self.storage.active_pct, 70.0, 90.0, true),
            },
            detail,
        }
    }
}

#[derive(Default)]
pub struct SystemPerfMonitor {
    latest: SystemSnapshot,
    last_tick: Option<Instant>,
    last_idle_tick: Option<Instant>,
    #[cfg(windows)]
    cpu_prev: Option<(u64, u64)>,
    #[cfg(windows)]
    self_prev: Option<(u64, u64, Instant)>,
    overhead_ms: VecDeque<f64>,
    match_active: bool,
    frame_capture: super::frame_capture::FrameCapture,
    /// CoD HUD OCR is the FPS fallback; VRAM stays independently sourced.
    #[cfg(windows)]
    game_fps: Option<f64>,
    #[cfg(windows)]
    game_vram_pct: Option<f64>,
    #[cfg(windows)]
    game_vram_mb: Option<f64>,
    game_pid: Option<u32>,
    #[cfg(windows)]
    pdh: Option<windows_pdh::PdhSamplers>,
}

impl SystemPerfMonitor {
    pub fn set_match_active(&mut self, active: bool) {
        self.match_active = active;
    }

    #[cfg(windows)]
    pub fn set_game_pid(&mut self, pid: Option<u32>) {
        self.game_pid = pid;
    }

    #[cfg(windows)]
    pub fn set_game_overlay(
        &mut self,
        fps: Option<f64>,
        vram_pct: Option<f64>,
        vram_mb: Option<f64>,
    ) {
        self.game_fps = fps;
        self.game_vram_pct = vram_pct;
        self.game_vram_mb = vram_mb;
    }

    pub fn snapshot(&self) -> &SystemSnapshot {
        &self.latest
    }

    pub fn tick(&mut self) {
        let now = Instant::now();
        let interval = if self.match_active {
            Duration::from_millis(500)
        } else {
            Duration::from_secs(2)
        };
        if self
            .last_tick
            .is_some_and(|t| now.duration_since(t) < interval)
        {
            return;
        }
        self.last_tick = Some(now);
        let started = Instant::now();
        self.latest = sample_system(self);
        let overhead = started.elapsed().as_secs_f64() * 1000.0;
        self.overhead_ms.push_back(overhead);
        while self.overhead_ms.len() > 30 {
            self.overhead_ms.pop_front();
        }
        let avg = self.overhead_ms.iter().sum::<f64>() / self.overhead_ms.len() as f64;
        self.latest.self_metrics.collector_overhead_ms =
            MetricSample::measured(avg, "ms", "packetboss-collector");
        self.latest.in_match = self.match_active;
    }
}

fn sample_system(monitor: &mut SystemPerfMonitor) -> SystemSnapshot {
    let mut snap = SystemSnapshot::default();

    #[cfg(windows)]
    {
        sample_windows(monitor, &mut snap);
    }
    #[cfg(not(windows))]
    {
        snap.cpu.total_pct =
            MetricSample::unavailable("%", "CPU sampling not implemented on this platform yet");
        snap.memory.used_pct =
            MetricSample::unavailable("%", "Memory sampling not implemented on this platform yet");
        snap.notes
            .push("System collectors prioritize Windows first.".into());
    }

    if let Some(frames) = monitor
        .frame_capture
        .sample(monitor.game_pid, monitor.match_active)
    {
        snap.backends.push("presentmon".into());
        snap.frames = frames;
    }
    snap.frame_capture_status = monitor.frame_capture.status().into();

    if !snap.frames.fps.available {
        snap.frames.fps =
            MetricSample::unavailable("fps", "Enable CoD HUD FPS (or RTSS) for Live strip FPS");
        snap.frames.frame_time_ms =
            MetricSample::unavailable("ms", "No fresh frame capture or FPS estimate");
        snap.frames.avg_fps = snap.frames.fps.clone();
        snap.frames.low_1pct =
            MetricSample::unavailable("fps", "1% lows require frame-time history");
        snap.frames.low_01pct =
            MetricSample::unavailable("fps", "0.1% lows require frame-time history");
    }
    if !snap.gpu.engine_pct.available {
        snap.gpu.engine_pct =
            MetricSample::unavailable("%", "GPU engine counters unavailable on this system");
    }
    if !snap.gpu.vram_pressure_pct.available {
        snap.gpu.vram_pressure_pct =
            MetricSample::unavailable("%", "VRAM usage counters unavailable on this system");
    }
    if !snap.storage.active_pct.available {
        snap.storage.active_pct =
            MetricSample::unavailable("%", "Disk active-time counter unavailable");
    }
    if monitor
        .last_idle_tick
        .is_none_or(|t| t.elapsed() > Duration::from_secs(5))
    {
        monitor.last_idle_tick = Some(Instant::now());
    }
    snap
}

#[cfg(windows)]
fn sample_windows(monitor: &mut SystemPerfMonitor, snap: &mut SystemSnapshot) {
    snap.backends.push("windows-system-times".into());
    snap.backends.push("windows-memory-status".into());

    if let Some((total, self_pct)) = sample_cpu(monitor) {
        snap.cpu.total_pct = MetricSample::measured(total, "%", "GetSystemTimes");
        snap.cpu.packetboss_pct = MetricSample::measured(self_pct, "%", "GetProcessTimes");
        snap.self_metrics.cpu_pct = snap.cpu.packetboss_pct.clone();
    } else {
        snap.cpu.total_pct = MetricSample::unavailable("%", "CPU counters unavailable");
    }
    snap.cpu.game_pct =
        MetricSample::unavailable("%", "Game process CPU needs process attribution");
    snap.cpu.temp_c = MetricSample::unavailable(
        "C",
        "CPU temperature needs ADLX / LibreHardwareMonitor / WMI",
    );
    snap.cpu.power_w = MetricSample::unavailable("W", "CPU power needs vendor telemetry");
    snap.cpu.throttling = MetricSample::unavailable("", "Throttling indicators not connected");
    snap.cpu.clock_mhz = MetricSample::unavailable("MHz", "Effective clocks not sampled yet");

    if let Some((used_pct, avail_mb, commit_mb, limit_mb, pb_mb)) = sample_memory() {
        snap.memory.used_pct = MetricSample::measured(used_pct, "%", "GlobalMemoryStatusEx");
        snap.memory.available_mb = MetricSample::measured(avail_mb, "MB", "GlobalMemoryStatusEx");
        snap.memory.committed_mb = MetricSample::measured(commit_mb, "MB", "GlobalMemoryStatusEx");
        snap.memory.commit_limit_mb =
            MetricSample::measured(limit_mb, "MB", "GlobalMemoryStatusEx");
        snap.memory.packetboss_mb = MetricSample::measured(pb_mb, "MB", "WorkingSet");
        snap.self_metrics.memory_mb = snap.memory.packetboss_mb.clone();
        snap.memory.game_mb =
            MetricSample::unavailable("MB", "Game process memory needs process attribution");
        snap.memory.hard_faults_per_s =
            MetricSample::unavailable("/s", "Hard page faults not sampled yet");
    }

    if monitor.pdh.is_none() {
        monitor.pdh = windows_pdh::PdhSamplers::open();
    }
    if let Some(pdh) = monitor.pdh.as_mut() {
        if let Some(sample) = pdh.sample(monitor.game_pid) {
            snap.backends.push("windows-pdh".into());
            let system_gpu = sample.system_gpu_pct;
            let game_gpu = sample.game_gpu_pct;
            // Strip prefers game GPU when CoD is attributed; keep system in notes.
            if let Some(gpu) = game_gpu.or(system_gpu) {
                let source = if game_gpu.is_some() {
                    "PDH GPU Engine (game)"
                } else {
                    "PDH GPU Engine (system)"
                };
                snap.gpu.engine_pct = MetricSample::measured(gpu, "%", source);
            }
            if let Some(used_mb) = sample.vram_used_mb {
                snap.gpu.vram_used_mb =
                    MetricSample::measured(used_mb, "MB", "PDH GPU Adapter Memory");
                let budget = sample
                    .vram_budget_mb
                    .or_else(gpu_dedicated_budget_mb)
                    .filter(|v| *v > 0.0);
                if let Some(budget) = budget {
                    snap.gpu.vram_budget_mb =
                        MetricSample::measured(budget, "MB", "display adapter registry");
                    let pressure = (used_mb / budget * 100.0).clamp(0.0, 100.0);
                    snap.gpu.vram_pressure_pct =
                        MetricSample::measured(pressure, "%", "PDH + adapter budget");
                }
            }
            if let Some(disk) = sample.disk_active_pct {
                snap.storage.active_pct = MetricSample::measured(disk, "%", "PDH PhysicalDisk");
            }
            if let Some(latency) = sample.disk_latency_ms {
                snap.storage.latency_ms = MetricSample::measured(latency, "ms", "PDH PhysicalDisk");
            }
        }
    }

    // OCR and RTSS are fallbacks; fresh PresentMon intervals replace these later.
    if let Some(fps) = monitor.game_fps.filter(|v| *v >= 1.0) {
        snap.backends.push("cod-ocr-fps".into());
        snap.frames.fps = MetricSample::measured(fps, "fps", "CoD OCR");
        snap.frames.avg_fps = snap.frames.fps.clone();
        // Derived instantaneous frame time from OCR FPS (milliseconds).
        snap.frames.frame_time_ms =
            MetricSample::measured(1000.0 / fps, "ms", "CoD OCR · derived from FPS");
    } else if let Some((fps, frame_ms)) = sample_rtss_fps(monitor.game_pid) {
        snap.backends.push("rtss-shared-memory".into());
        snap.frames.fps = MetricSample::measured(fps, "fps", "RTSS");
        snap.frames.avg_fps = snap.frames.fps.clone();
        snap.frames.frame_time_ms =
            MetricSample::measured(frame_ms, "ms", "RTSS · derived from FPS");
    }

    if let Some(pct) = monitor.game_vram_pct {
        snap.backends.push("cod-ocr-vram".into());
        snap.gpu.vram_pressure_pct = MetricSample::measured(pct, "%", "CoD OCR VRAM USAGE");
    } else if let (Some(used_mb), Some(budget)) = (
        monitor.game_vram_mb,
        snap.gpu
            .vram_budget_mb
            .value
            .or_else(gpu_dedicated_budget_mb),
    ) {
        if budget > 0.0 {
            let pressure = (used_mb / budget * 100.0).clamp(0.0, 100.0);
            snap.gpu.vram_used_mb = MetricSample::measured(used_mb, "MB", "CoD OCR VRAM USAGE");
            snap.gpu.vram_pressure_pct =
                MetricSample::measured(pressure, "%", "CoD OCR VRAM USAGE");
        }
    }

    snap.gpu.temp_c = MetricSample::unavailable("C", "GPU temperature needs vendor telemetry");
    snap.gpu.encoder_pct =
        MetricSample::unavailable("%", "Encoder utilization reported by capture backend");
    snap.adapter.download_mbps =
        MetricSample::unavailable("Mbps", "Adapter throughput shared with bandwidth monitor");
    snap.adapter.upload_mbps =
        MetricSample::unavailable("Mbps", "Adapter throughput shared with bandwidth monitor");
    snap.adapter.link_mbps =
        MetricSample::unavailable("Mbps", "Link speed is not internet capacity");
    snap.adapter.errors = MetricSample::unavailable("", "Interface errors not sampled yet");
    snap.adapter.drops = MetricSample::unavailable("", "Dropped packets not sampled yet");
    snap.adapter.wifi_signal_pct =
        MetricSample::unavailable("%", "Wi-Fi signal quality not sampled yet");
    snap.self_metrics.encoder_pct =
        MetricSample::unavailable("%", "Encoder utilization reported by capture backend");
    snap.self_metrics.dropped_frames =
        MetricSample::unavailable("", "Recording dropped frames reported by capture backend");
}

#[cfg(windows)]
fn sample_cpu(monitor: &mut SystemPerfMonitor) -> Option<(f64, f64)> {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, GetProcessTimes, GetSystemTimes,
    };

    unsafe fn filetime_to_u64(ft: FILETIME) -> u64 {
        ((ft.dwHighDateTime as u64) << 32) | ft.dwLowDateTime as u64
    }

    let mut idle = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    let mut kernel = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    let mut user = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    let ok = unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) };
    if ok == 0 {
        return None;
    }
    let idle_t = unsafe { filetime_to_u64(idle) };
    let kernel_t = unsafe { filetime_to_u64(kernel) };
    let user_t = unsafe { filetime_to_u64(user) };
    // Kernel includes idle time on Windows.
    let total = kernel_t.saturating_add(user_t);
    let busy = total.saturating_sub(idle_t);

    let mut self_pct = 0.0;
    let mut creation = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    let mut exit = creation;
    let mut kernel_p = creation;
    let mut user_p = creation;
    if unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &mut creation,
            &mut exit,
            &mut kernel_p,
            &mut user_p,
        )
    } != 0
    {
        let proc = unsafe { filetime_to_u64(kernel_p).saturating_add(filetime_to_u64(user_p)) };
        let now = Instant::now();
        if let Some((prev_proc, prev_total, prev_at)) = monitor.self_prev {
            let dt_proc = proc.saturating_sub(prev_proc) as f64;
            let dt_total = total.saturating_sub(prev_total) as f64;
            let wall = now.duration_since(prev_at).as_secs_f64().max(0.001);
            let _ = wall;
            if dt_total > 0.0 {
                self_pct = (dt_proc / dt_total * 100.0).clamp(0.0, 100.0);
            }
        }
        monitor.self_prev = Some((proc, total, now));
    }

    let total_pct = if let Some((prev_busy, prev_total)) = monitor.cpu_prev {
        let db = busy.saturating_sub(prev_busy) as f64;
        let dt = total.saturating_sub(prev_total) as f64;
        if dt > 0.0 {
            Some((db / dt * 100.0).clamp(0.0, 100.0))
        } else {
            None
        }
    } else {
        None
    };
    monitor.cpu_prev = Some((busy, total));
    total_pct.map(|pct| (pct, self_pct))
}

#[cfg(windows)]
fn sample_memory() -> Option<(f64, f64, f64, f64, f64)> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

    let mut status = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        dwMemoryLoad: 0,
        ullTotalPhys: 0,
        ullAvailPhys: 0,
        ullTotalPageFile: 0,
        ullAvailPageFile: 0,
        ullTotalVirtual: 0,
        ullAvailVirtual: 0,
        ullAvailExtendedVirtual: 0,
    };
    let ok = unsafe { GlobalMemoryStatusEx(&mut status) };
    if ok == 0 {
        return None;
    }
    let used_pct = status.dwMemoryLoad as f64;
    let avail_mb = status.ullAvailPhys as f64 / (1024.0 * 1024.0);
    let commit_mb = (status
        .ullTotalPageFile
        .saturating_sub(status.ullAvailPageFile)) as f64
        / (1024.0 * 1024.0);
    let limit_mb = status.ullTotalPageFile as f64 / (1024.0 * 1024.0);

    // Working set via GetProcessMemoryInfo would need psapi; approximate with
    // unavailable until ProcessStatus feature is wired — use 0 and mark measured from status only.
    let pb_mb = working_set_mb().unwrap_or(0.0);
    Some((used_pct, avail_mb, commit_mb, limit_mb, pb_mb))
}

#[cfg(windows)]
fn working_set_mb() -> Option<f64> {
    // Minimal: use GetProcessHeap stats are not WS. Prefer ToolHelp-less path via
    // GetCurrentProcess + QueryWorkingSet is heavy. Leave 0 until ProcessStatus lands.
    // Report availability via GlobalMemoryStatusEx path only.
    let _ = ();
    None
}

#[cfg(windows)]
fn gpu_dedicated_budget_mb() -> Option<f64> {
    static BUDGET: std::sync::OnceLock<Option<f64>> = std::sync::OnceLock::new();
    *BUDGET.get_or_init(read_gpu_dedicated_budget_mb)
}

#[cfg(windows)]
fn read_gpu_dedicated_budget_mb() -> Option<f64> {
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, HKEY_LOCAL_MACHINE, KEY_READ,
    };

    let path: Vec<u16> =
        "SYSTEM\\CurrentControlSet\\Control\\Class\\{4d36e968-e325-11ce-bfc1-08002be10318}"
            .encode_utf16()
            .chain([0])
            .collect();
    let mut class_key = std::ptr::null_mut();
    let open = unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            path.as_ptr(),
            0,
            KEY_READ,
            &mut class_key,
        )
    };
    if open != 0 {
        return None;
    }
    let mut best = 0u64;
    for index in 0..32u32 {
        let mut name = [0u16; 32];
        let mut name_len = name.len() as u32;
        let status = unsafe {
            RegEnumKeyExW(
                class_key,
                index,
                name.as_mut_ptr(),
                &mut name_len,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        if status != 0 {
            break;
        }
        let mut sub = std::ptr::null_mut();
        if unsafe { RegOpenKeyExW(class_key, name.as_ptr(), 0, KEY_READ, &mut sub) } != 0 {
            continue;
        }
        let value_name: Vec<u16> = "HardwareInformation.qwMemorySize"
            .encode_utf16()
            .chain([0])
            .collect();
        let mut data = [0u8; 8];
        let mut data_len = data.len() as u32;
        let mut kind = 0u32;
        let query = unsafe {
            RegQueryValueExW(
                sub,
                value_name.as_ptr(),
                std::ptr::null_mut(),
                &mut kind,
                data.as_mut_ptr(),
                &mut data_len,
            )
        };
        unsafe {
            RegCloseKey(sub);
        }
        if query == 0 && data_len >= 8 {
            let bytes = u64::from_le_bytes(data);
            if bytes > best {
                best = bytes;
            }
        }
    }
    unsafe {
        RegCloseKey(class_key);
    }
    if best == 0 {
        None
    } else {
        Some(best as f64 / (1024.0 * 1024.0))
    }
}

/// Best-effort game FPS from RivaTuner Statistics Server shared memory (MSI Afterburner).
#[cfg(windows)]
fn sample_rtss_fps(game_pid: Option<u32>) -> Option<(f64, f64)> {
    let game_pid = game_pid?;
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::Memory::{
        MapViewOfFile, OpenFileMappingW, UnmapViewOfFile, FILE_MAP_READ,
    };

    let name: Vec<u16> = "RTSSSharedMemoryV2".encode_utf16().chain([0]).collect();
    let mapping: HANDLE = unsafe { OpenFileMappingW(FILE_MAP_READ, 0, name.as_ptr()) };
    if mapping.is_null() {
        return None;
    }
    let view = unsafe { MapViewOfFile(mapping, FILE_MAP_READ, 0, 0, 0) };
    if view.Value.is_null() {
        unsafe {
            CloseHandle(mapping);
        }
        return None;
    }
    let result = unsafe { read_rtss_fps(view.Value as *const u8, game_pid) };
    unsafe {
        UnmapViewOfFile(view);
        CloseHandle(mapping);
    }
    result
}

#[cfg(windows)]
unsafe fn read_rtss_fps(base: *const u8, game_pid: u32) -> Option<(f64, f64)> {
    // RTSSSharedMemory layout (v2.x): signature, version, app entry size/offset/count…
    if base.is_null() {
        return None;
    }
    let signature = std::ptr::read_unaligned(base as *const u32);
    // 'RTSS' or 'SDTS' (byte-reversed on some builds)
    if signature != 0x5254_5353 && signature != 0x5353_5452 {
        return None;
    }
    let version = std::ptr::read_unaligned(base.add(4) as *const u32);
    if version < 0x0002_0000 {
        return None;
    }
    let entry_size = std::ptr::read_unaligned(base.add(8) as *const u32) as usize;
    let entry_arr_offset = std::ptr::read_unaligned(base.add(12) as *const u32) as usize;
    let entry_arr_size = std::ptr::read_unaligned(base.add(16) as *const u32) as usize;
    if entry_size == 0 || entry_arr_size == 0 || entry_arr_size > 256 {
        return None;
    }
    let mut best_fps = 0.0f64;
    for i in 0..entry_arr_size {
        let entry = base.add(entry_arr_offset + i * entry_size);
        // DWORD dwProcessID at 0
        let pid = std::ptr::read_unaligned(entry as *const u32);
        if pid != game_pid {
            continue;
        }
        // float flFramerate around offset 326 in classic layouts; also try 320–340 scan.
        // Prefer documented 2.1+ layout: after 260 wchar name (520 bytes) + padding.
        // dwProcessID(4) + name[260 WCHAR]=520 → offset 524 has dwFlags; flFramerate at 532.
        for offset in [532usize, 528, 536, 324, 328, 320] {
            if offset + 4 > entry_size {
                continue;
            }
            let fps = std::ptr::read_unaligned(entry.add(offset) as *const f32) as f64;
            if (1.0..1000.0).contains(&fps) && fps > best_fps {
                best_fps = fps;
            }
        }
    }
    if best_fps < 1.0 {
        None
    } else {
        Some((best_fps, 1000.0 / best_fps))
    }
}

#[cfg(windows)]
mod windows_pdh {
    use windows_sys::Win32::System::Performance::{
        PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
        PdhGetFormattedCounterValue, PdhOpenQueryW, PDH_FMT, PDH_FMT_COUNTERVALUE,
        PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE,
    };

    // windows-sys value (0x800007D2) — not the generic Win32 MORE_DATA code.
    const PDH_MORE_DATA: u32 = windows_sys::Win32::System::Performance::PDH_MORE_DATA;
    const PDH_CSTATUS_VALID_DATA: u32 = 0;
    const PDH_CSTATUS_NEW_DATA: u32 = 1;

    pub struct PdhSample {
        pub system_gpu_pct: Option<f64>,
        pub game_gpu_pct: Option<f64>,
        pub vram_used_mb: Option<f64>,
        pub vram_budget_mb: Option<f64>,
        pub disk_active_pct: Option<f64>,
        pub disk_latency_ms: Option<f64>,
    }

    pub struct PdhSamplers {
        query: isize,
        /// GPU Engine(*) has an instance per engine per process, so collecting it is the
        /// expensive part; it lives in its own query that is collected at most every 2s.
        gpu_query: isize,
        gpu: isize,
        vram: isize,
        disk: isize,
        disk_latency: isize,
        primed: bool,
        last_gpu_read: Option<std::time::Instant>,
        cached_system_gpu: Option<f64>,
        cached_game_gpu: Option<f64>,
        cached_vram_mb: Option<f64>,
    }

    impl PdhSamplers {
        pub fn open() -> Option<Self> {
            let query = open_query()?;
            let disk = add_counter(query, r"\PhysicalDisk(_Total)\% Disk Time");
            let disk_latency = add_counter(query, r"\PhysicalDisk(_Total)\Avg. Disk sec/Transfer");
            let gpu_query = open_query().unwrap_or(0);
            let (gpu, vram) = if gpu_query == 0 {
                (0, 0)
            } else {
                (
                    add_counter(gpu_query, r"\GPU Engine(*)\Utilization Percentage"),
                    add_counter(gpu_query, r"\GPU Adapter Memory(*)\Dedicated Usage"),
                )
            };
            if gpu == 0 && vram == 0 && disk == 0 {
                unsafe {
                    PdhCloseQuery(query);
                    if gpu_query != 0 {
                        PdhCloseQuery(gpu_query);
                    }
                }
                return None;
            }
            let mut samplers = Self {
                query,
                gpu_query,
                gpu,
                vram,
                disk,
                disk_latency,
                primed: false,
                last_gpu_read: None,
                cached_system_gpu: None,
                cached_game_gpu: None,
                cached_vram_mb: None,
            };
            // Rate counters need a priming collect.
            unsafe {
                let _ = PdhCollectQueryData(samplers.query);
                if samplers.gpu_query != 0 {
                    let _ = PdhCollectQueryData(samplers.gpu_query);
                }
            }
            samplers.primed = true;
            Some(samplers)
        }

        pub fn sample(&mut self, game_pid: Option<u32>) -> Option<PdhSample> {
            if !self.primed {
                let _ = unsafe { PdhCollectQueryData(self.query) };
                self.primed = true;
                return None;
            }
            if unsafe { PdhCollectQueryData(self.query) } != 0 {
                return None;
            }
            let refresh_gpu = self.gpu_query != 0
                && self
                    .last_gpu_read
                    .is_none_or(|t| t.elapsed() >= std::time::Duration::from_secs(2));
            if refresh_gpu {
                self.last_gpu_read = Some(std::time::Instant::now());
                if unsafe { PdhCollectQueryData(self.gpu_query) } == 0 {
                    (self.cached_system_gpu, self.cached_game_gpu) =
                        read_gpu_3d(self.gpu, game_pid);
                    self.cached_vram_mb = read_counter_max_bytes_mb(self.vram);
                }
            }
            Some(PdhSample {
                system_gpu_pct: self.cached_system_gpu,
                game_gpu_pct: self.cached_game_gpu,
                vram_used_mb: self.cached_vram_mb,
                vram_budget_mb: None,
                disk_active_pct: read_counter_double(self.disk).map(|v| v.clamp(0.0, 100.0)),
                disk_latency_ms: read_counter_double(self.disk_latency).map(|v| v * 1000.0),
            })
        }
    }

    impl Drop for PdhSamplers {
        fn drop(&mut self) {
            unsafe {
                PdhCloseQuery(self.query);
                if self.gpu_query != 0 {
                    PdhCloseQuery(self.gpu_query);
                }
            }
        }
    }

    fn open_query() -> Option<isize> {
        let mut query = 0isize;
        (unsafe { PdhOpenQueryW(std::ptr::null(), 0, &mut query) } == 0).then_some(query)
    }

    fn add_counter(query: isize, path: &str) -> isize {
        let wide: Vec<u16> = path.encode_utf16().chain([0]).collect();
        let mut counter = 0isize;
        let status = unsafe { PdhAddEnglishCounterW(query, wide.as_ptr(), 0, &mut counter) };
        if status == 0 {
            counter
        } else {
            0
        }
    }

    fn read_counter_double(counter: isize) -> Option<f64> {
        if counter == 0 {
            return None;
        }
        let mut kind = 0u32;
        let mut value = PDH_FMT_COUNTERVALUE {
            CStatus: 0,
            Anonymous: unsafe { std::mem::zeroed() },
        };
        let status = unsafe {
            PdhGetFormattedCounterValue(counter, PDH_FMT_DOUBLE as PDH_FMT, &mut kind, &mut value)
        };
        if status != 0 {
            return None;
        }
        if value.CStatus != PDH_CSTATUS_VALID_DATA && value.CStatus != PDH_CSTATUS_NEW_DATA {
            return None;
        }
        let v = unsafe { value.Anonymous.doubleValue };
        if v.is_finite() {
            Some(v)
        } else {
            None
        }
    }

    fn read_gpu_3d(counter: isize, game_pid: Option<u32>) -> (Option<f64>, Option<f64>) {
        let Some(items) = read_counter_array(counter) else {
            return (None, None);
        };
        let mut system_best = 0.0f64;
        let mut system_any = false;
        let mut game_best = 0.0f64;
        let mut game_any = false;
        let pid_token = game_pid.map(|pid| format!("pid_{pid}_"));
        for (name, value) in &items {
            let lower = name.to_ascii_lowercase();
            if !lower.contains("engtype_3d") && !lower.contains("engtype_graphics") {
                continue;
            }
            if !value.is_finite() {
                continue;
            }
            let clamped = value.clamp(0.0, 100.0);
            system_best = system_best.max(clamped);
            system_any = true;
            if pid_token
                .as_ref()
                .is_some_and(|token| lower.contains(token))
            {
                game_best = game_best.max(clamped);
                game_any = true;
            }
        }
        if !system_any {
            // Fall back to max of all engines if engtype filter matched nothing.
            for (_, value) in items {
                if value.is_finite() {
                    system_best = system_best.max(value.clamp(0.0, 100.0));
                    system_any = true;
                }
            }
        }
        (
            system_any.then_some(system_best),
            game_any.then_some(game_best),
        )
    }

    fn read_counter_max_bytes_mb(counter: isize) -> Option<f64> {
        let items = read_counter_array(counter)?;
        items
            .into_iter()
            .map(|(_, v)| v)
            .filter(|v| v.is_finite() && *v > 0.0)
            .map(|v| v / (1024.0 * 1024.0))
            .max_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal))
    }

    fn read_counter_array(counter: isize) -> Option<Vec<(String, f64)>> {
        if counter == 0 {
            return None;
        }
        let mut buf_size = 0u32;
        let mut item_count = 0u32;
        let first = unsafe {
            PdhGetFormattedCounterArrayW(
                counter,
                PDH_FMT_DOUBLE as PDH_FMT,
                &mut buf_size,
                &mut item_count,
                std::ptr::null_mut(),
            )
        };
        if first != PDH_MORE_DATA || buf_size == 0 {
            return None;
        }
        let mut buffer = vec![0u8; buf_size as usize];
        let status = unsafe {
            PdhGetFormattedCounterArrayW(
                counter,
                PDH_FMT_DOUBLE as PDH_FMT,
                &mut buf_size,
                &mut item_count,
                buffer.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W,
            )
        };
        if status != 0 || item_count == 0 {
            return None;
        }
        let mut out = Vec::with_capacity(item_count as usize);
        let item_size = std::mem::size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>();
        for i in 0..item_count as usize {
            let item = unsafe {
                &*(buffer.as_ptr().add(i * item_size) as *const PDH_FMT_COUNTERVALUE_ITEM_W)
            };
            if item.FmtValue.CStatus != PDH_CSTATUS_VALID_DATA
                && item.FmtValue.CStatus != PDH_CSTATUS_NEW_DATA
            {
                continue;
            }
            let name = if item.szName.is_null() {
                String::new()
            } else {
                wide_ptr_to_string(item.szName)
            };
            let value = unsafe { item.FmtValue.Anonymous.doubleValue };
            out.push((name, value));
        }
        Some(out)
    }

    fn wide_ptr_to_string(ptr: *const u16) -> String {
        if ptr.is_null() {
            return String::new();
        }
        let mut len = 0usize;
        unsafe {
            while *ptr.add(len) != 0 {
                len += 1;
                if len > 512 {
                    break;
                }
            }
            String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn high_util_alone_is_not_enough_for_stutter_signal() {
        let mut snap = SystemSnapshot::default();
        snap.cpu.total_pct = MetricSample::measured(92.0, "%", "test");
        snap.gpu.engine_pct = MetricSample::measured(98.0, "%", "test");
        let signals = snap.signals();
        assert!(!signals.stutter_spike);
        assert!(signals.any_hardware_data);
    }

    #[test]
    fn frame_time_spike_marks_stutter() {
        let mut snap = SystemSnapshot::default();
        snap.frames.frame_time_ms = MetricSample::measured(45.0, "ms", "test");
        assert!(snap.signals().stutter_spike);
    }

    #[test]
    fn strip_shows_dashes_when_unavailable() {
        let snap = SystemSnapshot::default();
        let strip = snap.health_strip();
        assert_eq!(strip.fps, "—");
        assert_eq!(strip.tones.fps, "gray");
    }
}
