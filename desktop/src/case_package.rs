//! One-click ISP case package: session report + path health + replays.

use crate::archive::{self, Entry};
use crate::intelligence::replay::ReplayClipMeta;
use crate::monitor::{self, Timestamp};
use crate::path_health;
use chrono::Duration;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const PAD_MINUTES: i64 = 15;

#[derive(Debug)]
pub struct CasePackage {
    pub path: PathBuf,
    pub included: Vec<String>,
}

/// Build a folder under `work/case-packages/` with evidence for one session.
pub fn export(
    workspace: &Path,
    entry: &Entry,
    clips: &[&ReplayClipMeta],
    retention_days: i64,
    now: Timestamp,
) -> Result<CasePackage, String> {
    let folder_name = package_folder_name(entry, now);
    let root = workspace.join("work").join("case-packages").join(&folder_name);
    fs::create_dir_all(&root).map_err(|error| error.to_string())?;

    let mut included = Vec::new();
    let mut missing = Vec::new();

    let report = archive::isp_report_markdown(std::slice::from_ref(entry));
    write_file(&root.join("isp-investigation-report.md"), &report)?;
    included.push("isp-investigation-report.md".into());

    match path_health_for_session(workspace, entry, retention_days) {
        Some((markdown, label)) => {
            write_file(&root.join("path-health.md"), &markdown)?;
            included.push(format!("path-health.md ({label})"));
        }
        None => missing.push("Path health log (no capture window or no overlapping incidents journal)".into()),
    }

    if clips.is_empty() {
        missing.push("Replay bookmarks (none attached to this session)".into());
    } else {
        let replays_dir = root.join("replays");
        fs::create_dir_all(&replays_dir).map_err(|error| error.to_string())?;
        for clip in clips {
            let src = PathBuf::from(&clip.path);
            if !src.is_dir() {
                missing.push(format!("Replay {} (folder missing)", clip.id));
                continue;
            }
            let dest = replays_dir.join(&clip.id);
            copy_dir(&src, &dest).map_err(|error| {
                format!("Failed to copy replay {}: {error}", clip.id)
            })?;
            let kind = if clip.has_video { "video" } else { "telemetry" };
            included.push(format!("replays/{}/ ({kind})", clip.id));
        }
    }

    let case_md = build_case_index(entry, &included, &missing, now);
    write_file(&root.join("CASE.md"), &case_md)?;
    included.insert(0, "CASE.md".into());

    Ok(CasePackage {
        path: root,
        included,
    })
}

fn path_health_for_session(
    workspace: &Path,
    entry: &Entry,
    retention_days: i64,
) -> Option<(String, String)> {
    let (start, end) = archive::capture_window_bounds(entry)?;
    let padded_start = start - Duration::minutes(PAD_MINUTES);
    let padded_end = end + Duration::minutes(PAD_MINUTES);
    let markdown = path_health::isp_report_markdown_between(
        Some(workspace),
        padded_start,
        padded_end,
        retention_days,
    );
    let label = format!(
        "session window ±{PAD_MINUTES}m: {} → {}",
        padded_start.format("%Y-%m-%d %H:%M %:z"),
        padded_end.format("%Y-%m-%d %H:%M %:z")
    );
    Some((markdown, label))
}

fn build_case_index(
    entry: &Entry,
    included: &[String],
    missing: &[String],
    now: Timestamp,
) -> String {
    let outcome = entry.outcome.as_deref().unwrap_or("unknown");
    let endpoint = entry
        .endpoint
        .as_deref()
        .unwrap_or("not confidently identified");
    let window = entry
        .details
        .iter()
        .find(|line| line.starts_with("Capture window "))
        .map(String::as_str)
        .unwrap_or("not recorded");
    let stamp = entry.stamp.as_deref().unwrap_or("—");

    let mut text = String::from("# PacketBoss ISP case package\n\n");
    text.push_str(&format!(
        "Generated: {}\n\n",
        now.format("%Y-%m-%d %H:%M:%S %:z")
    ));
    text.push_str("## Session\n\n");
    text.push_str(&format!("- **Title:** {}\n", entry.title));
    text.push_str(&format!("- **Stamp:** `{stamp}`\n"));
    text.push_str(&format!("- **Endpoint:** `{endpoint}`\n"));
    text.push_str(&format!("- **Outcome:** {outcome}\n"));
    text.push_str(&format!("- **Capture window:** {window}\n\n"));
    text.push_str("## Included\n\n");
    for item in included {
        text.push_str(&format!("- {item}\n"));
    }
    if !missing.is_empty() {
        text.push_str("\n## Not included\n\n");
        for item in missing {
            text.push_str(&format!("- {item}\n"));
        }
    }
    text.push_str(
        "\n## How to use\n\nAttach this folder (or zip it) to an ISP support ticket. Start with `isp-investigation-report.md` and `path-health.md`; include `replays/` when the agent asks for synchronized telemetry around a spike.\n",
    );
    text
}

