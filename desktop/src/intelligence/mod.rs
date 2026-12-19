//! Gaming intelligence: diagnosis, baselines, reputation, bookmarks, bandwidth, replays.

pub mod bandwidth;
pub mod baselines;
#[cfg(windows)]
pub mod capture_windows;
pub mod clip_export;
pub mod diagnosis;
pub mod ffmpeg_capture;
pub mod frame_capture;
pub mod link_capacity;
pub mod replay;
pub mod reputation;
pub mod system_perf;
pub mod types;

pub use diagnosis::DiagnosisEngine;
pub use types::{DiagnosisInput, PathWindow};

use crate::glance;
use crate::monitor::{self, Probe, Timestamp};
use crate::Dashboard;

/// Seconds of sustained in-match HUD (ping + loss) before frame-pacing incidents may open.
#[cfg(windows)]
const GAME_HUD_CONFIRM_SECONDS: i64 = 10;

/// Build a diagnosis input snapshot from the live dashboard (~1 Hz).
pub fn snapshot_input(app: &Dashboard, now: Timestamp) -> DiagnosisInput {
    let window_secs = app.diagnosis.config.window.as_secs() as i64;
    let path = glance::path_snapshot(&app.probes, now, window_secs.max(15));

    let router = path_window_for(
        &app.probes,
        now,
        window_secs,
        |p| p.target == "Router",
        true,
    );
    let isp = path_window_for(
        &app.probes,
        now,
        window_secs,
        |p| matches!(p.target.as_str(), "ISPFirstHop" | "ISPUpstream"),
        true,
    );
    let public = path_window_for(&app.probes, now, window_secs, monitor::public, true);

    let server = server_window(app, now, window_secs);

    let (game_latency_ms, game_loss_pct, game_fresh) = game_reports(app, now);

    let jitter_ms = server_jitter(app, now);

    let bandwidth = app.bandwidth.snapshot();
    let match_active = app.match_is_active_for_api(now);
    #[cfg(windows)]
    let pregame_ui = app.session_supports_overlay_ocr()
        && (matches!(
            app.cod_session_phase(now),
            crate::session::CodSessionPhase::Lobby | crate::session::CodSessionPhase::PostMatch
        ) || app.cod_phase.ocr_label(now).is_some_and(|label| {
            matches!(
                crate::session::classify_ocr_phase_label(label),
                Some(crate::session::CodSessionPhase::Lobby)
                    | Some(crate::session::CodSessionPhase::PostMatch)
            )
        }));
    #[cfg(not(windows))]
    let pregame_ui = false;
    // Frame-pacing incidents wait for a sustained in-match HUD when the game has OCR telemetry.
    #[cfg(windows)]
    let game_hud_confirmed = !app.session_supports_overlay_ocr()
        || app.cod_hud.sustained_for(now, GAME_HUD_CONFIRM_SECONDS);
    #[cfg(not(windows))]
    let game_hud_confirmed = true;

    let mut system = app.system_perf.snapshot().signals();
    if app.game_unfocused {
        // Alt-tabbed games drop to a background FPS cap; that is not a stall.
        system.fps = None;
        system.frame_time_ms = None;
        system.frame_time_p95_ms = None;
        system.frame_time_max_ms = None;
        system.stutter_spike = false;
    }

    DiagnosisInput {
        now: Some(now),
        match_active,
        pregame_ui,
        game_hud_confirmed,
        game_latency_ms,
        game_loss_pct,
        game_fresh,
        game_latency_baseline_ms: app.baselines.typical_game_latency_ms(
            app.session_game(),
            app.candidate.as_ref().map(|e| e.key()).as_deref(),
        ),
        server,
        router: annotate_path_light(router, path.router),
        isp: annotate_path_light(isp, path.isp),
        public: annotate_path_light(public, path.public),
        jitter_ms,
        download_mbps: bandwidth.as_ref().and_then(|b| b.total_download_mbps),
        upload_mbps: bandwidth.as_ref().and_then(|b| b.total_upload_mbps),
        capacity_mbps: bandwidth.as_ref().and_then(|b| b.capacity_mbps),
        upload_capacity_mbps: bandwidth.as_ref().and_then(|b| b.upload_capacity_mbps),
        top_bandwidth_process: bandwidth.as_ref().and_then(|b| b.top_process_name.clone()),
        endpoint: app.candidate.as_ref().map(|e| e.key()),
        game: Some(app.session_game().to_owned()),
        session_id: app.capture.as_ref().map(|c| c.stamp.clone()),
        system,
    }
}

