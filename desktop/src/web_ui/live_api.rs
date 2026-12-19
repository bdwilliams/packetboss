use crate::server::LatencyTarget;
use crate::{
    format_duration, format_ms, glance, monitor, network_check_counts, path_probes, Dashboard,
};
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
    /// CoD session phase for Live badge: unknown | lobby | match_active | post_match.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cod_session_phase: Option<&'static str>,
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
    pub baselines: Vec<BaselineCompare>,
    pub baseline_summary: Option<String>,
    pub reputation: Option<ReputationPayload>,
    pub bad_server_alert: Option<BadServerAlert>,
    pub bandwidth: Option<BandwidthPayload>,
    pub recording_intel: RecordingPayload,
    pub system_health: Option<crate::intelligence::system_perf::SystemHealthStrip>,
    pub system_detail: Option<crate::intelligence::system_perf::SystemSnapshot>,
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
    pub link_label: String,
    pub link_ok: bool,
    /// Windows CoD OCR collector status for the Live health strip.
    pub ocr_label: String,
    pub ocr_ok: bool,
    pub ocr_show: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct PathSetupWizard {
    /// `onboarding` for first-run multi-step flow, `path` for the Live path-only card.
    pub mode: &'static str,
    /// welcome | path | options | router | done (onboarding); empty for path-only.
    pub step: String,
    pub steps: Vec<&'static str>,
    pub headline: String,
    pub detail: String,
    pub router: String,
    pub isp_first: String,
    pub isp_upstream: String,
    pub path_status: String,
    pub path_busy: bool,
    pub editable: bool,
    pub launch_admin: bool,
    pub cod_ocr: bool,
    pub show_windows_options: bool,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub headline: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub classification: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub severity: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tone: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub confidence: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_secs: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub incident_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recommended_action: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub supporting: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contradictory: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub missing_evidence: Option<Vec<String>>,
}

#[derive(Clone, Debug, Serialize)]
pub struct BaselineCompare {
    pub metric: String,
    pub current: String,
    pub typical: String,
    pub delta: String,
    pub summary: String,
    pub tone: &'static str,
}

