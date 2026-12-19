//! Deterministic real-time lag diagnosis and incident grouping.

use super::types::{
    Classification, Confidence, DiagnosisConfig, DiagnosisInput, EvidenceItem, Incident,
    IncidentSeverity, PeakMeasurements, Stamp,
};
use std::collections::VecDeque;

#[derive(Default)]
pub struct DiagnosisEngine {
    pub config: DiagnosisConfig,
    active: Option<Incident>,
    /// Recently closed incidents kept for sticky UI and dedupe.
    history: VecDeque<Incident>,
    next_id: u64,
    /// First tick of an unbroken frame-pacing run that has not opened an incident yet.
    frame_pacing_since: Option<Stamp>,
}

/// FPS transitions (e.g. dropping into the 30 FPS lobby cap) look like brief hitches.
const FRAME_PACING_OPEN_SECONDS: i64 = 4;

impl DiagnosisEngine {
    pub fn active(&self) -> Option<&Incident> {
        self.active.as_ref()
    }

    pub fn history(&self) -> &VecDeque<Incident> {
        &self.history
    }

    /// Incident to show on Live: active, or recovered within sticky window.
    pub fn banner_incident(&self, now: Stamp) -> Option<&Incident> {
        if let Some(active) = self.active.as_ref() {
            return Some(active);
        }
        self.history
            .iter()
            .rev()
            .find(|incident| incident.recovered_sticky(now, self.config.sticky_after_recovery))
    }

    pub fn evaluate(&mut self, input: &DiagnosisInput) -> Option<&Incident> {
        let now = input.now?;
        let mut snapshot = classify(input, &self.config);
        if snapshot
            .as_ref()
            .is_some_and(|next| next.classification == Classification::FramePacing)
        {
            let since = *self.frame_pacing_since.get_or_insert(now);
            if self.active.is_none()
                && now.signed_duration_since(since).num_seconds() < FRAME_PACING_OPEN_SECONDS
            {
                snapshot = None;
            }
        } else {
            self.frame_pacing_since = None;
        }

        match (&mut self.active, snapshot) {
            (None, None) => {}
            (None, Some(mut next)) => {
                if let Some(last) = self.history.back() {
                    let gap = now
                        .signed_duration_since(last.ended.unwrap_or(last.started))
                        .to_std()
                        .unwrap_or(self.config.group_gap);
                    if gap <= self.config.group_gap
                        && compatible_group(last.classification, next.classification)
                        && !next.manual_bookmark
                    {
                        // Re-open / extend the prior grouped incident.
                        let mut revived = last.clone();
                        revived.active = true;
                        revived.ended = None;
                        revived.severity = next.severity.max_rank(last.severity);
                        revived.confidence = next.confidence;
                        revived.headline = next.headline.clone();
                        revived.summary = next.summary.clone();
                        revived.supporting = next.supporting.clone();
                        revived.contradictory = next.contradictory.clone();
                        revived.missing_evidence = next.missing_evidence.clone();
                        revived.peaks = merge_peaks(&revived.peaks, &next.peaks);
                        revived.recommended_action = next.recommended_action.clone();
                        self.history.pop_back();
                        self.active = Some(revived);
                        return self.active.as_ref();
                    }
                    if gap < self.config.cooldown
                        && last.classification == next.classification
                        && !next.manual_bookmark
                    {
                        // Cooldown against duplicate incidents of the same class.
                        return self.banner_incident(now);
                    }
                }
                next.id = self.alloc_id(now);
                self.active = Some(next);
            }
            (Some(active), Some(next)) => {
                if compatible_group(active.classification, next.classification)
                    || next.severity.rank() >= active.severity.rank()
                {
                    active.classification = next.classification;
                    active.severity = next.severity.max_rank(active.severity);
                    active.confidence = next.confidence;
                    active.headline = next.headline;
                    active.summary = next.summary;
                    active.supporting = next.supporting;
                    active.contradictory = next.contradictory;
                    active.missing_evidence = next.missing_evidence;
                    active.peaks = merge_peaks(&active.peaks, &next.peaks);
                    active.recommended_action = next.recommended_action;
                    active.endpoint = next.endpoint.or_else(|| active.endpoint.clone());
                }
            }
            (Some(active), None) => {
                let mut closed = active.clone();
                closed.active = false;
                closed.ended = Some(now);
                self.history.push_back(closed);
                while self.history.len() > 64 {
                    self.history.pop_front();
                }
                self.active = None;
            }
        }

        self.banner_incident(now)
    }

    /// Manual bookmark even when probes look healthy.
    pub fn bookmark(
        &mut self,
        now: Stamp,
        input: &DiagnosisInput,
        note: Option<String>,
    ) -> &Incident {
        let mut incident = classify(input, &self.config).unwrap_or_else(|| Incident {
            id: String::new(),
            classification: Classification::InsufficientEvidence,
            severity: IncidentSeverity::Unknown,
            confidence: Confidence::Insufficient,
            headline: "MANUAL BOOKMARK".into(),
            summary: "Manual bookmark — no measurable network issue detected.".into(),
            supporting: Vec::new(),
            contradictory: Vec::new(),
            missing_evidence: collect_missing_network_evidence(input),
            started: now,
            ended: None,
            active: true,
            peaks: peaks_from(input),
            recommended_action: Some(
                "Review the bookmarked telemetry window and path probes to see whether the symptom was local, upstream, or game-side."
                    .into(),
            ),
            manual_bookmark: true,
            session_id: input.session_id.clone(),
            endpoint: input.endpoint.clone(),
            game: input.game.clone(),
            replay_id: None,
        });
        incident.manual_bookmark = true;
        if let Some(note) = note {
            if !note.trim().is_empty() {
                incident.summary = note;
            }
        }
        if incident.headline == Classification::Healthy.label()
            || incident.classification == Classification::Healthy
        {
            incident.headline = "MANUAL BOOKMARK".into();
            incident.classification = Classification::InsufficientEvidence;
            incident.severity = IncidentSeverity::Unknown;
        }
        incident.id = self.alloc_id(now);
        incident.started = now;
        incident.active = true;
        incident.ended = None;

        if let Some(active) = self.active.take() {
            let mut closed = active;
            closed.active = false;
            closed.ended = Some(now);
            self.history.push_back(closed);
        }
        self.active = Some(incident);
        self.active.as_ref().expect("bookmark stored")
    }

    fn alloc_id(&mut self, now: Stamp) -> String {
        self.next_id = self.next_id.saturating_add(1);
        format!("inc-{}-{}", now.format("%Y%m%d%H%M%S"), self.next_id)
    }
}

trait SeverityRank {
    fn rank(self) -> u8;
    fn max_rank(self, other: Self) -> Self;
}

