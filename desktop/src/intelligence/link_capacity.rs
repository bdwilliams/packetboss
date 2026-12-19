//! One-shot WAN link capacity baseline (Cloudflare speed endpoints via curl).
//!
//! This is ISP/public TCP throughput — not game UDP path health. Store once
//! (or on demand) so Live/diagnosis can compare utilization against capacity.

use crate::monitor;
use serde::{Deserialize, Serialize};
use std::fs;
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const CHUNK_BYTES: u64 = 25_000_000;
const UPLOAD_BYTES: usize = 8_000_000;
const DOWNLOAD_URL: &str = "https://speed.cloudflare.com/__down";
const UPLOAD_URL: &str = "https://speed.cloudflare.com/__up";
/// TCP connect RTT target used for loaded-latency samples (not ICMP, not game traffic).
const LATENCY_TARGET: Ipv4Addr = Ipv4Addr::new(1, 1, 1, 1);
const LATENCY_PORT: u16 = 443;
const IDLE_LATENCY_SECS: u64 = 2;
const LATENCY_INTERVAL: Duration = Duration::from_millis(250);
const MIN_LATENCY_SAMPLES: usize = 3;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LinkCapacityBaseline {
    pub download_mbps: f64,
    pub upload_mbps: Option<f64>,
    /// Unix seconds when the test finished.
    pub measured_at: i64,
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loaded_latency: Option<LoadedLatency>,
}

/// Latency measured while the speedtest saturates the link, compared with idle.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LoadedLatency {
    pub target: String,
    pub idle: LatencyStats,
    pub download: Option<LatencyStats>,
    pub upload: Option<LatencyStats>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct LatencyStats {
    pub attempts: usize,
    pub timeouts: usize,
    /// Only set when at least `MIN_LATENCY_SAMPLES` probes answered.
    pub median_ms: Option<f64>,
    pub p95_ms: Option<f64>,
}

impl LatencyStats {
    fn from_values(values: &[Option<f64>]) -> Self {
        let mut answered: Vec<f64> = values.iter().flatten().copied().collect();
        answered.sort_by(f64::total_cmp);
        let enough = answered.len() >= MIN_LATENCY_SAMPLES;
        Self {
            attempts: values.len(),
            timeouts: values.iter().filter(|v| v.is_none()).count(),
            median_ms: enough.then(|| percentile(&answered, 0.5)).flatten(),
            p95_ms: enough.then(|| percentile(&answered, 0.95)).flatten(),
        }
    }
}

fn percentile(sorted: &[f64], quantile: f64) -> Option<f64> {
    if sorted.is_empty() {
        return None;
    }
    let rank = ((quantile * sorted.len() as f64).ceil() as usize).clamp(1, sorted.len());
    Some(sorted[rank - 1])
}

impl LoadedLatency {
    fn from_samples(samples: &[(LatencyStage, Option<f64>)]) -> Self {
        let values = |stage: LatencyStage| -> Vec<Option<f64>> {
            samples
                .iter()
                .filter(|(s, _)| *s == stage)
                .map(|(_, ms)| *ms)
                .collect()
        };
        let stage_stats = |stage: LatencyStage| {
            let values = values(stage);
            (!values.is_empty()).then(|| LatencyStats::from_values(&values))
        };
        Self {
            target: format!("TCP to {LATENCY_TARGET}:{LATENCY_PORT}"),
            idle: LatencyStats::from_values(&values(LatencyStage::Idle)),
            download: stage_stats(LatencyStage::Download),
            upload: stage_stats(LatencyStage::Upload),
        }
    }

