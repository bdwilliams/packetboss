use crate::{archive, format_ms, map, monitor, path_health, server, Dashboard, View};
use monitor::{GameProfile, Method, Timestamp};
use serde_json::{json, Value};
use std::net::Ipv4Addr;
use std::str::FromStr;

pub fn snapshot(app: &Dashboard, now: Timestamp) -> (&'static str, Value) {
    if let Some(endpoint) = &app.selected_server {
        return ("server", server_details(app, endpoint, now));
    }
    match app.view {
        View::Live if app.live_session_details => ("details", details(app, now)),
        View::Live => ("live", Value::Null),
        View::History => ("sessions", history(app)),
        View::PathHealth => (
            "path-health",
            path_health::snapshot(
                app.workspace.as_deref(),
                &app.path_health_window,
                app.path_health_days,
                now,
            ),
        ),
        View::Settings => ("settings", settings(app, now)),
    }
}

fn event(event: &monitor::Event) -> Value {
    json!({
        "time": event.time.format("%Y-%m-%d %H:%M:%S %:z").to_string(),
        "severity": event.severity.label(),
        "summary": event.summary,
        "detail": event.detail,
        "endpoint": event.endpoint,
    })
}

fn history(app: &Dashboard) -> Value {
    let entries: Vec<_> = app
        .entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| {
            crate::matches_session(entry, &app.query, app.history_endpoint.as_deref())
                && (!app.history_replays_only || crate::session_has_replay(app, entry))
        })
        .collect();
    let mut visits = std::collections::BTreeMap::new();
    for key in app
        .entries
        .iter()
        .filter_map(|entry| entry.endpoint.as_deref())
    {
        *visits.entry(key).or_insert(0usize) += 1;
    }
    let selected = app
        .selected_entry
        .and_then(|id| app.entries.get(id).map(|entry| (id, entry)));
    // Detail only when the player explicitly opened a session (or raw capture).
    let detail_open = app.selected_entry.is_some() || app.selected_capture.is_some();
    let detail = if let Some(stamp) = &app.selected_capture {
        let probes = &app.history_probe;
        let points: Vec<_> = probes
            .iter()
            .step_by((probes.len() / 400).max(1))
            .filter_map(|probe| {
                probe
                    .ms
                    .map(|ms| [probe.time.timestamp_millis() as f64, ms])
            })
            .collect();
        json!({ "title": stamp, "details": archive::summarize(probes), "points": points })
    } else if let Some((index, entry)) = selected {
        let endpoint = entry.endpoint.as_deref();
        let replays = entry
            .stamp
            .as_deref()
            .map(|stamp| replay_clips_json(app, stamp))
            .unwrap_or_default();
        let scrub = app
            .workspace
            .as_deref()
            .map(|root| archive::session_scrub_series(root, entry))
            .unwrap_or_else(|| json!({ "game_samples": [], "path_samples": [] }));
        let raw_report = archive::isp_report_markdown(std::slice::from_ref(entry));
        let (redacted_report, redaction_summary) = crate::redact::redact_with_summary(&raw_report);
        json!({
            "id": index,
            "title": entry.title,
            "endpoint": entry.endpoint,
            "details": entry.details,
            "events": entry.events.iter().map(event).collect::<Vec<_>>(),
            "review": archive::session_review(entry),
            "scrub": scrub,
            "outcome": crate::session_outcome(entry).0,
            "location": endpoint
                .and_then(server::endpoint_address)
                .and_then(|ip| app.locations.get(&ip))
                .map(server::Location::label),
            "hostname": endpoint
                .and_then(server::endpoint_address)
                .and_then(|ip| app.hostnames.get(&ip))
                .cloned()
                .or_else(|| {
                    entry.details.iter().find_map(|line| {
                        line.strip_prefix("Server hostname (reverse DNS): ")
                            .map(str::to_owned)
                    })
                }),
            "same_server": endpoint.map(|key| same_server_list(app, key, Some(index))),
            "map": endpoint.map(|key| session_focus_map(app, key)).unwrap_or_else(|| map_data(app, false)),
            "replays": replays,
            "report_preview": {
                "raw": raw_report,
                "redacted": redacted_report,
                "summary": redaction_summary.label(),
            },
        })
    } else {
        Value::Null
    };
    json!({
        "mode": if detail_open { "detail" } else { "list" },
        "query": app.query,
        "endpoint": app.history_endpoint,
        "with_replays": app.history_replays_only,
        "selected": app.selected_entry,
        "raw": app.stamps.iter().filter(|stamp| stamp.contains(app.query.trim())).collect::<Vec<_>>(),
        "raw_selected": app.selected_capture,
        "rows": entries.iter().map(|(index, entry)| {
            let location = entry.endpoint.as_deref().and_then(server::endpoint_address);
            let review = archive::session_review(entry);
            let clips = entry
                .stamp
                .as_deref()
                .map(|stamp| app.replays.clips_for_session(stamp))
                .unwrap_or_default();
            let replay_count = clips.len();
            let has_video = clips.iter().any(|c| c.has_video);
            json!({
                "id": index, "when": crate::session_time_ago(entry), "title": entry.title,
                "endpoint": entry.endpoint, "outcome": crate::session_outcome(entry).0,
                "events": entry.events.len(),
                "visits": entry.endpoint.as_deref().and_then(|key| visits.get(key)).copied().unwrap_or(0),
                "location": location.and_then(|ip| app.locations.get(&ip)).map(server::Location::label),
                "hostname": location.and_then(|ip| app.hostnames.get(&ip)),
                "duration": review.get("duration").cloned().unwrap_or(Value::Null),
                "headline": review.get("headline").cloned().unwrap_or(Value::Null),
                "ended": review.get("ended").cloned().unwrap_or(Value::Null),
                "game_loss_events": review.get("game_loss_events").cloned().unwrap_or(json!(0)),
                "probe_loss_events": review.get("probe_loss_events").cloned().unwrap_or(json!(0)),
                "replay_count": replay_count,
                "has_replay": replay_count > 0,
                "has_video_replay": has_video,
            })
        }).collect::<Vec<_>>(),
        "detail": detail,
        "map": map_data(app, false),
    })
}

