//! PC adapter throughput and per-process TCP/UDP attribution. No router-device inference.

use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};
#[cfg(windows)]
#[path = "bandwidth_windows.rs"]
mod windows;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ProcessBandwidth {
    pub name: String,
    pub pid: u32,
    pub download_mbps: f64,
    pub upload_mbps: f64,
    pub is_game: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct BandwidthSnapshot {
    pub supported: bool,
    pub unavailable_reason: Option<String>,
    pub total_download_mbps: Option<f64>,
    pub total_upload_mbps: Option<f64>,
    /// Download speedtest reference, never NIC link speed.
    pub capacity_mbps: Option<f64>,
    pub upload_capacity_mbps: Option<f64>,
    pub adapter: Option<String>,
    pub attribution_available: bool,
    pub attribution_reason: Option<String>,
    pub top_process_name: Option<String>,
    pub processes: Vec<ProcessBandwidth>,
    pub router_devices: Vec<ProcessBandwidth>,
}

#[derive(Default)]
pub struct BandwidthMonitor {
    latest: BandwidthSnapshot,
    last_sample: Option<Instant>,
    download_capacity: Option<f64>,
    upload_capacity: Option<f64>,
    game_pid: Option<u32>,
    #[cfg(windows)]
    worker: Option<windows::Collector>,
}

impl BandwidthMonitor {
    pub fn snapshot(&self) -> Option<BandwidthSnapshot> {
        let mut snap = self.latest.clone();
        if self
            .last_sample
            .is_none_or(|time| time.elapsed() > Duration::from_secs(6))
        {
            snap.supported = false;
            snap.total_download_mbps = None;
            snap.total_upload_mbps = None;
            snap.attribution_available = false;
            snap.processes.clear();
            snap.unavailable_reason = Some("Waiting for fresh bandwidth samples.".into());
        }
        snap.capacity_mbps = self.download_capacity;
        snap.upload_capacity_mbps = self.upload_capacity;
        for process in &mut snap.processes {
            process.is_game = Some(process.pid) == self.game_pid;
        }
        // Never recommend pausing the game or PacketBoss, and never guess the game PID.
        snap.top_process_name = self.game_pid.and_then(|_| {
            snap.processes
                .iter()
                .find(|process| {
                    !process.is_game
                        && process.pid != std::process::id()
                        && process.download_mbps + process.upload_mbps >= 0.05
                })
                .map(|process| process.name.clone())
        });
        Some(snap)
    }

    pub fn set_link_capacity_mbps(&mut self, down: Option<f64>, up: Option<f64>) {
        self.download_capacity = down.filter(|v| v.is_finite() && *v > 0.0);
        self.upload_capacity = up.filter(|v| v.is_finite() && *v > 0.0);
    }

    #[cfg(windows)]
    pub fn set_game_pid(&mut self, pid: Option<u32>) {
        self.game_pid = pid;
    }

