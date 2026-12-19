//! One-click ISP case package: session report + path health + replays.

use crate::archive::{self, Entry};
use crate::intelligence::replay::ReplayClipMeta;
use crate::monitor::Timestamp;
use crate::path_health;
use chrono::Duration;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const PAD_MINUTES: i64 = 15;

#[derive(Debug)]
pub struct CasePackage {
    pub path: PathBuf,
}

/// Build a folder under `work/case-packages/` with evidence for one session.
pub fn export(
    workspace: &Path,
    entry: &Entry,
    clips: &[&ReplayClipMeta],
    retention_days: i64,
    now: Timestamp,
    redact: bool,
) -> Result<CasePackage, String> {
    let folder_name = package_folder_name(entry, now, redact);
    let root = workspace
        .join("work")
        .join("case-packages")
        .join(&folder_name);
    fs::create_dir_all(&root).map_err(|error| error.to_string())?;

    let mut included = Vec::new();
    let mut missing = Vec::new();

    let report = archive::isp_report_markdown(std::slice::from_ref(entry));
    let report = if redact {
        crate::redact::redact_text(&report)
    } else {
        report
    };
    write_file(&root.join("isp-investigation-report.md"), &report)?;
    included.push("isp-investigation-report.md".into());

    match path_health_for_session(workspace, entry, retention_days) {
        Some((markdown, label)) => {
            let markdown = if redact {
                crate::redact::redact_text(&markdown)
            } else {
                markdown
            };
            write_file(&root.join("path-health.md"), &markdown)?;
            included.push(format!("path-health.md ({label})"));
        }
        None => missing
            .push("Path health log (no capture window or no overlapping incidents journal)".into()),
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
            copy_dir(&src, &dest, redact)
                .map_err(|error| format!("Failed to copy replay {}: {error}", clip.id))?;
            let kind = if clip.has_video { "video" } else { "telemetry" };
            included.push(format!("replays/{}/ ({kind})", clip.id));
        }
    }

    let case_md = build_case_index(entry, &included, &missing, now, redact);
    let case_md = if redact {
        crate::redact::redact_text(&case_md)
    } else {
        case_md
    };
    write_file(&root.join("CASE.md"), &case_md)?;

    Ok(CasePackage { path: root })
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
    redact: bool,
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
    if redact {
        text.push_str(
            "\n## Redaction\n\nIP addresses and hostnames were redacted in text, Markdown, CSV, and JSON files. Video clips (if present) are not automatically redacted — review video frames before sharing.\n",
        );
    }
    text.push_str(
        "\n## How to use\n\nAttach this folder (or zip it) to an ISP support ticket. Start with `isp-investigation-report.md` and `path-health.md`; include `replays/` when the agent asks for synchronized telemetry around a spike.\n",
    );
    text
}

fn package_folder_name(entry: &Entry, now: Timestamp, redact: bool) -> String {
    let base = entry
        .stamp
        .as_deref()
        .map(sanitize_name)
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| now.format("%Y-%m-%d_%H%M%S").to_string());
    let suffix = if redact { "-redacted" } else { "" };
    format!("case-{}-{}{suffix}", base, now.format("%Y%m%d_%H%M%S"))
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

fn copy_dir(src: &Path, dest: &Path, redact: bool) -> io::Result<()> {
    fs::create_dir_all(dest)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let ty = entry.file_type()?;
        let from = entry.path();
        let to = dest.join(entry.file_name());
        if ty.is_dir() {
            copy_dir(&from, &to, redact)?;
        } else if ty.is_file() {
            let is_text = from
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|ext| {
                    matches!(
                        ext.to_ascii_lowercase().as_str(),
                        "json" | "md" | "txt" | "csv"
                    )
                });
            if redact && is_text {
                let raw = fs::read_to_string(&from)?;
                fs::write(&to, crate::redact::redact_text(&raw))?;
            } else {
                fs::copy(&from, &to)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::intelligence::replay::ReplayClipMeta;
    use crate::monitor::{self, Event, Severity};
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
        let dir =
            std::env::temp_dir().join(format!("packetboss-case-package-{}", std::process::id()));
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
            video_start: None,
            bookmark_offset_secs: None,
            post_event_complete: true,
            video_post_complete: false,
        };

        let entry = sample_entry();
        let package = export(&dir, &entry, &[&clip], 7, start, false).expect("export");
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

        let redacted = export(&dir, &entry, &[&clip], 7, start, true).expect("redacted export");
        let redacted_case = fs::read_to_string(redacted.path.join("CASE.md")).expect("case");
        assert!(!redacted_case.contains("203.0.113.10"));
        assert!(redacted_case.contains("[REDACTED-IP]:3074"));
        assert!(redacted_case.contains("## Redaction"));

        let _ = fs::remove_dir_all(&dir);
    }
}