fn replay_clips_json(app: &Dashboard, stamp: &str) -> Vec<Value> {
    app.replays
        .clips_for_session(stamp)
        .into_iter()
        .map(|clip| {
            let video_url = clip.video_url.clone().or_else(|| {
                clip.has_video
                    .then(|| format!("/api/replay/{}/gameplay.mp4", clip.id))
            });
            json!({
                "id": clip.id,
                "classification": clip.classification,
                "severity": clip.severity,
                "has_video": clip.has_video,
                "peak_loss_pct": clip.peak_loss_pct,
                "peak_latency_ms": clip.peak_latency_ms,
                "created": clip.created.to_rfc3339(),
                "overlay_preset": clip.overlay_preset.as_str(),
                "video_url": video_url,
                "telemetry_url": format!("/api/replay/{}/telemetry.json", clip.id),
                "duration_secs": clip.duration_secs,
                "clip_id": clip.id,
                "video_start": clip.video_start.map(|t| t.to_rfc3339()),
                "bookmark_offset_secs": clip.bookmark_offset_secs,
                "post_event_complete": clip.post_event_complete,
                "video_post_complete": clip.video_post_complete,
                "exportable": clip.has_video && clip.video_start.is_some() && clip.bookmark_offset_secs.is_some(),
            })
        })
        .collect()
}

fn same_server_list(app: &Dashboard, endpoint: &str, current_id: Option<usize>) -> Value {
    let rows: Vec<_> = app
        .entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| entry.endpoint.as_deref() == Some(endpoint))
        .map(|(index, entry)| {
            let review = archive::session_review(entry);
            json!({
                "id": index,
                "when": crate::session_time_ago(entry),
                "title": entry.title,
                "duration": review.get("duration"),
                "headline": review.get("headline"),
                "outcome": crate::session_outcome(entry).0,
                "game_loss_events": review.get("game_loss_events").cloned().unwrap_or(json!(0)),
                "probe_loss_events": review.get("probe_loss_events").cloned().unwrap_or(json!(0)),
                "current": current_id == Some(index),
            })
        })
        .collect();
    json!({
        "endpoint": endpoint,
        "visits": rows.len(),
        "rows": rows,
    })
}

