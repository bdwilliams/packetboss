//! Path probe rollups for Live UI (no egui).

use crate::median;
use crate::monitor::{self, Probe};

pub fn recent_path_pings(probes: &[Probe], now: monitor::Timestamp) -> [Option<f64>; 3] {
    let cutoff = now - chrono::Duration::seconds(15);
    let mut groups: [Vec<&Probe>; 3] = [Vec::new(), Vec::new(), Vec::new()];
    for sample in probes.iter().filter(|sample| {
        sample.method == monitor::Method::Icmp && (cutoff..=now).contains(&sample.time)
    }) {
        let index = match sample.target.as_str() {
            "Router" => 0,
            "ISPFirstHop" | "ISPUpstream" => 1,
            _ if monitor::public(sample) => 2,
            _ => continue,
        };
        groups[index].push(sample);
    }
    groups.map(|samples| median(samples.iter().filter_map(|p| p.ms)))
}
