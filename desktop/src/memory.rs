use crate::archive::Entry;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, path::Path};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MemoryEntry {
    pub spikes: u32,
    pub blocked: bool,
    /// Skip auto-detect recording when this endpoint reappears.
    pub suppress_auto: bool,
    pub last_title: String,
    pub note: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ServerMemory {
    pub endpoints: BTreeMap<String, MemoryEntry>,
}

impl ServerMemory {
    pub fn load(workspace: &Path) -> Self {
        fs::read(workspace.join("work/packetboss-server-memory.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, workspace: &Path) -> Result<(), String> {
        let work = workspace.join("work");
        fs::create_dir_all(&work).map_err(|error| error.to_string())?;
        let file = work.join("packetboss-server-memory.json");
        let pending = work.join("packetboss-server-memory.tmp");
        let data = serde_json::to_vec_pretty(self).map_err(|error| error.to_string())?;
        fs::write(&pending, data).map_err(|error| error.to_string())?;
        fs::rename(pending, file).map_err(|error| error.to_string())
    }

    pub fn get(&self, endpoint: &str) -> Option<&MemoryEntry> {
        self.endpoints.get(endpoint)
    }

    pub fn note_spike(&mut self, endpoint: &str, title: &str) {
        let entry = self.endpoints.entry(endpoint.to_owned()).or_default();
        entry.spikes = entry.spikes.saturating_add(1);
        entry.last_title = title.to_owned();
        if entry.note.is_empty() {
            entry.note = "Reported loss in a reviewed session.".into();
        }
    }

    #[allow(dead_code)]
    pub fn set_blocked(&mut self, endpoint: &str, blocked: bool) {
        let entry = self.endpoints.entry(endpoint.to_owned()).or_default();
        entry.blocked = blocked;
        if blocked && entry.note.is_empty() {
            entry.note = "Marked or blocked as a bad server.".into();
        }
    }

    pub fn mark_bad(&mut self, endpoint: &str, note: &str) {
        let entry = self.endpoints.entry(endpoint.to_owned()).or_default();
        entry.blocked = true;
        entry.note = if note.trim().is_empty() {
            "Marked as a bad server.".into()
        } else {
            note.trim().into()
        };
    }

    pub fn set_suppress_auto(&mut self, endpoint: &str, suppress: bool) {
        let entry = self.endpoints.entry(endpoint.to_owned()).or_default();
        entry.suppress_auto = suppress;
        if suppress {
            if entry.note.is_empty() {
                entry.note = "Don't auto-record this server.".into();
            } else if !entry.note.to_ascii_lowercase().contains("auto-record") {
                entry.note = format!("{} · Don't auto-record.", entry.note);
            }
        }
    }

    pub fn forget(&mut self, endpoint: &str) {
        self.endpoints.remove(endpoint);
    }

    /// Refresh spike counts from reviewed sessions while keeping blocked/notes.
    pub fn sync_from_entries(&mut self, entries: &[Entry]) {
        let mut spikes: BTreeMap<String, (u32, String)> = BTreeMap::new();
        for entry in entries {
            let Some(endpoint) = entry.endpoint.as_deref() else {
                continue;
            };
            if entry.outcome.as_deref() != Some("spike") {
                continue;
            }
            let slot = spikes
                .entry(endpoint.to_owned())
                .or_insert((0, String::new()));
            slot.0 = slot.0.saturating_add(1);
            if slot.1.is_empty() {
                slot.1 = entry.title.clone();
            }
        }
        for (endpoint, (count, title)) in spikes {
            let entry = self.endpoints.entry(endpoint).or_default();
            entry.spikes = entry.spikes.max(count);
            if entry.last_title.is_empty() {
                entry.last_title = title;
            }
            if entry.note.is_empty() {
                entry.note = "Reported loss in a reviewed session.".into();
            }
        }
    }

    pub fn warning(&self, endpoint: &str) -> Option<String> {
        let entry = self.get(endpoint)?;
        if entry.blocked {
            return Some(format!(
                "Previously blocked or marked bad{}",
                if entry.spikes > 0 {
                    format!(
                        " · {} loss session{}",
                        entry.spikes,
                        if entry.spikes == 1 { "" } else { "s" }
                    )
                } else {
                    String::new()
                }
            ));
        }
        if entry.spikes > 0 {
            return Some(format!(
                "Watch: {} prior {} with reported loss on this endpoint",
                entry.spikes,
                if entry.spikes == 1 {
                    "session"
                } else {
                    "sessions"
                }
            ));
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembers_blocked_and_spike_history() {
        let mut memory = ServerMemory::default();
        memory.note_spike("203.0.113.10:3074", "first spike");
        memory.note_spike("203.0.113.10:3074", "second spike");
        memory.set_blocked("203.0.113.10:3074", true);
        let warning = memory.warning("203.0.113.10:3074").expect("warning");
        assert!(warning.contains("blocked") || warning.contains("marked"));
        assert!(warning.contains('2'));
        memory.forget("203.0.113.10:3074");
        assert!(memory.warning("203.0.113.10:3074").is_none());
    }

    #[test]
    fn sync_keeps_blocked_flag() {
        let mut memory = ServerMemory::default();
        memory.mark_bad("203.0.113.10:3074", "manual");
        let entries = vec![Entry {
            title: "session".into(),
            endpoint: Some("203.0.113.10:3074".into()),
            outcome: Some("spike".into()),
            ..Entry::default()
        }];
        memory.sync_from_entries(&entries);
        let entry = memory.get("203.0.113.10:3074").expect("entry");
        assert!(entry.blocked);
        assert!(entry.spikes >= 1);
        assert_eq!(entry.note, "manual");
    }

    #[test]
    fn suppress_auto_persists_note() {
        let mut memory = ServerMemory::default();
        memory.set_suppress_auto("203.0.113.10:3074", true);
        let entry = memory.get("203.0.113.10:3074").expect("entry");
        assert!(entry.suppress_auto);
        assert!(entry.note.to_ascii_lowercase().contains("auto-record"));
    }
}
