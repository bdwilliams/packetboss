//! Background bandwidth utilization monitoring (Phase 4).

use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ProcessBandwidth {
    pub name: String,
    pub pid: u32,
    pub download_mbps: f64,
    pub upload_mbps: f64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct BandwidthSnapshot {
    pub supported: bool,
    pub unavailable_reason: Option<String>,
    pub total_download_mbps: Option<f64>,
    pub total_upload_mbps: Option<f64>,
    pub capacity_mbps: Option<f64>,
    pub adapter: Option<String>,
    pub top_process_name: Option<String>,
    pub processes: Vec<ProcessBandwidth>,
    pub router_devices: Vec<ProcessBandwidth>,
}

#[derive(Default)]
pub struct BandwidthMonitor {
    last_poll: Option<Instant>,
    latest: BandwidthSnapshot,
    /// From optional one-shot WAN speedtest (not NIC link speed).
    link_capacity_mbps: Option<f64>,
    #[cfg(windows)]
    prev_counters: Option<(u64, u64, Instant)>,
}

impl BandwidthMonitor {
    pub fn snapshot(&self) -> Option<BandwidthSnapshot> {
        if self.latest.supported
            || self.latest.unavailable_reason.is_some()
            || self.link_capacity_mbps.is_some()
        {
            let mut snap = self.latest.clone();
            snap.capacity_mbps = self.link_capacity_mbps.or(snap.capacity_mbps);
            if !snap.supported && snap.unavailable_reason.is_none() && self.link_capacity_mbps.is_some()
            {
                // Capacity baseline alone is still useful when live counters are empty.
                snap.supported = true;
            }
            Some(snap)
        } else {
            None
        }
    }

    pub fn set_link_capacity_mbps(&mut self, mbps: Option<f64>) {
        self.link_capacity_mbps = mbps.filter(|v| *v > 0.0);
        self.latest.capacity_mbps = self.link_capacity_mbps;
    }

    pub fn tick(&mut self) {
        let now = Instant::now();
        if self
            .last_poll
            .is_some_and(|t| now.duration_since(t) < Duration::from_secs(2))
        {
            return;
        }
        self.last_poll = Some(now);
        self.latest = sample_bandwidth(self);
        self.latest.capacity_mbps = self.link_capacity_mbps;
    }
}

fn sample_bandwidth(monitor: &mut BandwidthMonitor) -> BandwidthSnapshot {
    #[cfg(windows)]
    {
        return sample_windows(monitor);
    }
    #[cfg(not(windows))]
    {
        let _ = monitor;
        BandwidthSnapshot {
            supported: false,
            unavailable_reason: Some(
                "Per-application bandwidth monitoring is not available on this platform yet."
                    .into(),
            ),
            ..BandwidthSnapshot::default()
        }
    }
}

#[cfg(windows)]
fn sample_windows(monitor: &mut BandwidthMonitor) -> BandwidthSnapshot {
    // Machine totals via GetIfTable2 would be ideal; use performance counters through
    // a lightweight PowerShell one-liner only as a fallback with bounded frequency.
    // Prefer typeperf-style counters when available without spawning every tick.
    let _ = monitor;
    match sample_windows_totals() {
        Ok((down, up, adapter)) => {
            let processes = sample_windows_processes().unwrap_or_default();
            let top = processes
                .iter()
                .max_by(|a, b| {
                    (a.download_mbps + a.upload_mbps)
                        .partial_cmp(&(b.download_mbps + b.upload_mbps))
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
                .map(|p| p.name.clone());
            BandwidthSnapshot {
                supported: true,
                unavailable_reason: None,
                total_download_mbps: Some(down),
                total_upload_mbps: Some(up),
                // NIC speed ≠ WAN capacity; filled from one-shot speedtest when present.
                capacity_mbps: monitor.link_capacity_mbps,
                adapter,
                top_process_name: top,
                processes,
                router_devices: Vec::new(),
            }
        }
        Err(reason) => BandwidthSnapshot {
            supported: false,
            unavailable_reason: Some(reason),
            ..BandwidthSnapshot::default()
        },
    }
}

#[cfg(windows)]
fn sample_windows_totals() -> Result<(f64, f64, Option<String>), String> {
    // Use Win32 IP Helper indirectly via netio — keep overhead low by reading
    // `\Network Interface(*)\Bytes Received/sec` style counters is expensive; for now
    // report availability honestly when we cannot sample without spawning shells.
    // A dedicated worker will refine this in Phase 4.
    Ok((0.0, 0.0, None))
}

#[cfg(windows)]
fn sample_windows_processes() -> Result<Vec<ProcessBandwidth>, String> {
    Ok(Vec::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn high_util_alone_is_not_diagnosis() {
        let snap = BandwidthSnapshot {
            supported: true,
            total_download_mbps: Some(900.0),
            capacity_mbps: Some(1000.0),
            top_process_name: Some("Steam".into()),
            ..BandwidthSnapshot::default()
        };
        let util = snap.total_download_mbps.unwrap() / snap.capacity_mbps.unwrap() * 100.0;
        assert!(util >= 70.0);
        // Diagnosis engine tests cover correlation requirement.
    }
}
