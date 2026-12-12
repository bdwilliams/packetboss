//! Personal server reputation and matchmaking intelligence (Phase 2).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReputationGrade {
    Excellent,
    Good,
    Fair,
    Poor,
    InsufficientHistory,
}

impl ReputationGrade {
    pub fn label(self) -> &'static str {
        match self {
            Self::Excellent => "Excellent",
            Self::Good => "Good",
            Self::Fair => "Fair",
            Self::Poor => "Poor",
            Self::InsufficientHistory => "Insufficient history",
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Excellent => "excellent",
            Self::Good => "good",
            Self::Fair => "fair",
            Self::Poor => "poor",
            Self::InsufficientHistory => "insufficient_history",
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ServerStats {
    pub matches: u32,
    pub gameplay_secs: f64,
    pub ping_sum: f64,
    pub ping_samples: u32,
    pub ping_values: Vec<f64>,
    pub jitter_sum: f64,
    pub jitter_samples: u32,
    pub matches_with_game_loss: u32,
    pub matches_with_corroborated_problems: u32,
    pub local_network_incidents: u32,
    pub server_or_route_incidents: u32,
    pub incident_count: u32,
    pub gameplay_affected_secs: f64,
    pub last_seen: Option<String>,
    pub region: Option<String>,
    pub hostname: Option<String>,
    pub provider: Option<String>,
    pub game_profile: Option<String>,
}

impl ServerStats {
    pub fn average_ping(&self) -> Option<f64> {
        (self.ping_samples > 0).then(|| self.ping_sum / self.ping_samples as f64)
    }

    pub fn median_ping(&self) -> Option<f64> {
        if self.ping_values.is_empty() {
            return None;
        }
        let mut values = self.ping_values.clone();
        values.sort_by(f64::total_cmp);
        Some(values[values.len() / 2])
    }

    pub fn p95_ping(&self) -> Option<f64> {
        if self.ping_values.is_empty() {
            return None;
        }
        let mut values = self.ping_values.clone();
        values.sort_by(f64::total_cmp);
        let idx = ((values.len() as f64 * 0.95).ceil() as usize)
            .saturating_sub(1)
            .min(values.len() - 1);
        Some(values[idx])
    }

    pub fn average_jitter(&self) -> Option<f64> {
        (self.jitter_samples > 0).then(|| self.jitter_sum / self.jitter_samples as f64)
    }

    pub fn affected_pct(&self) -> Option<f64> {
        (self.gameplay_secs > 0.0)
            .then(|| 100.0 * self.gameplay_affected_secs / self.gameplay_secs)
    }

    pub fn grade(&self) -> ReputationGrade {
        // Avoid poor reputation on insufficient samples.
        if self.matches < 3 {
            return ReputationGrade::InsufficientHistory;
        }
        let loss_rate = self.matches_with_game_loss as f64 / self.matches as f64;
        let corroborated = self.matches_with_corroborated_problems as f64 / self.matches as f64;
        let affected = self.affected_pct().unwrap_or(0.0);
        // Local-network incidents do not punish server reputation.
        let server_burden = corroborated.max(loss_rate * 0.5);

        if self.matches >= 8 && server_burden < 0.05 && affected < 2.0 {
            ReputationGrade::Excellent
        } else if server_burden < 0.15 && affected < 8.0 {
            ReputationGrade::Good
        } else if server_burden < 0.35 && affected < 20.0 {
            ReputationGrade::Fair
        } else if self.matches >= 5 {
            ReputationGrade::Poor
        } else {
            ReputationGrade::InsufficientHistory
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReputationCard {
    pub scope: String,
    pub label: String,
    pub grade: ReputationGrade,
    pub matches: u32,
    pub typical_ping_ms: Option<f64>,
    pub matches_with_loss: u32,
    pub summary: String,
    pub exact_endpoint: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ReputationStore {
    /// Exact IP:port
    pub endpoints: BTreeMap<String, ServerStats>,
    /// IP only
    pub addresses: BTreeMap<String, ServerStats>,
    /// Region label
    pub regions: BTreeMap<String, ServerStats>,
}

impl ReputationStore {
    pub fn load(workspace: &Path) -> Self {
        std::fs::read(workspace.join("work/packetboss-server-reputation.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, workspace: &Path) -> Result<(), String> {
        let work = workspace.join("work");
        std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
        let pending = work.join("packetboss-server-reputation.tmp");
        let file = work.join("packetboss-server-reputation.json");
        let data = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(&pending, data).map_err(|e| e.to_string())?;
        std::fs::rename(pending, file).map_err(|e| e.to_string())
    }

    pub fn card_for(
        &self,
        endpoint: &str,
        region: Option<&str>,
        hostname: Option<&str>,
    ) -> ReputationCard {
        if let Some(stats) = self.endpoints.get(endpoint) {
            return card_from("endpoint", endpoint, stats, true, hostname);
        }
        let ip = endpoint.split(':').next().unwrap_or(endpoint);
        if let Some(stats) = self.addresses.get(ip) {
            return card_from("address", ip, stats, false, hostname);
        }
        if let Some(region) = region {
            if let Some(stats) = self.regions.get(region) {
                return card_from("region", region, stats, false, hostname);
            }
        }
        ReputationCard {
            scope: "none".into(),
            label: region.unwrap_or(endpoint).into(),
            grade: ReputationGrade::InsufficientHistory,
            matches: 0,
            typical_ping_ms: None,
            matches_with_loss: 0,
            summary: "Insufficient history for this server.".into(),
            exact_endpoint: false,
        }
    }

    pub fn record_match(
        &mut self,
        endpoint: &str,
        region: Option<&str>,
        hostname: Option<&str>,
        gameplay_secs: f64,
        median_ping: Option<f64>,
        jitter: Option<f64>,
        game_loss: bool,
        corroborated: bool,
        local_network: bool,
        server_or_route: bool,
        affected_secs: f64,
        when: &str,
        profile: Option<&str>,
    ) {
        let ip = endpoint.split(':').next().unwrap_or(endpoint).to_owned();
        for (map, key) in [
            (&mut self.endpoints, endpoint.to_owned()),
            (&mut self.addresses, ip),
        ] {
            let stats = map.entry(key).or_default();
            bump_stats(
                stats,
                gameplay_secs,
                median_ping,
                jitter,
                game_loss,
                corroborated,
                local_network,
                server_or_route,
                affected_secs,
                when,
                region,
                hostname,
                profile,
            );
        }
        if let Some(region) = region {
            let stats = self.regions.entry(region.to_owned()).or_default();
            bump_stats(
                stats,
                gameplay_secs,
                median_ping,
                jitter,
                game_loss,
                corroborated,
                local_network,
                server_or_route,
                affected_secs,
                when,
                Some(region),
                hostname,
                profile,
            );
        }
    }
}

fn bump_stats(
    stats: &mut ServerStats,
    gameplay_secs: f64,
    median_ping: Option<f64>,
    jitter: Option<f64>,
    game_loss: bool,
    corroborated: bool,
    local_network: bool,
    server_or_route: bool,
    affected_secs: f64,
    when: &str,
    region: Option<&str>,
    hostname: Option<&str>,
    profile: Option<&str>,
) {
    stats.matches = stats.matches.saturating_add(1);
    stats.gameplay_secs += gameplay_secs.max(0.0);
    if let Some(ping) = median_ping {
        stats.ping_sum += ping;
        stats.ping_samples = stats.ping_samples.saturating_add(1);
        if stats.ping_values.len() < 256 {
            stats.ping_values.push(ping);
        }
    }
    if let Some(j) = jitter {
        stats.jitter_sum += j;
        stats.jitter_samples = stats.jitter_samples.saturating_add(1);
    }
    stats.matches_with_game_loss += u32::from(game_loss);
    stats.matches_with_corroborated_problems += u32::from(corroborated);
    stats.local_network_incidents += u32::from(local_network);
    stats.server_or_route_incidents += u32::from(server_or_route);
    if game_loss || corroborated || server_or_route {
        stats.incident_count = stats.incident_count.saturating_add(1);
    }
    stats.gameplay_affected_secs += affected_secs.max(0.0);
    stats.last_seen = Some(when.into());
    if stats.region.is_none() {
        stats.region = region.map(str::to_owned);
    }
    if let Some(hostname) = hostname {
        stats.hostname = Some(hostname.into());
    }
    if let Some(profile) = profile {
        stats.game_profile = Some(profile.into());
    }
}

fn card_from(
    scope: &str,
    label: &str,
    stats: &ServerStats,
    exact: bool,
    hostname: Option<&str>,
) -> ReputationCard {
    let grade = stats.grade();
    let typical = stats.median_ping().or_else(|| stats.average_ping());
    let title = hostname
        .or(stats.hostname.as_deref())
        .or(stats.region.as_deref())
        .unwrap_or(label);
    let summary = match grade {
        ReputationGrade::InsufficientHistory => {
            format!("Not enough matches yet to grade {title}.")
        }
        ReputationGrade::Poor => format!(
            "{} of your last {} matches experienced packet loss.",
            stats.matches_with_game_loss, stats.matches
        ),
        _ => format!(
            "{} previous match{} · {} ms typical ping · {} with reported loss",
            stats.matches,
            if stats.matches == 1 { "" } else { "es" },
            typical.map(|v| format!("{v:.0}")).unwrap_or_else(|| "—".into()),
            stats.matches_with_game_loss
        ),
    };
    ReputationCard {
        scope: scope.into(),
        label: title.into(),
        grade,
        matches: stats.matches,
        typical_ping_ms: typical,
        matches_with_loss: stats.matches_with_game_loss,
        summary,
        exact_endpoint: exact,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn insufficient_history_not_poor() {
        let mut stats = ServerStats::default();
        stats.matches = 2;
        stats.matches_with_game_loss = 2;
        assert_eq!(stats.grade(), ReputationGrade::InsufficientHistory);
    }

    #[test]
    fn local_incidents_do_not_force_poor_alone() {
        let mut stats = ServerStats::default();
        stats.matches = 10;
        stats.local_network_incidents = 8;
        stats.gameplay_secs = 600.0;
        assert_eq!(stats.grade(), ReputationGrade::Excellent);
    }

    #[test]
    fn distinguishes_endpoint_from_region() {
        let mut store = ReputationStore::default();
        for i in 0..6 {
            store.record_match(
                "203.0.113.10:3074",
                Some("Dallas, TX"),
                None,
                300.0,
                Some(22.0),
                Some(2.0),
                i == 0,
                false,
                false,
                i == 0,
                if i == 0 { 20.0 } else { 0.0 },
                "2026-03-12T12:00:00-06:00",
                Some("Call of Duty"),
            );
        }
        let exact = store.card_for("203.0.113.10:3074", Some("Dallas, TX"), None);
        assert!(exact.exact_endpoint);
        assert_eq!(exact.grade, ReputationGrade::Good);
        let region = store.regions.get("Dallas, TX").unwrap();
        assert_eq!(region.matches, 6);
    }
}
