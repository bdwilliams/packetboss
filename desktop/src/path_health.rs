//! Always-on path probe incident journal and cadence rollups.

use crate::monitor::{Method, Probe, Timestamp};
use chrono::{Duration, Timelike};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};

pub const DEFAULT_RETENTION_DAYS: i64 = 7;
pub const MIN_RETENTION_DAYS: i64 = 1;
pub const MAX_RETENTION_DAYS: i64 = 90;
const JOURNAL_NAME: &str = "path-health.jsonl";
const RETENTION_PREF: &str = "packetboss-path-health-days.txt";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Incident {
    pub time: Timestamp,
    pub kind: String,
    pub severity: String,
    pub hops: Vec<String>,
    pub missed: usize,
    pub total: usize,
    pub summary: String,
    pub detail: String,
    #[serde(default)]
    pub in_match: bool,
}

pub fn journal_path(workspace: &Path) -> PathBuf {
    workspace.join("work").join(JOURNAL_NAME)
}

/// Tag which hop groups showed trouble in the same 10s window as a public burst.
pub fn hop_tags(probes: &[Probe], time: Timestamp) -> Vec<&'static str> {
    let mut hops = Vec::new();
    let troubled = |targets: &[&str]| {
        let recent: Vec<_> = probes
            .iter()
            .filter(|row| {
                targets.contains(&row.target.as_str())
                    && row.method == Method::Icmp
                    && (0..=10).contains(&(time - row.time).num_seconds())
            })
            .collect();
        if recent.is_empty() {
            return false;
        }
        let misses = recent.iter().filter(|row| row.ms.is_none()).count();
        misses >= 2 || (recent.len() >= 2 && misses == recent.len())
    };
    if troubled(&["Router"]) {
        hops.push("router");
    }
    if troubled(&["ISPFirstHop", "ISPUpstream"]) {
        hops.push("isp");
    }
    // detect_burst is public-target based, so public is always implicated.
    hops.push("public");
    hops
}

pub fn clamp_retention_days(days: i64) -> i64 {
    days.clamp(MIN_RETENTION_DAYS, MAX_RETENTION_DAYS)
}

pub fn load_retention_days(workspace: Option<&Path>) -> i64 {
    workspace
        .map(|root| root.join("work").join(RETENTION_PREF))
        .and_then(|path| fs::read_to_string(path).ok())
        .and_then(|value| value.trim().parse().ok())
        .map(clamp_retention_days)
        .unwrap_or(DEFAULT_RETENTION_DAYS)
}

pub fn save_retention_days(workspace: &Path, days: i64) -> Result<i64, String> {
    let days = clamp_retention_days(days);
    let work = workspace.join("work");
    fs::create_dir_all(&work).map_err(|error| error.to_string())?;
    fs::write(work.join(RETENTION_PREF), days.to_string()).map_err(|error| error.to_string())?;
    Ok(days)
}

pub fn append(workspace: &Path, incident: &Incident, retention_days: i64) -> Result<(), String> {
    let work = workspace.join("work");
    fs::create_dir_all(&work).map_err(|error| error.to_string())?;
    let path = journal_path(workspace);
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .map_err(|error| error.to_string())?;
    let line = serde_json::to_string(incident).map_err(|error| error.to_string())?;
    writeln!(file, "{line}").map_err(|error| error.to_string())?;
    prune(workspace, incident.time, retention_days)
}

pub fn load(workspace: &Path) -> Vec<Incident> {
    let path = journal_path(workspace);
    let Ok(file) = fs::File::open(path) else {
        return Vec::new();
    };
    BufReader::new(file)
        .lines()
        .map_while(Result::ok)
        .filter(|line| !line.trim().is_empty())
        .filter_map(|line| serde_json::from_str(&line).ok())
        .collect()
}

pub fn prune(workspace: &Path, now: Timestamp, retention_days: i64) -> Result<(), String> {
    let cutoff = now - Duration::days(clamp_retention_days(retention_days));
    let kept: Vec<_> = load(workspace)
        .into_iter()
        .filter(|incident| incident.time >= cutoff)
        .collect();
    rewrite(workspace, &kept)
}

fn rewrite(workspace: &Path, incidents: &[Incident]) -> Result<(), String> {
    let path = journal_path(workspace);
    let tmp = path.with_extension("jsonl.tmp");
    {
        let mut file = fs::File::create(&tmp).map_err(|error| error.to_string())?;
        for incident in incidents {
            let line = serde_json::to_string(incident).map_err(|error| error.to_string())?;
            writeln!(file, "{line}").map_err(|error| error.to_string())?;
        }
        file.flush().map_err(|error| error.to_string())?;
    }
    fs::rename(&tmp, &path).map_err(|error| error.to_string())
}

