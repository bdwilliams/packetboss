use crate::{
    format_duration, format_ms, glance, monitor, network_check_counts, path_probes, Dashboard,
};
use crate::server::LatencyTarget;
use monitor::{Method, Timestamp};
use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct LivePayload {
    pub page: &'static str,
    pub page_data: serde_json::Value,
    pub message: String,
    pub status: &'static str,
    pub detection: Option<String>,
    pub can_confirm: bool,
    pub correcting_cod: bool,
    pub phase: &'static str,
    pub recording: Option<String>,
    pub recording_secs: Option<i64>,
    pub details_open: bool,
    pub game_reports: GameReports,
    pub packetboss_checks: PacketbossChecks,
    pub paths: Vec<PathRow>,
    pub standby: bool,
    pub recent_event: Option<RecentEvent>,
    pub chart: ChartPayload,
    pub monitoring_active: bool,
    pub recording_active: bool,
    pub network_monitoring: bool,
    pub confirm_label: Option<String>,
    pub health: LiveHealth,
    pub path_setup: Option<PathSetupWizard>,
    pub build_id: String,
    pub debug_logging: bool,
    pub endpoint_source: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct LiveHealth {
    pub elevated: bool,
    pub elevated_label: &'static str,
    pub path_configured: bool,
    pub path_live: bool,
    pub path_label: &'static str,
    pub router_enrichment: bool,
    pub router_label: &'static str,
    pub router_ok: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct PathSetupWizard {
    pub headline: String,
    pub detail: String,
    pub router: String,
    pub isp_first: String,
    pub isp_upstream: String,
    pub path_status: String,
    pub path_busy: bool,
    pub editable: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct GameReports {
    pub subtitle: String,
    pub latency: String,
    pub latency_label: String,
    pub latency_avg: Option<String>,
    /// `high` when current ping is above the running match average.
    pub latency_tone: &'static str,
    pub loss: String,
    pub loss_label: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct PacketbossChecks {
    pub subtitle: String,
    pub primary: String,
    pub primary_label: String,
    pub secondary: String,
    pub secondary_label: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct PathRow {
    pub label: &'static str,
    pub status: &'static str,
    pub status_kind: &'static str,
    pub result: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct RecentEvent {
    pub time: String,
    pub body: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct ChartPayload {
    pub title: String,
    pub mode: &'static str,
    pub router_rtt: Vec<[f64; 2]>,
    pub public_rtt: Vec<[f64; 2]>,
    pub server_rtt: Vec<[f64; 2]>,
    pub game_loss: Vec<[f64; 2]>,
}

pub fn snapshot(app: &Dashboard, now: Timestamp) -> LivePayload {
    let match_active = app.match_is_active_for_api(now);
    let phase = if match_active {
        "match_active"
    } else {
        "waiting"
    };
    let recording_active = app.capture.is_some() || app.external.is_some();
    let recording_secs = app.capture.as_ref().map(|c| (now - c.started).num_seconds());
    let recording = recording_secs.map(|secs| format!("RECORDING {}", format_duration(secs)));
    let network_monitoring = app.probe_engine.is_some() && !match_active && !app.saving.is_some();
    let health = live_health(app, now);
    let path_setup = path_setup_wizard(app, &health);

    let game_reports = game_reports(app, now, match_active);
    let packetboss_checks = packetboss_checks(app, now, match_active);
    let paths = path_rows(app, now, match_active);
    let chart = chart_payload(app, now, match_active);
    let (page, page_data) = super::pages::snapshot(app, now);
    #[cfg(windows)]
    let detection = matches!(app.game_profile, monitor::GameProfile::Automatic | monitor::GameProfile::CallOfDuty)
        .then(|| app.cod_detection_text(now));
    #[cfg(not(windows))]
    let detection = None;

    LivePayload {
        page,
        page_data,
        message: app.message.clone(),
        status: if app.saving.is_some() { "SAVING SESSION" } else if app.probe_engine.is_none() {
            "SET UP MONITORING"
        } else if match_active { "MATCH ACTIVE" } else { "WAITING FOR MATCH" },
        detection,
        #[cfg(windows)]
        can_confirm: app.can_confirm_cod_match() || app.can_keep_cod_match(now),
        #[cfg(not(windows))]
        can_confirm: false,
        confirm_label: {
            #[cfg(windows)]
            {
                if app.can_confirm_cod_match() {
                    Some("I'm in a match".into())
                } else if app.can_keep_cod_match(now) {
                    Some("Still in match".into())
                } else {
                    None
                }
            }
            #[cfg(not(windows))]
            {
                None
            }
        },
        correcting_cod: app.capture.is_some() && app.session_game() == "Call of Duty",
        phase,
        recording,
        recording_secs,
        details_open: app.live_session_details,
        game_reports,
        packetboss_checks,
        paths,
        standby: !match_active,
        recent_event: recent_event(app, match_active, now),
        chart,
        monitoring_active: app.probe_engine.is_some(),
        recording_active,
        network_monitoring,
        health,
        path_setup,
        build_id: crate::debug_log::build_id(),
        debug_logging: app.debug_logging,
        endpoint_source: (!app.endpoint_source.is_empty()).then(|| app.endpoint_source.clone()),
    }
}

fn path_router_valid(app: &Dashboard) -> bool {
    use std::net::Ipv4Addr;
    use std::str::FromStr;
    Ipv4Addr::from_str(app.path_router.trim()).is_ok()
}

fn path_probes_live(app: &Dashboard, now: Timestamp) -> bool {
    app.probes.iter().any(|probe| {
        probe.method == Method::Icmp && (0..=10).contains(&(now - probe.time).num_seconds())
    })
}

fn live_health(app: &Dashboard, now: Timestamp) -> LiveHealth {
    let path_configured = app.probe_engine.is_some() && path_router_valid(app);
    let path_live = path_configured && path_probes_live(app, now);
    let path_label = if !path_configured {
        "Needs setup"
    } else if path_live {
        "Live"
    } else {
        "Waiting"
    };
    #[cfg(windows)]
    let (elevated, elevated_label) = if app.packet_monitor_elevated {
        (true, "Administrator")
    } else {
        (false, "Standard user")
    };
    #[cfg(not(windows))]
    let (elevated, elevated_label) = (false, "Not applicable");
    let router_enrichment = app.router_enrichment;
    let router_ready = app.router_online == Some(true)
        && app
            .router_live_verified
            .is_some_and(|time| (0..=15).contains(&(now - time).num_seconds()));
    let (router_label, router_ok) = if !router_enrichment {
        ("Off", false)
    } else if app.settings.is_none() {
        ("Needs setup", false)
    } else {
        match (app.router_online, router_ready) {
            (Some(true), true) => ("Connected", true),
            (Some(true), false) => ("Stale sample", false),
            (Some(false), _) => ("SSH failed", false),
            (None, _) => ("Waiting", false),
        }
    };
    LiveHealth {
        elevated,
        elevated_label,
        path_configured,
        path_live,
        path_label,
        router_enrichment,
        router_label,
        router_ok,
    }
}

fn path_setup_wizard(app: &Dashboard, health: &LiveHealth) -> Option<PathSetupWizard> {
    if health.path_configured && health.path_live {
        return None;
    }
    if app.capture.is_some() || app.external.is_some() || app.saving.is_some() {
        return None;
    }
    if health.path_configured {
        return None;
    }
    let editable = app.capture.is_none() && app.external.is_none() && app.saving.is_none();
    if app.workspace.is_none() || app.settings.is_none() {
        return Some(PathSetupWizard {
            headline: "Workspace not ready".into(),
            detail: "PacketBoss needs a workspace folder with monitoring settings before path probes can run. Check the message at the top of the window or restart from your PacketBoss data folder.".into(),
            router: app.path_router.clone(),
            isp_first: app.path_isp_first.clone(),
            isp_upstream: app.path_isp_upstream.clone(),
            path_status: app.path_test_status.clone(),
            path_busy: app.path_test_request.is_some(),
            editable: false,
        });
    }
    Some(PathSetupWizard {
        headline: "Set up path probes".into(),
        detail: "Enter your router’s LAN IP (usually the default gateway on this PC). PacketBoss pings your router, ISP hops, and the public internet every few seconds—this powers the path table and readiness chart. ISP hops are optional; suggest them after the router IP is saved.".into(),
        router: app.path_router.clone(),
        isp_first: app.path_isp_first.clone(),
        isp_upstream: app.path_isp_upstream.clone(),
        path_status: app.path_test_status.clone(),
        path_busy: app.path_test_request.is_some(),
        editable,
    })
}

fn game_reports(app: &Dashboard, _now: Timestamp, match_active: bool) -> GameReports {
    if !match_active {
        return GameReports {
            subtitle: "Waiting for in-game telemetry".into(),
            latency: "—".into(),
            latency_label: "Ping".into(),
            latency_avg: None,
            latency_tone: "neutral",
            loss: "—".into(),
            loss_label: "Packet loss".into(),
        };
    }
    #[cfg(windows)]
    let ago = (app.cod_ocr_enabled && app.session_game() == "Call of Duty")
        .then(|| app.cod_ocr_latest.newest_time())
        .flatten()
        .map(|t| seconds_ago(_now, t));
    #[cfg(not(windows))]
    let ago: Option<String> = None;
    let game = app.session_game();
    let subtitle = ago
        .map(|a| format!("{game} telemetry · {a}"))
        .unwrap_or_else(|| format!("{game} telemetry"));
    #[cfg(windows)]
    let loss = (app.cod_ocr_enabled && game == "Call of Duty")
        .then(|| app.cod_ocr_latest.loss(_now))
        .flatten();
    #[cfg(not(windows))]
    let loss: Option<f64> = None;
    let current = app.overlay_latency();
    let average = app.match_ping_average();
    let latency_avg = average.map(|avg| format!("avg {avg:.0} ms"));
    let latency_tone = match (current, average) {
        (Some(current), Some(average)) if current > average => "high",
        (Some(_), Some(_)) => "ok",
        _ => "neutral",
    };
    GameReports {
        subtitle,
        latency: format_ms(current),
        latency_label: "Ping".into(),
        latency_avg,
        latency_tone,
        loss: loss
            .map(|v| format!("{v:.0}%"))
            .unwrap_or_else(|| "—".into()),
        loss_label: "Packet loss".into(),
    }
}

fn packetboss_checks(app: &Dashboard, now: Timestamp, match_active: bool) -> PacketbossChecks {
    if !match_active {
        let public = format_ms(path_probes::recent_path_pings(&app.probes, now)[2]);
        let ago = app
            .probes
            .iter()
            .rev()
            .find(|p| p.method == Method::Icmp && (0..=5).contains(&(now - p.time).num_seconds()))
            .map(|p| seconds_ago(now, p.time))
            .unwrap_or_else(|| "—".into());
        return PacketbossChecks {
            subtitle: format!("Network path probes · updated {ago}"),
            primary: public,
            primary_label: "Public latency".into(),
            secondary: probe_loss_percent(app, now),
            secondary_label: "Probe loss".into(),
        };
    }
    let probe_ago = app
        .server_probe_history
        .iter()
        .rev()
        .find(|s| (0..=20).contains(&(now - s.time).num_seconds()))
        .map(|s| seconds_ago(now, s.time))
        .unwrap_or_else(|| "—".into());
    PacketbossChecks {
        subtitle: format!("Direct server probe · {probe_ago}"),
        primary: probe_latency_display(app, now),
        primary_label: "Probe latency (RTT)".into(),
        secondary: server_probe_loss(app, now),
        secondary_label: "Probe loss".into(),
    }
}

pub(super) fn path_rows(app: &Dashboard, now: Timestamp, match_active: bool) -> Vec<PathRow> {
    let path = glance::path_snapshot(&app.probes, now, 15);
    let pings = path_probes::recent_path_pings(&app.probes, now);
    let counts = network_check_counts(&app.probes, now);
    let labels = ["PC → Router", "ISP", "Public internet"];
    let lights = [path.router, path.isp, path.public];
    let mut rows = Vec::new();
    for (gi, (label, light)) in labels.into_iter().zip(lights).enumerate() {
        let (status, kind) = path_status(light);
        let result = match pings[gi] {
            Some(ms) if matches!(light, glance::PathLight::Degraded | glance::PathLight::Down) => {
                let (missed, _) = counts[gi];
                format!("{missed} missed probes · {ms:.0} ms")
            }
            Some(ms) => format!("{ms:.0} ms"),
            None => "—".into(),
        };
        rows.push(PathRow {
            label,
            status,
            status_kind: kind,
            result,
        });
    }
    let (status, kind, result) = if app.candidate.is_some() {
        ("OK", "ok", app.game_server_status_detail(now))
    } else if match_active {
        ("WAITING", "waiting", app.game_server_status_detail(now))
    } else {
        ("WAITING", "waiting", app.game_server_status_detail(now))
    };
    rows.push(PathRow {
        label: "Game server",
        status,
        status_kind: kind,
        result,
    });
    rows
}

fn chart_payload(app: &Dashboard, now: Timestamp, match_active: bool) -> ChartPayload {
    let start = now - chrono::Duration::seconds(180);
    let bucket_seconds = 15_i64;
    let mut buckets: std::collections::BTreeMap<i64, Vec<&monitor::Probe>> =
        std::collections::BTreeMap::new();
    for probe in app
        .probes
        .iter()
        .filter(|p| p.time >= start && p.method == Method::Icmp)
    {
        let offset = (probe.time - start).num_seconds();
        let bucket = offset / bucket_seconds * bucket_seconds;
        buckets.entry(bucket).or_default().push(probe);
    }
    let median_bucket =
        |filter: fn(&&monitor::Probe) -> bool| -> Vec<[f64; 2]> {
            buckets
                .iter()
                .filter_map(|(sec, rows)| {
                    let values: Vec<f64> = rows
                        .iter()
                        .filter(|p| filter(p))
                        .filter_map(|p| p.ms)
                        .collect();
                    if values.is_empty() {
                        return None;
                    }
                    let mut values = values;
                    values.sort_by(f64::total_cmp);
                    let ms = values[values.len() / 2];
                    Some([*sec as f64, ms])
                })
                .collect()
        };
    let router_rtt = median_bucket(|p| p.target == "Router");
    let public_rtt = median_bucket(|p| monitor::public(p));
    let target = app
        .candidate
        .as_ref()
        .and_then(|e| LatencyTarget::from_key(&e.key(), &e.transport));
    let server_rtt: Vec<[f64; 2]> = app
        .server_probe_history
        .iter()
        .filter(|s| Some(s.target) == target && s.time >= start && s.ms.is_some())
        .map(|s| {
            [
                (s.time - start).num_seconds() as f64,
                s.ms.unwrap(),
            ]
        })
        .collect();
    let game_loss: Vec<[f64; 2]> = app
        .notes
        .iter()
        .filter(|e| e.time >= start && e.summary.contains("Game-reported"))
        .filter_map(|e| {
            e.detail
                .split_whitespace()
                .find_map(|tok| tok.strip_suffix('%'))
                .and_then(|v| v.parse::<f64>().ok())
                .map(|loss| [(e.time - start).num_seconds() as f64, loss])
        })
        .collect();
    let (title, mode) = if match_active {
        ("LAST 3 MINUTES", "match")
    } else {
        ("NETWORK READINESS · LAST 3 MINUTES", "waiting")
    };
    ChartPayload {
        title: title.into(),
        mode,
        router_rtt,
        public_rtt,
        server_rtt,
        game_loss,
    }
}

/// How long a spike/loss banner stays on Live after the newest qualifying event.
const RECENT_EVENT_SECONDS: i64 = 60;

fn recent_event(app: &Dashboard, match_active: bool, now: Timestamp) -> Option<RecentEvent> {
    if !match_active {
        return None;
    }
    // Newest first; a fresh event resets the 60s sticky window.
    let event = app.notes.iter().find(|event| {
        (0..=RECENT_EVENT_SECONDS).contains(&(now - event.time).num_seconds())
            && (glance::event_is_spike_worthy(&event.summary, event.severity)
                || event.summary.contains("Game-reported"))
    })?;
    let time = event.time.format("%I:%M:%S %p").to_string();
    let time = time.trim_start_matches('0').trim_start_matches(' ').to_string();
    let body = if event.detail.is_empty() {
        format!("{time} · {}", event.summary)
    } else {
        format!("{time} · {} · {}", event.summary, event.detail)
    };
    Some(RecentEvent { time, body })
}

fn path_status(light: glance::PathLight) -> (&'static str, &'static str) {
    match light {
        glance::PathLight::Ok => ("OK", "ok"),
        glance::PathLight::Degraded | glance::PathLight::Down => ("WATCH", "watch"),
        glance::PathLight::Unknown => ("WAITING", "waiting"),
    }
}

fn seconds_ago(now: Timestamp, sample: Timestamp) -> String {
    let seconds = (now - sample).num_seconds().max(0);
    if seconds <= 1 {
        "1s ago".into()
    } else {
        format!("{seconds}s ago")
    }
}

fn probe_loss_percent(app: &Dashboard, end: Timestamp) -> String {
    let start = end - chrono::Duration::seconds(15);
    let window: Vec<_> = app
        .probes
        .iter()
        .filter(|p| (start..=end).contains(&p.time) && p.method == Method::Icmp)
        .collect();
    if window.is_empty() {
        return "—".into();
    }
    let missed = window.iter().filter(|p| p.ms.is_none()).count();
    format!("{:.0}%", 100.0 * missed as f64 / window.len() as f64)
}

fn probe_latency_display(app: &Dashboard, now: Timestamp) -> String {
    let target = app
        .candidate
        .as_ref()
        .and_then(|e| LatencyTarget::from_key(&e.key(), &e.transport));
    let sample = target.and_then(|target| {
        app.server_probe_history
            .iter()
            .rev()
            .find(|s| s.target == target && (0..=20).contains(&(now - s.time).num_seconds()))
    });
    match sample.and_then(|s| s.ms) {
        Some(ms) => format!("{ms:.0} ms"),
        None => {
            let (text, _) = app.server_latency_primary(now);
            if text.ends_with(" ms") && text.len() <= 12 {
                text
            } else {
                "—".into()
            }
        }
    }
}

fn server_probe_loss(app: &Dashboard, now: Timestamp) -> String {
    let target = app
        .candidate
        .as_ref()
        .and_then(|e| LatencyTarget::from_key(&e.key(), &e.transport));
    let Some(target) = target else {
        return probe_loss_percent(app, now);
    };
    let start = now - chrono::Duration::seconds(15);
    let attempts: Vec<_> = app
        .server_probe_history
        .iter()
        .filter(|s| {
            s.target == target
                && (start..=now).contains(&s.time)
                && s.method.counts_as_probe_miss()
        })
        .collect();
    if attempts.is_empty() {
        return "0%".into();
    }
    let missed = attempts.iter().filter(|s| s.ms.is_none()).count();
    format!("{:.0}%", 100.0 * missed as f64 / attempts.len() as f64)
}
