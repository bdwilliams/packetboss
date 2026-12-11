use crate::monitor::{self, Burst, Probe, Severity};
use eframe::egui::Color32;
use std::str::FromStr;

/// How much of the window the in-game glance layout uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum GlanceDensity {
    #[default]
    Full,
    Compact,
    Minimized,
}

impl GlanceDensity {
    pub fn label(self) -> &'static str {
        match self {
            Self::Full => "Full",
            Self::Compact => "Compact",
            Self::Minimized => "Minimized",
        }
    }

    pub fn detail(self) -> &'static str {
        match self {
            Self::Full => "Large readout for a second monitor",
            Self::Compact => "One-bar essentials while gaming",
            Self::Minimized => "Thin strip · smallest footprint",
        }
    }

    pub fn from_pref(text: &str) -> Self {
        match text.trim().to_ascii_lowercase().as_str() {
            "compact" | "collapsed" | "bar" => Self::Compact,
            "minimized" | "minimal" | "mini" => Self::Minimized,
            _ => Self::Full,
        }
    }

    pub fn to_pref(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::Compact => "compact",
            Self::Minimized => "minimized",
        }
    }
}

impl FromStr for GlanceDensity {
    type Err = ();

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Ok(Self::from_pref(text))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathLight {
    Ok,
    Degraded,
    Down,
    Unknown,
}

impl PathLight {
    pub fn label(self) -> &'static str {
        match self {
            Self::Ok => "OK",
            Self::Degraded => "Degraded",
            Self::Down => "Down",
            Self::Unknown => "No data",
        }
    }