impl SeverityRank for IncidentSeverity {
    fn rank(self) -> u8 {
        match self {
            Self::Unknown => 0,
            Self::Healthy => 1,
            Self::Warning => 2,
            Self::Impact => 3,
        }
    }

    fn max_rank(self, other: Self) -> Self {
        if self.rank() >= other.rank() {
            self
        } else {
            other
        }
    }
}

fn compatible_group(a: Classification, b: Classification) -> bool {
    a == b
        || matches!(
            (a, b),
            (Classification::MultipleFactors, _) | (_, Classification::MultipleFactors)
        )
}

fn merge_peaks(a: &PeakMeasurements, b: &PeakMeasurements) -> PeakMeasurements {
    PeakMeasurements {
        game_latency_ms: max_opt(a.game_latency_ms, b.game_latency_ms),
        game_loss_pct: max_opt(a.game_loss_pct, b.game_loss_pct),
        server_latency_ms: max_opt(a.server_latency_ms, b.server_latency_ms),
        server_loss_pct: max_opt(a.server_loss_pct, b.server_loss_pct),
        router_latency_ms: max_opt(a.router_latency_ms, b.router_latency_ms),
        public_latency_ms: max_opt(a.public_latency_ms, b.public_latency_ms),
        jitter_ms: max_opt(a.jitter_ms, b.jitter_ms),
        download_mbps: max_opt(a.download_mbps, b.download_mbps),
        upload_mbps: max_opt(a.upload_mbps, b.upload_mbps),
        fps: min_opt(a.fps, b.fps),
        frame_time_ms: max_opt(a.frame_time_ms, b.frame_time_ms),
        cpu_pct: max_opt(a.cpu_pct, b.cpu_pct),
        gpu_pct: max_opt(a.gpu_pct, b.gpu_pct),
        vram_pressure_pct: max_opt(a.vram_pressure_pct, b.vram_pressure_pct),
        ram_used_pct: max_opt(a.ram_used_pct, b.ram_used_pct),
    }
}

fn max_opt(a: Option<f64>, b: Option<f64>) -> Option<f64> {
    match (a, b) {
        (Some(x), Some(y)) => Some(x.max(y)),
        (Some(x), None) | (None, Some(x)) => Some(x),
        (None, None) => None,
    }
}

fn min_opt(a: Option<f64>, b: Option<f64>) -> Option<f64> {
    match (a, b) {
        (Some(x), Some(y)) => Some(x.min(y)),
        (Some(x), None) | (None, Some(x)) => Some(x),
        (None, None) => None,
    }
}

fn peaks_from(input: &DiagnosisInput) -> PeakMeasurements {
    PeakMeasurements {
        game_latency_ms: input.game_latency_ms,
        game_loss_pct: input.game_loss_pct,
        server_latency_ms: input.server.latest_ms.or(input.server.median_ms),
        server_loss_pct: input.server.loss_pct(),
        router_latency_ms: input.router.latest_ms.or(input.router.median_ms),
        public_latency_ms: input.public.latest_ms.or(input.public.median_ms),
        jitter_ms: input.jitter_ms,
        download_mbps: input.download_mbps,
        upload_mbps: input.upload_mbps,
        fps: input.system.fps,
        frame_time_ms: input.system.frame_time_ms,
        cpu_pct: input.system.cpu_pct,
        gpu_pct: input.system.gpu_pct,
        vram_pressure_pct: input.system.vram_pressure_pct,
        ram_used_pct: input.system.ram_used_pct,
    }
}

