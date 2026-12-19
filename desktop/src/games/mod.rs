//! Supported-game adapters.
//!
//! To add a game: implement [`GameAdapter`], add a module, and append `&YourAdapter` to [`ALL`].
//! Detection, ports, process names, OCR capability, and quiet timing all flow from that registration.

mod arc_raiders;
mod call_of_duty;
mod counter_strike;
mod destiny2;
mod fortnite;
mod minecraft;

use crate::monitor::GameProfile;
use arc_raiders::ArcRaiders;
use call_of_duty::CallOfDuty;
use counter_strike::CounterStrike2;
use destiny2::Destiny2;
use fortnite::Fortnite;
use minecraft::{MinecraftBedrock, MinecraftJava};
use std::net::Ipv4Addr;

pub const CALL_OF_DUTY: &str = "call-of-duty";
pub const MINECRAFT_JAVA: &str = "minecraft-java";
pub const MINECRAFT_BEDROCK: &str = "minecraft-bedrock";
pub const FORTNITE: &str = "fortnite";
pub const DESTINY_2: &str = "destiny-2";
pub const ARC_RAIDERS: &str = "arc-raiders";
pub const COUNTER_STRIKE_2: &str = "counter-strike-2";

/// Everything PacketBoss needs to detect and monitor one supported game.
pub trait GameAdapter: Send + Sync {
    fn id(&self) -> &'static str;
    fn name(&self) -> &'static str;
    fn process_names(&self) -> &'static [&'static str];
    fn transport(&self) -> &'static str;
    fn local_port(&self) -> Option<u16>;
    fn remote_port(&self) -> Option<u16>;
    fn accepts_custom_port(&self) -> bool {
        self.remote_port().is_some()
    }
    fn matches_socket(
        &self,
        proto: &str,
        local_port: u16,
        remote_port: u16,
        custom_port: u16,
    ) -> bool;
    /// When true, auto-start waits until a matching process is visible.
    fn requires_running_process(&self) -> bool {
        false
    }
    fn supports_overlay_ocr(&self) -> bool {
        false
    }
    fn uses_packet_monitor(&self) -> bool {
        false
    }
    fn match_quiet_seconds(&self) -> i64 {
        60
    }
    /// How many router/PC activity renewals confirm a match (CoD needs 2).
    fn confirmation_renewals(&self) -> usize {
        1
    }
    /// Split archived sessions when the gameplay endpoint changes mid-recording.
    fn split_session_on_endpoint_change(&self) -> bool {
        false
    }
    fn ignore_endpoint(&self, _address: Ipv4Addr, _port: u16) -> bool {
        false
    }
    fn profile(&self) -> GameProfile {
        GameProfile::Game(self.id())
    }
}

/// Sole registration list. Append new adapters here only.
pub static ALL: &[&dyn GameAdapter] = &[
    &CallOfDuty,
    &MinecraftJava,
    &MinecraftBedrock,
    &Fortnite,
    &Destiny2,
    &ArcRaiders,
    &CounterStrike2,
];

pub fn adapter(id: &str) -> Option<&'static dyn GameAdapter> {
    ALL.iter().copied().find(|game| game.id() == id)
}

pub fn adapter_for(profile: GameProfile) -> Option<&'static dyn GameAdapter> {
    match profile {
        GameProfile::Game(id) => adapter(id),
        _ => None,
    }
}

pub fn identify_socket(
    proto: &str,
    local_port: u16,
    remote_port: u16,
    custom_port: u16,
) -> Option<&'static dyn GameAdapter> {
    ALL.iter()
        .copied()
        .find(|game| game.matches_socket(proto, local_port, remote_port, custom_port))
}

/// Prefer the adapter whose process names match `process_name` (disambiguating shared ports
/// such as UDP 3074 between Call of Duty and Destiny 2) before falling back to port-only match.
pub fn identify_socket_for_process(
    process_name: Option<&str>,
    proto: &str,
    local_port: u16,
    remote_port: u16,
    custom_port: u16,
) -> Option<&'static dyn GameAdapter> {
    if let Some(name) = process_name {
        if let Some(game) = ALL.iter().copied().find(|game| {
            process_belongs_to(name, *game)
                && game.matches_socket(proto, local_port, remote_port, custom_port)
        }) {
            return Some(game);
        }
    }
    identify_socket(proto, local_port, remote_port, custom_port)
}

pub fn interesting_socket(proto: &str, local_port: u16, remote_port: u16) -> bool {
    ALL.iter().any(|game| {
        game.matches_socket(
            proto,
            local_port,
            remote_port,
            game.remote_port().unwrap_or(0),
        )
    })
}