fn session_focus_map(app: &Dashboard, endpoint: &str) -> Value {
    let mut data = map::aggregate(&app.entries, &app.locations, app.map_period);
    for point in &mut data.points {
        point.current = false;
    }
    if let Some(address) = server::endpoint_address(endpoint) {
        if let Some(location) = app.locations.get(&address) {
            map::include_current(&mut data.points, location, endpoint.to_owned());
        }
    }
    json!({
        "points": data.points.into_iter().map(|point| json!({
            "label": point.label, "lat": point.latitude, "lon": point.longitude,
            "sessions": point.sessions, "spikes": point.spikes, "current": point.current,
            "endpoints": point.endpoints,
        })).collect::<Vec<_>>(),
        "mapped": data.mapped_sessions, "unmapped": data.unmapped_sessions,
        "missing": data.missing.len(),
        "message": app.map_message,
        "focus": true,
    })
}

fn diagnostics(app: &Dashboard, now: Timestamp) -> Vec<Value> {
    let age = |sample: Option<Timestamp>| {
        sample
            .map(|time| format!("{}s ago", (now - time).num_seconds().max(0)))
            .unwrap_or_else(|| "No recent sample".into())
    };
    let base_rows = vec![
        json!({ "name": "Network probes", "cadence": "2 s", "age": age(app.probes.iter().map(|p| p.time).max()), "status": format!("{} retained samples", app.probes.len()) }),
        json!({ "name": "Router conntrack", "cadence": "4 s", "age": age(app.last_router_observation), "status": app.router_status }),
        json!({ "name": "PC socket discovery", "cadence": "4 s", "age": age(app.last_pc_observation), "status": app.local_discovery_status }),
        json!({ "name": "Direct server probes", "cadence": "1 s", "age": age(app.server_probe_history.back().map(|p| p.time)), "status": format!("{} retained attempts", app.server_probe_history.len()) }),
        json!({ "name": "Router ICMP to server", "cadence": "5 s",
            "age": age(app.router_server_ping.map(|(_, _, time)| time)),
            "status": format_ms(app.router_server_ping.and_then(|(_, ms, _)| ms)) }),
    ];
    #[cfg(windows)]
    {
        let mut rows = base_rows;
        rows.extend([
            json!({ "name": "Game overlay OCR", "cadence": "1 s",
                "age": age(app.cod_ocr_latest.newest_time()), "status": app.cod_ocr_status }),
            json!({ "name": "Windows Packet Monitor", "cadence": "During recording",
                "age": if app.packet_monitor_elevated { "Running as administrator" } else { "Standard user" },
                "status": app.packet_monitor_status }),
            json!({ "name": "UDP flow RTT", "cadence": "30 s",
                "age": age(app.udp_flow_rtt.map(|(time, _, _)| time)),
                "status": app.udp_flow_rtt.map(|(_, ms, pairs)| format!("{ms:.0} ms · {pairs} pairs")).unwrap_or_else(|| app.udp_rtt_status.clone()) }),
        ]);
        return rows;
    }
    #[cfg(not(windows))]
    base_rows
}

fn path_router_valid(router: &str) -> bool {
    Ipv4Addr::from_str(router.trim()).is_ok()
}

fn path_probes_live(app: &Dashboard, now: Timestamp) -> bool {
    app.probes.iter().any(|probe| {
        probe.method == Method::Icmp && (0..=10).contains(&(now - probe.time).num_seconds())
    })
}

fn requirement(ok: bool, severity: &str, title: &str, status: &str, detail: &str) -> Value {
    json!({
        "ok": ok,
        "severity": if ok { "ok" } else { severity },
        "title": title,
        "status": status,
        "detail": detail,
    })
}