pub fn normalize_window(label: &str) -> &'static str {
    match label {
        "7d" => "7d",
        "all" => "all",
        _ => "24h",
    }
}

pub fn window_hours(label: &str, retention_days: i64) -> i64 {
    match normalize_window(label) {
        "7d" => 24 * 7,
        "all" => 24 * clamp_retention_days(retention_days),
        _ => 24,
    }
}

pub fn window_label(window: &str, retention_days: i64) -> String {
    match normalize_window(window) {
        "7d" => "Last 7 days".into(),
        "all" => format!("All retained ({retention_days} days)"),
        _ => "Last 24 hours".into(),
    }
}

fn incidents_in_window(
    workspace: Option<&Path>,
    window: &str,
    retention_days: i64,
    now: Timestamp,
) -> (Vec<Incident>, Timestamp) {
    let hours = window_hours(window, retention_days);
    let cutoff = now - Duration::hours(hours);
    let mut incidents: Vec<_> = workspace
        .map(load)
        .unwrap_or_default()
        .into_iter()
        .filter(|incident| incident.time >= cutoff && incident.time <= now)
        .collect();
    incidents.sort_by_key(|incident| incident.time);
    (incidents, cutoff)
}

pub fn snapshot(
    workspace: Option<&Path>,
    window: &str,
    retention_days: i64,
    now: Timestamp,
) -> Value {
    let window = normalize_window(window);
    let retention_days = clamp_retention_days(retention_days);
    let (incidents, cutoff) = incidents_in_window(workspace, window, retention_days, now);

    let count = incidents.len();
    let gaps: Vec<i64> = incidents
        .windows(2)
        .map(|pair| (pair[1].time - pair[0].time).num_seconds().max(0))
        .collect();
    let median_gap = median_i64(&gaps);
    let longest_quiet = longest_quiet_seconds(&incidents, cutoff, now);
    let cadence = cadence_label(median_gap, count);

    let mut router = 0usize;
    let mut isp = 0usize;
    let mut public = 0usize;
    for incident in &incidents {
        if incident.hops.iter().any(|hop| hop == "router") {
            router += 1;
        }
        if incident.hops.iter().any(|hop| hop == "isp") {
            isp += 1;
        }
        if incident.hops.iter().any(|hop| hop == "public") {
            public += 1;
        }
    }

    let density = density_buckets(&incidents, window, retention_days, cutoff, now);

    json!({
        "window": window,
        "retention_days": retention_days,
        "min_retention_days": MIN_RETENTION_DAYS,
        "max_retention_days": MAX_RETENTION_DAYS,
        "honesty": "PC path probes only (router, ISP hops, public internet). Not game OCR or match evidence.",
        "cadence": {
            "count": count,
            "headline": cadence,
            "median_gap_seconds": median_gap,
            "longest_quiet_seconds": longest_quiet,
            "median_gap_label": duration_label(median_gap),
            "longest_quiet_label": duration_label(Some(longest_quiet)),
        },
        "hops": {
            "router": router,
            "isp": isp,
            "public": public,
        },
        "density": density,
        "incidents": incidents.iter().rev().take(200).map(incident_json).collect::<Vec<_>>(),
        "incident_total": count,
    })
}

pub fn isp_report_markdown(
    workspace: Option<&Path>,
    window: &str,
    retention_days: i64,
    now: Timestamp,
) -> String {
    let window = normalize_window(window);
    let retention_days = clamp_retention_days(retention_days);
    let (incidents, _cutoff) = incidents_in_window(workspace, window, retention_days, now);
    let snap = snapshot(workspace, window, retention_days, now);
    let cadence = snap.get("cadence").cloned().unwrap_or(json!({}));
    let hops = snap.get("hops").cloned().unwrap_or(json!({}));
    format_isp_report(
        &incidents,
        retention_days,
        window_label(window, retention_days),
        cadence
            .get("headline")
            .and_then(Value::as_str)
            .unwrap_or("—"),
        cadence
            .get("median_gap_label")
            .and_then(Value::as_str)
            .unwrap_or("—"),
        cadence
            .get("longest_quiet_label")
            .and_then(Value::as_str)
            .unwrap_or("—"),
        hops.get("router").and_then(Value::as_u64).unwrap_or(0),
        hops.get("isp").and_then(Value::as_u64).unwrap_or(0),
        hops.get("public").and_then(Value::as_u64).unwrap_or(0),
    )
}