fn classify(input: &DiagnosisInput, config: &DiagnosisConfig) -> Option<Incident> {
    let now = input.now?;
    // Waiting / lobby without MATCH ACTIVE: close prior incidents and do not open new ones.
    // Menu FPS dips otherwise become sticky "Frame pacing problems" banners.
    if !input.match_active {
        return None;
    }
    let game_loss = input.game_loss_pct.filter(|_| input.game_fresh);
    let game_latency_high = input
        .game_latency_ms
        .zip(input.game_latency_baseline_ms)
        .is_some_and(|(current, base)| {
            input.game_fresh && current >= (base + 25.0).max(base * 1.6)
        })
        || input.game_latency_ms.is_some_and(|ms| {
            input.game_fresh && ms >= 120.0 && input.game_latency_baseline_ms.is_none()
        });

    let game_impact =
        game_loss.is_some_and(|pct| pct >= config.game_loss_impact_pct) || game_latency_high;
    let router_bad = input.router.degraded();
    let isp_bad = input.isp.degraded();
    let public_bad = input.public.degraded();
    let server_bad = input.server.degraded();
    let path_any = router_bad || isp_bad || public_bad;

    let util = utilization(input);
    let congestion_signal = util.is_some_and(|pct| pct >= config.congestion_util_pct)
        && (game_impact || path_any || server_bad);

    let sys = &input.system;
    // CoD caps menus/lobby at a steady 30 FPS (33.3 ms) while the GPU idles; that is a
    // deliberate limiter, not match frame pacing. Real stutter at 30 FPS shows a wide p95
    // or a loaded GPU/CPU.
    let menu_fps_cap = sys.fps.is_some_and(|fps| (27.0..=33.5).contains(&fps))
        && sys
            .frame_time_ms
            .is_none_or(|ft| (29.0..=37.5).contains(&ft))
        && sys.frame_time_p95_ms.is_none_or(|p95| p95 <= 42.0)
        && sys.frame_time_max_ms.is_none_or(|peak| peak <= 42.0)
        && sys.gpu_pct.is_none_or(|gpu| gpu < 70.0)
        && sys.cpu_pct.is_none_or(|cpu| cpu < 85.0);
    // High utilization alone is never a bottleneck without frame-time / impact evidence.
    // Pregame/lobby OCR still reports FPS; menu hitches are not match frame pacing.
    let frame_impact = !input.pregame_ui
        && input.game_hud_confirmed
        && !menu_fps_cap
        && (sys.stutter_spike
            || sys.frame_time_ms.is_some_and(|ft| ft >= 28.0)
            || sys.fps.is_some_and(|fps| fps > 0.0 && fps < 45.0));
    let cpu_pressure =
        sys.cpu_pct.is_some_and(|v| v >= 92.0) || sys.game_cpu_pct.is_some_and(|v| v >= 90.0);
    let gpu_pressure = sys.gpu_pct.is_some_and(|v| v >= 97.0);
    let vram_pressure = sys.vram_pressure_pct.is_some_and(|v| v >= 92.0);
    let ram_pressure = sys.ram_used_pct.is_some_and(|v| v >= 92.0);
    let storage_pressure = sys.storage_active_pct.is_some_and(|v| v >= 85.0)
        || sys.storage_latency_ms.is_some_and(|v| v >= 25.0);
    let system_issue = frame_impact
        && (cpu_pressure
            || gpu_pressure
            || vram_pressure
            || ram_pressure
            || storage_pressure
            || sys.thermal_throttle
            || sys.power_throttle
            || sys.background_interference
            || sys.recording_overhead)
        || (frame_impact && sys.any_frame_data && !sys.any_hardware_data);

    // Healthy short-circuit when we have enough independent evidence.
    let independent_ok = (input.router.healthy() || !input.router.available())
        && (input.isp.healthy() || !input.isp.available())
        && (input.public.healthy()
            || input.public.available() && !public_bad
            || !input.public.available())
        && (input.server.healthy()
            || !input.server.available()
            || !input.server.normally_responsive);

    let has_independent = input.router.available()
        || input.isp.available()
        || input.public.available()
        || input.server.available();

    if !game_impact
        && !path_any
        && !server_bad
        && !congestion_signal
        && !system_issue
        && !frame_impact
    {
        return None;
    }

    // Frame stalls with healthy network → system-side classification path.
    if frame_impact && !game_impact && !path_any && !server_bad && independent_ok {
        return Some(classify_system(input, now, sys, frame_impact));
    }
    if system_issue && (game_impact || path_any) {
        let mut supporting = system_evidence(sys, true);
        let mut contradictory = system_evidence(sys, false);
        let mut missing = system_missing_evidence(sys);
        collect_network_evidence(
            input,
            game_loss,
            game_latency_high,
            router_bad,
            isp_bad,
            public_bad,
            server_bad,
            util,
            congestion_signal,
            &mut supporting,
            &mut contradictory,
            &mut missing,
        );
        return Some(build(
            input,
            now,
            Classification::CombinedHardwareNetwork,
            IncidentSeverity::Impact,
            Confidence::Medium,
            "HARDWARE AND NETWORK DEGRADATION",
            "Frame-time or system pressure coincided with network or game-reported symptoms.",
            supporting,
            contradictory,
            missing,
            Some(
                "Check System Health and network path probes separately before changing settings."
                    .into(),
            ),
        ));
    }

    if !has_independent && !input.game_fresh {
        return Some(build(
            input,
            now,
            Classification::InsufficientEvidence,
            IncidentSeverity::Unknown,
            Confidence::Insufficient,
            "INSUFFICIENT EVIDENCE",
            "Not enough fresh measurements to classify this moment.",
            vec![],
            vec![],
            collect_missing_network_evidence(input),
            Some("Keep PacketBoss monitoring and verify path probes or game HUD telemetry are active.".into()),
        ));
    }

    let mut supporting = Vec::new();
    let mut contradictory = Vec::new();
    let mut missing = Vec::new();

    collect_network_evidence(
        input,
        game_loss,
        game_latency_high,
        router_bad,
        isp_bad,
        public_bad,
        server_bad,
        util,
        congestion_signal,
        &mut supporting,
        &mut contradictory,
        &mut missing,
    );

    // Single intermediate ICMP miss is never treated as gameplay loss proof —
    // PathWindow.degraded requires samples >= 2 and meaningful miss ratio / RTT spike.

    let (classification, severity, confidence, headline, summary, action) = if congestion_signal
        && !router_bad
        && !(isp_bad && public_bad)
    {
        let candidate = input.top_bandwidth_process.as_deref();
        let attribution = candidate.map(|name| format!(" Largest attributed background app: {name}; this is a candidate, not a proven cause."))
            .unwrap_or_else(|| " No background application can be identified from the current measurements.".into());
        (
            Classification::BandwidthCongestion,
            if game_impact {
                IncidentSeverity::Impact
            } else {
                IncidentSeverity::Warning
            },
            Confidence::Medium,
            "POSSIBLE NETWORK CONGESTION".to_owned(),
            format!(
                "High PC adapter traffic coincided with latency or loss; LAN/VPN traffic may be included.{attribution}"
            ),
            Some(candidate.map(|name| format!("Consider pausing {name} uploads or downloads to test the correlation."))
                .unwrap_or_else(|| "Review per-app traffic before choosing an application to pause.".into())),
        )
    } else if router_bad && (isp_bad || public_bad || game_impact) {
        (
            Classification::LocalNetwork,
            IncidentSeverity::Impact,
            Confidence::High,
            "LOCAL NETWORK ISSUE".to_owned(),
            "Router and downstream targets degraded together. Possible local network issue.".into(),
            Some("Check Wi-Fi/Ethernet, local congestion, and the router.".into()),
        )
    } else if router_bad && !isp_bad && !public_bad {
        (
            Classification::LocalNetwork,
            IncidentSeverity::Warning,
            Confidence::Medium,
            "LOCAL NETWORK WARNING".to_owned(),
            "Router path degraded while upstream public targets stayed healthier.".into(),
            Some("Inspect the LAN path to the router.".into()),
        )
    } else if !router_bad
        && input.router.healthy()
        && (isp_bad || public_bad)
        && (isp_bad && public_bad || public_bad)
    {
        (
            Classification::IspOrUpstream,
            if game_impact {
                IncidentSeverity::Impact
            } else {
                IncidentSeverity::Warning
            },
            Confidence::High,
            "POSSIBLE ISP OR UPSTREAM ISSUE".to_owned(),
            "Router remained healthy while multiple public targets degraded.".into(),
            Some("Capture timestamps for your ISP; local LAN looks comparatively healthy.".into()),
        )
    } else if game_impact && independent_ok && !server_bad && has_independent {
        let peak = game_loss.unwrap_or(0.0);
        (
            Classification::GameReportedOnly,
            IncidentSeverity::Impact,
            if input.public.healthy() || input.router.healthy() {
                Confidence::High
            } else {
                Confidence::Medium
            },
            if peak > 0.0 {
                format!("GAME IMPACT — {peak:.0}% PACKET LOSS")
            } else {
                "GAME IMPACT — LATENCY SPIKE".into()
            },
            "Game HUD reported loss or latency while independent network probes stayed healthy — this disagrees with a local or ISP-wide outage.".into(),
            Some("Do not blame the ISP yet; note the server endpoint/region and compare across matches or try a different lobby.".into()),
        )
    } else if (server_bad || game_impact)
        && !path_any
        && (input.public.healthy() || !input.public.available())
    {
        (
            Classification::GameServerOrRoute,
            if game_impact {
                IncidentSeverity::Impact
            } else {
                IncidentSeverity::Warning
            },
            Confidence::Medium,
            "POSSIBLE GAME ROUTE OR SERVER ISSUE".to_owned(),
            "Public internet remained healthier while direct game-server measurements and/or game telemetry degraded.".into(),
            Some("Note the server endpoint and region for later comparison.".into()),
        )
    } else if count_true([
        router_bad,
        isp_bad,
        public_bad,
        server_bad,
        game_impact,
        congestion_signal,
    ]) >= 3
    {
        (
            Classification::MultipleFactors,
            IncidentSeverity::Impact,
            Confidence::Medium,
            "MULTIPLE CONTRIBUTING FACTORS".to_owned(),
            "Several measurement domains degraded together; no single cause dominates.".into(),
            Some("Review supporting evidence before changing network settings.".into()),
        )
    } else if path_any || server_bad || game_impact {
        let next_check = if !input.router.available() || !input.public.available() {
            "Configure and keep router and public path probes running so PacketBoss can separate local, ISP, and server issues."
        } else {
            "Wait for more probe samples or compare across another match before changing network settings."
        };
        (
            Classification::InsufficientEvidence,
            if game_impact {
                IncidentSeverity::Impact
            } else {
                IncidentSeverity::Warning
            },
            Confidence::Low,
            "INSUFFICIENT EVIDENCE".to_owned(),
            "Symptoms were observed, but correlated evidence is incomplete or mixed.".into(),
            Some(next_check.into()),
        )
    } else {
        return None;
    };

    // If both local and ISP/public signals fire strongly, escalate to multiple factors.
    let (classification, headline, summary) = if matches!(
        classification,
        Classification::LocalNetwork | Classification::IspOrUpstream
    ) && router_bad
        && isp_bad
        && public_bad
        && game_impact
    {
        (
            Classification::MultipleFactors,
            "MULTIPLE CONTRIBUTING FACTORS".into(),
            "Local, ISP/public, and game signals all degraded.".into(),
        )
    } else {
        (classification, headline, summary)
    };

    Some(build(
        input,
        now,
        classification,
        severity,
        confidence,
        &headline,
        &summary,
        supporting,
        contradictory,
        missing,
        action,
    ))
}