fn setup_requirements(app: &Dashboard, now: Timestamp) -> Vec<Value> {
    let mut rows = Vec::new();

    let (workspace_ok, workspace_status, workspace_detail) = match (&app.workspace, &app.settings) {
        (None, _) => (
            false,
            "Missing",
            "Set PACKETBOSS_WORKSPACE or add workspace.local.txt beside the app (or in the repo root) so PacketBoss can read settings and save sessions.",
        ),
        (Some(_), None) => (
            false,
            "Unreadable",
            "The workspace folder is set but monitor settings failed to load. Fix or recreate settings in the workspace work/ folder.",
        ),
        _ => (
            true,
            "Ready",
            "Capture workspace and monitor settings are loaded.",
        ),
    };
    rows.push(requirement(
        workspace_ok,
        "high",
        "Workspace",
        workspace_status,
        workspace_detail,
    ));

    let path_configured = app.probe_engine.is_some() && path_router_valid(&app.path_router);
    let path_live = path_configured && path_probes_live(app, now);
    rows.push(if !path_configured {
        requirement(
            false,
            "high",
            "Path probes",
            "Needs router IP",
            "Enter your router LAN IP (default gateway) under Path probe targets—or use the setup card on Live—then Save and Test targets.",
        )
    } else if !path_live {
        requirement(
            false,
            "warn",
            "Path probes",
            "Waiting for samples",
            "Targets are saved but no router/ISP/public ICMP arrived in the last 10 seconds. Run Test targets or check that the router allows ping from this PC.",
        )
    } else {
        requirement(
            true,
            "ok",
            "Path probes",
            "Live",
            "Continuous path probes are running (router, ISP hops, public internet).",
        )
    });

    #[cfg(windows)]
    {
        rows.push(if app.packet_monitor_elevated {
            requirement(
                true,
                "ok",
                "Windows permissions",
                "Administrator",
                "Packet Monitor, frame capture, and per-app bandwidth attribution have administrator permissions.",
            )
        } else {
            requirement(
                false,
                "warn",
                "Windows permissions",
                "Standard user",
                "Turn on “Launch as administrator” below and restart PacketBoss, or run the app as administrator. Match traffic capture and Packet Monitor need elevation.",
            )
        });

        if app.full_packet_capture_enabled && !app.packet_monitor_elevated {
            rows.push(requirement(
                false,
                "warn",
                "Full-match Packet Monitor",
                "Blocked",
                "The setting is on but this process is not elevated. Approve administrator access on launch or run as administrator.",
            ));
        }

        let ocr_profile = app.session_supports_overlay_ocr()
            || app
                .game_profile
                .adapter()
                .is_some_and(|game| game.supports_overlay_ocr());
        if !app.cod_ocr_enabled && ocr_profile {
            rows.push(requirement(
                false,
                "warn",
                "Call of Duty HUD telemetry (OCR)",
                "Disabled",
                "Enable “Read in-game overlay telemetry (OCR)” below and show Ping and Packet Loss on the in-game HUD (borderless fullscreen helps).",
            ));
        } else if app.cod_ocr_enabled && ocr_profile && app.cod_running == Some(true) {
            let fresh =
                app.cod_ocr_latest.latency(now).is_some() || app.cod_ocr_latest.loss(now).is_some();
            rows.push(if fresh {
                requirement(
                    true,
                    "ok",
                    "Call of Duty HUD telemetry (OCR)",
                    "Reading HUD",
                    &app.cod_ocr_status,
                )
            } else {
                requirement(
                    false,
                    "warn",
                    "Call of Duty HUD telemetry (OCR)",
                    "No fresh readings",
                    "The game is open but PacketBoss is not reading ping/loss. Show both HUD widgets, use borderless windowed mode if needed, or use Retry OCR on session details.",
                )
            });
        }
    }

    #[cfg(not(windows))]
    {
        rows.push(requirement(
            true,
            "ok",
            "Web interface",
            "Running",
            "Embedded WebKit/WebView serves the PacketBoss UI on this platform.",
        ));
    }

    if app.router_enrichment {
        let ssh_configured = app
            .workspace
            .as_ref()
            .zip(app.settings.as_ref())
            .is_some_and(|(root, settings)| {
                monitor::router_ssh_configured(&root.join("work"), settings)
            });
        let router_ready = app.router_online == Some(true)
            && app
                .router_live_verified
                .is_some_and(|time| (0..=15).contains(&(now - time).num_seconds()));
        rows.push(if !ssh_configured {
            requirement(
                false,
                "high",
                "Router enrichment (SSH)",
                "Not configured",
                "Router enrichment is enabled but SSH keys or host settings are incomplete. Choose “Set up router SSH” below and finish the wizard.",
            )
        } else if app.router_online == Some(false) {
            requirement(
                false,
                "warn",
                "Router enrichment (SSH)",
                "Connection failed",
                if app.router_status.is_empty() {
                    "SSH to the router failed. Verify LAN IP, user, port, and keys in the router setup wizard."
                } else {
                    app.router_status.as_str()
                },
            )
        } else if router_ready {
            requirement(
                true,
                "ok",
                "Router enrichment (SSH)",
                "Connected",
                "Live conntrack and router-side checks are available.",
            )
        } else {
            requirement(
                false,
                "warn",
                "Router enrichment (SSH)",
                "Waiting",
                "SSH is configured; waiting for the next live router poll (every few seconds during monitoring).",
            )
        });
    } else {
        rows.push(requirement(
            true,
            "ok",
            "Router enrichment (SSH)",
            "Off",
            "PC-only mode: game discovery and path probes run from this PC without router SSH.",
        ));
    }

    rows.push(match &app.link_capacity {
        Some(cap) => requirement(
            true,
            "ok",
            "Link capacity baseline",
            &format!("{:.0} Mbps down", cap.download_mbps),
            &format!(
                "{} This is a one-shot WAN speedtest (TCP), not game path health. Re-run from Settings after ISP changes.",
                cap.summary()
            ),
        ),
        None => requirement(
            false,
            "warn",
            "Link capacity baseline",
            "Not measured",
            "Run a one-shot Cloudflare speedtest in Settings (away from a match) so PacketBoss knows your available WAN speed for congestion context.",
        ),
    });

    rows
}

