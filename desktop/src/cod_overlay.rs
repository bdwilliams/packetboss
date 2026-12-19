use crate::monitor::{self, Capture, Timestamp};
use std::{
    fs::OpenOptions,
    io::{self, BufRead, BufReader},
    process::{Child, Stdio},
    sync::mpsc,
};

const SCRIPT: &str = include_str!("cod_overlay.ps1");

#[derive(Clone, Copy)]
pub struct Sample {
    pub time: Timestamp,
    pub latency: Option<f64>,
    pub loss: Option<f64>,
    pub fps: Option<f64>,
    /// Game HUD VRAM as percent of budget when available.
    pub vram_pct: Option<f64>,
    /// Game HUD VRAM absolute usage in MB when reported as GB.
    pub vram_used_mb: Option<f64>,
}

#[derive(Default)]
pub struct Latest {
    latency: Option<(Timestamp, f64)>,
    loss: Option<(Timestamp, f64)>,
    fps: Option<(Timestamp, f64)>,
    vram_pct: Option<(Timestamp, f64)>,
    vram_used_mb: Option<(Timestamp, f64)>,
}

impl Latest {
    pub fn update(&mut self, sample: Sample) {
        if let Some(latency) = sample.latency {
            self.latency = Some((sample.time, latency));
        }
        if let Some(loss) = sample.loss {
            self.loss = Some((sample.time, loss));
        }
        if let Some(fps) = sample.fps {
            self.fps = Some((sample.time, fps));
        }
        if let Some(vram_pct) = sample.vram_pct {
            self.vram_pct = Some((sample.time, vram_pct));
        }
        if let Some(vram_used_mb) = sample.vram_used_mb {
            self.vram_used_mb = Some((sample.time, vram_used_mb));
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

    pub fn fps(&self, now: Timestamp) -> Option<f64> {
        Self::recent(self.fps, now)
    }

    pub fn vram_pct(&self, now: Timestamp) -> Option<f64> {
        Self::recent(self.vram_pct, now)
    }

    pub fn vram_used_mb(&self, now: Timestamp) -> Option<f64> {
        Self::recent(self.vram_used_mb, now)
    }

    pub fn newest_time(&self) -> Option<Timestamp> {
        [
            self.latency.map(|value| value.0),
            self.loss.map(|value| value.0),
            self.fps.map(|value| value.0),
            self.vram_pct.map(|value| value.0),
            self.vram_used_mb.map(|value| value.0),
        ]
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
        let rest = line.strip_prefix("SAMPLE|")?;
        let mut parts = rest.split('|');
        let latency = parts.next().unwrap_or_default();
        let loss = parts.next().unwrap_or_default();
        let fps = parts.next().unwrap_or_default();
        let vram = parts.next().unwrap_or_default();
        let number = |text: &str, max: f64| {
            text.replace(',', ".")
                .parse::<f64>()
                .ok()
                .filter(|value| (0.0..=max).contains(value))
        };
        let (vram_pct, vram_used_mb) = parse_vram_token(vram);
        let loss = number(loss, 100.0).filter(|value| {
            // Unlabeled top-row OCR fallback can pick up "VRAM USAGE 36%" as packet loss.
            !(vram_pct.is_some_and(|vram| (value - vram).abs() < 0.01 && *value >= 20.0))
        });
        let fps = number(fps, 1000.0)
            // CoD never shows sub-20 FPS in menus or matches; lower OCR reads are other HUD fields.
            .filter(|value| *value >= 20.0)
            // Reject when OCR grabbed the adjacent VRAM % as FPS.
            .filter(|value| {
                !vram_pct.is_some_and(|vram| (value - vram).abs() < 0.01 && *value < 60.0)
            });
        Some(Self::Sample(Sample {
            time,
            latency: number(latency, 9999.0),
            loss,
            fps,
            vram_pct,
            vram_used_mb,
        }))
    }
}

fn parse_vram_token(raw: &str) -> (Option<f64>, Option<f64>) {
    let text = raw.trim();
    if text.is_empty() {
        return (None, None);
    }
    let lower = text.to_ascii_lowercase();
    if let Some(num) = lower.strip_suffix('%') {
        let pct = num
            .replace(',', ".")
            .parse::<f64>()
            .ok()
            .filter(|v| (0.0..=100.0).contains(v));
        return (pct, None);
    }
    if let Some(num) = lower.strip_suffix("gb").or_else(|| lower.strip_suffix('g')) {
        let gb = num
            .replace(',', ".")
            .parse::<f64>()
            .ok()
            .filter(|v| (0.0..=64.0).contains(v));
        return (None, gb.map(|v| v * 1024.0));
    }
    // Bare number → treat as percent (older/partial OCR).
    let pct = text
        .replace(',', ".")
        .parse::<f64>()
        .ok()
        .filter(|v| (0.0..=100.0).contains(v));
    (pct, None)
}

pub struct Worker {
    child: Child,
    pub readings: mpsc::Receiver<Reading>,
}

impl Worker {
    pub fn start() -> io::Result<Self> {
        let mut command = powershell_from_stdin()?;
        let mut child = command
            .env_remove("PACKETBOSS_OCR_SELF_TEST")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        send_script(&mut child, SCRIPT);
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

/// PowerShell that reads its script from stdin as UTF-8.
/// EncodedCommand exceeds the Windows 32767-character limit once the HUD script includes
/// FPS/VRAM, and a script file under LocalAppData could be swapped by a standard process
/// before an elevated PowerShell runs it.
fn powershell_from_stdin() -> io::Result<std::process::Command> {
    let program = crate::elevation::system_path(r"WindowsPowerShell\v1.0\powershell.exe")?;
    let mut command = monitor::quiet(
        program
            .to_str()
            .ok_or_else(|| io::Error::other("Invalid Windows system directory"))?,
    );
    command.args([
        "-NoProfile",
        "-NonInteractive",
        "-ExecutionPolicy",
        "Bypass",
        "-Command",
        "$pbReader = [System.IO.StreamReader]::new([Console]::OpenStandardInput(), [System.Text.UTF8Encoding]::new($false)); $pbScript = $pbReader.ReadToEnd(); $pbReader.Dispose(); & ([scriptblock]::Create($pbScript))",
    ]);
    Ok(command)
}

/// Writes the script on a thread so a slow PowerShell start never blocks the caller.
fn send_script(child: &mut Child, script: &'static str) {
    if let Some(mut stdin) = child.stdin.take() {
        std::thread::spawn(move || {
            use std::io::Write;
            let _ = stdin.write_all(script.as_bytes());
        });
    }
}

// PowerShell's EncodedCommand argument is Base64-encoded UTF-16LE.
#[cfg(test)]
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
            "ReportedFps",
            "ReportedVramPercent",
            "ReportedVramMb",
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
        sample
            .fps
            .map(|value| value.to_string())
            .unwrap_or_default(),
        sample
            .vram_pct
            .map(|value| value.to_string())
            .unwrap_or_default(),
        sample
            .vram_used_mb
            .map(|value| value.to_string())
            .unwrap_or_default(),
    ])?;
    writer.flush()
}

#[cfg(test)]
#[test]
fn parses_both_metrics_and_rejects_invalid_or_missing_values() {
    let time = monitor::now();
    let Some(Reading::Sample(sample)) = Reading::parse("SAMPLE|42|24,5|120|48%", time) else {
        panic!("expected a sample");
    };
    assert_eq!((sample.latency, sample.loss), (Some(42.0), Some(24.5)));
    assert_eq!(sample.fps, Some(120.0));
    assert_eq!(sample.vram_pct, Some(48.0));

    let Some(Reading::Sample(sample)) = Reading::parse("SAMPLE||130", time) else {
        panic!("expected a sample");
    };
    assert_eq!((sample.latency, sample.loss), (None, None));

    let Some(Reading::Sample(sample)) = Reading::parse("SAMPLE|20|0|90|6.5GB", time) else {
        panic!("expected a sample");
    };
    assert_eq!(sample.fps, Some(90.0));
    assert!((sample.vram_used_mb.unwrap() - 6.5 * 1024.0).abs() < 0.01);

    let Some(Reading::Sample(sample)) = Reading::parse("SAMPLE|16||16|", time) else {
        panic!("expected a sample");
    };
    assert_eq!(sample.fps, None);
    assert_eq!(encoded_command("AB"), "QQBCAA==");
}

#[cfg(test)]
#[test]
fn ocr_script_reaches_powershell_intact_over_stdin() {
    // ScriptBlock::Create parses the whole HUD script before the probe line exits.
    let script: &'static str = Box::leak(
        format!("[Console]::WriteLine('PB-PARSED|' + [int][char]'ü'); exit 0\n{SCRIPT}")
            .into_boxed_str(),
    );
    let mut child = powershell_from_stdin()
        .unwrap()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    send_script(&mut child, script);
    let output = child.wait_with_output().unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("PB-PARSED|252"),
        "stdout: {stdout} stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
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
        fps: Some(144.0),
        vram_pct: Some(50.0),
        vram_used_mb: None,
    });
    let later = now + chrono::Duration::seconds(3);
    latest.update(Sample {
        time: later,
        latency: None,
        loss: Some(0.0),
        fps: None,
        vram_pct: None,
        vram_used_mb: None,
    });
    assert_eq!(latest.latency(later), Some(42.0));
    assert_eq!(latest.loss(later), Some(0.0));
    assert_eq!(latest.fps(later), Some(144.0));
    assert_eq!(latest.vram_pct(later), Some(50.0));
    let expired = now + chrono::Duration::seconds(7);
    assert_eq!(latest.latency(expired), None);
    assert_eq!(latest.loss(expired), Some(0.0));
}
