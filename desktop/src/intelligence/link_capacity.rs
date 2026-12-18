//! One-shot WAN link capacity baseline (Cloudflare speed endpoints via curl).
//!
//! This is ISP/public TCP throughput — not game UDP path health. Store once
//! (or on demand) so Live/diagnosis can compare utilization against capacity.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const CHUNK_BYTES: u64 = 25_000_000;
const UPLOAD_BYTES: usize = 8_000_000;
const DOWNLOAD_URL: &str = "https://speed.cloudflare.com/__down";
const UPLOAD_URL: &str = "https://speed.cloudflare.com/__up";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LinkCapacityBaseline {
    pub download_mbps: f64,
    pub upload_mbps: Option<f64>,
    /// Unix seconds when the test finished.
    pub measured_at: i64,
    pub source: String,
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
    let _ = tx.send(SpeedtestUpdate::Progress {
        pct: 10,
        status: "Warming up download (25 MB)…".into(),
    });
    let warmup_bps = match measure_download(CHUNK_BYTES) {
        Ok(bps) => bps,
        Err(err) => {
            let _ = tx.send(SpeedtestUpdate::Done(Err(err)));
            return;
        }
    };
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
        let _ = tx.send(SpeedtestUpdate::Done(Err(format!(
            "Speedtest download looked broken ({download_mbps:.2} Mbps). Check internet and try again."
        ))));
        return;
    }

    let _ = tx.send(SpeedtestUpdate::Progress {
        pct: 65,
        status: format!("Download {download_mbps:.0} Mbps · testing upload (8 MB)…"),
    });
    let upload_mbps = measure_upload(UPLOAD_BYTES)
        .ok()
        .map(bytes_per_sec_to_mbps)
        .filter(|v| *v >= 0.25);

    let measured_at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;

    let _ = tx.send(SpeedtestUpdate::Done(Ok(LinkCapacityBaseline {
        download_mbps,
        upload_mbps,
        measured_at,
        source: "cloudflare".into(),
    })));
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
}