    pub fn summary(&self) -> String {
        let Some(idle) = self.idle.median_ms else {
            return format!(
                "Loaded latency ({}): not enough idle samples to compare.",
                self.target
            );
        };
        let stage = |label: &str, stats: &Option<LatencyStats>| match stats
            .as_ref()
            .and_then(|s| s.median_ms)
        {
            Some(loaded) => format!("{label} {loaded:.0} ms (+{:.0})", loaded - idle),
            None => format!("{label} n/a (too few samples)"),
        };
        let lost: usize = [self.download.as_ref(), self.upload.as_ref()]
            .into_iter()
            .flatten()
            .map(|s| s.timeouts)
            .sum();
        let mut text = format!(
            "Loaded latency ({}, test traffic): idle {idle:.0} ms · {} · {}",
            self.target,
            stage("download", &self.download),
            stage("upload", &self.upload),
        );
        if lost > 0 {
            text.push_str(&format!(" · {lost} probe(s) lost"));
        }
        text
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LatencyStage {
    Idle = 0,
    Download = 1,
    Upload = 2,
}

impl LatencyStage {
    fn from_u8(value: u8) -> Self {
        match value {
            1 => Self::Download,
            2 => Self::Upload,
            _ => Self::Idle,
        }
    }
}

/// Background TCP-connect RTT sampler tagged with the speedtest stage in progress.
struct LatencySampler {
    stage: Arc<AtomicU8>,
    stop: Arc<AtomicBool>,
    samples: Arc<Mutex<Vec<(LatencyStage, Option<f64>)>>>,
    worker: JoinHandle<()>,
}

impl LatencySampler {
    fn start() -> Self {
        let stage = Arc::new(AtomicU8::new(LatencyStage::Idle as u8));
        let stop = Arc::new(AtomicBool::new(false));
        let samples = Arc::new(Mutex::new(Vec::new()));
        let worker = {
            let stage = Arc::clone(&stage);
            let stop = Arc::clone(&stop);
            let samples = Arc::clone(&samples);
            std::thread::spawn(move || {
                while !stop.load(Ordering::Acquire) {
                    let current = LatencyStage::from_u8(stage.load(Ordering::Acquire));
                    let ms = monitor::tcp_time(LATENCY_TARGET, LATENCY_PORT);
                    if let Ok(mut rows) = samples.lock() {
                        rows.push((current, ms));
                    }
                    std::thread::sleep(LATENCY_INTERVAL);
                }
            })
        };
        Self {
            stage,
            stop,
            samples,
            worker,
        }
    }

    fn set_stage(&self, stage: LatencyStage) {
        self.stage.store(stage as u8, Ordering::Release);
    }

    fn finish(self) -> Vec<(LatencyStage, Option<f64>)> {
        self.stop.store(true, Ordering::Release);
        let _ = self.worker.join();
        self.samples
            .lock()
            .map(|rows| rows.clone())
            .unwrap_or_default()
    }
}

impl LinkCapacityBaseline {
    pub fn summary(&self) -> String {
        let when = format_age(self.measured_at);
        match self.upload_mbps {
            Some(up) => format!(
                "Link capacity ≈ {:.0}↓ / {:.0}↑ Mbps ({when}, Cloudflare)",
                self.download_mbps, up
            ),
            None => format!(
                "Link capacity ≈ {:.0} Mbps down ({when}, Cloudflare)",
                self.download_mbps
            ),
        }
    }

    /// Single number for congestion math — prefer download (common bottleneck).
    pub fn capacity_mbps(&self) -> f64 {
        self.download_mbps
    }
}

pub fn load(workspace: &Path) -> Option<LinkCapacityBaseline> {
    let path = storage_path(workspace);
    let bytes = fs::read(&path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

pub fn save(workspace: &Path, baseline: &LinkCapacityBaseline) -> Result<(), String> {
    let work = workspace.join("work");
    fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    let pending = work.join("packetboss-link-capacity.tmp");
    let file = storage_path(workspace);
    let data = serde_json::to_vec_pretty(baseline).map_err(|e| e.to_string())?;
    fs::write(&pending, data).map_err(|e| e.to_string())?;
    fs::rename(pending, file).map_err(|e| e.to_string())
}

fn storage_path(workspace: &Path) -> PathBuf {
    workspace.join("work/packetboss-link-capacity.json")
}

#[derive(Clone, Debug)]
pub enum SpeedtestUpdate {
    Progress { pct: u8, status: String },
    Done(Result<LinkCapacityBaseline, String>),
}

/// Blocking download (+ optional upload) speed sample with stage progress updates.
pub fn run_speedtest_with_progress(tx: &std::sync::mpsc::Sender<SpeedtestUpdate>) {
    let latency = LatencySampler::start();
    let throughput = measure_throughput(tx, &latency);
    let samples = latency.finish();
    let (download_mbps, upload_mbps) = match throughput {
        Ok(rates) => rates,
        Err(err) => {
            let _ = tx.send(SpeedtestUpdate::Done(Err(err)));
            return;
        }
    };

    let measured_at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;

    let _ = tx.send(SpeedtestUpdate::Done(Ok(LinkCapacityBaseline {
        download_mbps,
        upload_mbps,
        measured_at,
        source: "cloudflare".into(),
        loaded_latency: Some(LoadedLatency::from_samples(&samples)),
    })));
}

fn measure_throughput(
    tx: &std::sync::mpsc::Sender<SpeedtestUpdate>,
    latency: &LatencySampler,
) -> Result<(f64, Option<f64>), String> {
    let _ = tx.send(SpeedtestUpdate::Progress {
        pct: 2,
        status: format!("Measuring idle latency ({IDLE_LATENCY_SECS} s)…"),
    });
    std::thread::sleep(Duration::from_secs(IDLE_LATENCY_SECS));
    latency.set_stage(LatencyStage::Download);
    let _ = tx.send(SpeedtestUpdate::Progress {
        pct: 10,
        status: "Warming up download (25 MB)…".into(),
    });
    let warmup_bps = measure_download(CHUNK_BYTES)?;
    let warmup_mbps = bytes_per_sec_to_mbps(warmup_bps);
    // One short TCP stream cannot fill a multi-gig line, so faster links get more
    // parallel streams with several reused-connection chunks each.
    let (streams, chunks) = if warmup_mbps >= 200.0 {
        (6, 4)
    } else if warmup_mbps >= 50.0 {
        (4, 2)
    } else {
        (1, 1)
    };
    let mut download_mbps = warmup_mbps;
    if streams > 1 {
        let _ = tx.send(SpeedtestUpdate::Progress {
            pct: 30,
            status: format!(
                "Warm-up {warmup_mbps:.0} Mbps · testing {streams} parallel streams ({} MB)…",
                streams * chunks * CHUNK_BYTES as usize / 1_000_000
            ),
        });
        if let Ok(bps) = measure_download_parallel(streams, chunks) {
            download_mbps = download_mbps.max(bytes_per_sec_to_mbps(bps));
        }
    }
    if download_mbps < 0.5 {
        return Err(format!(
            "Speedtest download looked broken ({download_mbps:.2} Mbps). Check internet and try again."
        ));
    }

    let _ = tx.send(SpeedtestUpdate::Progress {
        pct: 65,
        status: format!("Download {download_mbps:.0} Mbps · testing upload (8 MB)…"),
    });
    latency.set_stage(LatencyStage::Upload);
    let upload_mbps = measure_upload(UPLOAD_BYTES)
        .ok()
        .map(bytes_per_sec_to_mbps)
        .filter(|v| *v >= 0.25);

    Ok((download_mbps, upload_mbps))
}

fn measure_download(bytes: u64) -> Result<f64, String> {
    let url = format!("{DOWNLOAD_URL}?bytes={bytes}");
    let mut cmd = Command::new("curl");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let output = cmd
        .args([
            "-fsSL",
            "--max-time",
            "90",
            "-A",
            "PacketBoss-LinkCapacity/1.0",
            "-o",
            null_sink(),
            "-w",
            "%{speed_download}",
            &url,
        ])
        .output()
        .map_err(|e| format!("curl failed to start (needed for speedtest): {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "Speedtest download failed: {}",
            stderr.trim().chars().take(160).collect::<String>()
        ));
    }
    parse_speed(&output.stdout)
}

/// Aggregate throughput of `streams` concurrent curl processes, each downloading
/// `chunks` sequential chunks over one kept-alive connection.
fn measure_download_parallel(streams: usize, chunks: usize) -> Result<f64, String> {
    let url = format!("{DOWNLOAD_URL}?bytes={CHUNK_BYTES}&n=[1-{chunks}]");
    let started = std::time::Instant::now();
    let workers: Vec<_> = (0..streams)
        .map(|_| {
            let url = url.clone();
            std::thread::spawn(move || -> u64 {
                let mut cmd = Command::new("curl");
                #[cfg(windows)]
                {
                    use std::os::windows::process::CommandExt;
                    cmd.creation_flags(0x0800_0000);
                }
                let Ok(output) = cmd
                    .args([
                        "-s",
                        "--max-time",
                        "60",
                        "-A",
                        "PacketBoss-LinkCapacity/1.0",
                        "-w",
                        "%{stderr}%{size_download}\\n",
                        &url,
                    ])
                    .stdout(std::process::Stdio::null())
                    .output()
                else {
                    return 0;
                };
                String::from_utf8_lossy(&output.stderr)
                    .lines()
                    .filter_map(|line| line.trim().parse::<u64>().ok())
                    .sum()
            })
        })
        .collect();
    let total: u64 = workers
        .into_iter()
        .map(|worker| worker.join().unwrap_or(0))
        .sum();
    let secs = started.elapsed().as_secs_f64();
    if total == 0 || secs <= 0.0 {
        return Err("Parallel speedtest downloaded nothing.".into());
    }
    Ok(total as f64 / secs)
}

fn measure_upload(bytes: usize) -> Result<f64, String> {
    let dir = std::env::temp_dir();
    let path = dir.join(format!(
        "packetboss-speedtest-up-{}.bin",
        std::process::id()
    ));
    let payload = vec![0u8; bytes];
    fs::write(&path, &payload).map_err(|e| format!("Could not write upload probe: {e}"))?;
    let path_str = path.to_string_lossy().into_owned();
    let result = (|| {
        let output = Command::new("curl")
            .args([
                "-fsSL",
                "--max-time",
                "90",
                "-A",
                "PacketBoss-LinkCapacity/1.0",
                "-X",
                "POST",
                "-H",
                "Content-Type: application/octet-stream",
                "--data-binary",
                &format!("@{path_str}"),
                "-o",
                null_sink(),
                "-w",
                "%{speed_upload}",
                UPLOAD_URL,
            ])
            .output()
            .map_err(|e| format!("curl upload failed to start: {e}"))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(format!(
                "Speedtest upload failed: {}",
                stderr.trim().chars().take(160).collect::<String>()
            ));
        }
        parse_speed(&output.stdout)
    })();
    let _ = fs::remove_file(&path);
    result
}

fn parse_speed(stdout: &[u8]) -> Result<f64, String> {
    let text = String::from_utf8_lossy(stdout).trim().to_string();
    text.parse::<f64>()
        .map_err(|_| format!("Could not parse curl speed output: {text}"))
}

fn bytes_per_sec_to_mbps(bps: f64) -> f64 {
    (bps * 8.0) / 1_000_000.0
}

fn null_sink() -> &'static str {
    #[cfg(windows)]
    {
        "NUL"
    }
    #[cfg(not(windows))]
    {
        "/dev/null"
    }
}

fn format_age(measured_at: i64) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or(Duration::ZERO)
        .as_secs() as i64;
    let age = (now - measured_at).max(0);
    if age < 60 {
        "just now".into()
    } else if age < 3600 {
        format!("{}m ago", age / 60)
    } else if age < 86_400 {
        format!("{}h ago", age / 3600)
    } else {
        format!("{}d ago", age / 86_400)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mbps_conversion() {
        assert!((bytes_per_sec_to_mbps(12_500_000.0) - 100.0).abs() < 0.01);
    }

    #[test]
    fn latency_stats_count_timeouts_and_require_enough_answers() {
        let stats = LatencyStats::from_values(&[Some(10.0), Some(12.0), Some(14.0), None]);
        assert_eq!(stats.attempts, 4);
        assert_eq!(stats.timeouts, 1);
        assert_eq!(stats.median_ms, Some(12.0));
        assert_eq!(stats.p95_ms, Some(14.0));

        let sparse = LatencyStats::from_values(&[Some(10.0), None, None]);
        assert_eq!(sparse.median_ms, None);
        assert_eq!(sparse.timeouts, 2);
    }

    #[test]
    fn loaded_latency_reports_increase_per_stage_with_loss() {
        let mut samples = vec![
            (LatencyStage::Idle, Some(14.0)),
            (LatencyStage::Idle, Some(15.0)),
            (LatencyStage::Idle, Some(16.0)),
        ];
        samples.extend([
            (LatencyStage::Download, Some(120.0)),
            (LatencyStage::Download, Some(130.0)),
            (LatencyStage::Download, Some(140.0)),
            (LatencyStage::Upload, Some(200.0)),
            (LatencyStage::Upload, None),
            (LatencyStage::Upload, Some(260.0)),
            (LatencyStage::Upload, Some(280.0)),
        ]);
        let loaded = LoadedLatency::from_samples(&samples);
        assert_eq!(loaded.idle.median_ms, Some(15.0));
        assert_eq!(
            loaded.download.as_ref().and_then(|s| s.median_ms),
            Some(130.0)
        );
        let summary = loaded.summary();
        assert!(summary.contains("idle 15 ms"), "{summary}");
        assert!(summary.contains("download 130 ms (+115)"), "{summary}");
        assert!(summary.contains("upload 260 ms (+245)"), "{summary}");
        assert!(summary.contains("1 probe(s) lost"), "{summary}");
    }

    #[test]
    fn baseline_without_loaded_latency_still_loads() {
        let json =
            r#"{"download_mbps":500.0,"upload_mbps":20.0,"measured_at":0,"source":"cloudflare"}"#;
        let baseline: LinkCapacityBaseline = serde_json::from_str(json).expect("old baseline");
        assert!(baseline.loaded_latency.is_none());
        assert_eq!(baseline.download_mbps, 500.0);
    }
}