fn settings(app: &Dashboard, now: Timestamp) -> Value {
    let base_toggles = vec![
        ("auto-detect", "Auto-detect games", app.auto_detect),
        (
            "router-enrichment",
            "Router enrichment (SSH)",
            app.router_enrichment,
        ),
        ("auto-locate", "Auto-locate servers", app.auto_locate),
        (
            "desktop-alerts",
            "Desktop attention alerts",
            app.desktop_alerts,
        ),
        ("audio-alerts", "Audible loss alerts", app.audio_alerts),
        ("always-on-top", "Always on top", app.pin),
        (
            "debug-logging",
            "Write debug log for match detection",
            app.debug_logging,
        ),
        (
            "video-capture",
            "Enable gameplay video capture (when encoder ready)",
            app.replays.config.video_enabled,
        ),
        (
            "auto-record-incidents",
            "Auto-bookmark high-impact incidents",
            app.replays.config.auto_record_incidents,
        ),
    ];
    #[cfg(windows)]
    let toggles = {
        let mut toggles = base_toggles;
        toggles.extend([
            (
                "launch-admin",
                "Launch as administrator (approve once)",
                app.launch_admin,
            ),
            (
                "start-with-windows",
                "Start with Windows",
                app.start_with_windows.as_ref().copied().unwrap_or(false),
            ),
            (
                "cod-ocr",
                "Read Call of Duty HUD telemetry (OCR)",
                app.cod_ocr_enabled,
            ),
            (
                "full-packet-capture",
                "Capture matches with Packet Monitor",
                app.full_packet_capture_enabled,
            ),
        ]);
        toggles
    };
    #[cfg(not(windows))]
    let toggles = base_toggles;
    let wizard = &app.router_wizard;
    json!({
        "toggles": toggles, "profile": app.game_profile.name(), "game_port": app.game_port,
        "profiles": GameProfile::options().into_iter().map(|profile| (profile.name(), profile.accepts_custom_port(), profile.remote_port())).collect::<Vec<_>>(),
        "editable_detection": app.capture.is_none() && app.saving.is_none() && app.external.is_none(),
        "router": app.path_router, "isp_first": app.path_isp_first, "isp_upstream": app.path_isp_upstream,
        "path_status": app.path_test_status, "path_busy": app.path_test_request.is_some(),
        "requirements": setup_requirements(app, now),
        "readiness": {
            "tools": app.readiness.tools,
            "busy": app.readiness.busy(),
            "status": app.readiness.status,
            "windows": cfg!(windows),
            "tools_folder": crate::readiness::tools_dir().map(|path| path.display().to_string()),
        },
        "diagnostics": diagnostics(app, now),
        "sockets": app.local_discovery.sockets.iter().take(20).collect::<Vec<_>>(),
        "build_id": crate::debug_log::build_id(),
        "debug_logging": app.debug_logging,
        "debug_log_path": crate::debug_log::log_path().map(|path| path.display().to_string()),
        "update_status": app.update_status,
        "speedtest_status": if app.speedtest_request.is_some() {
            app.speedtest_status.clone()
        } else if let Some(cap) = &app.link_capacity {
            cap.summary()
        } else if !app.speedtest_status.is_empty() {
            app.speedtest_status.clone()
        } else {
            "No link capacity baseline yet.".into()
        },
        "speedtest_busy": app.speedtest_request.is_some(),
        "speedtest_progress_pct": app.speedtest_progress_pct,
        "link_capacity": app.link_capacity.as_ref().map(|cap| json!({
            "download_mbps": cap.download_mbps,
            "upload_mbps": cap.upload_mbps,
            "summary": cap.summary(),
            "loaded_latency_summary": cap.loaded_latency.as_ref().map(|l| l.summary()),
        })),
        "wizard": wizard.open.then(|| json!({
            "router": wizard.router, "client": wizard.client, "username": wizard.ssh_user,
            "port": wizard.ssh_port, "key": wizard.key_name, "hosts": wizard.hosts_name,
            "public_key": wizard.public_key, "busy": wizard.test_request.is_some() || wizard.setup_request.is_some(),
            "status": wizard.status, "verified": wizard.step == 3,
        })),
        "intelligence": {
            "hotkey": app.replays.config.hotkey,
            "hotkey_options": crate::intelligence::replay::HOTKEY_OPTIONS,
            "hotkey_conflict": crate::intelligence::replay::hotkey_conflict_note(&app.replays.config.hotkey),
            "video_enabled": app.replays.config.video_enabled,
            "auto_record_incidents": app.replays.config.auto_record_incidents,
            "encoder_available": app.replays.encoder_available(),
            "encoder": app.replays.capture_health().encoder,
            "pre_event_secs": app.replays.config.pre_event.as_secs(),
            "post_event_secs": app.replays.config.post_event.as_secs(),
            "overlay_preset": app.replays.config.overlay_preset.as_str(),
            "rolling": app.replays.capture_health().rolling,
            "ffmpeg_available": crate::intelligence::ffmpeg_capture::FfmpegCaptureBackend::available(),
            "readiness": capture_readiness_note(app),
            "note": "Gameplay video capture stays opt-in. Telemetry bookmarks work without video. Auto-clips attach overlays when video is enabled.",
        },
    })
}