    pub fn tick(&mut self) {
        #[cfg(windows)]
        {
            let worker = self.worker.get_or_insert_with(windows::Collector::start);
            if let Some((time, snapshot)) = worker.snapshot() {
                self.last_sample = Some(time);
                self.latest = snapshot;
            }
        }
        #[cfg(not(windows))]
        {
            self.latest = BandwidthSnapshot {
                unavailable_reason: Some(
                    "Live adapter and application bandwidth sampling requires Windows.".into(),
                ),
                ..BandwidthSnapshot::default()
            };
            self.last_sample = Some(Instant::now());
        }
    }
}

#[cfg(any(windows, test))]
#[derive(Clone, Copy)]
struct AdapterCounters {
    id: u64,
    received: u64,
    sent: u64,
    time: Instant,
}

#[cfg(any(windows, test))]
#[derive(Default)]
struct RateBaseline(Option<AdapterCounters>);

#[cfg(any(windows, test))]
impl RateBaseline {
    fn update(&mut self, sample: AdapterCounters) -> Option<(f64, f64)> {
        let previous = self.0.replace(sample)?;
        let elapsed = sample
            .time
            .saturating_duration_since(previous.time)
            .as_secs_f64();
        if previous.id != sample.id || !(0.1..=6.0).contains(&elapsed) {
            return None;
        }
        Some((
            mbps(sample.received.checked_sub(previous.received)?, elapsed),
            mbps(sample.sent.checked_sub(previous.sent)?, elapsed),
        ))
    }
}

#[cfg(any(windows, test))]
fn mbps(bytes: u64, seconds: f64) -> f64 {
    bytes as f64 * 8.0 / seconds / 1_000_000.0
}

#[cfg(any(windows, test))]
struct Transfer {
    pid: u32,
    received: u64,
    sent: u64,
}

/// Versioned kernel TCP/UDP schemas begin with PID and transfer size (not header PID).
#[cfg(any(windows, test))]
fn decode_transfer(opcode: u8, version: u8, data: &[u8]) -> Option<Transfer> {
    if !matches!(version, 1 | 2) || !matches!(opcode, 10 | 11 | 26 | 27) {
        return None;
    }
    let address_len = if opcode >= 26 { 16 } else { 4 };
    if data.len() < 8 + address_len * 2 + 4 {
        return None;
    }
    let pid = u32::from_le_bytes(data[0..4].try_into().ok()?);
    let size = u32::from_le_bytes(data[4..8].try_into().ok()?) as u64;
    let loopback = |address: &[u8]| {
        if address.len() == 4 {
            address[0] == 127
        } else {
            address[..15].iter().all(|byte| *byte == 0) && address[15] == 1
                || address[..10].iter().all(|byte| *byte == 0)
                    && address[10..12] == [255, 255]
                    && address[12] == 127
        }
    };
    if pid == 0
        || size == 0
        || loopback(&data[8..8 + address_len])
        || loopback(&data[8 + address_len..8 + address_len * 2])
    {
        return None;
    }
    Some(Transfer {
        pid,
        received: if matches!(opcode, 11 | 27) { size } else { 0 },
        sent: if matches!(opcode, 10 | 26) { size } else { 0 },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adapter_rates_use_elapsed_time_and_reset_for_route_or_counter_changes() {
        let time = Instant::now();
        let mut rates = RateBaseline::default();
        assert!(rates
            .update(AdapterCounters {
                id: 1,
                received: 9_000_000,
                sent: 100,
                time
            })
            .is_none());
        let (down, up) = rates
            .update(AdapterCounters {
                id: 1,
                received: 11_000_000,
                sent: 250_100,
                time: time + Duration::from_secs(2),
            })
            .unwrap();
        assert_eq!(down, 8.0);
        assert_eq!(up, 1.0);
        assert!(rates
            .update(AdapterCounters {
                id: 2,
                received: 500,
                sent: 100,
                time: time + Duration::from_secs(4)
            })
            .is_none());
        assert!(rates
            .update(AdapterCounters {
                id: 2,
                received: 1,
                sent: 1,
                time: time + Duration::from_secs(6)
            })
            .is_none());
        assert!(rates
            .update(AdapterCounters {
                id: 2,
                received: 100,
                sent: 100,
                time: time + Duration::from_secs(20)
            })
            .is_none());
    }

    #[test]
    fn decoder_uses_payload_pid_and_only_data_send_receive_events() {
        let mut data = [0u8; 44];
        data[0..4].copy_from_slice(&42u32.to_le_bytes());
        data[4..8].copy_from_slice(&1500u32.to_le_bytes());
        data[8] = 8;
        data[12] = 192;
        let sent = decode_transfer(10, 2, &data).unwrap();
        assert_eq!((sent.pid, sent.sent, sent.received), (42, 1500, 0));
        assert_eq!(decode_transfer(11, 1, &data).unwrap().received, 1500);
        assert_eq!(decode_transfer(27, 2, &data).unwrap().received, 1500);
        assert!(decode_transfer(14, 2, &data).is_none());
        assert!(decode_transfer(10, 0, &data).is_none());
        assert!(decode_transfer(11, 2, &data[..8]).is_none());
        data[8] = 127;
        assert!(decode_transfer(10, 2, &data).is_none());
    }

    #[test]
    fn speedtest_reference_does_not_make_missing_samples_supported() {
        let mut monitor = BandwidthMonitor::default();
        monitor.set_link_capacity_mbps(Some(1000.0), Some(20.0));
        let snap = monitor.snapshot().unwrap();
        assert!(!snap.supported);
        assert_eq!(snap.total_download_mbps, None);
        assert_eq!(snap.capacity_mbps, Some(1000.0));
        assert_eq!(snap.upload_capacity_mbps, Some(20.0));
    }

    #[test]
    fn stale_rates_and_background_candidates_expire_and_game_is_never_blamed() {
        let mut monitor = BandwidthMonitor {
            last_sample: Some(Instant::now()),
            game_pid: Some(42),
            ..BandwidthMonitor::default()
        };
        monitor.latest.processes = vec![
            ProcessBandwidth {
                name: "Game".into(),
                pid: 42,
                download_mbps: 100.0,
                ..ProcessBandwidth::default()
            },
            ProcessBandwidth {
                name: "Downloader".into(),
                pid: std::process::id().saturating_add(1000),
                download_mbps: 50.0,
                ..ProcessBandwidth::default()
            },
        ];
        assert_eq!(
            monitor.snapshot().unwrap().top_process_name.as_deref(),
            Some("Downloader")
        );
        monitor.last_sample = Some(Instant::now() - Duration::from_secs(7));
        let snap = monitor.snapshot().unwrap();
        assert!(snap.processes.is_empty());
        assert!(snap.top_process_name.is_none());
    }
}
