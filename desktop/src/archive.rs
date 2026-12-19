use crate::monitor::{self, Capture, Endpoint, Event, Method, Probe, Severity, Timestamp};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Entry {
    pub title: String,
    pub details: Vec<String>,
    pub outcome: Option<String>,
    #[serde(rename = "gameplayEndpoint")]
    pub endpoint: Option<String>,
    #[serde(rename = "serverTransport")]
    pub server_transport: Option<String>,
    #[serde(rename = "observedEndpoints")]
    pub observed_endpoints: Vec<String>,
    pub capture: Option<String>,
    pub stamp: Option<String>,
    pub events: Vec<Event>,
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, String> {
    let contents = fs::read_to_string(path).map_err(|error| error.to_string())?;
    serde_json::from_str(contents.trim_start_matches('\u{feff}')).map_err(|error| error.to_string())
}

pub fn workspace() -> Result<PathBuf, String> {
    let configured = std::env::var_os("PACKETBOSS_WORKSPACE").map(PathBuf::from);
    let local = std::env::current_exe()
        .ok()
        .and_then(|exe| {
            exe.parent().and_then(|parent| {
                parent
                    .ancestors()
                    .take(5)
                    .find_map(|dir| fs::read_to_string(dir.join("workspace.local.txt")).ok())
            })
        })
        .map(|text| PathBuf::from(text.trim().trim_start_matches('\u{feff}')));
    let root = configured
        .or(local)
        .or_else(|| dirs::data_local_dir().map(|path| path.join("PacketBoss")))
        .ok_or("No local workspace directory available")?;
    fs::create_dir_all(root.join("work")).map_err(|error| error.to_string())?;
    fs::create_dir_all(root.join("outputs")).map_err(|error| error.to_string())?;
    Ok(root)
}

pub fn entries(root: &Path) -> Result<Vec<Entry>, String> {
    let work = root.join("work");
    let mut files = fs::read_dir(&work)
        .map_err(|error| error.to_string())?
        .flatten()
        .map(|file| file.path())
        .filter(|path| {
            path.file_name()
                .and_then(|x| x.to_str())
                .is_some_and(|name| name.starts_with("monitor-entry-") && name.ends_with(".json"))
        })
        .collect::<Vec<_>>();
    files.sort_by(|a, b| b.cmp(a));
    let mut entries = Vec::new();
    for file in files {
        entries.push(read_json(&file).map_err(|error| format!("{}: {error}", file.display()))?);
    }
    let history = work.join("dashboard-history.json");
    if history.is_file() {
        entries.extend(read_json::<Vec<Entry>>(&history)?);
    }
    Ok(entries)
}

pub fn stamps(root: &Path) -> Vec<String> {
    let Ok(files) = fs::read_dir(root.join("outputs")) else {
        return Vec::new();
    };
    let mut names = files
        .flatten()
        .filter_map(|file| {
            let name = file.file_name().into_string().ok()?;
            let (prefix, stamp) = name.strip_suffix(".csv")?.split_once(" - ")?;
            matches!(prefix, "Expanded ICMP" | "Expanded TCP").then(|| stamp.to_owned())
        })
        .collect::<Vec<_>>();
    names.sort_unstable_by(|a, b| b.cmp(a));
    names.dedup();
    names
}

/// Polled every second while idle, so only the newest stamps are checked. A capture being
/// written right now is always among the most recent, and stamps sort chronologically.
pub fn current_external(root: &Path) -> Option<String> {
    let output = root.join("outputs");
    let work = root.join("work");
    stamps(root).into_iter().take(5).find(|stamp| {
        if work.join(format!("monitor-entry-{stamp}.json")).is_file() {
            return false;
        }
        let changed = fs::metadata(output.join(format!("Expanded ICMP - {stamp}.csv")))
            .and_then(|file| file.modified());
        changed
            .ok()
            .and_then(|time| time.elapsed().ok())
            .is_some_and(|age| age.as_secs() < 12)
    })
}

pub fn capture_probes(root: &Path, stamp: &str, recent: bool) -> Vec<Probe> {
    let output = root.join("outputs");
    let cutoff = monitor::now() - chrono::Duration::seconds(125);
    let mut results = Vec::new();
    for method in [Method::Icmp, Method::Tcp] {
        let path = output.join(format!("Expanded {} - {stamp}.csv", method.label()));
        let Ok(mut reader) = reader(path, recent) else {
            continue;
        };
        for row in reader.records().flatten() {
            let (Some(time), Some(target), Some(address)) = (
                row.get(0).and_then(monitor::parse_time),
                row.get(1),
                row.get(2).and_then(|value| value.parse().ok()),
            ) else {
                continue;
            };
            if recent && time < cutoff {
                continue;
            }
            let status = row.get(if method == Method::Icmp { 3 } else { 4 });
            let ms = matches!(status, Some("Success" | "Connected"))
                .then(|| {
                    row.get(if method == Method::Icmp { 4 } else { 5 })?
                        .parse()
                        .ok()
                })
                .flatten();
            results.push(Probe {
                time,
                method,
                target: target.to_owned(),
                address,
                ms,
            });
        }
    }
    results.sort_by_key(|row| row.time);
    results
}

fn reader(path: PathBuf, recent: bool) -> io::Result<csv::Reader<fs::File>> {
    use std::io::{BufRead, Seek, SeekFrom};
    let mut source = fs::File::open(path)?;
    let mut headers = true;
    if recent && source.metadata()?.len() > 32768 {
        source.seek(SeekFrom::End(-32768))?;
        let mut stream = io::BufReader::new(source);
        stream.read_until(b'\n', &mut Vec::new())?;
        let position = stream.stream_position()?;
        source = stream.into_inner();
        source.seek(SeekFrom::Start(position))?;
        headers = false;
    }
    Ok(csv::ReaderBuilder::new()
        .has_headers(headers)
        .flexible(true)
        .from_reader(source))
}

pub fn capture_endpoints(root: &Path, stamp: &str, recent: bool) -> Vec<Endpoint> {
    let path = root
        .join("outputs")
        .join(format!("Warzone Endpoints - {stamp}.csv"));
    let Ok(mut reader) = reader(path, recent) else {
        return Vec::new();
    };
    reader
        .records()
        .flatten()
        .filter_map(|row| {
            let assured = row.get(3)?.eq_ignore_ascii_case("true");
            if !assured && row.get(8) != Some("Accelerated") {
                return None;
            }
            Some(Endpoint {
                game: None,
                time: monitor::parse_time(row.get(0)?)?,
                address: row.get(1)?.parse().ok()?,
                port: row.get(2)?.parse().ok()?,
                transport: row.get(7).unwrap_or("udp").into(),
                ttl: row.get(4).and_then(|value| value.parse().ok()).unwrap_or(0),
                assured,
                local_port: row.get(9).and_then(|value| value.parse().ok()),
                packets: row.get(10).and_then(|value| value.parse().ok()),
                reply_packets: row.get(11).and_then(|value| value.parse().ok()),
                bytes: None,
                reply_bytes: None,
            })
        })
        .collect()
}

pub fn summarize(probes: &[Probe]) -> Vec<String> {
    let mut groups: BTreeMap<(&str, &str), Vec<&Probe>> = BTreeMap::new();
    for row in probes {
        groups
            .entry((row.method.label(), &row.target))
            .or_default()
            .push(row);
    }
    groups
        .into_iter()
        .map(|((method, target), rows)| {
            let mut replies: Vec<_> = rows.iter().filter_map(|row| row.ms).collect();
            replies.sort_by(f64::total_cmp);
            let tail = if replies.is_empty() {
                "unavailable".into()
            } else {
                format!(
                    "{:.1} ms",
                    replies[(0.95 * replies.len() as f64).ceil() as usize - 1]
                )
            };
            format!(
                "{method} {target}: {}/{} missed, p95 {tail}",
                rows.len() - replies.len(),
                rows.len()
            )
        })
        .collect()
}

pub fn save(
    root: &Path,
    capture: Capture,
    end: Timestamp,
    events: Vec<Event>,
    clear: bool,
    candidate: Option<String>,
    game: &str,
) -> Result<Entry, String> {
    let started = capture.started;
    let stamp = capture.stamp.clone();
    let transport = capture.transport.clone();
    capture.stop();
    let probes = capture_probes(root, &stamp, false);
    let endpoints = capture_endpoints(root, &stamp, false);
    let mut counts = BTreeMap::new();
    for endpoint in endpoints {
        *counts.entry(endpoint.key()).or_insert(0usize) += 1;
    }
    let reported: Vec<_> = events
        .iter()
        .filter(|event| event.summary.starts_with("Reported in-game loss"))
        .collect();
    let outcome = if !reported.is_empty() {
        "spike"
    } else if clear {
        "clear"
    } else {
        "unknown"
    };
    let associated: std::collections::BTreeSet<_> = reported
        .iter()
        .filter_map(|event| event.endpoint.clone())
        .collect();
    let endpoint = if associated.len() == 1 {
        associated.into_iter().next()
    } else if reported.is_empty() {
        candidate
    } else {
        None
    };
    let mut details = vec![
        format!(
            "Capture window {} through {}.",
            monitor::csv_time(started),
            monitor::csv_time(end)
        ),
        format!("Player outcome: {outcome}."),
    ];
    if let Some(ip) = endpoint
        .as_deref()
        .and_then(crate::server::endpoint_address)
    {
        if let Some(hostname) = crate::server::load_hostnames(root).get(&ip) {
            details.push(format!("Server hostname (reverse DNS): {hostname}."));
        }
    }
    for event in &events {
        let near = probes
            .iter()
            .filter(|row| (row.time - event.time).num_seconds().abs() <= 10)
            .collect::<Vec<_>>();
        details.push(format!(
            "{} · {}. Parallel probes within 10 s: {}/{} missed.",
            event.time.format("%H:%M:%S %:z"),
            event.summary.trim_end_matches('.'),
            near.iter().filter(|row| row.ms.is_none()).count(),
            near.len()
        ));
        if !event.detail.is_empty() {
            details.push(format!("{}: {}", event.severity.label(), event.detail));
        }
    }
    details.extend(summarize(&probes));
    let replies_path = root
        .join("outputs")
        .join(format!("PacketBoss Server Latency - {stamp}.csv"));
    if let Ok(mut reader) = csv::Reader::from_path(replies_path) {
        let mut samples: BTreeMap<(String, String), Vec<f64>> = BTreeMap::new();
        for row in reader.records().flatten() {
            if let (Some(key), Some(method)) = (row.get(1), row.get(2)) {
                let sample = samples.entry((key.into(), method.into())).or_default();
                if let Some(ms) = row.get(3).and_then(|value| value.parse().ok()) {
                    sample.push(ms);
                }
            }
        }
        for ((key, method), mut values) in samples {
            values.sort_by(f64::total_cmp);
            let summary = values
                .get(values.len() / 2)
                .map(|ms| format!("median {ms:.1} ms from {} replies", values.len()))
                .unwrap_or_else(|| "no replies".into());
            details.push(format!("{key} {method}: {summary}."));
        }
    }
    details.extend(
        counts
            .iter()
            .map(|(key, count)| format!("{key}: {count} router observations.")),
    );
    let entry = Entry {
        title: format!("{game} capture - {}", started.format("%Y-%m-%d %H:%M %:z")),
        details,
        outcome: Some(outcome.into()),
        endpoint,
        server_transport: Some(transport),
        observed_endpoints: counts.into_keys().collect(),
        capture: Some(format!("Warzone Endpoints - {stamp}.csv")),
        stamp: Some(stamp.clone()),
        events,
    };
    let work = root.join("work");
    let data = serde_json::to_vec_pretty(&entry).map_err(|error| error.to_string())?;
    let pending = work.join(format!("monitor-entry-{stamp}.tmp"));
    fs::write(&pending, data).map_err(|error| error.to_string())?;
    fs::rename(pending, work.join(format!("monitor-entry-{stamp}.json")))
        .map_err(|error| error.to_string())?;
    Ok(entry)
}

pub fn update_legacy_dashboard(root: &Path) -> Option<String> {
    let builder = root.join("work/build-dashboard.cjs");
    if !builder.is_file() {
        return None;
    }
    // Optional legacy HTML builder. If Node is missing (common after Codex runtime
    // moves), stay quiet — the native Live UI already has the session.
    let node = resolve_node(root)?;
    let output = monitor::quiet(&node)
        .current_dir(root)
        .arg(&builder)
        .output();
    Some(match output {
        Ok(output) if output.status.success() => "HTML dashboard updated.".into(),
        Ok(output) => {
            let err = String::from_utf8_lossy(&output.stderr).trim().to_owned();
            if err.is_empty() {
                "HTML dashboard update failed.".into()
            } else {
                format!("HTML dashboard update failed: {err}")
            }
        }
        Err(_) => return None,
    })
}

fn resolve_node(root: &Path) -> Option<String> {
    let stored = fs::read_to_string(root.join("work/node-path.txt")).ok();
    if let Some(path) = stored
        .as_deref()
        .map(str::trim)
        .filter(|path| !path.is_empty() && Path::new(path).is_file())
    {
        return Some(path.to_owned());
    }
    for candidate in [
        r"C:\Program Files\nodejs\node.exe",
        r"C:\Program Files (x86)\nodejs\node.exe",
    ] {
        if Path::new(candidate).is_file() {
            return Some(candidate.to_owned());
        }
    }
    None
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SameServerVisit {
    pub title: String,
    pub outcome: &'static str,
    pub loss_events: usize,
    pub probe_events: usize,
    pub headline: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SameServerCompare {
    pub endpoint: String,
    pub visits: usize,
    pub spikes: usize,
    pub clears: usize,
    pub unknown: usize,
    pub total_loss_events: usize,
    pub rows: Vec<SameServerVisit>,
}

/// Summarize every reviewed session on one exact IP:port for side-by-side comparison.
pub fn compare_same_server(entries: &[Entry], endpoint: &str) -> SameServerCompare {
    let mut rows = Vec::new();
    let mut spikes = 0usize;
    let mut clears = 0usize;
    let mut unknown = 0usize;
    let mut total_loss_events = 0usize;
    for entry in entries
        .iter()
        .filter(|entry| entry.endpoint.as_deref() == Some(endpoint))
    {
        let outcome = match entry.outcome.as_deref() {
            Some("spike") => {
                spikes += 1;
                "spike"
            }
            Some("clear") => {
                clears += 1;
                "clear"
            }
            _ => {
                unknown += 1;
                "unknown"
            }
        };
        let loss_events = entry
            .events
            .iter()
            .filter(|event| {
                event.summary.contains("packet loss")
                    || event.summary.starts_with("Reported in-game loss")
                    || event.summary.contains("Game-reported")
            })
            .count();
        let probe_events = entry
            .events
            .iter()
            .filter(|event| {
                event.severity != Severity::Info
                    && (event.summary.contains("missed")
                        || event.summary.contains("Probe")
                        || event.summary.contains("Latency")
                        || event.summary.contains("burst"))
            })
            .count();
        total_loss_events += loss_events;
        let headline = entry
            .events
            .iter()
            .find(|event| {
                event.summary.contains("packet loss")
                    || event.summary.starts_with("Reported in-game loss")
                    || event.severity != Severity::Info
            })
            .map(|event| event.summary.clone())
            .unwrap_or_else(|| "No loss or probe events".into());
        rows.push(SameServerVisit {
            title: entry.title.clone(),
            outcome,
            loss_events,
            probe_events,
            headline,
        });
    }
    SameServerCompare {
        endpoint: endpoint.to_owned(),
        visits: rows.len(),
        spikes,
        clears,
        unknown,
        total_loss_events,
        rows,
    }
}

/// Build an ISP-facing Markdown report for the selected sessions.
pub fn isp_report_markdown(entries: &[Entry]) -> String {
    let mut text = String::from("# PacketBoss ISP investigation report\n\n");
    text.push_str(&format!(
        "Generated: {}\n\n",
        monitor::now().format("%Y-%m-%d %H:%M %:z")
    ));
    text.push_str(&format!("Sessions included: {}\n\n", entries.len()));
    text.push_str("## How to read this\n\n");
    text.push_str(
        "PacketBoss records game-reported symptoms alongside independent path probes (router, ISP hops, and public internet targets) from the player's PC. Use the timestamps below when asking your ISP to check for loss or congestion on the access path. ICMP and TCP probes measure their own paths; a quiet probe does not prove the game path was healthy, and a missed probe can also mean the target rate-limits replies.\n\n",
    );
    if entries.is_empty() {
        text.push_str("No sessions were selected.\n");
        return text;
    }
    for (index, entry) in entries.iter().enumerate() {
        text.push_str(&format!("## Session {}: {}\n\n", index + 1, entry.title));
        let outcome = entry.outcome.as_deref().unwrap_or("unknown");
        text.push_str(&format!("- Player outcome: **{outcome}**\n"));
        match entry.endpoint.as_deref() {
            Some(endpoint) => text.push_str(&format!("- Likely game endpoint: `{endpoint}`\n")),
            None => text.push_str("- Likely game endpoint: not confidently identified\n"),
        }
        if let Some(window) = entry
            .details
            .iter()
            .find(|detail| detail.starts_with("Capture window "))
        {
            text.push_str(&format!("- {window}\n"));
        }
        text.push('\n');

        let timeline: Vec<_> = entry
            .events
            .iter()
            .filter(|event| event_belongs_in_isp_timeline(event))
            .collect();
        if timeline.is_empty() {
            text.push_str("### Notable moments\n\n");
            text.push_str(
                "No game-reported loss or probe-loss events were recorded in this session.\n\n",
            );
        } else {
            text.push_str("### Notable moments (game vs path)\n\n");
            for event in timeline {
                text.push_str(&format!(
                    "- **{}** — {} ({})\n",
                    event.time.format("%Y-%m-%d %H:%M:%S %:z"),
                    event.summary.trim_end_matches('.'),
                    event.severity.label()
                ));
                if !event.detail.is_empty() {
                    text.push_str(&format!("  - {}\n", event.detail.trim()));
                }
                if let Some(near) = entry.details.iter().find(|detail| {
                    detail.starts_with(&event.time.format("%H:%M:%S").to_string())
                        && detail.contains("Parallel probes")
                }) {
                    if let Some((_, rest)) = near.split_once(" · ") {
                        text.push_str(&format!("  - Path context: {}\n", rest.trim()));
                    }
                }
            }
            text.push('\n');
        }

        let path_lines: Vec<_> = entry
            .details
            .iter()
            .filter(|detail| {
                detail.starts_with("ICMP ")
                    || detail.starts_with("TCP ")
                    || detail.contains("median ")
                    || detail.contains("router observations")
            })
            .collect();
        if !path_lines.is_empty() {
            text.push_str("### Path and server summaries\n\n");
            for line in path_lines {
                text.push_str(&format!("- {line}\n"));
            }
            text.push('\n');
        }
    }
    text.push_str("## Notes for the ISP\n\n");
    text.push_str(
        "- Compare the notable-moment timestamps with access-link and peering counters for this customer.\n",
    );
    text.push_str(
        "- When game-reported loss coincides with missed ISP-hop or public probes while the LAN router still replied, an upstream issue is more likely than a local Wi-Fi or PC fault.\n",
    );
    text.push_str(
        "- When path probes stayed clean while the game reported loss, the evidence does not isolate the ISP; the game path or server may still be involved.\n",
    );
    text
}

fn event_belongs_in_isp_timeline(event: &Event) -> bool {
    if event.severity != Severity::Info {
        return true;
    }
    let summary = event.summary.as_str();
    summary.contains("packet loss")
        || summary.contains("Probe-loss")
        || summary.contains("missed probes")
        || summary.contains("Game-reported")
        || summary.starts_with("Reported in-game loss")
        || summary.contains("Latency")
}

fn event_belongs_in_review_timeline(event: &Event) -> bool {
    event_belongs_in_isp_timeline(event)
        || event.summary.contains("Game HUD detected")
        || event.summary.contains("Game server confirmed")
        || event.summary.contains("Match ended")
        || event.summary.contains("Automatic recording ended")
        || event.summary.contains("Call of Duty closed")
        || event.summary.contains("Session boundary")
}

/// Parse the archived capture window bounds when present.
pub fn capture_window_bounds(entry: &Entry) -> Option<(Timestamp, Timestamp)> {
    let detail = entry
        .details
        .iter()
        .find(|line| line.starts_with("Capture window "))?;
    let rest = detail.strip_prefix("Capture window ")?;
    let (start, end) = rest.split_once(" through ")?;
    let parse = |value: &str| {
        let value = value.trim().trim_end_matches('.');
        monitor::parse_time(value)
            .or_else(|| Timestamp::parse_from_str(value, "%Y-%m-%d %H:%M:%S%.3f %:z").ok())
    };
    Some((parse(start)?, parse(end)?))
}

fn capture_window_seconds(entry: &Entry) -> Option<i64> {
    let (start, end) = capture_window_bounds(entry)?;
    Some((end - start).num_seconds().max(0))
}

fn timeline_event_kind(event: &Event) -> &'static str {
    let summary = event.summary.as_str();
    if summary.contains("Game-reported")
        || summary.contains("packet loss")
        || summary.starts_with("Reported in-game loss")
    {
        "game_loss"
    } else if summary.contains("Probe-loss") || summary.contains("missed probes") {
        "probe_loss"
    } else if event.severity != Severity::Info {
        "diagnosis"
    } else {
        "info"
    }
}

/// Downsampled in-game OCR samples for the session scrubber (loss spikes preferred).
pub fn capture_game_telemetry(
    root: &Path,
    stamp: &str,
) -> Vec<(Timestamp, Option<f64>, Option<f64>)> {
    let path = root
        .join("outputs")
        .join(format!("PacketBoss Call of Duty Telemetry - {stamp}.csv"));
    let Ok(mut reader) = reader(path, false) else {
        return Vec::new();
    };
    let mut rows = Vec::new();
    for row in reader.records().flatten() {
        let Some(time) = row.get(0).and_then(monitor::parse_time) else {
            continue;
        };
        let latency = row.get(2).and_then(|value| value.parse().ok());
        let loss = row.get(3).and_then(|value| value.parse().ok());
        if latency.is_none() && loss.is_none() {
            continue;
        }
        rows.push((time, latency, loss));
    }
    rows
}

/// Compact scrub series for Sessions detail (offsets relative to capture start).
/// Cached per session because the open detail view is re-rendered every frame and
/// building the series rereads the capture CSVs.
pub fn session_scrub_series(root: &Path, entry: &Entry) -> serde_json::Value {
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    type Cached = (PathBuf, String, Instant, serde_json::Value);
    static CACHE: Mutex<Option<Cached>> = Mutex::new(None);

    let Some(stamp) = entry.stamp.as_deref() else {
        return serde_json::json!({ "game_samples": [], "path_samples": [] });
    };
    let mut cache = CACHE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some((cached_root, cached_stamp, built, series)) = cache.as_ref() {
        if cached_root == root && cached_stamp == stamp && built.elapsed() < Duration::from_secs(30)
        {
            return series.clone();
        }
    }
    let series = build_scrub_series(root, entry, stamp);
    *cache = Some((
        root.to_path_buf(),
        stamp.to_owned(),
        Instant::now(),
        series.clone(),
    ));
    series
}

fn build_scrub_series(root: &Path, entry: &Entry, stamp: &str) -> serde_json::Value {
    use serde_json::json;

    let bounds = capture_window_bounds(entry).or_else(|| {
        let first = entry.events.first()?.time;
        let last = entry.events.last()?.time;
        Some((first, last))
    });
    let Some((start, end)) = bounds else {
        return json!({ "game_samples": [], "path_samples": [] });
    };
    let duration = (end - start).num_seconds().max(1);

    let mut game_samples = Vec::new();
    let game_rows = capture_game_telemetry(root, stamp);
    let step = (game_rows.len() / 48).max(1);
    for (index, (time, latency, loss)) in game_rows.iter().enumerate() {
        if *time < start || *time > end {
            continue;
        }
        let loss_spike = loss.is_some_and(|pct| pct > 0.0);
        if !loss_spike && index % step != 0 {
            continue;
        }
        let offset = (*time - start).num_seconds().clamp(0, duration);
        game_samples.push(json!({
            "offset_secs": offset,
            "game_latency_ms": latency,
            "game_loss_pct": loss,
            "key": loss_spike,
        }));
        if game_samples.len() >= 80 {
            break;
        }
    }

    let probes = capture_probes(root, stamp, false);
    let step = (probes.len() / 48).max(1);
    let mut path_samples = Vec::new();
    for (index, probe) in probes.iter().enumerate() {
        if probe.time < start || probe.time > end {
            continue;
        }
        let miss = probe.ms.is_none();
        if !miss && index % step != 0 {
            continue;
        }
        let offset = (probe.time - start).num_seconds().clamp(0, duration);
        path_samples.push(json!({
            "offset_secs": offset,
            "path_ms": probe.ms,
            "path_miss": miss,
            "target": probe.target,
            "method": probe.method.label(),
            "key": miss,
        }));
        if path_samples.len() >= 80 {
            break;
        }
    }

    json!({
        "game_samples": game_samples,
        "path_samples": path_samples,
    })
}

fn format_duration_seconds(seconds: i64) -> String {
    match seconds {
        0..=59 => format!("{seconds}s"),
        60..=3599 => format!("{}m {}s", seconds / 60, seconds % 60),
        _ => format!("{}h {}m", seconds / 3600, (seconds % 3600) / 60),
    }
}

/// Structured post-game review for the Sessions UI.
pub fn session_review(entry: &Entry) -> serde_json::Value {
    use serde_json::json;

    let bounds = capture_window_bounds(entry).or_else(|| {
        let first = entry.events.first()?.time;
        let last = entry.events.last()?.time;
        Some((first, last))
    });
    let duration_secs = bounds
        .map(|(start, end)| (end - start).num_seconds().max(0))
        .or_else(|| capture_window_seconds(entry));
    let duration = duration_secs.map(format_duration_seconds);
    let origin = bounds.map(|(start, _)| start);
    let end = entry.events.iter().rev().find(|event| {
        event.summary.contains("Match ended")
            || event.summary.contains("Automatic recording ended")
            || event.summary.contains("Call of Duty closed")
            || event.summary.contains("Session boundary")
    });
    let game_loss = entry
        .events
        .iter()
        .filter(|event| {
            event.summary.contains("Game-reported")
                || event.summary.contains("packet loss")
                || event.summary.starts_with("Reported in-game loss")
        })
        .count();
    let probe_loss = entry
        .events
        .iter()
        .filter(|event| {
            event.summary.contains("Probe-loss") || event.summary.contains("missed probes")
        })
        .count();
    let headline = if game_loss > 0 && probe_loss > 0 {
        "Game loss with path probe bursts"
    } else if game_loss > 0 {
        "Game-reported loss; path probes were quieter"
    } else if probe_loss > 0 {
        "Path probe bursts; game HUD stayed clean"
    } else {
        "No major loss events recorded"
    };
    let path_summary: Vec<_> = entry
        .details
        .iter()
        .filter(|detail| {
            detail.starts_with("ICMP ")
                || detail.starts_with("TCP ")
                || detail.contains("Median UDP RTT")
                || detail.contains("inbound /")
                || detail.contains("router observations")
        })
        .cloned()
        .collect();
    let window = entry
        .details
        .iter()
        .find(|detail| detail.starts_with("Capture window "))
        .cloned();
    let hostname = entry.details.iter().find_map(|detail| {
        detail
            .strip_prefix("Server hostname (reverse DNS): ")
            .map(str::to_owned)
    });
    let timeline: Vec<_> = entry
        .events
        .iter()
        .filter(|event| event_belongs_in_review_timeline(event))
        .map(|event| {
            let offset_secs = origin
                .map(|start| (event.time - start).num_seconds().max(0))
                .unwrap_or(0);
            json!({
                "time": event.time.format("%I:%M:%S %p").to_string().trim_start_matches('0').to_string(),
                "offset_secs": offset_secs,
                "epoch_ms": event.time.timestamp_millis(),
                "severity": event.severity.label(),
                "summary": event.summary,
                "detail": event.detail,
                "endpoint": event.endpoint,
                "kind": timeline_event_kind(event),
                "notable": event_belongs_in_isp_timeline(event),
            })
        })
        .collect();

    json!({
        "headline": headline,
        "duration": duration,
        "duration_secs": duration_secs,
        "start_ms": bounds.map(|(start, _)| start.timestamp_millis()),
        "end_ms": bounds.map(|(_, end)| end.timestamp_millis()),
        "window": window,
        "hostname": hostname,
        "ended": end.map(|event| event.summary.clone()),
        "ended_detail": end.map(|event| event.detail.clone()).unwrap_or_default(),
        "game_loss_events": game_loss,
        "probe_loss_events": probe_loss,
        "path_summary": path_summary,
        "timeline": timeline,
    })
}

pub fn report_with_redaction(root: &Path, entries: &[Entry], redact: bool) -> io::Result<PathBuf> {
    let suffix = if redact { " (redacted)" } else { "" };
    let file = root.join("outputs").join(format!(
        "PacketBoss ISP report - {}{suffix}.md",
        monitor::now().format("%Y-%m-%d_%H%M%S")
    ));
    let markdown = isp_report_markdown(entries);
    let contents = if redact {
        crate::redact::redact_text(&markdown)
    } else {
        markdown
    };
    fs::write(&file, contents)?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::monitor::Severity;

    #[test]
    fn same_server_compare_counts_outcomes_and_loss_events() {
        let entries = vec![
            Entry {
                title: "first".into(),
                endpoint: Some("203.0.113.10:3074".into()),
                outcome: Some("spike".into()),
                events: vec![Event {
                    time: monitor::parse_time("2026-12-10 21:05:01.000 -06:00").expect("time"),
                    summary: "Game-reported packet loss".into(),
                    endpoint: None,
                    severity: Severity::High,
                    detail: String::new(),
                }],
                ..Entry::default()
            },
            Entry {
                title: "second".into(),
                endpoint: Some("203.0.113.10:3074".into()),
                outcome: Some("clear".into()),
                ..Entry::default()
            },
            Entry {
                title: "other server".into(),
                endpoint: Some("203.0.113.99:3074".into()),
                outcome: Some("spike".into()),
                ..Entry::default()
            },
        ];
        let compare = compare_same_server(&entries, "203.0.113.10:3074");
        assert_eq!(compare.visits, 2);
        assert_eq!(compare.spikes, 1);
        assert_eq!(compare.clears, 1);
        assert_eq!(compare.total_loss_events, 1);
        assert_eq!(compare.rows[0].headline, "Game-reported packet loss");
    }

    #[test]
    fn session_review_summarizes_duration_and_headline() {
        let start = monitor::now();
        let end = start + chrono::Duration::seconds(553);
        let entry = Entry {
            title: "Call of Duty capture".into(),
            details: vec![
                format!(
                    "Capture window {} through {}.",
                    start.format("%Y-%m-%d %H:%M:%S%.3f %:z"),
                    end.format("%Y-%m-%d %H:%M:%S%.3f %:z")
                ),
                "ICMP Router: 0/10 missed, p95 0.0 ms".into(),
            ],
            events: vec![
                Event {
                    time: start,
                    summary: "Game HUD detected".into(),
                    endpoint: None,
                    severity: Severity::Info,
                    detail: "started".into(),
                },
                Event {
                    time: start + chrono::Duration::seconds(300),
                    summary: "Probe-loss burst across public targets".into(),
                    endpoint: Some("203.0.113.1:44998".into()),
                    severity: Severity::High,
                    detail: "public missed".into(),
                },
                Event {
                    time: end,
                    summary: "Match ended".into(),
                    endpoint: Some("203.0.113.1:44998".into()),
                    severity: Severity::Info,
                    detail: "HUD absent".into(),
                },
            ],
            ..Entry::default()
        };
        let review = session_review(&entry);
        assert_eq!(review["duration"], "9m 13s");
        assert_eq!(
            review["headline"],
            "Path probe bursts; game HUD stayed clean"
        );
        assert_eq!(review["probe_loss_events"], 1);
        assert_eq!(review["ended"], "Match ended");
        assert_eq!(review["timeline"][1]["offset_secs"], 300);
        assert_eq!(review["timeline"][1]["kind"], "probe_loss");
    }

    #[test]
    fn isp_report_frames_game_and_path_moments() {
        let entry = Entry {
            title: "Call of Duty capture - 2026-12-10 21:00 -06:00".into(),
            outcome: Some("spike".into()),
            endpoint: Some("203.0.113.10:3074".into()),
            details: vec![
                "Capture window 2026-12-10 21:00:00 -06:00 through 2026-12-10 21:12:00 -06:00."
                    .into(),
                "21:05:01 -06:00 · Game-reported packet loss. Parallel probes within 10 s: 2/8 missed."
                    .into(),
                "ICMP Router: 0/40 missed, p95 2.1 ms".into(),
                "ICMP ISPFirstHop: 4/40 missed, p95 18.0 ms".into(),
            ],
            events: vec![Event {
                time: monitor::parse_time("2026-12-10 21:05:01.000 -06:00").expect("time"),
                summary: "Game-reported packet loss".into(),
                endpoint: Some("203.0.113.10:3074".into()),
                severity: Severity::High,
                detail: "Call of Duty reported 12.0% loss. Independent checks: Router OK, ISP 2 missed."
                    .into(),
            }],
            ..Entry::default()
        };
        let text = isp_report_markdown(&[entry]);
        assert!(text.contains("ISP investigation report"));
        assert!(text.contains("203.0.113.10:3074"));
        assert!(text.contains("Notable moments (game vs path)"));
        assert!(text.contains("Game-reported packet loss"));
        assert!(text.contains("Path context:"));
        assert!(text.contains("ICMP ISPFirstHop"));
        assert!(text.contains("Notes for the ISP"));
    }
}