fn capture_readiness_note(app: &Dashboard) -> String {
    let ffmpeg = crate::intelligence::ffmpeg_capture::FfmpegCaptureBackend::available();
    #[cfg(windows)]
    let hw = crate::intelligence::capture_windows::detect_encoders()
        .into_iter()
        .any(|e| e.hardware);
    #[cfg(not(windows))]
    let hw = false;
    if !app.replays.config.video_enabled {
        return "Video capture is off.".into();
    }
    if !ffmpeg {
        return "FFmpeg is missing. Use Setup & readiness above to download it, open the tools folder, and Recheck."
            .into();
    }
    if !hw {
        return "FFmpeg found, but no hardware encoder (AMF/NVENC/QSV) was detected.".into();
    }
    "FFmpeg and a hardware encoder are ready for rolling capture.".into()
}

fn server_details(app: &Dashboard, key: &str, now: Timestamp) -> Value {
    let address = server::endpoint_address(key);
    let location = address.and_then(|ip| app.locations.get(&ip));
    let memory = app.server_memory.get(key);
    let live = app
        .candidate
        .as_ref()
        .is_some_and(|endpoint| endpoint.key() == key);
    let (latency, source) = if live {
        app.server_latency_primary(now)
    } else {
        ("—".into(), "")
    };
    let compare = archive::compare_same_server(&app.entries, key);
    let observed = app
        .observed_since
        .get(key)
        .map(|(first, last)| crate::format_duration((*last - *first).num_seconds()));
    let target = app
        .candidate
        .as_ref()
        .filter(|_| live)
        .and_then(|endpoint| server::LatencyTarget::from_key(key, &endpoint.transport));
    let probes: Vec<_> = app
        .server_probe_history
        .iter()
        .filter(|sample| {
            Some(sample.target) == target && (0..=180).contains(&(now - sample.time).num_seconds())
        })
        .collect();
    let replies: Vec<_> = probes.iter().filter_map(|sample| sample.ms).collect();
    let grade = server::latency_grade(replies.clone()).map(|(grade, ms, samples)| {
        format!("Latency grade {grade} · {ms:.0} ms median · {samples} replies")
    });
    let measurable = probes
        .iter()
        .filter(|sample| sample.method.counts_as_probe_miss())
        .count();
    let missed = probes
        .iter()
        .filter(|sample| sample.method.counts_as_probe_miss() && sample.ms.is_none())
        .count();
    let variation = replies
        .windows(2)
        .map(|pair| (pair[1] - pair[0]).abs())
        .sum::<f64>();
    json!({
        "key": key, "hostname": address.and_then(|ip| app.hostnames.get(&ip)),
        "location": location.map(server::Location::label),
        "latency": latency, "source": source, "sessions": compare.visits, "loss_sessions": compare.spikes,
        "observed": observed, "grade": grade,
        "loss": (measurable > 0).then(|| format!("Direct probe loss {missed}/{measurable} · last 3 min")),
        "jitter": (replies.len() >= 2).then(|| format!("Server jitter {:.1} ms · last 3 min", variation / (replies.len() - 1) as f64)),
        "spikes": memory.map_or(compare.spikes as u32, |entry| entry.spikes),
        "note": memory.map(|entry| &entry.note), "blocked": memory.is_some_and(|entry| entry.blocked),
        "message": app.server_message,
    })
}