fn classify_system(
    input: &DiagnosisInput,
    now: Stamp,
    sys: &crate::intelligence::system_perf::SystemSignals,
    frame_impact: bool,
) -> Incident {
    let cpu_pressure =
        sys.cpu_pct.is_some_and(|v| v >= 92.0) || sys.game_cpu_pct.is_some_and(|v| v >= 90.0);
    let gpu_pressure = sys.gpu_pct.is_some_and(|v| v >= 97.0);
    let vram_pressure = sys.vram_pressure_pct.is_some_and(|v| v >= 92.0);
    let ram_pressure = sys.ram_used_pct.is_some_and(|v| v >= 92.0);
    let storage_pressure = sys.storage_active_pct.is_some_and(|v| v >= 85.0)
        || sys.storage_latency_ms.is_some_and(|v| v >= 25.0);

    let factors = [
        cpu_pressure,
        gpu_pressure,
        vram_pressure,
        ram_pressure,
        storage_pressure,
        sys.thermal_throttle,
        sys.power_throttle,
        sys.background_interference,
        sys.recording_overhead,
    ]
    .into_iter()
    .filter(|v| *v)
    .count();

    let (classification, headline, summary, action, confidence) = if sys.thermal_throttle
        && frame_impact
    {
        (
            Classification::ThermalThrottling,
            "POSSIBLE THERMAL THROTTLING",
            "Frame times rose while thermal throttling indicators were present.",
            Some("Check CPU/GPU temperatures and cooling before blaming the network.".into()),
            Confidence::Medium,
        )
    } else if sys.power_throttle && frame_impact {
        (
            Classification::PowerThrottling,
            "POSSIBLE POWER THROTTLING",
            "Frame times rose with power-limit throttling indicators.",
            Some("Check power limits and laptop power mode.".into()),
            Confidence::Medium,
        )
    } else if sys.recording_overhead && frame_impact {
        (
            Classification::RecordingDegradation,
            "POSSIBLE RECORDING OVERHEAD",
            "Frame-time degradation coincided with PacketBoss capture/encoder load.",
            Some("Disable gameplay capture temporarily to compare.".into()),
            Confidence::Medium,
        )
    } else if sys.background_interference && frame_impact {
        let name = sys
            .background_name
            .clone()
            .unwrap_or_else(|| "a background process".into());
        (
            Classification::BackgroundInterference,
            "POSSIBLE BACKGROUND INTERFERENCE",
            "Frame times rose while a background process used significant CPU.",
            Some(format!(
                "Consider pausing {name}. PacketBoss will not terminate processes."
            )),
            Confidence::Medium,
        )
    } else if vram_pressure && frame_impact {
        (
            Classification::VramPressure,
            "POSSIBLE VRAM PRESSURE",
            "Frame-time degradation coincided with high VRAM pressure.",
            Some("Lower textures/resolution or close GPU-heavy apps.".into()),
            Confidence::Medium,
        )
    } else if ram_pressure && frame_impact {
        (
            Classification::MemoryPressure,
            "POSSIBLE SYSTEM MEMORY PRESSURE",
            "Frame-time degradation coincided with very high RAM use.",
            Some("Free memory or close background apps.".into()),
            Confidence::Medium,
        )
    } else if storage_pressure && frame_impact {
        (
            Classification::StorageBottleneck,
            "POSSIBLE STORAGE BOTTLENECK",
            "Frame-time degradation coincided with high disk activity or latency.",
            Some("Check game-drive load and background disk activity.".into()),
            Confidence::Medium,
        )
    } else if cpu_pressure && frame_impact && !gpu_pressure {
        (
            Classification::CpuBottleneck,
            "POSSIBLE CPU BOTTLENECK",
            "Frame times rose while CPU utilization was saturated and network checks stayed healthier.",
            Some("Compare CPU-bound settings; high CPU alone is not proof without frame impact.".into()),
            Confidence::Medium,
        )
    } else if gpu_pressure && frame_impact {
        (
            Classification::GpuBottleneck,
            "POSSIBLE GPU BOTTLENECK",
            "Frame times rose while GPU engine utilization was saturated.",
            Some("Lower graphics settings and re-check System Health.".into()),
            Confidence::Medium,
        )
    } else if frame_impact
        && sys.any_frame_data
        && !cpu_pressure
        && !gpu_pressure
        && !vram_pressure
        && !ram_pressure
        && factors == 0
    {
        // Isolated hitch without sustained load — do not claim shader compile without more evidence.
        (
            Classification::FramePacing,
            "FRAME PACING PROBLEMS",
            "Frame times spiked while sustained CPU/GPU saturation was not confirmed.",
            Some(
                "Possible hitch or pacing issue; insufficient evidence for shader compilation."
                    .into(),
            ),
            Confidence::Low,
        )
    } else if factors >= 2 {
        (
            Classification::MultipleFactors,
            "MULTIPLE SYSTEM FACTORS",
            "Several hardware signals accompanied frame-time degradation.",
            Some("Review System Health details for each contributor.".into()),
            Confidence::Medium,
        )
    } else {
        (
            Classification::InsufficientEvidence,
            "INSUFFICIENT SYSTEM EVIDENCE",
            "Frame impact was observed but supporting hardware sensors were incomplete or mixed.",
            Some("Check System Health sensors or enable PresentMon frame capture in Settings to narrow down hardware vs pacing causes.".into()),
            Confidence::Low,
        )
    };

    let supporting = system_evidence(sys, true);
    let mut contradictory = system_evidence(sys, false);
    let mut missing = system_missing_evidence(sys);
    for (source, window) in [
        ("router", &input.router),
        ("isp", &input.isp),
        ("public_internet", &input.public),
        ("game_server_probe", &input.server),
    ] {
        if window.healthy() {
            push_path_evidence(
                &mut Vec::new(),
                &mut contradictory,
                &mut missing,
                source,
                window,
                false,
            );
        }
    }

    build(
        input,
        now,
        classification,
        if frame_impact {
            IncidentSeverity::Impact
        } else {
            IncidentSeverity::Warning
        },
        confidence,
        headline,
        summary,
        supporting,
        contradictory,
        missing,
        action,
    )
}

