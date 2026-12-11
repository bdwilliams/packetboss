use crate::monitor::{self, Capture, Timestamp};
use std::{
    fs::OpenOptions,
    io::{self, BufRead, BufReader},
    path::PathBuf,
    process::{Child, Stdio},
    sync::mpsc,
};

const SCRIPT: &str = include_str!("cod_overlay.ps1");

#[derive(Clone, Copy)]
pub struct Sample {
    pub time: Timestamp,
    pub latency: Option<f64>,
    pub loss: Option<f64>,
}

#[derive(Default)]
pub struct Latest {
    latency: Option<(Timestamp, f64)>,
    loss: Option<(Timestamp, f64)>,
}

impl Latest {
    pub fn update(&mut self, sample: Sample) {
        if let Some(latency) = sample.latency {
            self.latency = Some((sample.time, latency));
        }
        if let Some(loss) = sample.loss {
            self.loss = Some((sample.time, loss));
        }
    }

    fn recent(value: Option<(Timestamp, f64)>, now: Timestamp) -> Option<f64> {
        value
            .filter(|(time, _)| (0..=6).contains(&(now - *time).num_seconds()))
            .map(|(_, value)| value)
    }

    pub fn latency(&self, now: Timestamp) -> Option<f64> {
        Self::recent(self.latency, now)
    }

    pub fn loss_sample(&self, now: Timestamp) -> Option<(Timestamp, f64)> {
        self.loss
            .filter(|(time, _)| (0..=6).contains(&(now - *time).num_seconds()))
    }

    pub fn loss(&self, now: Timestamp) -> Option<f64> {
        self.loss_sample(now).map(|(_, value)| value)
    }

    pub fn newest_time(&self) -> Option<Timestamp> {
        [self.latency.map(|value| value.0), self.loss.map(|value| value.0)]
            .into_iter()
            .flatten()
            .max()
    }
}

pub enum Reading {
    Ready,
    Phase(Timestamp, &'static str),
    HudAbsent(Timestamp),
    Sample(Sample),
    Error(String),
}

impl Reading {
    fn parse(line: &str, time: Timestamp) -> Option<Self> {
        if line == "READY" {
            return Some(Self::Ready);
        }
        if line == "HUD_ABSENT" {
            return Some(Self::HudAbsent(time));
        }
        if let Some(phase) = line.strip_prefix("PHASE|") {
            let label = match phase {
                "signing-in" => "Signing in",
                "matchmaking" => "Searching for a match",
                "pregame" => "Waiting for players",
                "postmatch" => "Post-match screen",
                _ => return None,
            };
            return Some(Self::Phase(time, label));
        }
        if let Some(message) = line.strip_prefix("ERROR|") {
            return Some(Self::Error(message.into()));
        }
        let (latency, loss) = line.strip_prefix("SAMPLE|")?.split_once('|')?;
        let number = |text: &str, max: f64| {
            text.replace(',', ".")
                .parse::<f64>()
                .ok()
                .filter(|value| (0.0..=max).contains(value))
        };
        Some(Self::Sample(Sample {
            time,
            latency: number(latency, 9999.0),
            loss: number(loss, 100.0),
        }))
    }
}

pub struct Worker {
    child: Child,
    pub readings: mpsc::Receiver<Reading>,
}

impl Worker {
    pub fn start() -> io::Result<Self> {
        let system_root = std::env::var_os("SystemRoot")
            .map(PathBuf::from)
            .ok_or_else(|| io::Error::other("Windows system directory is unavailable"))?;
        let mut command = monitor::quiet(
            system_root
                .join(r"System32\WindowsPowerShell\v1.0\powershell.exe")
                .to_str()
                .ok_or_else(|| io::Error::other("Invalid Windows system directory"))?,
        );
        let mut child = command
            .args(["-NoProfile", "-NonInteractive", "-EncodedCommand"])
            .arg(encoded_command(SCRIPT))
            .env_remove("PACKETBOSS_OCR_SELF_TEST")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let stdout = child.stdout.take().expect("stdout was piped");
        let (sender, readings) = mpsc::sync_channel(16);
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if let Some(reading) = Reading::parse(&line, monitor::now()) {
                    if let Err(mpsc::TrySendError::Disconnected(_)) = sender.try_send(reading) {
                        return;
                    }
                }
            }
        });
        Ok(Self { child, readings })
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

// PowerShell's EncodedCommand argument is Base64-encoded UTF-16LE.
fn encoded_command(script: &str) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let bytes: Vec<_> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut output = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let first = chunk[0];
        let second = chunk.get(1).copied().unwrap_or_default();
        let third = chunk.get(2).copied().unwrap_or_default();
        output.push(ALPHABET[(first >> 2) as usize] as char);
        output.push(ALPHABET[((first & 3) << 4 | second >> 4) as usize] as char);
        output.push(if chunk.len() > 1 {
            ALPHABET[((second & 15) << 2 | third >> 6) as usize] as char
        } else {
            '='
        });
        output.push(if chunk.len() > 2 {
            ALPHABET[(third & 63) as usize] as char
        } else {
            '='
        });
    }
    output
}

pub fn record(capture: &Capture, endpoint: &str, sample: Sample) -> io::Result<()> {
    let path = capture.output.join(format!(
        "PacketBoss Call of Duty Telemetry - {}.csv",
        capture.stamp
    ));
    let file = OpenOptions::new().create(true).append(true).open(path)?;
    let needs_header = file.metadata()?.len() == 0;
    let mut writer = csv::Writer::from_writer(file);
    if needs_header {
        writer.write_record([
            "Timestamp",
            "Endpoint",
            "ReportedLatencyMs",
            "ReportedLossPercent",
        ])?;
    }
    writer.write_record([
        sample.time.to_rfc3339(),
        endpoint.to_owned(),
        sample
            .latency
            .map(|value| value.to_string())
            .unwrap_or_default(),
        sample
            .loss
            .map(|value| value.to_string())
            .unwrap_or_default(),
    ])?;
    writer.flush()
}

#[cfg(test)]
#[test]
fn parses_both_metrics_and_rejects_invalid_or_missing_values() {
    let time = monitor::now();
    let Some(Reading::Sample(sample)) = Reading::parse("SAMPLE|42|24,5", time) else {
        panic!("expected a sample");
    };
    assert_eq!((sample.latency, sample.loss), (Some(42.0), Some(24.5)));

    let Some(Reading::Sample(sample)) = Reading::parse("SAMPLE||130", time) else {
        panic!("expected a sample");
    };
    assert_eq!((sample.latency, sample.loss), (None, None));
    assert_eq!(encoded_command("AB"), "QQBCAA==");
}

#[cfg(test)]
#[test]
fn a_partial_read_does_not_wipe_the_other_metric_or_refresh_its_age() {
    let now = monitor::now();
    let mut latest = Latest::default();
    latest.update(Sample {
        time: now,
        latency: Some(42.0),
        loss: Some(24.0),
    });
    let later = now + chrono::Duration::seconds(3);
    latest.update(Sample {
        time: later,
        latency: None,
        loss: Some(0.0),
    });
    assert_eq!(latest.latency(later), Some(42.0));
    assert_eq!(latest.loss(later), Some(0.0));
    let expired = now + chrono::Duration::seconds(7);
    assert_eq!(latest.latency(expired), None);
    assert_eq!(latest.loss(expired), Some(0.0));
}
