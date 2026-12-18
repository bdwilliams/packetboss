use crate::monitor::{self, Probe, Severity};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathLight {
    Ok,
    Degraded,
    Down,
    Unknown,
}

#[derive(Clone, Debug)]
pub struct PathSnapshot {
    pub router: PathLight,
    pub isp: PathLight,
    pub public: PathLight,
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
    }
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
    fn spike_worthy_events() {
        assert!(event_is_spike_worthy(
            "Game-reported packet loss",
            Severity::Warning
        ));
        assert!(!event_is_spike_worthy("Game detected", Severity::Info));
    }
}