fn system_evidence(
    sys: &crate::intelligence::system_perf::SystemSignals,
    supporting: bool,
) -> Vec<EvidenceItem> {
    let mut items = Vec::new();
    let push = |items: &mut Vec<EvidenceItem>, source: &str, detail: String, measured: bool| {
        items.push(if measured {
            EvidenceItem::measured(source, detail)
        } else {
            EvidenceItem::inferred(source, detail)
        });
    };
    if supporting {
        if let Some(ft) = sys.frame_time_ms {
            push(&mut items, "frames", format!("Frame time {ft:.1} ms"), true);
        }
        if let Some(fps) = sys.fps {
            push(&mut items, "frames", format!("FPS {fps:.0}"), true);
        }
        if let Some(v) = sys.cpu_pct.filter(|v| *v >= 85.0) {
            push(&mut items, "cpu", format!("CPU {v:.0}%"), true);
        }
        if let Some(v) = sys.gpu_pct.filter(|v| *v >= 90.0) {
            push(&mut items, "gpu", format!("GPU engine {v:.0}%"), true);
        }
        if let Some(v) = sys.vram_pressure_pct.filter(|v| *v >= 85.0) {
            push(&mut items, "vram", format!("VRAM pressure {v:.0}%"), true);
        }
        if let Some(v) = sys.ram_used_pct.filter(|v| *v >= 85.0) {
            push(&mut items, "memory", format!("RAM used {v:.0}%"), true);
        }
        if sys.thermal_throttle {
            push(
                &mut items,
                "thermal",
                "Thermal throttling indicator present".into(),
                true,
            );
        }
        if sys.background_interference {
            push(
                &mut items,
                "background",
                format!(
                    "Background load from {}",
                    sys.background_name.as_deref().unwrap_or("process")
                ),
                true,
            );
        }
        if sys.recording_overhead {
            push(
                &mut items,
                "recording",
                "Capture/encoder overhead elevated".into(),
                true,
            );
        }
    } else {
        if sys.cpu_pct.is_some_and(|v| v < 70.0) {
            push(
                &mut items,
                "cpu",
                format!("CPU {:.0}% — not saturated", sys.cpu_pct.unwrap()),
                true,
            );
        }
        if !sys.thermal_throttle {
            push(
                &mut items,
                "thermal",
                "No confirmed thermal throttling indicator".into(),
                false,
            );
        }
    }
    items
}

fn system_missing_evidence(
    sys: &crate::intelligence::system_perf::SystemSignals,
) -> Vec<EvidenceItem> {
    let mut missing = Vec::new();
    if !sys.any_frame_data {
        missing.push(EvidenceItem::inferred(
            "frames",
            "Frame presentation telemetry unavailable",
        ));
    }
    if !sys.any_hardware_data {
        missing.push(EvidenceItem::inferred(
            "system",
            "CPU/GPU hardware sensors unavailable — classification confidence limited",
        ));
    }
    missing
}

fn collect_network_evidence(
    input: &DiagnosisInput,
    game_loss: Option<f64>,
    game_latency_high: bool,
    router_bad: bool,
    isp_bad: bool,
    public_bad: bool,
    server_bad: bool,
    util: Option<f64>,
    congestion_signal: bool,
    supporting: &mut Vec<EvidenceItem>,
    contradictory: &mut Vec<EvidenceItem>,
    missing: &mut Vec<EvidenceItem>,
) {
    if !input.game_fresh {
        missing.push(EvidenceItem::inferred(
            "game_reports",
            "Game HUD telemetry unavailable or stale",
        ));
    } else {
        if let Some(pct) = game_loss {
            supporting.push(EvidenceItem::measured(
                "game_reports",
                format!("Game-reported packet loss {pct:.1}%"),
            ));
        }
        if let Some(ms) = input.game_latency_ms {
            let detail = match input.game_latency_baseline_ms {
                Some(base) => format!("Game-reported latency {ms:.0} ms (typical {base:.0} ms)"),
                None => format!("Game-reported latency {ms:.0} ms"),
            };
            if game_latency_high {
                supporting.push(EvidenceItem::measured("game_reports", detail));
            } else {
                contradictory.push(EvidenceItem::measured("game_reports", detail));
            }
        }
    }
    push_path_evidence(
        supporting,
        contradictory,
        missing,
        "router",
        &input.router,
        router_bad,
    );
    push_path_evidence(
        supporting,
        contradictory,
        missing,
        "isp",
        &input.isp,
        isp_bad,
    );
    push_path_evidence(
        supporting,
        contradictory,
        missing,
        "public_internet",
        &input.public,
        public_bad,
    );
    push_path_evidence(
        supporting,
        contradictory,
        missing,
        "game_server_probe",
        &input.server,
        server_bad,
    );
    if let Some(pct) = util {
        let proc = input
            .top_bandwidth_process
            .as_deref()
            .unwrap_or("background traffic");
        let detail = format!(
            "PC adapter traffic ≈ {pct:.0}% of the measured directional speedtest reference ({proc}); LAN/VPN traffic can be included"
        );
        if congestion_signal {
            supporting.push(EvidenceItem::measured("bandwidth", detail));
            if input.top_bandwidth_process.is_none() {
                missing.push(EvidenceItem::inferred(
                    "bandwidth",
                    "No background application could be attributed for adapter traffic",
                ));
            }
        } else if pct >= 40.0 {
            contradictory.push(EvidenceItem::measured(
                "bandwidth",
                format!("{detail} without supporting latency/loss correlation"),
            ));
        }
    } else if input.download_mbps.is_some() || input.upload_mbps.is_some() {
        missing.push(EvidenceItem::inferred(
            "bandwidth",
            "No link speedtest reference to compare adapter throughput",
        ));
    }
}