pub fn process_name_needles() -> Vec<&'static str> {
    let mut names = Vec::new();
    for game in ALL {
        for name in game.process_names() {
            if !names.contains(name) {
                names.push(*name);
            }
        }
    }
    names
}

/// True when `process_name` (e.g. `cod.exe` or `java`) belongs to this adapter.
pub fn process_belongs_to(process_name: &str, game: &dyn GameAdapter) -> bool {
    let name = process_name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(process_name)
        .trim_end_matches(".exe")
        .to_ascii_lowercase();
    game.process_names().iter().any(|needle| {
        let needle = needle.trim_end_matches(".exe").to_ascii_lowercase();
        name == needle || name.contains(&needle)
    })
}

pub fn adapters_where(pred: impl Fn(&dyn GameAdapter) -> bool) -> Vec<&'static dyn GameAdapter> {
    ALL.iter().copied().filter(|game| pred(*game)).collect()
}

#[cfg(windows)]
pub fn process_needles_where(pred: impl Fn(&dyn GameAdapter) -> bool) -> Vec<&'static str> {
    let mut names = Vec::new();
    for game in adapters_where(pred) {
        for name in game.process_names() {
            if !names.contains(name) {
                names.push(*name);
            }
        }
    }
    names
}

pub fn ignore_endpoint(address: Ipv4Addr, port: u16) -> bool {
    ALL.iter().any(|game| game.ignore_endpoint(address, port))
}

pub fn profile_options() -> Vec<GameProfile> {
    let mut options = vec![GameProfile::Automatic, GameProfile::Workspace];
    options.extend(ALL.iter().map(|game| game.profile()));
    options.push(GameProfile::CustomTcp);
    options.push(GameProfile::CustomUdp);
    options
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_identifies_all_supported_games_and_disambiguates_shared_ports() {
        assert_eq!(
            identify_socket("udp", 3074, 33791, 0).map(GameAdapter::id),
            Some(CALL_OF_DUTY)
        );
        assert_eq!(
            identify_socket("tcp", 52344, 25565, 25565).map(GameAdapter::id),
            Some(MINECRAFT_JAVA)
        );
        assert_eq!(
            identify_socket("udp", 19100, 19132, 0).map(GameAdapter::id),
            Some(MINECRAFT_BEDROCK)
        );
        assert_eq!(
            identify_socket("udp", 19100, 19133, 0).map(GameAdapter::id),
            Some(MINECRAFT_BEDROCK)
        );
        assert_eq!(
            identify_socket("udp", 55000, 9024, 0).map(GameAdapter::id),
            Some(FORTNITE)
        );
        assert_eq!(
            identify_socket("udp", 3097, 30000, 0).map(GameAdapter::id),
            Some(DESTINY_2)
        );
        assert_eq!(
            identify_socket_for_process(Some("destiny2.exe"), "udp", 3074, 30000, 0)
                .map(GameAdapter::id),
            Some(DESTINY_2)
        );
        assert_eq!(
            identify_socket_for_process(Some("cod.exe"), "udp", 3074, 30000, 0)
                .map(GameAdapter::id),
            Some(CALL_OF_DUTY)
        );
        assert_eq!(
            identify_socket("udp", 55000, 7777, 0).map(GameAdapter::id),
            Some(ARC_RAIDERS)
        );
        assert_eq!(
            identify_socket_for_process(Some("cs2.exe"), "udp", 55000, 27015, 0)
                .map(GameAdapter::id),
            Some(COUNTER_STRIKE_2)
        );
        assert_eq!(
            identify_socket_for_process(Some("destiny2.exe"), "udp", 55000, 27015, 0)
                .map(GameAdapter::id),
            Some(DESTINY_2)
        );
        assert!(identify_socket("tcp", 52344, 443, 0).is_none());
    }

    #[test]
    fn adding_games_only_requires_registry_entries() {
        let ids: Vec<_> = ALL.iter().map(|game| game.id()).collect();
        assert!(ids.contains(&CALL_OF_DUTY));
        assert!(ids.contains(&MINECRAFT_JAVA));
        assert!(ids.contains(&MINECRAFT_BEDROCK));
        assert!(ids.contains(&FORTNITE));
        assert!(ids.contains(&DESTINY_2));
        assert!(ids.contains(&ARC_RAIDERS));
        assert!(ids.contains(&COUNTER_STRIKE_2));
        assert_eq!(profile_options().len(), 2 + ALL.len() + 2);
    }
}
