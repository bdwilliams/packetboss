//! Always-on path probe incident journal and cadence rollups.

use crate::monitor::{Method, Probe, Timestamp};
use chrono::{Duration, Timelike};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};

const RETENTION_DAYS: i64 = 7;
const JOURNAL_NAME: &str = "path-health.jsonl";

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

pub fn append(workspace: &Path, incident: &Incident) -> Result<(), String> {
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
    prune(workspace, incident.time)
}

pub fn load(workspace: &Path) -> Vec<Incident> {
    let path = journal_path(workspace);
    let Ok(file) = fs::File::open(path) else {
        return Vec::new();
    };
    BufReader::new(file)
        .lines()
        .filter_map(|line| line.ok())
        .filter(|line| !line.trim().is_empty())
        .filter_map(|line| serde_json::from_str(&line).ok())
        .collect()
}

fn prune(workspace: &Path, now: Timestamp) -> Result<(), String> {
    let cutoff = now - Duration::days(RETENTION_DAYS);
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

pub fn window_hours(label: &str) -> i64 {
    match label {
        "7d" => 24 * 7,
        _ => 24,
    }
}

pub fn snapshot(workspace: Option<&Path>, window: &str, now: Timestamp) -> Value {
    let hours = window_hours(window);
    let cutoff = now - Duration::hours(hours);
    let mut incidents: Vec<_> = workspace
        .map(load)
        .unwrap_or_default()
        .into_iter()
        .filter(|incident| incident.time >= cutoff && incident.time <= now)
        .collect();
    incidents.sort_by_key(|incident| incident.time);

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

    let density = density_buckets(&incidents, window, cutoff, now);

    json!({
        "window": if window == "7d" { "7d" } else { "24h" },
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
        "incidents": incidents.iter().rev().take(80).map(incident_json).collect::<Vec<_>>(),
    })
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
            format!("About every {} between incidents.", duration_label(Some(seconds)).unwrap_or_else(|| format!("{seconds}s")))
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
    cutoff: Timestamp,
    now: Timestamp,
) -> Value {
    if window == "7d" {
        let mut buckets = [0u32; 7];
        let day_secs = 86400i64;
        for incident in incidents {
            let age = (now - incident.time).num_seconds().max(0);
            let index = ((age / day_secs) as usize).min(6);
            // oldest left → newest right: reverse day index
            buckets[6 - index] = buckets[6 - index].saturating_add(1);
        }
        let labels: Vec<_> = (0..7)
            .map(|offset| {
                let day = (now - Duration::days(6 - offset as i64)).date_naive();
                day.format("%a").to_string()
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