fn collect_missing_network_evidence(input: &DiagnosisInput) -> Vec<EvidenceItem> {
    let mut missing = Vec::new();
    if !input.game_fresh {
        missing.push(EvidenceItem::inferred(
            "game_reports",
            "Game HUD telemetry unavailable or stale",
        ));
    }
    for (source, window) in [
        ("router", &input.router),
        ("isp", &input.isp),
        ("public_internet", &input.public),
        ("game_server_probe", &input.server),
    ] {
        if !window.available() {
            missing.push(EvidenceItem::inferred(
                source,
                "Measurements unavailable or stale",
            ));
        } else if !window.normally_responsive && window.loss_pct().is_some_and(|pct| pct > 50.0) {
            missing.push(EvidenceItem::inferred(
                source,
                "Often ignores direct probes; misses are not treated as gameplay loss",
            ));
        }
    }
    missing
}

fn build(
    input: &DiagnosisInput,
    now: Stamp,
    classification: Classification,
    severity: IncidentSeverity,
    confidence: Confidence,
    headline: &str,
    summary: &str,
    supporting: Vec<EvidenceItem>,
    contradictory: Vec<EvidenceItem>,
    missing_evidence: Vec<EvidenceItem>,
    recommended_action: Option<String>,
) -> Incident {
    Incident {
        id: String::new(),
        classification,
        severity,
        confidence,
        headline: headline.into(),
        summary: summary.into(),
        supporting,
        contradictory,
        missing_evidence,
        started: now,
        ended: None,
        active: true,
        peaks: peaks_from(input),
        recommended_action,
        manual_bookmark: false,
        session_id: input.session_id.clone(),
        endpoint: input.endpoint.clone(),
        game: input.game.clone(),
        replay_id: None,
    }
}

fn push_path_evidence(
    supporting: &mut Vec<EvidenceItem>,
    contradictory: &mut Vec<EvidenceItem>,
    missing: &mut Vec<EvidenceItem>,
    source: &str,
    window: &super::types::PathWindow,
    bad: bool,
) {
    if !window.available() {
        missing.push(EvidenceItem::inferred(
            source,
            "Measurements unavailable or stale",
        ));
        return;
    }
    if !window.normally_responsive && window.loss_pct().is_some_and(|pct| pct > 50.0) {
        missing.push(EvidenceItem::inferred(
            source,
            "Often ignores direct probes; misses are not treated as gameplay loss",
        ));
        return;
    }
    let loss = window
        .loss_pct()
        .map(|pct| format!("loss {pct:.0}%"))
        .unwrap_or_else(|| "loss n/a".into());
    let rtt = window
        .latest_ms
        .or(window.median_ms)
        .map(|ms| format!("rtt {ms:.0} ms"))
        .unwrap_or_else(|| "rtt n/a".into());
    let detail = format!("{rtt}, {loss} (n={})", window.samples);
    if bad {
        supporting.push(EvidenceItem::measured(source, detail));
    } else if window.healthy() {
        contradictory.push(EvidenceItem::measured(
            source,
            format!("{detail} — healthy"),
        ));
    }
}

fn utilization(input: &DiagnosisInput) -> Option<f64> {
    let down = input
        .download_mbps
        .zip(input.capacity_mbps)
        .filter(|(rate, capacity)| {
            rate.is_finite() && *rate >= 0.0 && capacity.is_finite() && *capacity > 0.0
        })
        .map(|(rate, capacity)| rate / capacity * 100.0);
    let up = input
        .upload_mbps
        .zip(input.upload_capacity_mbps)
        .filter(|(rate, capacity)| {
            rate.is_finite() && *rate >= 0.0 && capacity.is_finite() && *capacity > 0.0
        })
        .map(|(rate, capacity)| rate / capacity * 100.0);
    down.into_iter().chain(up).max_by(f64::total_cmp)
}

