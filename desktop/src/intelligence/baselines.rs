//! Personal performance baselines from reviewed sessions (Phase 2).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BaselineWindow {
    Days7,
    Days30,
    Days90,
    AllTime,
}

impl BaselineWindow {
    pub fn label(self) -> &'static str {
        match self {
            Self::Days7 => "7 days",
            Self::Days30 => "30 days",
            Self::Days90 => "90 days",
            Self::AllTime => "All time",
        }
    }

    pub fn days(self) -> Option<i64> {
        match self {
            Self::Days7 => Some(7),
            Self::Days30 => Some(30),
            Self::Days90 => Some(90),
            Self::AllTime => None,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MetricBaseline {
    pub samples: u32,
    pub median: Option<f64>,
    pub average: Option<f64>,
    pub p95: Option<f64>,
    pub p99: Option<f64>,
}

impl MetricBaseline {
    pub fn from_values(mut values: Vec<f64>) -> Self {
        values.retain(|v| v.is_finite());
        if values.is_empty() {
            return Self::default();
        }
        values.sort_by(f64::total_cmp);
        let n = values.len();
        let median = Some(values[n / 2]);
        let average = Some(values.iter().sum::<f64>() / n as f64);
        let p95 = Some(values[((n as f64 * 0.95).ceil() as usize).saturating_sub(1).min(n - 1)]);
        let p99 = Some(values[((n as f64 * 0.99).ceil() as usize).saturating_sub(1).min(n - 1)]);
        Self {
            samples: n as u32,
            median,
            average,
            p95,
            p99,
        }
    }

    pub fn sufficient(&self) -> bool {
        self.samples >= 20
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ScopeBaseline {
    pub game_latency_ms: MetricBaseline,
    pub independent_latency_ms: MetricBaseline,
    pub jitter_ms: MetricBaseline,
    pub game_loss_pct: MetricBaseline,
    pub independent_loss_pct: MetricBaseline,
    pub incident_count: u32,
    pub incident_duration_secs: f64,
    pub gameplay_affected_pct: Option<f64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BaselineHit {
    pub scope: String,
    pub window: BaselineWindow,
    pub metric: String,
    pub typical: f64,
    pub current: f64,
    pub delta: f64,
    pub samples: u32,
    pub summary: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct BaselineStore {
    /// Keyed by "game|profile|endpoint|region|connection|hod|dow|window"
    pub scopes: BTreeMap<String, ScopeBaseline>,
}

impl BaselineStore {
    pub fn load(workspace: &Path) -> Self {
        std::fs::read(workspace.join("work/packetboss-baselines.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, workspace: &Path) -> Result<(), String> {
        let work = workspace.join("work");
        std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
        let pending = work.join("packetboss-baselines.tmp");
        let file = work.join("packetboss-baselines.json");
        let data = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(&pending, data).map_err(|e| e.to_string())?;
        std::fs::rename(pending, file).map_err(|e| e.to_string())
    }

    pub fn typical_game_latency_ms(&self, game: &str, endpoint: Option<&str>) -> Option<f64> {
        self.lookup_metric(game, endpoint, "game_latency")
            .and_then(|b| b.median)
    }

    pub fn typical_jitter_ms(&self, game: &str, endpoint: Option<&str>) -> Option<f64> {
        self.lookup_metric(game, endpoint, "jitter")
            .and_then(|b| b.median)
    }

    pub fn typical_game_loss_pct(&self, game: &str, endpoint: Option<&str>) -> Option<f64> {
        self.lookup_metric(game, endpoint, "game_loss")
            .and_then(|b| b.median)
    }

    pub fn lookup_metric(
        &self,
        game: &str,
        endpoint: Option<&str>,
        metric: &str,
    ) -> Option<&MetricBaseline> {
        for window in [
            BaselineWindow::Days30,
            BaselineWindow::Days7,
            BaselineWindow::Days90,
            BaselineWindow::AllTime,
        ] {
            if let Some(endpoint) = endpoint {
                let key = scope_key(game, None, Some(endpoint), None, None, None, None, window);
                if let Some(scope) = self.scopes.get(&key) {
                    let baseline = metric_of(scope, metric);
                    if baseline.sufficient() {
                        return Some(baseline);
                    }
                }
            }
            let key = scope_key(game, None, None, None, None, None, None, window);
            if let Some(scope) = self.scopes.get(&key) {
                let baseline = metric_of(scope, metric);
                if baseline.sufficient() {
                    return Some(baseline);
                }
            }
        }
        // Fall back to broader / insufficient scopes with any samples.
        for window in [BaselineWindow::AllTime, BaselineWindow::Days90] {
            let key = scope_key(game, None, None, None, None, None, None, window);
            if let Some(scope) = self.scopes.get(&key) {
                let baseline = metric_of(scope, metric);
                if baseline.samples > 0 {
                    return Some(baseline);
                }
            }
        }
        None
    }

    pub fn compare(
        &self,
        game: &str,
        endpoint: Option<&str>,
        metric: &str,
        current: Option<f64>,
    ) -> Option<BaselineHit> {
        let current = current?;
        let baseline = self.lookup_metric(game, endpoint, metric)?;
        let typical = baseline.median?;
        let delta = current - typical;
        let sufficient = baseline.sufficient();
        let summary = if !sufficient {
            "Insufficient history to establish a baseline.".into()
        } else if metric.contains("loss") {
            if current <= typical + 0.5 {
                "Connection is performing normally.".into()
            } else {
                format!("Packet loss is above your typical {typical:.1}%.")
            }
        } else if delta.abs() < (typical * 0.15).max(5.0) {
            "Connection is performing normally.".into()
        } else if delta > 0.0 {
            format!(
                "Latency is significantly higher than usual (+{delta:.0} ms)."
            )
        } else {
            format!("Better than your typical {typical:.0} ms.")
        };
        Some(BaselineHit {
            scope: if endpoint.is_some() {
                "endpoint".into()
            } else {
                "game".into()
            },
            window: BaselineWindow::Days30,
            metric: metric.into(),
            typical,
            current,
            delta,
            samples: baseline.samples,
            summary,
        })
    }

    pub fn ingest_sample(
        &mut self,
        game: &str,
        endpoint: Option<&str>,
        region: Option<&str>,
        game_latency: Option<f64>,
        independent_latency: Option<f64>,
        jitter: Option<f64>,
        game_loss: Option<f64>,
        independent_loss: Option<f64>,
    ) {
        // Never mix game-reported and independent into the same metric series.
        for window in [
            BaselineWindow::Days7,
            BaselineWindow::Days30,
            BaselineWindow::Days90,
            BaselineWindow::AllTime,
        ] {
            let keys = [
                scope_key(game, None, endpoint, region, None, None, None, window),
                scope_key(game, None, None, region, None, None, None, window),
                scope_key(game, None, None, None, None, None, None, window),
            ];
            for key in keys {
                let scope = self.scopes.entry(key).or_default();
                if let Some(v) = game_latency {
                    push_rolling(&mut scope.game_latency_ms, v);
                }
                if let Some(v) = independent_latency {
                    push_rolling(&mut scope.independent_latency_ms, v);
                }
                if let Some(v) = jitter {
                    push_rolling(&mut scope.jitter_ms, v);
                }
                if let Some(v) = game_loss {
                    push_rolling(&mut scope.game_loss_pct, v);
                }
                if let Some(v) = independent_loss {
                    push_rolling(&mut scope.independent_loss_pct, v);
                }
            }
        }
    }
}

fn metric_of<'a>(scope: &'a ScopeBaseline, metric: &str) -> &'a MetricBaseline {
    match metric {
        "game_latency" => &scope.game_latency_ms,
        "independent_latency" => &scope.independent_latency_ms,
        "jitter" => &scope.jitter_ms,
        "game_loss" => &scope.game_loss_pct,
        "independent_loss" => &scope.independent_loss_pct,
        _ => &scope.game_latency_ms,
    }
}

fn push_rolling(baseline: &mut MetricBaseline, value: f64) {
    // Lightweight online update using Welford-ish median approximation via stored stats.
    // Full recomputation happens when rebuilding from session archives.
    let n = baseline.samples.saturating_add(1);
    let avg = match baseline.average {
        Some(prev) => prev + (value - prev) / n as f64,
        None => value,
    };
    let median = match baseline.median {
        Some(prev) => prev * 0.9 + value * 0.1,
        None => value,
    };
    baseline.samples = n;
    baseline.average = Some(avg);
    baseline.median = Some(median);
    baseline.p95 = Some(baseline.p95.unwrap_or(value).max(value));
    baseline.p99 = Some(baseline.p99.unwrap_or(value).max(value));
}

pub fn scope_key(
    game: &str,
    profile: Option<&str>,
    endpoint: Option<&str>,
    region: Option<&str>,
    connection: Option<&str>,
    hour: Option<u32>,
    weekday: Option<u32>,
    window: BaselineWindow,
) -> String {
    format!(
        "{}|{}|{}|{}|{}|{}|{}|{}",
        game,
        profile.unwrap_or("*"),
        endpoint.unwrap_or("*"),
        region.unwrap_or("*"),
        connection.unwrap_or("*"),
        hour.map(|h| h.to_string()).unwrap_or_else(|| "*".into()),
        weekday.map(|d| d.to_string()).unwrap_or_else(|| "*".into()),
        window.label()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metric_baseline_percentiles() {
        let values: Vec<f64> = (1..=100).map(|v| v as f64).collect();
        let baseline = MetricBaseline::from_values(values);
        assert!(baseline.sufficient());
        assert_eq!(baseline.median, Some(51.0));
        assert!(baseline.p95.unwrap() >= 95.0);
    }

    #[test]
    fn does_not_conclude_without_samples() {
        let store = BaselineStore::default();
        assert!(store.typical_game_latency_ms("Call of Duty", None).is_none());
        assert!(store
            .compare("Call of Duty", None, "game_latency", Some(40.0))
            .is_none());
    }

    #[test]
    fn separates_game_and_independent_metrics() {
        let mut store = BaselineStore::default();
        for _ in 0..25 {
            store.ingest_sample(
                "Call of Duty",
                Some("203.0.113.10:3074"),
                Some("Dallas"),
                Some(30.0),
                Some(22.0),
                Some(3.0),
                Some(0.0),
                Some(0.0),
            );
        }
        let game = store.typical_game_latency_ms("Call of Duty", Some("203.0.113.10:3074"));
        let indep = store
            .lookup_metric("Call of Duty", Some("203.0.113.10:3074"), "independent_latency")
            .and_then(|b| b.median);
        assert!(game.unwrap() > 25.0);
        assert!(indep.unwrap() < 25.0);
    }
}
