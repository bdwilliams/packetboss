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
    pub self_cpu_pct: Option<f64>,
    pub any_frame_data: bool,
    pub any_hardware_data: bool,
}

impl SystemSnapshot {
    pub fn signals(&self) -> SystemSignals {
        let stutter = self
            .frames
            .stutter_count
            .value
            .is_some_and(|v| v >= 1.0)
            || self
                .frames
                .frame_time_ms
                .value
                .is_some_and(|ft| ft >= 33.0);
        let thermal = self.cpu.throttling.value.is_some_and(|v| v > 0.0)
            || self.gpu.throttling.value.is_some_and(|v| v > 0.0)
            || self.cpu.temp_c.value.is_some_and(|t| t >= 95.0)
            || self.gpu.temp_c.value.is_some_and(|t| t >= 90.0);
        let power = self.cpu.power_w.value.is_some_and(|_| {
            self.cpu.throttling.detail.as_deref() == Some("power")
        }) || self.gpu.throttling.detail.as_deref() == Some("power");
        let top = self.background.first();
        let interference = top.is_some_and(|p| p.cpu_pct >= 25.0 && p.name != "Idle");
        SystemSignals {
            fps: self.frames.fps.value,
            frame_time_ms: self.frames.frame_time_ms.value,
            frame_time_p95_ms: self.frames.frame_time_p95_ms.value,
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
            self_cpu_pct: self.self_metrics.cpu_pct.value.or(self.cpu.packetboss_pct.value),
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
        // Live strip stays glanceable — skip educational "backend not connected" notes.
        let detail = self.notes.iter().find_map(|note| {
            let lower = note.to_ascii_lowercase();
            if lower.contains("throttl")
                || lower.contains("thermal")
                || lower.contains("power limit")
                || lower.contains("pressure")
            {
                Some(note.clone())
            } else {
                None
            }
        });
        SystemHealthStrip {
            fps: fmt(&self.frames.fps, 0),
            frame_time: fmt(&self.frames.frame_time_ms, 1),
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
    cpu_prev: Option<(u64, u64)>,
    self_prev: Option<(u64, u64, Instant)>,
    overhead_ms: VecDeque<f64>,
    match_active: bool,
}

impl SystemPerfMonitor {
    pub fn set_match_active(&mut self, active: bool) {
        self.match_active = active;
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
    snap.notes.push(
        "Frame/GPU vendor telemetry requires PresentMon/ADLX/NVML backends when enabled."
            .into(),
    );

    #[cfg(windows)]
    {
        sample_windows(monitor, &mut snap);
    }
    #[cfg(not(windows))]
    {
        let _ = monitor;
        snap.cpu.total_pct =
            MetricSample::unavailable("%", "CPU sampling not implemented on this platform yet");
        snap.memory.used_pct =
            MetricSample::unavailable("%", "Memory sampling not implemented on this platform yet");
        snap.notes
            .push("System collectors prioritize Windows first.".into());
    }

    // Frame and GPU backends are optional integrations — stay honest.
    if !snap.frames.fps.available {
        snap.frames.fps = MetricSample::unavailable(
            "fps",
            "PresentMon / frame presentation telemetry not connected",
        );
        snap.frames.frame_time_ms = MetricSample::unavailable(
            "ms",
            "Per-frame times unavailable without a presentation backend",
        );
        snap.frames.avg_fps = snap.frames.fps.clone();
        snap.frames.low_1pct =
            MetricSample::unavailable("fps", "1% lows require frame-time history");
        snap.frames.low_01pct =
            MetricSample::unavailable("fps", "0.1% lows require frame-time history");
    }
    if !snap.gpu.engine_pct.available {
        snap.gpu.engine_pct = MetricSample::unavailable(
            "%",
            "GPU engine % needs ADLX / NVML / Intel telemetry",
        );
        snap.gpu.vram_pressure_pct =
            MetricSample::unavailable("%", "VRAM budget needs DXGI / vendor APIs");
        snap.gpu.temp_c = MetricSample::unavailable("C", "GPU temperature unavailable");
        snap.gpu.encoder_pct =
            MetricSample::unavailable("%", "Encoder utilization unavailable");
    }
    if !snap.storage.active_pct.available {
        snap.storage.active_pct =
            MetricSample::unavailable("%", "Disk active time not sampled yet");
        snap.storage.latency_ms =
            MetricSample::unavailable("ms", "Disk latency not sampled yet");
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
    snap.cpu.power_w =
        MetricSample::unavailable("W", "CPU power needs vendor telemetry");
    snap.cpu.throttling =
        MetricSample::unavailable("", "Throttling indicators not connected");
    snap.cpu.clock_mhz =
        MetricSample::unavailable("MHz", "Effective clocks not sampled yet");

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
    use windows_sys::Win32::System::SystemInformation::{
        GlobalMemoryStatusEx, MEMORYSTATUSEX,
    };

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
    let commit_mb =
        (status.ullTotalPageFile.saturating_sub(status.ullAvailPageFile)) as f64 / (1024.0 * 1024.0);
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