fn details(app: &Dashboard, now: Timestamp) -> Value {
    #[cfg(windows)]
    let can_confirm_server = app.can_check_match_server();
    #[cfg(not(windows))]
    let can_confirm_server = false;
    let incidents: Vec<_> = app
        .diagnosis
        .history()
        .iter()
        .chain(app.diagnosis.active())
        .map(|incident| {
            json!({
                "id": incident.id,
                "headline": incident.headline,
                "classification": incident.classification.short_label(),
                "severity": incident.severity.as_str(),
                "confidence": incident.confidence.label(),
                "summary": incident.summary,
                "duration_secs": incident.duration_secs(now),
                "active": incident.active,
                "recommended_action": incident.recommended_action,
                "supporting": incident
                    .supporting
                    .iter()
                    .map(|e| e.display_text())
                    .collect::<Vec<_>>(),
                "contradictory": incident
                    .contradictory
                    .iter()
                    .map(|e| e.display_text())
                    .collect::<Vec<_>>(),
                "missing_evidence": incident
                    .missing_evidence
                    .iter()
                    .map(|e| e.display_text())
                    .collect::<Vec<_>>(),
                "peak_loss_pct": incident.peaks.game_loss_pct,
                "peak_latency_ms": incident.peaks.game_latency_ms.or(incident.peaks.server_latency_ms),
            })
        })
        .collect();
    let related_replays: Vec<_> = app
        .replays
        .clips
        .iter()
        .filter(|clip| {
            app.capture
                .as_ref()
                .is_some_and(|c| clip.session_id.as_deref() == Some(c.stamp.as_str()))
                || clip.session_id.is_none()
        })
        .take(12)
        .map(|clip| {
            json!({
                "id": clip.id,
                "classification": clip.classification,
                "severity": clip.severity,
                "has_video": clip.has_video,
                "peak_loss_pct": clip.peak_loss_pct,
                "created": clip.created.to_rfc3339(),
            })
        })
        .collect();
    json!({
        "recording": app.capture.is_some(),
        "clear": app.clear,
        "can_confirm_server": can_confirm_server,
        "endpoint": app.candidate.as_ref().map(|endpoint| server_details(app, &endpoint.key(), now)),
        "path": super::live_api::path_rows(app, now),
        "diagnostics": diagnostics(app, now),
        "events": app.notes.iter().map(event).collect::<Vec<_>>(),
        "incidents": incidents,
        "replays": related_replays,
        "baseline_summary": app.baselines.compare(
            app.session_game(),
            app.candidate.as_ref().map(|e| e.key()).as_deref(),
            "game_latency",
            {
                #[cfg(windows)]
                { app.cod_ocr_latest.latency(now) }
                #[cfg(not(windows))]
                { None }
            },
        ).map(|hit| hit.summary),
        "system_health": app.system_perf.snapshot().health_strip(),
        "system": app.system_perf.snapshot(),
        "sockets": app.local_discovery.sockets.iter().take(20).collect::<Vec<_>>(),
        "map": map_data(app, true),
    })
}

fn map_data(app: &Dashboard, live: bool) -> Value {
    let mut data = map::aggregate(&app.entries, &app.locations, app.map_period);
    if live {
        if let Some(endpoint) = &app.candidate {
            if let Some(location) = app.locations.get(&endpoint.address) {
                map::include_current(&mut data.points, location, endpoint.key());
            }
        }
    }
    json!({
        "points": data.points.into_iter().map(|point| json!({
            "label": point.label, "lat": point.latitude, "lon": point.longitude,
            "sessions": point.sessions, "spikes": point.spikes, "current": point.current,
            "endpoints": point.endpoints,
        })).collect::<Vec<_>>(),
        "mapped": data.mapped_sessions, "unmapped": data.unmapped_sessions,
        "missing": data.missing.len(),
        "message": app.map_message,
    })
}