fn annotate_path_light(mut window: PathWindow, light: glance::PathLight) -> PathWindow {
    // When glance already marked Down/Degraded from miss ratios, keep samples honest.
    if matches!(light, glance::PathLight::Down | glance::PathLight::Degraded) && window.samples > 0
    {
        window.fresh = true;
    }
    window
}

fn path_window_for(
    probes: &[Probe],
    now: Timestamp,
    seconds: i64,
    pred: impl Fn(&Probe) -> bool,
    normally_responsive: bool,
) -> PathWindow {
    let start = now - chrono::Duration::seconds(seconds.max(1));
    let mut samples = Vec::new();
    let mut misses = 0usize;
    for probe in probes
        .iter()
        .filter(|p| pred(p) && (start..=now).contains(&p.time))
    {
        samples.push(probe);
        if probe.ms.is_none() {
            misses += 1;
        }
    }
    let mut rtts: Vec<f64> = samples.iter().filter_map(|p| p.ms).collect();
    rtts.sort_by(f64::total_cmp);
    let median_ms = if rtts.is_empty() {
        None
    } else {
        Some(rtts[rtts.len() / 2])
    };
    let latest_ms = samples.iter().rev().find_map(|p| p.ms);
    let fresh = samples
        .last()
        .is_some_and(|p| (0..=seconds.max(10)).contains(&(now - p.time).num_seconds()));
    PathWindow {
        samples: samples.len(),
        misses,
        median_ms,
        latest_ms,
        fresh,
        normally_responsive,
    }
}

fn server_window(app: &Dashboard, now: Timestamp, seconds: i64) -> PathWindow {
    use crate::server::LatencyTarget;
    let Some(target) = app
        .candidate
        .as_ref()
        .and_then(|e| LatencyTarget::from_key(&e.key(), &e.transport))
    else {
        return PathWindow {
            normally_responsive: false,
            ..PathWindow::default()
        };
    };
    let start = now - chrono::Duration::seconds(seconds.max(1));
    let attempts: Vec<_> = app
        .server_probe_history
        .iter()
        .filter(|s| s.target == target && (start..=now).contains(&s.time))
        .collect();
    let samples = attempts.len();
    let misses = attempts.iter().filter(|s| s.ms.is_none()).count();
    let mut rtts: Vec<f64> = attempts.iter().filter_map(|s| s.ms).collect();
    rtts.sort_by(f64::total_cmp);
    let median_ms = (!rtts.is_empty()).then(|| rtts[rtts.len() / 2]);
    let latest_ms = attempts.iter().rev().find_map(|s| s.ms);
    let fresh = attempts
        .last()
        .is_some_and(|s| (0..=20).contains(&(now - s.time).num_seconds()));
    // UDP game servers often ignore ICMP; treat as nonresponsive unless we saw replies.
    let normally_responsive = rtts.len() >= 2 || misses * 2 < samples.max(1);
    PathWindow {
        samples,
        misses,
        median_ms,
        latest_ms,
        fresh,
        normally_responsive,
    }
}

fn game_reports(app: &Dashboard, now: Timestamp) -> (Option<f64>, Option<f64>, bool) {
    #[cfg(windows)]
    {
        if !app.session_supports_overlay_ocr() {
            return (None, None, false);
        }
        let latency = app.cod_ocr_latest.latency(now);
        let loss = app.cod_ocr_latest.loss(now);
        let fresh = latency.is_some() || loss.is_some();
        return (latency, loss, fresh);
    }
    #[cfg(not(windows))]
    {
        let _ = (app, now);
        (None, None, false)
    }
}

fn server_jitter(app: &Dashboard, now: Timestamp) -> Option<f64> {
    use crate::server::LatencyTarget;
    let target = app
        .candidate
        .as_ref()
        .and_then(|e| LatencyTarget::from_key(&e.key(), &e.transport))?;
    let start = now - chrono::Duration::seconds(60);
    let mut prev: Option<f64> = None;
    let mut deltas = Vec::new();
    for sample in app
        .server_probe_history
        .iter()
        .filter(|s| s.target == target && (start..=now).contains(&s.time))
    {
        if let Some(ms) = sample.ms {
            if let Some(previous) = prev {
                deltas.push((ms - previous).abs());
            }
            prev = Some(ms);
        }
    }
    if deltas.len() < 2 {
        return None;
    }
    Some(deltas.iter().sum::<f64>() / deltas.len() as f64)
}