    pub fn color(self) -> Color32 {
        match self {
            Self::Ok => Color32::from_rgb(101, 243, 176),
            Self::Degraded => Color32::from_rgb(255, 183, 76),
            Self::Down => Color32::from_rgb(255, 124, 130),
            Self::Unknown => Color32::from_rgb(173, 193, 216),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlanceHealth {
    Ok,
    Watch,
    Spike,
}

impl GlanceHealth {
    pub fn label(self) -> &'static str {
        match self {
            Self::Ok => "OK",
            Self::Watch => "WATCH",
            Self::Spike => "SPIKE",
        }
    }

    pub fn color(self) -> Color32 {
        match self {
            Self::Ok => Color32::from_rgb(101, 243, 176),
            Self::Watch => Color32::from_rgb(255, 183, 76),
            Self::Spike => Color32::from_rgb(255, 124, 130),
        }
    }
}

#[derive(Clone, Debug)]
pub struct PathSnapshot {
    pub router: PathLight,
    pub isp: PathLight,
    pub public: PathLight,
    /// `(missed, total)` for ISP first hop and upstream probes in the window.
    pub isp_hops: [(usize, usize); 2],
}

pub fn path_light(missed: usize, total: usize) -> PathLight {
    if total == 0 {
        return PathLight::Unknown;
    }
    if missed == 0 {
        return PathLight::Ok;
    }
    if missed * 3 >= total * 2 {
        return PathLight::Down;
    }
    PathLight::Degraded
}

pub fn path_snapshot(probes: &[Probe], end: monitor::Timestamp, seconds: i64) -> PathSnapshot {
    let start = end - chrono::Duration::seconds(seconds);
    let mut counts = [(0usize, 0usize); 4];
    for probe in probes
        .iter()
        .filter(|probe| probe.time >= start && probe.time <= end)
    {
        let index = match probe.target.as_str() {
            "Router" => 0,
            "ISPFirstHop" => 1,
            "ISPUpstream" => 2,
            _ if monitor::public(probe) => 3,
            _ => continue,
        };
        counts[index].1 += 1;
        counts[index].0 += usize::from(probe.ms.is_none());
    }
    PathSnapshot {
        router: path_light(counts[0].0, counts[0].1),
        isp: path_light(counts[1].0 + counts[2].0, counts[1].1 + counts[2].1),
        public: path_light(counts[3].0, counts[3].1),
        isp_hops: [(counts[1].0, counts[1].1), (counts[2].0, counts[2].1)],
    }
}

pub fn compute_health(
    path: &PathSnapshot,
    match_uncertain: bool,
    endpoint_ready: bool,
    active_burst: Option<Burst>,
    game_loss_recent: bool,
    game_loss_value: Option<f64>,
) -> (GlanceHealth, String) {
    let path_down = [path.router, path.isp, path.public]
        .iter()
        .filter(|light| **light == PathLight::Down)
        .count();
    let path_degraded = [path.router, path.isp, path.public]
        .iter()
        .filter(|light| matches!(light, PathLight::Degraded))
        .count();

    if active_burst.is_some()
        || game_loss_recent && game_loss_value.is_some_and(|loss| loss > 0.0)
        || (path_down >= 2)
        || (path.router == PathLight::Down && path.public == PathLight::Down)
    {
        let detail = match active_burst {
            Some(Burst::MultipleTargetsLost) => {
                "Multiple public targets lost at once.".into()
            }
            Some(Burst::RepeatedMisses) => "Repeated missed probes to a public target.".into(),
            Some(Burst::LatencyIncrease) => "Sustained latency increase on public targets.".into(),
            None if game_loss_recent && game_loss_value.is_some_and(|v| v > 0.0) => {
                format!(
                    "Game reported {:.1}% packet loss.",
                    game_loss_value.unwrap_or_default()
                )
            }
            None => "Path probes degraded on router and internet.".into(),
            _ => "Network spike detected.".into(),
        };
        return (GlanceHealth::Spike, detail);
    }

    if match_uncertain
        || !endpoint_ready
        || path_down > 0
        || path_degraded > 0
        || game_loss_recent
    {
        let detail = if !endpoint_ready {
            "Waiting for a confirmed game server.".into()
        } else if match_uncertain {
            "Match traffic not confirmed on the router.".into()
        } else if path_down > 0 || path_degraded > 0 {
            "Some path probes missed in the last 15 seconds.".into()
        } else {
            "Elevated game telemetry.".into()
        };
        return (GlanceHealth::Watch, detail);
    }

    (GlanceHealth::Ok, "Path probes and game telemetry look normal.".into())
}

pub fn event_is_spike_worthy(summary: &str, severity: Severity) -> bool {
    severity != Severity::Info
        || summary.contains("packet loss")
            || summary.contains("Probe-loss")
            || summary.contains("missed probes")
            || summary.contains("Game-reported")
}

#[cfg(test)]
mod tests {
    use super::*;
    use monitor::Severity;

    #[test]
    fn path_light_thresholds() {
        assert_eq!(path_light(0, 4), PathLight::Ok);
        assert_eq!(path_light(1, 4), PathLight::Degraded);
        assert_eq!(path_light(3, 4), PathLight::Down);
        assert_eq!(path_light(0, 0), PathLight::Unknown);
    }

    #[test]
    fn spike_when_both_router_and_public_are_down() {
        let path = PathSnapshot {
            router: PathLight::Down,
            isp: PathLight::Ok,
            public: PathLight::Down,
            isp_hops: [(0, 1), (0, 1)],
        };
        let (health, _) = compute_health(&path, false, true, None, false, None);
        assert_eq!(health, GlanceHealth::Spike);
    }

    #[test]
    fn watch_when_endpoint_missing() {
        let path = PathSnapshot {
            router: PathLight::Ok,
            isp: PathLight::Unknown,
            public: PathLight::Ok,
            isp_hops: [(0, 0), (0, 0)],
        };
        let (health, _) = compute_health(&path, false, false, None, false, None);
        assert_eq!(health, GlanceHealth::Watch);
    }

    #[test]
    fn spike_worthy_events() {
        assert!(event_is_spike_worthy(
            "Game-reported packet loss",
            Severity::Warning
        ));
        assert!(!event_is_spike_worthy("Game detected", Severity::Info));
    }

    #[test]
    fn glance_density_pref() {
        assert_eq!(
            GlanceDensity::from_pref("compact"),
            GlanceDensity::Compact
        );
        assert_eq!(
            GlanceDensity::from_pref("minimized"),
            GlanceDensity::Minimized
        );
        assert_eq!(GlanceDensity::from_pref("full"), GlanceDensity::Full);
    }
}