/// Path health Markdown for incidents that fall inside `[start, end]` (inclusive).
pub fn isp_report_markdown_between(
    workspace: Option<&Path>,
    start: Timestamp,
    end: Timestamp,
    retention_days: i64,
) -> String {
    let retention_days = clamp_retention_days(retention_days);
    let mut incidents: Vec<_> = workspace
        .map(load)
        .unwrap_or_default()
        .into_iter()
        .filter(|incident| incident.time >= start && incident.time <= end)
        .collect();
    incidents.sort_by_key(|incident| incident.time);
    let gaps: Vec<i64> = incidents
        .windows(2)
        .map(|pair| (pair[1].time - pair[0].time).num_seconds().max(0))
        .collect();
    let median_gap = median_i64(&gaps);
    let mut router = 0usize;
    let mut isp = 0usize;
    let mut public = 0usize;
    for incident in &incidents {
        if incident.hops.iter().any(|hop| hop == "router") {
            router += 1;
        }
        if incident.hops.iter().any(|hop| hop == "isp") {
            isp += 1;
        }
        if incident.hops.iter().any(|hop| hop == "public") {
            public += 1;
        }
    }
    let window = format!(
        "{} through {}",
        start.format("%Y-%m-%d %H:%M:%S %:z"),
        end.format("%Y-%m-%d %H:%M:%S %:z")
    );
    format_isp_report(
        &incidents,
        retention_days,
        window,
        cadence_label(median_gap, incidents.len()),
        duration_label(median_gap).as_deref().unwrap_or("—"),
        "—",
        router as u64,
        isp as u64,
        public as u64,
    )
}

fn format_isp_report(
    incidents: &[Incident],
    retention_days: i64,
    window: impl AsRef<str>,
    cadence: impl AsRef<str>,
    median_gap: impl AsRef<str>,
    longest_quiet: impl AsRef<str>,
    router: u64,
    isp: u64,
    public: u64,
) -> String {
    let mut text = String::from("# PacketBoss path health report\n\n");
    text.push_str(
        "PacketBoss records independent PC path probes (router LAN, configured ISP hops, and public internet targets). These are not game OCR readings and are not proof of a single root cause—ICMP/TCP targets can rate-limit or drop replies while forwarding traffic.\n\n",
    );
    text.push_str(&format!(
        "- **Window:** {}\n- **Retention setting:** {retention_days} days\n- **Cadence:** {}\n- **Incidents:** {}\n- **Median gap:** {}\n- **Longest quiet:** {}\n- **Hop counts:** router {router}, ISP {isp}, public {public}\n\n",
        window.as_ref(),
        cadence.as_ref(),
        incidents.len(),
        median_gap.as_ref(),
        longest_quiet.as_ref(),
    ));

    if incidents.is_empty() {
        text.push_str("No path incidents were recorded in this window.\n");
        return text;
    }

    text.push_str("## Timeline\n\n");
    for incident in incidents.iter().rev() {
        let hops = if incident.hops.is_empty() {
            "public".into()
        } else {
            incident.hops.join(", ")
        };
        let match_note = if incident.in_match {
            "yes"
        } else {
            "no (idle / outside match)"
        };
        text.push_str(&format!(
            "### {} · {}\n\n- **Summary:** {}\n- **Hops:** {hops}\n- **Public probes missed:** {}/{}\n- **During match capture:** {match_note}\n- **Detail:** {}\n\n",
            incident.time.format("%Y-%m-%d %H:%M:%S %:z"),
            incident.severity,
            incident.summary,
            incident.missed,
            incident.total,
            incident.detail,
        ));
    }
    text
}

pub fn save_report(
    workspace: &Path,
    window: &str,
    retention_days: i64,
    now: Timestamp,
) -> Result<PathBuf, String> {
    let outputs = workspace.join("outputs");
    fs::create_dir_all(&outputs).map_err(|error| error.to_string())?;
    let file = outputs.join(format!(
        "PacketBoss path health - {}.md",
        now.format("%Y-%m-%d_%H%M%S")
    ));
    let markdown = isp_report_markdown(Some(workspace), window, retention_days, now);
    fs::write(&file, markdown).map_err(|error| error.to_string())?;
    Ok(file)
}

fn incident_json(incident: &Incident) -> Value {
    json!({
        "time": incident.time.format("%Y-%m-%d %H:%M:%S %:z").to_string(),
        "kind": incident.kind,
        "severity": incident.severity,
        "hops": incident.hops,
        "missed": incident.missed,
        "total": incident.total,
        "summary": incident.summary,
        "detail": incident.detail,
        "in_match": incident.in_match,
    })
}