fn count_true(flags: impl IntoIterator<Item = bool>) -> usize {
    flags.into_iter().filter(|v| *v).count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::intelligence::types::PathWindow;
    use chrono::TimeZone;

    fn stamp(secs: i64) -> Stamp {
        chrono::FixedOffset::east_opt(-6 * 3600)
            .unwrap()
            .with_ymd_and_hms(2026, 3, 12, 12, 0, 0)
            .unwrap()
            + chrono::Duration::seconds(secs)
    }

    fn healthy_path() -> PathWindow {
        PathWindow {
            samples: 6,
            misses: 0,
            median_ms: Some(12.0),
            latest_ms: Some(13.0),
            fresh: true,
            normally_responsive: true,
        }
    }

    fn degraded_path(median: f64, latest: f64, misses: usize, samples: usize) -> PathWindow {
        PathWindow {
            samples,
            misses,
            median_ms: Some(median),
            latest_ms: Some(latest),
            fresh: true,
            normally_responsive: true,
        }
    }

    fn base_input() -> DiagnosisInput {
        DiagnosisInput {
            now: Some(stamp(0)),
            match_active: true,
            pregame_ui: false,
            game_hud_confirmed: true,
            game_fresh: true,
            server: PathWindow {
                normally_responsive: true,
                ..healthy_path()
            },
            router: healthy_path(),
            isp: healthy_path(),
            public: healthy_path(),
            ..DiagnosisInput::default()
        }
    }

    #[test]
    fn healthy_game_and_probes_yields_no_incident() {
        let mut engine = DiagnosisEngine::default();
        let input = base_input();
        assert!(engine.evaluate(&input).is_none());
    }

    #[test]
    fn game_loss_with_healthy_probes_is_game_reported_only() {
        let mut engine = DiagnosisEngine::default();
        let mut input = base_input();
        input.game_loss_pct = Some(24.0);
        let incident = engine.evaluate(&input).expect("incident");
        assert_eq!(incident.classification, Classification::GameReportedOnly);
        assert_eq!(incident.severity, IncidentSeverity::Impact);
        assert!(incident.headline.contains("24%"));
        assert!(incident
            .contradictory
            .iter()
            .any(|e| e.source == "public_internet"));
    }

    #[test]
    fn router_and_downstream_degrade_is_local() {
        let mut engine = DiagnosisEngine::default();
        let mut input = base_input();
        input.router = degraded_path(5.0, 5.0, 4, 5);
        input.isp = degraded_path(10.0, 10.0, 3, 5);
        input.public = degraded_path(20.0, 200.0, 0, 5);
        let incident = engine.evaluate(&input).expect("incident");
        assert_eq!(incident.classification, Classification::LocalNetwork);
    }

    #[test]
    fn healthy_router_with_public_degrade_is_isp() {
        let mut engine = DiagnosisEngine::default();
        let mut input = base_input();
        input.isp = degraded_path(8.0, 8.0, 4, 5);
        input.public = degraded_path(15.0, 15.0, 4, 5);
        let incident = engine.evaluate(&input).expect("incident");
        assert_eq!(incident.classification, Classification::IspOrUpstream);
    }

    #[test]
    fn public_healthy_server_and_game_bad_is_route_issue() {
        let mut engine = DiagnosisEngine::default();
        let mut input = base_input();
        input.game_loss_pct = Some(8.0);
        input.server = degraded_path(30.0, 180.0, 0, 5);
        let incident = engine.evaluate(&input).expect("incident");
        assert_eq!(incident.classification, Classification::GameServerOrRoute);
    }

    #[test]
    fn nonresponsive_server_misses_are_not_loss_proof() {
        let mut engine = DiagnosisEngine::default();
        let mut input = base_input();
        input.server = PathWindow {
            samples: 5,
            misses: 5,
            median_ms: None,
            latest_ms: None,
            fresh: true,
            normally_responsive: false,
        };
        // No game impact and healthy path → no incident from black-hole ICMP alone.
        assert!(engine.evaluate(&input).is_none());
    }

    #[test]
    fn single_miss_ratio_does_not_mark_path_degraded() {
        let window = PathWindow {
            samples: 5,
            misses: 1,
            median_ms: Some(10.0),
            latest_ms: Some(11.0),
            fresh: true,
            normally_responsive: true,
        };
        assert!(!window.degraded());
        assert!(window.healthy());
    }

    #[test]
    fn congestion_requires_supporting_evidence() {
        let mut engine = DiagnosisEngine::default();
        let mut input = base_input();
        input.download_mbps = Some(900.0);
        input.capacity_mbps = Some(1000.0);
        input.top_bandwidth_process = Some("OneDrive".into());
        // High util alone → no incident.
        assert!(engine.evaluate(&input).is_none());

        input.game_latency_ms = Some(90.0);
        input.game_latency_baseline_ms = Some(28.0);
        let incident = engine.evaluate(&input).expect("incident");
        assert_eq!(incident.classification, Classification::BandwidthCongestion);
        assert!(incident
            .recommended_action
            .as_deref()
            .unwrap_or("")
            .contains("OneDrive"));
    }

    #[test]
    fn upload_pressure_uses_upload_baseline_and_never_invents_an_application() {
        let mut input = base_input();
        input.capacity_mbps = Some(1000.0);
        input.upload_capacity_mbps = Some(20.0);
        input.download_mbps = Some(1.0);
        input.upload_mbps = Some(18.0);
        assert_eq!(utilization(&input), Some(90.0));
        assert!(classify(&input, &DiagnosisConfig::default()).is_none());
        input.game_latency_ms = Some(90.0);
        input.game_latency_baseline_ms = Some(28.0);
        let incident = classify(&input, &DiagnosisConfig::default()).unwrap();
        assert_eq!(incident.classification, Classification::BandwidthCongestion);
        assert!(incident
            .summary
            .contains("No background application can be identified"));
        input.upload_capacity_mbps = None;
        assert_eq!(utilization(&input), Some(0.1));
        input.download_mbps = None;
        assert_eq!(utilization(&input), None);
    }

    #[test]
    fn sticky_recovered_incident_stays_visible() {
        let mut engine = DiagnosisEngine::default();
        let mut input = base_input();
        input.game_loss_pct = Some(12.0);
        engine.evaluate(&input).expect("active");

        let mut recovered = base_input();
        recovered.now = Some(stamp(5));
        recovered.game_loss_pct = None;
        let banner = engine.evaluate(&recovered).expect("sticky");
        assert!(!banner.active);
        assert_eq!(banner.classification, Classification::GameReportedOnly);

        let mut later = base_input();
        later.now = Some(stamp(70));
        assert!(engine.evaluate(&later).is_none());
    }

    #[test]
    fn overlapping_incidents_group_instead_of_duplicating() {
        let mut engine = DiagnosisEngine::default();
        let mut input = base_input();
        input.game_loss_pct = Some(10.0);
        let first_id = engine.evaluate(&input).unwrap().id.clone();

        let mut quiet = base_input();
        quiet.now = Some(stamp(3));
        quiet.game_loss_pct = None;
        engine.evaluate(&quiet);

        let mut again = base_input();
        again.now = Some(stamp(6));
        again.game_loss_pct = Some(15.0);
        let second = engine.evaluate(&again).unwrap();
        assert_eq!(second.id, first_id);
        assert!(second.active);
        assert_eq!(second.peaks.game_loss_pct, Some(15.0));
    }

    #[test]
    fn manual_bookmark_works_without_measurable_issue() {
        let mut engine = DiagnosisEngine::default();
        let input = base_input();
        let bookmark = engine.bookmark(stamp(0), &input, Some("Felt a hitch".into()));
        assert!(bookmark.manual_bookmark);
        assert_eq!(bookmark.summary, "Felt a hitch");
    }

    #[test]
    fn missing_stale_game_telemetry_with_path_issue_stays_honest() {
        let mut engine = DiagnosisEngine::default();
        let mut input = base_input();
        input.game_fresh = false;
        input.game_loss_pct = Some(50.0); // stale — must be ignored
        input.public = degraded_path(20.0, 20.0, 4, 5);
        input.isp = degraded_path(10.0, 10.0, 3, 4);
        let incident = engine.evaluate(&input).expect("incident");
        assert_ne!(incident.classification, Classification::GameReportedOnly);
        assert!(!incident
            .supporting
            .iter()
            .any(|e| e.detail.contains("Game-reported packet loss")));
    }

    #[test]
    fn high_cpu_alone_without_frame_impact_is_not_bottleneck() {
        let mut engine = DiagnosisEngine::default();
        let mut input = base_input();
        input.system.cpu_pct = Some(96.0);
        input.system.any_hardware_data = true;
        assert!(engine.evaluate(&input).is_none());
    }

    #[test]
    fn frame_stall_with_cpu_saturation_is_cpu_bottleneck() {
        let mut engine = DiagnosisEngine::default();
        let mut input = base_input();
        input.system.frame_time_ms = Some(40.0);
        input.system.stutter_spike = true;
        input.system.cpu_pct = Some(96.0);
        input.system.any_frame_data = true;
        input.system.any_hardware_data = true;
        let incident = engine.evaluate(&input).expect("incident");
        assert_eq!(incident.classification, Classification::CpuBottleneck);
    }

    #[test]
    fn frame_stall_with_healthy_network_and_no_hw_is_frame_pacing() {
        let mut engine = DiagnosisEngine::default();
        let mut input = base_input();
        input.system.frame_time_ms = Some(45.0);
        input.system.stutter_spike = true;
        input.system.any_frame_data = true;
        input.system.any_hardware_data = false;
        for secs in 0..FRAME_PACING_OPEN_SECONDS {
            input.now = Some(stamp(secs));
            engine.evaluate(&input);
        }
        input.now = Some(stamp(FRAME_PACING_OPEN_SECONDS));
        let incident = engine.evaluate(&input).expect("incident");
        assert!(matches!(
            incident.classification,
            Classification::FramePacing | Classification::InsufficientEvidence
        ));
    }

    #[test]
    fn frame_stall_without_confirmed_in_match_hud_is_not_frame_pacing() {
        let mut engine = DiagnosisEngine::default();
        let mut input = base_input();
        input.game_hud_confirmed = false;
        input.system.frame_time_ms = Some(45.0);
        input.system.stutter_spike = true;
        input.system.any_frame_data = true;
        input.system.any_hardware_data = false;
        for secs in 0..=FRAME_PACING_OPEN_SECONDS {
            input.now = Some(stamp(secs));
            assert!(engine.evaluate(&input).is_none());
        }
    }

    #[test]
    fn brief_fps_transition_does_not_open_frame_pacing() {
        let mut engine = DiagnosisEngine::default();
        let mut input = base_input();
        input.system.frame_time_ms = Some(45.0);
        input.system.stutter_spike = true;
        input.system.any_frame_data = true;
        input.system.any_hardware_data = false;
        for secs in 0..2 {
            input.now = Some(stamp(secs));
            assert!(engine.evaluate(&input).is_none());
        }
        input.system.frame_time_ms = Some(33.3);
        input.system.fps = Some(30.0);
        input.system.gpu_pct = Some(15.0);
        input.system.cpu_pct = Some(18.0);
        input.system.any_hardware_data = true;
        for secs in 2..10 {
            input.now = Some(stamp(secs));
            assert!(engine.evaluate(&input).is_none());
        }
    }

    #[test]
    fn lobby_menu_fps_does_not_open_frame_pacing() {
        let mut engine = DiagnosisEngine::default();
        let mut input = base_input();
        input.pregame_ui = true;
        input.system.frame_time_ms = Some(45.0);
        input.system.stutter_spike = true;
        input.system.fps = Some(22.0);
        input.system.any_frame_data = true;
        assert!(engine.evaluate(&input).is_none());
    }

    #[test]
    fn steady_30_fps_menu_cap_does_not_open_frame_pacing() {
        let mut engine = DiagnosisEngine::default();
        let mut input = base_input();
        input.system.fps = Some(30.0);
        input.system.frame_time_ms = Some(33.3);
        input.system.frame_time_p95_ms = Some(34.0);
        input.system.stutter_spike = true;
        input.system.gpu_pct = Some(16.0);
        input.system.cpu_pct = Some(19.0);
        input.system.any_frame_data = true;
        input.system.any_hardware_data = true;
        assert!(engine.evaluate(&input).is_none());
    }

    #[test]
    fn measured_peak_is_not_hidden_by_the_30fps_cap_filter() {
        let mut input = base_input();
        input.system.fps = Some(30.0);
        input.system.frame_time_ms = Some(33.3);
        input.system.frame_time_p95_ms = Some(34.0);
        input.system.frame_time_max_ms = Some(100.0);
        input.system.stutter_spike = true;
        input.system.gpu_pct = Some(16.0);
        input.system.cpu_pct = Some(19.0);
        input.system.any_frame_data = true;
        input.system.any_hardware_data = true;
        let incident = classify(&input, &DiagnosisConfig::default()).expect("measured hitch");
        assert_eq!(incident.classification, Classification::FramePacing);
    }

    #[test]
    fn gpu_bound_30_fps_still_flags_frame_pacing() {
        let mut engine = DiagnosisEngine::default();
        let mut input = base_input();
        input.system.fps = Some(30.0);
        input.system.frame_time_ms = Some(33.3);
        input.system.stutter_spike = true;
        input.system.gpu_pct = Some(99.0);
        input.system.any_frame_data = true;
        input.system.any_hardware_data = true;
        let mut opened = false;
        for _ in 0..30 {
            if engine.evaluate(&input).is_some() {
                opened = true;
                break;
            }
        }
        assert!(opened);
    }

    #[test]
    fn waiting_without_match_does_not_diagnose() {
        let mut engine = DiagnosisEngine::default();
        let mut input = base_input();
        input.match_active = false;
        input.system.frame_time_ms = Some(45.0);
        input.system.stutter_spike = true;
        input.system.any_frame_data = true;
        assert!(engine.evaluate(&input).is_none());
    }

    #[test]
    fn game_reported_only_explains_disagreement_and_missing_probes() {
        let mut engine = DiagnosisEngine::default();
        let mut input = base_input();
        input.game_loss_pct = Some(12.0);
        input.isp = PathWindow::default();
        input.server = PathWindow {
            samples: 5,
            misses: 5,
            median_ms: None,
            latest_ms: None,
            fresh: true,
            normally_responsive: false,
        };
        let incident = engine.evaluate(&input).expect("incident");
        assert_eq!(incident.classification, Classification::GameReportedOnly);
        assert!(incident.summary.contains("disagrees"));
        assert!(incident
            .recommended_action
            .as_deref()
            .is_some_and(|a| a.contains("Do not blame the ISP")));
        assert!(incident
            .contradictory
            .iter()
            .any(|e| e.source == "router" && e.detail.contains("healthy")));
        assert!(incident
            .missing_evidence
            .iter()
            .any(|e| e.source == "isp" && e.detail.contains("unavailable")));
        assert!(
            incident
                .missing_evidence
                .iter()
                .any(|e| e.source == "game_server_probe"
                    && e.detail.contains("ignores direct probes"))
        );
    }

    #[test]
    fn system_incident_separates_missing_sensors_and_healthy_network() {
        let mut engine = DiagnosisEngine::default();
        let mut input = base_input();
        input.system.frame_time_ms = Some(48.0);
        input.system.stutter_spike = true;
        input.system.any_frame_data = true;
        input.system.any_hardware_data = false;
        for secs in 0..=FRAME_PACING_OPEN_SECONDS {
            input.now = Some(stamp(secs));
            engine.evaluate(&input);
        }
        let incident = engine.active().expect("active incident");
        assert!(incident
            .missing_evidence
            .iter()
            .any(|e| e.source == "system"));
        assert!(incident
            .contradictory
            .iter()
            .any(|e| e.source == "router" && e.detail.contains("healthy")));
        assert!(incident.recommended_action.is_some());
    }
}
