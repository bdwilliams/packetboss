use crate::{archive, format_ms, map, monitor, server, Dashboard, View};
use monitor::{GameProfile, Timestamp};
use serde_json::{json, Value};

pub fn snapshot(app: &Dashboard, now: Timestamp) -> (&'static str, Value) {
    if let Some(endpoint) = &app.selected_server {
        return ("server", server_details(app, endpoint, now));
    }
    match app.view {
        View::Live if app.live_session_details => ("details", details(app, now)),
        View::Live => ("live", Value::Null),
        View::History => ("sessions", history(app)),
        View::Settings => ("settings", settings(app, now)),
        View::Events => (
            "events",
            json!({ "events": app.notes.iter().map(event).collect::<Vec<_>>() }),
        ),
        View::Map => ("map", map_data(app, false)),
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
        .and_then(|id| entries.iter().find(|(index, _)| *index == id))
        .or_else(|| entries.first());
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
    } else if let Some((_, entry)) = selected {
        json!({ "title": entry.title, "endpoint": entry.endpoint, "details": entry.details,
            "events": entry.events.iter().map(event).collect::<Vec<_>>() })
    } else {
        Value::Null
    };
    let compare = app.history_endpoint.as_deref().map(|key| {
        let data = archive::compare_same_server(&app.entries, key);
        json!({
            "visits": data.visits, "loss": data.spikes, "clear": data.clears,
            "unknown": data.unknown, "events": data.total_loss_events,
            "rows": data.rows.into_iter().map(|row| json!({
                "title": row.title, "outcome": row.outcome, "loss": row.loss_events,
                "probes": row.probe_events, "headline": row.headline,
            })).collect::<Vec<_>>(),
        })
    });
    json!({
        "query": app.query,
        "endpoint": app.history_endpoint,
        "selected": selected.map(|(index, _)| *index),
        "raw": app.stamps.iter().filter(|stamp| stamp.contains(app.query.trim())).collect::<Vec<_>>(),
        "raw_selected": app.selected_capture,
        "rows": entries.iter().map(|(index, entry)| {
            let location = entry.endpoint.as_deref().and_then(server::endpoint_address);
            json!({
                "id": index, "when": crate::session_time_ago(entry), "title": entry.title,
                "endpoint": entry.endpoint, "outcome": crate::session_outcome(entry).0,
                "events": entry.events.len(),
                "visits": entry.endpoint.as_deref().and_then(|key| visits.get(key)).copied().unwrap_or(0),
                "location": location.and_then(|ip| app.locations.get(&ip)).map(server::Location::label),
                "hostname": location.and_then(|ip| app.hostnames.get(&ip)),
            })
        }).collect::<Vec<_>>(),
        "detail": detail,
        "compare": compare,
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
    ];
    #[cfg(windows)]
    let toggles = {
        let mut toggles = base_toggles;
        toggles.extend([
            (
                "launch-admin",
                "Request administrator access on launch",
                app.launch_admin,
            ),
            (
                "start-with-windows",
                "Start with Windows",
                app.start_with_windows.as_ref().copied().unwrap_or(false),
            ),
            (
                "cod-ocr",
                "Read Call of Duty telemetry (OCR)",
                app.cod_ocr_enabled,
            ),
            (
                "full-packet-capture",
                "Capture Call of Duty matches with Packet Monitor",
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
        "profiles": GameProfile::OPTIONS.map(|profile| (profile.name(), profile.accepts_custom_port(), profile.remote_port())),
        "editable_detection": app.capture.is_none() && app.saving.is_none() && app.external.is_none(),
        "router": app.path_router, "isp_first": app.path_isp_first, "isp_upstream": app.path_isp_upstream,
        "path_status": app.path_test_status, "path_busy": app.path_test_request.is_some(),
        "diagnostics": diagnostics(app, now),
        "sockets": app.local_discovery.sockets.iter().take(20).collect::<Vec<_>>(),
        "wizard": wizard.open.then(|| json!({
            "router": wizard.router, "client": wizard.client, "username": wizard.ssh_user,
            "port": wizard.ssh_port, "key": wizard.key_name, "hosts": wizard.hosts_name,
            "public_key": wizard.public_key, "busy": wizard.test_request.is_some() || wizard.setup_request.is_some(),
            "status": wizard.status, "verified": wizard.step == 3,
        })),
    })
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
    json!({
        "recording": app.capture.is_some(),
        "clear": app.clear,
        "can_confirm_server": can_confirm_server,
        "endpoint": app.candidate.as_ref().map(|endpoint| server_details(app, &endpoint.key(), now)),
        "path": super::live_api::path_rows(app, now, app.match_is_active_for_api(now)),
        "diagnostics": diagnostics(app, now),
        "events": app.notes.iter().map(event).collect::<Vec<_>>(),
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