fn median_i64(values: &[i64]) -> Option<i64> {
    if values.is_empty() {
        return None;
    }
    let mut sorted = values.to_vec();
    sorted.sort_unstable();
    Some(sorted[sorted.len() / 2])
}

fn longest_quiet_seconds(incidents: &[Incident], start: Timestamp, now: Timestamp) -> i64 {
    if incidents.is_empty() {
        return (now - start).num_seconds().max(0);
    }
    let mut longest = (incidents[0].time - start).num_seconds().max(0);
    for pair in incidents.windows(2) {
        longest = longest.max((pair[1].time - pair[0].time).num_seconds().max(0));
    }
    longest.max((now - incidents.last().unwrap().time).num_seconds().max(0))
}

fn cadence_label(median_gap: Option<i64>, count: usize) -> String {
    if count == 0 {
        return "No path incidents in this window.".into();
    }
    if count == 1 {
        return "One path incident in this window.".into();
    }
    match median_gap {
        Some(seconds) if seconds > 0 => {
            format!(
                "About every {} between incidents.",
                duration_label(Some(seconds)).unwrap_or_else(|| format!("{seconds}s"))
            )
        }
        _ => format!("{count} path incidents in this window."),
    }
}

fn duration_label(seconds: Option<i64>) -> Option<String> {
    let seconds = seconds?;
    if seconds < 60 {
        Some(format!("{seconds}s"))
    } else if seconds < 3600 {
        let minutes = (seconds as f64 / 60.0).round().max(1.0) as i64;
        Some(format!("{minutes} min"))
    } else if seconds < 86400 {
        let hours = seconds as f64 / 3600.0;
        if (hours - hours.round()).abs() < 0.15 {
            Some(format!("{} hr", hours.round() as i64))
        } else {
            Some(format!("{hours:.1} hr"))
        }
    } else {
        let days = seconds as f64 / 86400.0;
        Some(format!("{days:.1} days"))
    }
}

fn density_buckets(
    incidents: &[Incident],
    window: &str,
    retention_days: i64,
    cutoff: Timestamp,
    now: Timestamp,
) -> Value {
    let window = normalize_window(window);
    if window == "7d" || window == "all" {
        let days = if window == "7d" {
            7
        } else {
            clamp_retention_days(retention_days).clamp(1, 31) as usize
        };
        let mut buckets = vec![0u32; days];
        let day_secs = 86400i64;
        for incident in incidents {
            let age = (now - incident.time).num_seconds().max(0);
            let index = ((age / day_secs) as usize).min(days.saturating_sub(1));
            let slot = days - 1 - index;
            buckets[slot] = buckets[slot].saturating_add(1);
        }
        let labels: Vec<_> = (0..days)
            .map(|offset| {
                let day = (now - Duration::days((days - 1 - offset) as i64)).date_naive();
                if days <= 7 {
                    day.format("%a").to_string()
                } else {
                    day.format("%m/%d").to_string()
                }
            })
            .collect();
        return json!({ "mode": "day", "labels": labels, "counts": buckets });
    }

    let mut buckets = [0u32; 24];
    for incident in incidents {
        if incident.time < cutoff {
            continue;
        }
        let age_hours = ((now - incident.time).num_seconds().max(0) / 3600) as usize;
        let index = age_hours.min(23);
        buckets[23 - index] = buckets[23 - index].saturating_add(1);
    }
    let labels: Vec<_> = (0..24)
        .map(|offset| {
            let hour = (now - Duration::hours(23 - offset as i64)).hour();
            format!("{hour:02}")
        })
        .collect();
    json!({ "mode": "hour", "labels": labels, "counts": buckets })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::monitor::{Method, Probe};
    use std::net::Ipv4Addr;

    fn probe(target: &str, ms: Option<f64>, time: Timestamp) -> Probe {
        Probe {
            time,
            target: target.into(),
            address: Ipv4Addr::new(1, 1, 1, 1),
            method: Method::Icmp,
            ms,
        }
    }

    #[test]
    fn hop_tags_mark_router_and_public() {
        let time = crate::monitor::now();
        let probes = vec![
            probe("Router", None, time),
            probe("Router", None, time - Duration::seconds(2)),
            probe("Cloudflare", None, time),
            probe("Google", Some(12.0), time),
        ];
        let hops = hop_tags(&probes, time);
        assert!(hops.contains(&"router"));
        assert!(hops.contains(&"public"));
        assert!(!hops.contains(&"isp"));
    }

    #[test]
    fn cadence_uses_median_gap() {
        assert!(cadence_label(Some(600), 4).contains("10 min"));
        assert!(cadence_label(None, 0).contains("No path"));
    }
}