#[derive(Clone, Debug, Serialize)]
pub struct ReputationPayload {
    pub label: String,
    pub grade: String,
    pub summary: String,
    pub matches: u32,
    pub typical_ping: Option<String>,
    pub exact: bool,
    pub flagged: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct BadServerAlert {
    pub endpoint: String,
    pub severity: &'static str,
    pub headline: String,
    pub summary: String,
    pub spikes: u32,
    pub note: String,
    pub blocked: bool,
    pub reason: &'static str,
    pub can_firewall: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct BandwidthPayload {
    pub supported: bool,
    pub reason: Option<String>,
    pub download: Option<String>,
    pub upload: Option<String>,
    pub capacity: Option<String>,
    pub capacity_summary: Option<String>,
    pub scope: String,
    pub attribution_available: bool,
    pub attribution_reason: Option<String>,
    pub top: Option<String>,
    pub processes: Vec<BandwidthRow>,
}

#[derive(Clone, Debug, Serialize)]
pub struct BandwidthRow {
    pub name: String,
    pub pid: u32,
    pub is_game: bool,
    pub download: String,
    pub upload: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct RecordingPayload {
    pub ready: bool,
    pub enabled: bool,
    pub hotkey: String,
    pub status: String,
    pub rolling: bool,
    pub paused: bool,
    pub can_stop: bool,
    pub can_resume: bool,
    pub can_test: bool,
    pub testing: bool,
    pub encoder: Option<String>,
    pub ffmpeg_installed: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct ChartPayload {
    pub title: String,
    pub mode: &'static str,
    pub router_rtt: Vec<[f64; 2]>,
    pub public_rtt: Vec<[f64; 2]>,
    pub server_rtt: Vec<[f64; 2]>,
    pub game_ping: Vec<[f64; 2]>,
    pub game_loss: Vec<[f64; 2]>,
    /// Diagnosis incidents overlapping the window; x in seconds from window start.
    pub incidents: Vec<ChartIncident>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ChartIncident {
    pub start: f64,
    /// None while the incident is still active.
    pub end: Option<f64>,
    pub label: String,
    pub tone: String,
    pub active: bool,
}

pub fn snapshot(app: &Dashboard, now: Timestamp) -> LivePayload {
    let match_active = app.match_is_active_for_api(now);
    let phase = if match_active {
        "match_active"
    } else {
        "waiting"
    };
    #[cfg(windows)]
    let cod_session_phase = (matches!(app.game_profile, monitor::GameProfile::Automatic)
        || app
            .game_profile
            .adapter()
            .is_some_and(|game| game.id() == crate::games::CALL_OF_DUTY))
    .then(|| app.cod_session_phase(now).api_label());
    #[cfg(not(windows))]
    let cod_session_phase = None;
    let recording_active = app.capture.is_some() || app.external.is_some();
    let recording_secs = app
        .capture
        .as_ref()
        .map(|c| (now - c.started).num_seconds());
    let recording = recording_secs.map(|secs| format!("RECORDING {}", format_duration(secs)));
    let network_monitoring = app.probe_engine.is_some() && !match_active && !app.saving.is_some();
    let health = live_health(app, now);
    let path_setup = path_setup_wizard(app, &health);

    let game_reports = game_reports(app, now, match_active);
    let packetboss_checks = packetboss_checks(app, now, match_active);
    let paths = path_rows(app, now);
    let chart = chart_payload(app, now, match_active);
    let (page, page_data) = super::pages::snapshot(app, now);
    #[cfg(windows)]
    let detection = app
        .profile_tracks_game_process()
        .then(|| app.cod_detection_text(now));
    #[cfg(not(windows))]
    let detection = None;

    LivePayload {
        page,
        page_data,
        message: app.message.clone(),
        status: if app.saving.is_some() {
            "SAVING SESSION"
        } else if app.probe_engine.is_none() {
            "SET UP MONITORING"
        } else if match_active {
            "MATCH ACTIVE"
        } else {
            "WAITING FOR MATCH"
        },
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
        correcting_cod: app.capture.is_some() && app.session_supports_overlay_ocr(),
        phase,
        cod_session_phase,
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
        baselines: baseline_compares(app, now, match_active),
        baseline_summary: baseline_summary(app, now, match_active),
        reputation: reputation_payload(app, match_active),
        bad_server_alert: bad_server_alert(app, match_active),
        bandwidth: bandwidth_payload(app),
        recording_intel: {
            let health = app.replays.capture_health();
            let encoder = health.encoder.clone();
            let rolling = health.rolling;
            let paused = app.replays.user_paused_capture;
            let testing = app.replays.test_capture;
            let ffmpeg_installed = app.replays.ffmpeg_installed();
            let status = if rolling {
                format!(
                    "{}{}",
                    if testing {
                        "Test capture running"
                    } else {
                        "FFmpeg capturing"
                    },
                    encoder
                        .as_ref()
                        .map(|e| format!(" · {e}"))
                        .unwrap_or_default()
                )
            } else if paused && app.replays.config.video_enabled {
                "FFmpeg capture stopped".into()
            } else if app.replays.recording_ready() {
                format!(
                    "Capture ready{}",
                    encoder
                        .as_ref()
                        .map(|e| format!(" · {e}"))
                        .unwrap_or_default()
                )
            } else if app.replays.config.video_enabled && !ffmpeg_installed {
                "FFmpeg not installed — add FFmpeg to PATH, then restart PacketBoss".into()
            } else if app.replays.config.video_enabled {
                health
                    .last_error
                    .clone()
                    .unwrap_or_else(|| "Hardware encoder unavailable (need AMF/NVENC/QSV)".into())
            } else {
                "Telemetry bookmarks on".into()
            };
            RecordingPayload {
                ready: app.replays.recording_ready(),
                enabled: app.replays.config.video_enabled,
                hotkey: app.replays.config.hotkey.clone(),
                status,
                rolling,
                paused,
                can_stop: rolling,
                can_resume: paused && app.replays.config.video_enabled && ffmpeg_installed,
                // Allow the button when video is on so a missing FFmpeg/encoder
                // surfaces a clear error instead of a silent hidden control.
                can_test: app.replays.config.video_enabled && !rolling && !match_active,
                testing,
                encoder,
                ffmpeg_installed,
            }
        },
        system_health: Some(app.system_perf.snapshot().health_strip()),
        system_detail: match_active.then(|| app.system_perf.snapshot().clone()),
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
    let (link_label, link_ok) = if app.speedtest_request.is_some() {
        let label = match app.speedtest_progress_pct {
            Some(pct) => format!("Testing… {pct}%"),
            None => "Testing…".into(),
        };
        (label, false)
    } else if let Some(cap) = &app.link_capacity {
        (format!("{:.0} Mbps", cap.download_mbps), true)
    } else {
        ("Not measured".into(), false)
    };
    #[cfg(windows)]
    let (ocr_label, ocr_ok, ocr_show) = ocr_health(app, now);
    #[cfg(not(windows))]
    let (ocr_label, ocr_ok, ocr_show) = (String::new(), true, false);
    LiveHealth {
        elevated,
        elevated_label,
        path_configured,
        path_live,
        path_label,
        router_enrichment,
        router_label,
        router_ok,
        link_label,
        link_ok,
        ocr_label,
        ocr_ok,
        ocr_show,
    }
}

#[cfg(windows)]
fn ocr_health(app: &Dashboard, now: Timestamp) -> (String, bool, bool) {
    if !app.cod_ocr_enabled {
        return ("Off".into(), true, true);
    }
    match app.cod_running {
        Some(false) => return ("Waiting for game".into(), true, true),
        None => return ("Process unknown".into(), false, true),
        Some(true) => {}
    }
    if app.cod_ocr_failed {
        let label = if app.cod_ocr_status.to_ascii_lowercase().contains("retry") {
            app.cod_ocr_status.clone()
        } else {
            "Failed · retrying".into()
        };
        return (label, false, true);
    }
    if app.cod_ocr_worker.is_none() {
        return ("Starting…".into(), false, true);
    }
    if app.cod_ocr_latest.latency(now).is_some() || app.cod_ocr_latest.loss(now).is_some() {
        return ("Reading HUD".into(), true, true);
    }
    if app.cod_ocr_latest.fps(now).is_some() {
        return ("FPS only".into(), true, true);
    }
    let status = app.cod_ocr_status.trim();
    let lower = status.to_ascii_lowercase();
    if lower.contains("no supported metric") {
        return ("No HUD metrics".into(), false, true);
    }
    if lower.contains("waiting for readable") || lower.contains("starting windows ocr") {
        return ("No telemetry yet".into(), false, true);
    }
    if lower.contains("collector running") {
        return ("No telemetry yet".into(), false, true);
    }
    if !status.is_empty() {
        return (status.to_owned(), false, true);
    }
    ("Waiting".into(), false, true)
}

fn path_setup_wizard(app: &Dashboard, health: &LiveHealth) -> Option<PathSetupWizard> {
    if app.capture.is_some() || app.external.is_some() || app.saving.is_some() {
        return None;
    }
    let editable = true;
    #[cfg(windows)]
    let launch_admin = app.launch_admin;
    #[cfg(not(windows))]
    let launch_admin = false;
    #[cfg(windows)]
    let cod_ocr = app.cod_ocr_enabled;
    #[cfg(not(windows))]
    let cod_ocr = false;
    #[cfg(windows)]
    let show_windows_options = true;
    #[cfg(not(windows))]
    let show_windows_options = false;

    if !app.setup_complete {
        let step = if app.onboarding_step.is_empty() {
            "welcome".to_string()
        } else {
            app.onboarding_step.clone()
        };
        let (headline, detail) = match step.as_str() {
            "path" => (
                "Set up path probes".into(),
                "Enter your router’s LAN IP (usually this PC’s default gateway). PacketBoss pings your router, optional ISP hops, and the public internet every few seconds. Save targets before continuing.".into(),
            ),
            "options" => (
                "Windows monitoring options".into(),
                "These defaults keep Packet Monitor, Call of Duty OCR, and elevation ready for Live sessions. You can change them later in Settings.".into(),
            ),
            "router" => (
                "Optional: router SSH enrichment".into(),
                "Advanced. PacketBoss can read conntrack over SSH for stronger NAT-side server identification. Path probes already work without this—skip if you are unsure.".into(),
            ),
            "done" => (
                "You’re ready".into(),
                "Path monitoring is configured. Open Live to watch for a match, or fine-tune Settings anytime.".into(),
            ),
            _ => (
                "Welcome to PacketBoss".into(),
                "This short setup points path probes at your router, reviews Windows options, and optionally configures router SSH. You can revisit everything in Settings.".into(),
            ),
        };
        let mut steps = vec!["welcome", "path"];
        if show_windows_options {
            steps.push("options");
        }
        steps.push("router");
        steps.push("done");
        return Some(PathSetupWizard {
            mode: "onboarding",
            step,
            steps,
            headline,
            detail,
            router: app.path_router.clone(),
            isp_first: app.path_isp_first.clone(),
            isp_upstream: app.path_isp_upstream.clone(),
            path_status: app.path_test_status.clone(),
            path_busy: app.path_test_request.is_some(),
            editable: editable && app.workspace.is_some() && app.settings.is_some(),
            launch_admin,
            cod_ocr,
            show_windows_options,
        });
    }

    if health.path_configured {
        return None;
    }
    if app.workspace.is_none() || app.settings.is_none() {
        return Some(PathSetupWizard {
            mode: "path",
            step: String::new(),
            steps: Vec::new(),
            headline: "Workspace not ready".into(),
            detail: "PacketBoss needs a workspace folder with monitoring settings before path probes can run. Check the message at the top of the window or restart from your PacketBoss data folder.".into(),
            router: app.path_router.clone(),
            isp_first: app.path_isp_first.clone(),
            isp_upstream: app.path_isp_upstream.clone(),
            path_status: app.path_test_status.clone(),
            path_busy: app.path_test_request.is_some(),
            editable: false,
            launch_admin,
            cod_ocr,
            show_windows_options,
        });
    }
    Some(PathSetupWizard {
        mode: "path",
        step: String::new(),
        steps: Vec::new(),
        headline: "Set up path probes".into(),
        detail: "Enter your router’s LAN IP (usually the default gateway on this PC). PacketBoss pings your router, ISP hops, and the public internet every few seconds—this powers the path table and readiness chart. ISP hops are optional; suggest them after the router IP is saved.".into(),
        router: app.path_router.clone(),
        isp_first: app.path_isp_first.clone(),
        isp_upstream: app.path_isp_upstream.clone(),
        path_status: app.path_test_status.clone(),
        path_busy: app.path_test_request.is_some(),
        editable,
        launch_admin,
        cod_ocr,
        show_windows_options,
    })
}

/// Color Game Reports ping only when it leaves a 5% band around the match average.
fn ping_tone(current: Option<f64>, average: Option<f64>) -> &'static str {
    let (Some(current), Some(average)) = (current, average) else {
        return "neutral";
    };
    if average <= 0.0 {
        return "neutral";
    }
    let ratio = current / average;
    if ratio > 1.05 {
        "high"
    } else if ratio < 0.95 {
        "ok"
    } else {
        "neutral"
    }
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
    let ago = (app.cod_ocr_enabled && app.session_supports_overlay_ocr())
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
    let loss = (app.cod_ocr_enabled && app.session_supports_overlay_ocr())
        .then(|| app.cod_ocr_latest.loss(_now))
        .flatten();
    #[cfg(not(windows))]
    let loss: Option<f64> = None;
    let current = app.overlay_latency();
    let average = app.match_ping_average();
    let latency_avg = average.map(|avg| format!("avg {avg:.0} ms"));
    let latency_tone = ping_tone(current, average);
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
    let primary = probe_latency_display(app, now);
    let subtitle = match probe_latency_source(app, now) {
        _ if primary == "—" => "Server ignores direct probes · no independent RTT".to_string(),
        Some(source) => format!("{source} · {probe_ago}"),
        None => format!("Direct server probe · {probe_ago}"),
    };
    PacketbossChecks {
        subtitle,
        primary,
        primary_label: "Probe latency (RTT)".into(),
        secondary: server_probe_loss(app, now),
        secondary_label: "Probe loss".into(),
    }
}

pub(super) fn path_rows(app: &Dashboard, now: Timestamp) -> Vec<PathRow> {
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
    let bucket_seconds = 5_i64;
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
    let median_bucket = |filter: fn(&&monitor::Probe) -> bool| -> Vec<[f64; 2]> {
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
        .map(|s| [(s.time - start).num_seconds() as f64, s.ms.unwrap()])
        .collect();
    let game_ping: Vec<[f64; 2]> = app
        .game_ping_history()
        .iter()
        .filter(|(t, _)| *t >= start && *t <= now)
        .map(|(t, ms)| [(*t - start).num_milliseconds() as f64 / 1000.0, *ms])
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
        game_ping,
        game_loss,
        incidents: chart_incidents(app, start, now),
    }
}

fn chart_incidents(app: &Dashboard, start: Timestamp, now: Timestamp) -> Vec<ChartIncident> {
    let offset = |t: Timestamp| ((t - start).num_milliseconds() as f64 / 1000.0).clamp(0.0, 180.0);
    app.diagnosis
        .history()
        .iter()
        .chain(app.diagnosis.active())
        .filter(|incident| incident.ended.unwrap_or(now) >= start && !incident.manual_bookmark)
        .map(|incident| ChartIncident {
            start: offset(incident.started),
            end: incident.ended.map(offset),
            label: incident.classification.short_label().into(),
            tone: incident.severity.tone().into(),
            active: incident.active,
        })
        .collect()
}

/// How long a spike/loss banner stays on Live after the newest qualifying event.
const RECENT_EVENT_SECONDS: i64 = 60;

fn recent_event(app: &Dashboard, match_active: bool, now: Timestamp) -> Option<RecentEvent> {
    if !match_active {
        return None;
    }
    if let Some(incident) = app.diagnosis.banner_incident(now) {
        let time = incident.started.format("%I:%M:%S %p").to_string();
        let time = time
            .trim_start_matches('0')
            .trim_start_matches(' ')
            .to_string();
        let duration = incident.duration_secs(now);
        let status = if incident.active {
            "Active"
        } else {
            "Recovered"
        };
        let body = format!(
            "{} · {} · {} · Duration {duration}s · {status}",
            incident.headline,
            incident.summary,
            incident.classification.short_label()
        );
        return Some(RecentEvent {
            time,
            body,
            headline: Some(incident.headline.clone()),
            summary: Some(incident.summary.clone()),
            classification: Some(incident.classification.short_label().into()),
            severity: Some(incident.severity.as_str().into()),
            tone: Some(incident.severity.tone().into()),
            confidence: Some(incident.confidence.label().into()),
            duration_secs: Some(duration),
            active: Some(incident.active),
            incident_id: Some(incident.id.clone()),
            recommended_action: incident.recommended_action.clone(),
            supporting: Some(
                incident
                    .supporting
                    .iter()
                    .map(|e| e.display_text())
                    .collect(),
            ),
            contradictory: Some(
                incident
                    .contradictory
                    .iter()
                    .map(|e| e.display_text())
                    .collect(),
            ),
            missing_evidence: Some(
                incident
                    .missing_evidence
                    .iter()
                    .map(|e| e.display_text())
                    .collect(),
            ),
        });
    }
    // Fallback to legacy note-based banner.
    let event = app.notes.iter().find(|event| {
        (0..=RECENT_EVENT_SECONDS).contains(&(now - event.time).num_seconds())
            && (glance::event_is_spike_worthy(&event.summary, event.severity)
                || event.summary.contains("Game-reported"))
    })?;
    let time = event.time.format("%I:%M:%S %p").to_string();
    let time = time
        .trim_start_matches('0')
        .trim_start_matches(' ')
        .to_string();
    let body = if event.detail.is_empty() {
        format!("{time} · {}", event.summary)
    } else {
        format!("{time} · {} · {}", event.summary, event.detail)
    };
    Some(RecentEvent {
        time,
        body,
        headline: Some(event.summary.clone()),
        summary: Some(event.detail.clone()),
        classification: None,
        severity: Some(match event.severity {
            monitor::Severity::High => "impact".into(),
            monitor::Severity::Warning => "warning".into(),
            monitor::Severity::Info => "unknown".into(),
        }),
        tone: Some(match event.severity {
            monitor::Severity::High => "red".into(),
            monitor::Severity::Warning => "amber".into(),
            monitor::Severity::Info => "gray".into(),
        }),
        confidence: None,
        duration_secs: None,
        active: Some(true),
        incident_id: None,
        recommended_action: None,
        supporting: None,
        contradictory: None,
        missing_evidence: None,
    })
}

fn baseline_compares(app: &Dashboard, _now: Timestamp, match_active: bool) -> Vec<BaselineCompare> {
    if !match_active {
        return Vec::new();
    }
    let game = app.session_game();
    let endpoint = app.candidate.as_ref().map(|e| e.key());
    let mut rows = Vec::new();
    #[cfg(windows)]
    let current_latency = app.cod_ocr_latest.latency(_now);
    #[cfg(not(windows))]
    let current_latency = None;
    #[cfg(windows)]
    let current_loss = app.cod_ocr_latest.loss(_now);
    #[cfg(not(windows))]
    let current_loss = None;
    for (metric, current) in [
        ("game_latency", current_latency),
        ("game_loss", current_loss),
    ] {
        if let Some(hit) = app
            .baselines
            .compare(game, endpoint.as_deref(), metric, current)
        {
            let tone = if hit.samples < 20 {
                "gray"
            } else if metric.contains("loss") {
                if hit.delta <= 0.5 {
                    "green"
                } else if hit.delta < 2.0 {
                    "amber"
                } else {
                    "red"
                }
            } else if hit.delta.abs() < (hit.typical * 0.15).max(5.0) {
                "green"
            } else if hit.delta > 0.0 {
                "amber"
            } else {
                "green"
            };
            rows.push(BaselineCompare {
                metric: metric.into(),
                current: if metric.contains("loss") {
                    format!("{:.1}%", hit.current)
                } else {
                    format!("{:.0} ms", hit.current)
                },
                typical: if metric.contains("loss") {
                    format!("{:.1}%", hit.typical)
                } else {
                    format!("{:.0} ms", hit.typical)
                },
                delta: if metric.contains("loss") {
                    format!("{:+.1}%", hit.delta)
                } else {
                    format!("{:+.0} ms", hit.delta)
                },
                summary: hit.summary,
                tone,
            });
        }
    }
    rows
}

fn baseline_summary(app: &Dashboard, now: Timestamp, match_active: bool) -> Option<String> {
    let rows = baseline_compares(app, now, match_active);
    rows.first()
        .map(|row| row.summary.clone())
        .or_else(|| match_active.then(|| "Insufficient history to establish a baseline.".into()))
}

fn reputation_payload(app: &Dashboard, match_active: bool) -> Option<ReputationPayload> {
    if !match_active {
        return None;
    }
    let endpoint = app.candidate.as_ref()?.key();
    let region = app
        .candidate
        .as_ref()
        .and_then(|e| app.locations.get(&e.address))
        .map(|loc| {
            [loc.city.as_str(), loc.region.as_str()]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(", ")
        })
        .filter(|s| !s.is_empty());
    let hostname = app
        .candidate
        .as_ref()
        .and_then(|e| app.hostnames.get(&e.address))
        .cloned();
    let card = app
        .reputation
        .card_for(&endpoint, region.as_deref(), hostname.as_deref());
    let memory = app.server_memory.get(&endpoint);
    let flagged = memory.is_some_and(|entry| entry.blocked || entry.suppress_auto);
    let mut summary = card.summary;
    if flagged {
        let flag = if memory.is_some_and(|entry| entry.blocked) {
            "Marked bad/blocked"
        } else {
            "Auto-record suppressed"
        };
        summary = format!("{flag}. {summary}");
    }
    Some(ReputationPayload {
        label: card.label,
        grade: card.grade.label().into(),
        summary,
        matches: card.matches,
        typical_ping: card.typical_ping_ms.map(|ms| format!("{ms:.0} ms")),
        exact: card.exact_endpoint,
        flagged,
    })
}

fn bad_server_alert(app: &Dashboard, match_active: bool) -> Option<BadServerAlert> {
    if !match_active {
        return None;
    }
    let endpoint = app.candidate.as_ref()?.key();
    if app.bad_server_alert_dismissed.contains(&endpoint) {
        return None;
    }
    let memory = app.server_memory.get(&endpoint);
    let blocked = memory.is_some_and(|entry| entry.blocked);
    let spikes = memory.map(|entry| entry.spikes).unwrap_or(0);
    let note = memory
        .map(|entry| entry.note.clone())
        .filter(|note| !note.is_empty())
        .unwrap_or_default();
    let region = app
        .candidate
        .as_ref()
        .and_then(|e| app.locations.get(&e.address))
        .map(|loc| {
            [loc.city.as_str(), loc.region.as_str()]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(", ")
        })
        .filter(|s| !s.is_empty());
    let hostname = app
        .candidate
        .as_ref()
        .and_then(|e| app.hostnames.get(&e.address))
        .cloned();
    let card = app
        .reputation
        .card_for(&endpoint, region.as_deref(), hostname.as_deref());
    let poor = matches!(
        card.grade,
        crate::intelligence::reputation::ReputationGrade::Poor
    );
    if !blocked && spikes == 0 && !poor {
        return None;
    }
    let (headline, reason) = if blocked {
        ("BAD SERVER", "blocked")
    } else if poor {
        ("POOR REPUTATION", "poor_reputation")
    } else {
        ("LOSSY SERVER", "lossy")
    };
    let mut summary = app
        .server_memory
        .warning(&endpoint)
        .unwrap_or_else(|| card.summary.clone());
    if poor && !summary.to_ascii_lowercase().contains("reputation") {
        summary = format!("{summary} · Reputation: {}", card.summary);
    }
    if !note.is_empty() && !summary.contains(&note) {
        summary = format!("{summary} · {note}");
    }
    summary = format!("{summary} · {endpoint}");
    Some(BadServerAlert {
        endpoint,
        severity: "high",
        headline: headline.into(),
        summary,
        spikes,
        note,
        blocked,
        reason,
        can_firewall: cfg!(windows),
    })
}

fn bandwidth_payload(app: &Dashboard) -> Option<BandwidthPayload> {
    let snap = app.bandwidth.snapshot();
    let capacity = app
        .link_capacity
        .as_ref()
        .map(|c| format!("{:.0} Mbps", c.capacity_mbps()))
        .or_else(|| {
            snap.as_ref()
                .and_then(|s| s.capacity_mbps.map(|v| format!("{v:.0} Mbps")))
        });
    let capacity_summary = app.link_capacity.as_ref().map(|c| c.summary());
    match snap {
        Some(snap) => Some(BandwidthPayload {
            supported: snap.supported,
            reason: snap.unavailable_reason.clone(),
            download: snap.total_download_mbps.map(|v| format!("{v:.1} Mbps")),
            upload: snap.total_upload_mbps.map(|v| format!("{v:.1} Mbps")),
            capacity,
            capacity_summary,
            scope: snap
                .adapter
                .as_ref()
                .map(|adapter| {
                    format!(
                        "PC adapter: {adapter}. Includes LAN/VPN traffic; not measured WAN usage."
                    )
                })
                .unwrap_or_else(|| "PC adapter not selected.".into()),
            attribution_available: snap.attribution_available,
            attribution_reason: snap.attribution_reason.clone(),
            top: snap.top_process_name.clone(),
            processes: snap
                .processes
                .iter()
                .take(8)
                .map(|p| BandwidthRow {
                    name: p.name.clone(),
                    pid: p.pid,
                    is_game: p.is_game,
                    download: format!("{:.1} Mbps", p.download_mbps),
                    upload: format!("{:.1} Mbps", p.upload_mbps),
                })
                .collect(),
        }),
        None if capacity.is_some() => Some(BandwidthPayload {
            supported: false,
            reason: Some("Bandwidth samples unavailable.".into()),
            download: None,
            upload: None,
            capacity,
            capacity_summary,
            scope: "Speedtest reference only; no live adapter measurements.".into(),
            attribution_available: false,
            attribution_reason: None,
            top: None,
            processes: Vec::new(),
        }),
        None => None,
    }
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
            let (text, source) = app.server_latency_primary(now);
            // Never echo Game Reports here; this card is independent measurement only.
            if text.ends_with(" ms") && text.len() <= 12 && !source.starts_with("Game overlay") {
                text
            } else {
                "—".into()
            }
        }
    }
}

fn probe_latency_source(app: &Dashboard, now: Timestamp) -> Option<&'static str> {
    let (text, source) = app.server_latency_primary(now);
    (text.ends_with(" ms") && !source.starts_with("Game overlay")).then_some(source)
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
            s.target == target && (start..=now).contains(&s.time) && s.method.counts_as_probe_miss()
        })
        .collect();
    if attempts.is_empty() {
        return "0%".into();
    }
    let missed = attempts.iter().filter(|s| s.ms.is_none()).count();
    format!("{:.0}%", 100.0 * missed as f64 / attempts.len() as f64)
}