fn package_folder_name(entry: &Entry, now: Timestamp) -> String {
    let base = entry
        .stamp
        .as_deref()
        .map(sanitize_name)
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| now.format("%Y-%m-%d_%H%M%S").to_string());
    format!(
        "case-{}-{}",
        base,
        now.format("%Y%m%d_%H%M%S")
    )
}

fn sanitize_name(value: &str) -> String {
    value
        .chars()
        .map(|ch| match ch {
            'a'..='z' | 'A'..='Z' | '0'..='9' | '-' | '_' => ch,
            _ => '-',
        })
        .collect()
}

fn write_file(path: &Path, contents: &str) -> Result<(), String> {
    fs::write(path, contents).map_err(|error| error.to_string())
}

fn copy_dir(src: &Path, dest: &Path) -> io::Result<()> {
    fs::create_dir_all(dest)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let ty = entry.file_type()?;
        let from = entry.path();
        let to = dest.join(entry.file_name());
        if ty.is_dir() {
            copy_dir(&from, &to)?;
        } else if ty.is_file() {
            fs::copy(&from, &to)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::intelligence::replay::ReplayClipMeta;
    use crate::monitor::{Event, Severity};
    use crate::path_health::Incident;

    fn sample_entry() -> Entry {
        Entry {
            title: "Call of Duty capture - 2026-12-10 21:00 -06:00".into(),
            outcome: Some("spike".into()),
            endpoint: Some("203.0.113.10:3074".into()),
            stamp: Some("2026-12-10_210000-000".into()),
            details: vec![
                "Capture window 2026-12-10 21:00:00 -06:00 through 2026-12-10 21:12:00 -06:00."
                    .into(),
                "ICMP Router: 0/40 missed, p95 2.1 ms".into(),
            ],
            events: vec![Event {
                time: monitor::parse_time("2026-12-10 21:05:01.000 -06:00").expect("time"),
                summary: "Game-reported packet loss".into(),
                endpoint: Some("203.0.113.10:3074".into()),
                severity: Severity::High,
                detail: "Call of Duty reported 12.0% loss.".into(),
            }],
            ..Entry::default()
        }
    }

    #[test]
    fn export_writes_case_index_and_reports() {
        let dir = std::env::temp_dir().join(format!(
            "packetboss-case-package-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("work")).expect("work");

        let start = monitor::parse_time("2026-12-10 21:05:00.000 -06:00").expect("start");
        let incident = Incident {
            time: start,
            kind: "burst".into(),
            severity: "high".into(),
            hops: vec!["isp".into(), "public".into()],
            missed: 3,
            total: 8,
            summary: "Public probe burst".into(),
            detail: "ISP hop also missed".into(),
            in_match: true,
        };
        path_health::append(&dir, &incident, 7).expect("append");

        let replay_dir = dir
            .join("replays")
            .join("2026-12-10_210000-000")
            .join("clip-1");
        fs::create_dir_all(&replay_dir).expect("replay dir");
        fs::write(replay_dir.join("telemetry.json"), b"[]").expect("telemetry");
        fs::write(replay_dir.join("metadata.json"), b"{}").expect("metadata");

        let clip = ReplayClipMeta {
            id: "clip-1".into(),
            session_id: Some("2026-12-10_210000-000".into()),
            incident_id: None,
            game: Some("cod".into()),
            endpoint: Some("203.0.113.10:3074".into()),
            region: None,
            created: start,
            duration_secs: 45.0,
            severity: "impact".into(),
            classification: "isp_path".into(),
            peak_latency_ms: Some(120.0),
            peak_loss_pct: Some(8.0),
            protected: false,
            has_video: false,
            bytes: 12,
            path: replay_dir.display().to_string(),
            overlay_preset: Default::default(),
            video_url: None,
        };

        let entry = sample_entry();
        let package = export(&dir, &entry, &[&clip], 7, start).expect("export");
        assert!(package.path.join("CASE.md").is_file());
        assert!(package.path.join("isp-investigation-report.md").is_file());
        assert!(package.path.join("path-health.md").is_file());
        assert!(package
            .path
            .join("replays")
            .join("clip-1")
            .join("telemetry.json")
            .is_file());

        let case = fs::read_to_string(package.path.join("CASE.md")).expect("case");
        assert!(case.contains("203.0.113.10:3074"));
        assert!(case.contains("isp-investigation-report.md"));
        assert!(case.contains("replays/clip-1/"));

        let _ = fs::remove_dir_all(&dir);
    }
}
