use crate::monitor::{Endpoint, GameProfile, Timestamp};
use std::{
    collections::{BTreeMap, VecDeque},
    net::Ipv4Addr,
};

#[derive(Clone, Default)]
pub struct LocalDiscovery {
    pub game_processes: Vec<String>,
    pub sockets: Vec<String>,
    #[cfg(any(windows, test))]
    pub socket_owners: BTreeMap<String, u32>,
}

pub fn discover_local_game() -> Result<LocalDiscovery, String> {
    #[cfg(windows)]
    {
        return discover_windows();
    }
    #[cfg(target_os = "linux")]
    {
        let pattern = crate::games::process_name_needles().join("|");
        let script = format!(
            r#"pgrep -af '{pattern}' 2>/dev/null | head -40 | while IFS= read -r line; do pid=${{line%% *}}; name=${{line#* }}; name=${{name%% *}}; echo "PROCESS|$pid|$name"; done; ss -tunapH 2>/dev/null || true"#
        );
        return discover_unix(&script, parse_ss_socket_line);
    }
    #[cfg(target_os = "macos")]
    {
        let pattern = crate::games::process_name_needles().join("|");
        let script = format!(
            r#"pgrep -ifl '{pattern}' 2>/dev/null | head -40 | while IFS= read -r line; do pid=${{line%% *}}; name=${{line#* }}; echo "PROCESS|$pid|$name"; done; lsof -nP -iTCP -iUDP -sTCP:ESTABLISHED 2>/dev/null || true"#
        );
        return discover_unix(&script, parse_lsof_socket_line);
    }
}

/// Native process and socket tables: no PowerShell or netstat child process per poll.
#[cfg(windows)]
fn discover_windows() -> Result<LocalDiscovery, String> {
    let needles = crate::games::process_name_needles();
    let mut processes = Vec::new();
    walk_windows_processes(|pid, exe| {
        if exe_matches_needles(exe, &needles) {
            processes.push((pid, process_display_name(exe).to_owned()));
        }
        true
    })
    .ok_or("Local discovery unavailable: process snapshot failed")?;
    let sockets = windows_socket_rows()
        .map_err(|status| format!("Local discovery unavailable: socket table error {status}"))?;
    Ok(native_discovery(&processes, &sockets))
}

#[cfg(any(windows, test))]
struct NativeSocket {
    proto: &'static str,
    local: std::net::SocketAddr,
    /// `None` for UDP endpoints, which have no peer in the OS table.
    remote: Option<std::net::SocketAddr>,
    pid: u32,
}

/// Game-owned sockets are always kept; other connections only on known game ports.
#[cfg(any(windows, test))]
fn native_discovery(processes: &[(u32, String)], sockets: &[NativeSocket]) -> LocalDiscovery {
    let mut result = LocalDiscovery {
        game_processes: processes
            .iter()
            .map(|(pid, name)| format!("{pid}|{name}"))
            .collect(),
        ..LocalDiscovery::default()
    };
    for socket in sockets {
        let owned = processes.iter().any(|(pid, _)| *pid == socket.pid);
        let remote = match socket.remote {
            Some(remote)
                if owned
                    || interesting_game_port(socket.proto, socket.local.port(), remote.port()) =>
            {
                remote.to_string()
            }
            None if owned => "*".to_owned(),
            _ => continue,
        };
        let Some(line) = format_socket_line(socket.proto, &socket.local.to_string(), &remote)
        else {
            continue;
        };
        if !result.sockets.contains(&line) {
            result.sockets.push(line.clone());
        }
        result.socket_owners.insert(line, socket.pid);
    }
    result
}

/// PowerShell-style process name: the executable without `.exe`.
#[cfg(any(windows, test))]
fn process_display_name(exe: &str) -> &str {
    exe.len()
        .checked_sub(4)
        .filter(|split| exe.is_char_boundary(*split) && exe[*split..].eq_ignore_ascii_case(".exe"))
        .map_or(exe, |split| &exe[..split])
}

#[cfg(any(windows, test))]
fn exe_matches_needles(exe: &str, needles: &[&str]) -> bool {
    let name = process_display_name(exe);
    needles
        .iter()
        .any(|needle| name.eq_ignore_ascii_case(process_display_name(needle)))
}

/// IP Helper stores ports in network byte order in the low 16 bits of a DWORD.
#[cfg(any(windows, test))]
fn port_from_table(value: u32) -> u16 {
    let bytes = value.to_ne_bytes();
    u16::from_be_bytes([bytes[0], bytes[1]])
}

#[cfg(any(windows, test))]
fn ipv4_from_table(value: u32) -> Ipv4Addr {
    Ipv4Addr::from(value.to_ne_bytes())
}

/// Visits every process until `visit` returns false. `None` when the snapshot fails.
#[cfg(windows)]
fn walk_windows_processes(mut visit: impl FnMut(u32, &str) -> bool) -> Option<()> {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, GetLastError, ERROR_NO_MORE_FILES, INVALID_HANDLE_VALUE},
        System::Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
            TH32CS_SNAPPROCESS,
        },
    };

    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut result = None;
        if Process32FirstW(snapshot, &mut entry) != 0 {
            loop {
                let name = entry
                    .szExeFile
                    .split(|unit| *unit == 0)
                    .next()
                    .unwrap_or_default();
                if !visit(entry.th32ProcessID, &String::from_utf16_lossy(name)) {
                    result = Some(());
                    break;
                }
                if Process32NextW(snapshot, &mut entry) == 0 {
                    if GetLastError() == ERROR_NO_MORE_FILES {
                        result = Some(());
                    }
                    break;
                }
            }
        }
        CloseHandle(snapshot);
        result
    }
}

/// TCP and UDP sockets for IPv4 and IPv6 with owning PIDs. IPv6 tables are best effort.
#[cfg(windows)]
fn windows_socket_rows() -> Result<Vec<NativeSocket>, u32> {
    use std::{
        mem::offset_of,
        net::{Ipv6Addr, SocketAddr},
    };
    use windows_sys::Win32::{
        NetworkManagement::IpHelper::{
            GetExtendedTcpTable, GetExtendedUdpTable, MIB_TCP6ROW_OWNER_PID,
            MIB_TCP6TABLE_OWNER_PID, MIB_TCPROW_OWNER_PID, MIB_TCPTABLE_OWNER_PID,
            MIB_UDP6ROW_OWNER_PID, MIB_UDP6TABLE_OWNER_PID, MIB_UDPROW_OWNER_PID,
            MIB_UDPTABLE_OWNER_PID, TCP_TABLE_OWNER_PID_ALL, UDP_TABLE_OWNER_PID,
        },
        Networking::WinSock::{AF_INET, AF_INET6},
    };

    let tcp = |family: u16| {
        ip_helper_table(|buffer, size| unsafe {
            GetExtendedTcpTable(buffer, size, 0, family.into(), TCP_TABLE_OWNER_PID_ALL, 0)
        })
    };
    let udp = |family: u16| {
        ip_helper_table(|buffer, size| unsafe {
            GetExtendedUdpTable(buffer, size, 0, family.into(), UDP_TABLE_OWNER_PID, 0)
        })
    };

    let mut sockets = Vec::new();
    let tcp4 = tcp(AF_INET)?;
    for row in table_rows::<MIB_TCPROW_OWNER_PID>(&tcp4, offset_of!(MIB_TCPTABLE_OWNER_PID, table))
    {
        sockets.push(NativeSocket {
            proto: "tcp",
            local: SocketAddr::from((
                ipv4_from_table(row.dwLocalAddr),
                port_from_table(row.dwLocalPort),
            )),
            remote: Some(SocketAddr::from((
                ipv4_from_table(row.dwRemoteAddr),
                port_from_table(row.dwRemotePort),
            ))),
            pid: row.dwOwningPid,
        });
    }
    if let Ok(tcp6) = tcp(AF_INET6) {
        for row in
            table_rows::<MIB_TCP6ROW_OWNER_PID>(&tcp6, offset_of!(MIB_TCP6TABLE_OWNER_PID, table))
        {
            sockets.push(NativeSocket {
                proto: "tcp",
                local: SocketAddr::from((
                    Ipv6Addr::from(row.ucLocalAddr),
                    port_from_table(row.dwLocalPort),
                )),
                remote: Some(SocketAddr::from((
                    Ipv6Addr::from(row.ucRemoteAddr),
                    port_from_table(row.dwRemotePort),
                ))),
                pid: row.dwOwningPid,
            });
        }
    }
    let udp4 = udp(AF_INET)?;
    for row in table_rows::<MIB_UDPROW_OWNER_PID>(&udp4, offset_of!(MIB_UDPTABLE_OWNER_PID, table))
    {
        sockets.push(NativeSocket {
            proto: "udp",
            local: SocketAddr::from((
                ipv4_from_table(row.dwLocalAddr),
                port_from_table(row.dwLocalPort),
            )),
            remote: None,
            pid: row.dwOwningPid,
        });
    }
    if let Ok(udp6) = udp(AF_INET6) {
        for row in
            table_rows::<MIB_UDP6ROW_OWNER_PID>(&udp6, offset_of!(MIB_UDP6TABLE_OWNER_PID, table))
        {
            sockets.push(NativeSocket {
                proto: "udp",
                local: SocketAddr::from((
                    Ipv6Addr::from(row.ucLocalAddr),
                    port_from_table(row.dwLocalPort),
                )),
                remote: None,
                pid: row.dwOwningPid,
            });
        }
    }
    Ok(sockets)
}

/// Calls an IP Helper table function, growing the buffer until the table fits.
#[cfg(windows)]
fn ip_helper_table(
    mut query: impl FnMut(*mut std::ffi::c_void, *mut u32) -> u32,
) -> Result<Vec<u64>, u32> {
    use windows_sys::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, NO_ERROR};

    let mut buffer: Vec<u64> = Vec::new();
    // The table can grow between the size probe and the read; retry a few times.
    for _ in 0..4 {
        let mut size = (buffer.len() * std::mem::size_of::<u64>()) as u32;
        let pointer = if buffer.is_empty() {
            std::ptr::null_mut()
        } else {
            buffer.as_mut_ptr().cast()
        };
        match query(pointer, &mut size) {
            NO_ERROR => return Ok(buffer),
            ERROR_INSUFFICIENT_BUFFER => {
                buffer = vec![0; (size as usize).div_ceil(std::mem::size_of::<u64>()) + 1];
            }
            status => return Err(status),
        }
    }
    Err(ERROR_INSUFFICIENT_BUFFER)
}

/// Reads the rows of an IP Helper table: a `u32` count followed by `Row` entries at `offset`.
#[cfg(windows)]
fn table_rows<Row: Copy>(buffer: &[u64], offset: usize) -> Vec<Row> {
    let bytes = std::mem::size_of_val(buffer);
    if bytes < offset {
        return Vec::new();
    }
    let base = buffer.as_ptr().cast::<u8>();
    let count = unsafe { base.cast::<u32>().read() } as usize;
    let count = count.min((bytes - offset) / std::mem::size_of::<Row>());
    (0..count)
        .map(|index| unsafe { base.add(offset).cast::<Row>().add(index).read_unaligned() })
        .collect()
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn discover_unix(
    script: &str,
    parse_socket: fn(&str) -> Option<String>,
) -> Result<LocalDiscovery, String> {
    let output = std::process::Command::new("sh")
        .args(["-c", script])
        .output()
        .map_err(|error| format!("Local discovery unavailable: {error}"))?;
    let mut result = LocalDiscovery::default();
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        if let Some(value) = line.strip_prefix("PROCESS|") {
            result.game_processes.push(value.to_owned());
            continue;
        }
        if let Some(socket) = parse_socket(line) {
            if !result.sockets.iter().any(|existing| existing == &socket) {
                result.sockets.push(socket);
            }
        }
    }
    if result.game_processes.is_empty() && result.sockets.is_empty() && !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }
    Ok(result)
}

fn interesting_game_port(proto: &str, local_port: u16, remote_port: u16) -> bool {
    crate::games::interesting_socket(proto, local_port, remote_port)
}

#[cfg(target_os = "linux")]
fn parse_ss_socket_line(line: &str) -> Option<String> {
    let parts: Vec<_> = line.split_whitespace().collect();
    if parts.len() < 5 {
        return None;
    }
    let proto = parts[0].to_ascii_lowercase();
    if proto != "tcp" && proto != "udp" {
        return None;
    }
    let local = parts[4];
    let remote = parts.get(5).copied().unwrap_or("*:*");
    let local_port = local.rsplit(':').next()?.parse().ok()?;
    let remote_port = remote
        .rsplit(':')
        .next()
        .and_then(|port| port.parse().ok())
        .unwrap_or(0);
    let users = line.contains("users:(");
    if !users && !interesting_game_port(&proto, local_port, remote_port) {
        return None;
    }
    if remote == "*:*" || remote.ends_with(":*") {
        if interesting_game_port(&proto, local_port, 0) {
            return format_socket_line(&proto, local, "*");
        }
        return None;
    }
    format_socket_line(&proto, local, remote)
}

#[cfg(target_os = "macos")]
fn parse_lsof_socket_line(line: &str) -> Option<String> {
    let parts: Vec<_> = line.split_whitespace().collect();
    if parts.len() < 9 {
        return None;
    }
    let name = parts[8];
    let (proto, endpoint) = name.split_once(':').and_then(|(left, right)| {
        if left.eq_ignore_ascii_case("TCP") || left.eq_ignore_ascii_case("UDP") {
            Some((left.to_ascii_lowercase(), right))
        } else {
            None
        }
    })?;
    let (local, remote) = match endpoint.split_once("->") {
        Some((local, remote)) => (local, remote),
        None => (endpoint, "*"),
    };
    let local_port = local.rsplit(':').next()?.parse().ok()?;
    let remote_port = remote
        .rsplit(':')
        .next()
        .and_then(|port| port.parse().ok())
        .unwrap_or(0);
    let command = parts.first()?.to_ascii_lowercase();
    let game_process = crate::games::process_name_needles().iter().any(|needle| {
        let needle = needle.trim_end_matches(".exe").to_ascii_lowercase();
        command.contains(&needle)
    });
    if !game_process && !interesting_game_port(&proto, local_port, remote_port) {
        return None;
    }
    format_socket_line(&proto, local, remote)
}

fn format_socket_line(proto: &str, local: &str, remote: &str) -> Option<String> {
    Some(format!("SOCKET|{proto}|{local}|{remote}"))
}

fn parse_socket_endpoint(
    line: &str,
    profile: GameProfile,
    port: u16,
    time: Timestamp,
) -> Option<Endpoint> {
    let parts: Vec<_> = line.strip_prefix("SOCKET|")?.split('|').collect();
    if parts.len() < 3 {
        return None;
    }
    let proto = parts[0];
    let local = parts[1];
    let remote = parts[2];
    if remote == "*" || remote == "*:*" {
        return None;
    }
    let local_port = local.rsplit(':').next()?.parse().ok()?;
    let (address, remote_port) = parse_host_port(remote)?;
    let process_name = parts.get(3).copied().filter(|s| !s.is_empty());
    let game = match_game_socket(profile, port, process_name, proto, local_port, remote_port);
    if game.is_none() && !matches_profile_transport(profile, port, proto, local_port, remote_port) {
        return None;
    }
    Some(Endpoint {
        game,
        time,
        address,
        port: remote_port,
        transport: proto.into(),
        ttl: 30,
        assured: true,
        local_port: Some(local_port),
        packets: None,
        reply_packets: None,
        bytes: None,
        reply_bytes: None,
    })
}

fn parse_host_port(value: &str) -> Option<(Ipv4Addr, u16)> {
    let (host, port) = value.rsplit_once(':')?;
    let address = host.parse().ok()?;
    let port = port.parse().ok()?;
    Some((address, port))
}

fn match_game_socket(
    profile: GameProfile,
    port: u16,
    process_name: Option<&str>,
    proto: &str,
    local_port: u16,
    remote_port: u16,
) -> Option<GameProfile> {
    if profile == GameProfile::Automatic {
        return crate::games::identify_socket_for_process(
            process_name,
            proto,
            local_port,
            remote_port,
            0,
        )
        .map(|game| game.profile());
    }
    if let Some(game) = profile.adapter() {
        return game
            .matches_socket(proto, local_port, remote_port, port)
            .then_some(profile);
    }
    if matches_profile_transport(profile, port, proto, local_port, remote_port) {
        return Some(profile);
    }
    None
}

fn matches_profile_transport(
    profile: GameProfile,
    port: u16,
    proto: &str,
    local_port: u16,
    remote_port: u16,
) -> bool {
    match profile {
        GameProfile::Game(_) => profile
            .adapter()
            .is_some_and(|game| game.matches_socket(proto, local_port, remote_port, port)),
        GameProfile::CustomTcp => proto == "tcp" && remote_port == port,
        GameProfile::CustomUdp => proto == "udp" && remote_port == port,
        GameProfile::Workspace | GameProfile::Automatic => false,
    }
}

pub fn endpoints_from_local(
    discovery: &LocalDiscovery,
    profile: GameProfile,
    port: u16,
    time: Timestamp,
    packet_ticks: &mut BTreeMap<String, u64>,
) -> Vec<Endpoint> {
    let mut endpoints = discovery
        .sockets
        .iter()
        .filter_map(|line| parse_socket_endpoint(line, profile, port, time))
        .collect::<Vec<_>>();
    for endpoint in &mut endpoints {
        if endpoint
            .game
            .and_then(GameProfile::adapter)
            .is_some_and(|game| game.uses_packet_monitor())
        {
            // A persistent socket is a hint, not a count of packets transmitted.
            continue;
        }
        let tick = packet_ticks.entry(endpoint.key()).or_insert(0);
        *tick += 1;
        endpoint.packets = Some(*tick);
    }
    endpoints
}

pub fn local_game_active(discovery: &LocalDiscovery, profile: GameProfile, port: u16) -> bool {
    let socket_matches = |game: &dyn crate::games::GameAdapter| -> bool {
        discovery.sockets.iter().any(|line| {
            let Some(rest) = line.strip_prefix("SOCKET|") else {
                return false;
            };
            let parts: Vec<_> = rest.split('|').collect();
            if parts.len() < 3 {
                return false;
            }
            let proto = parts[0];
            let Ok(local_port) = parts[1]
                .rsplit(':')
                .next()
                .unwrap_or_default()
                .parse::<u16>()
            else {
                return false;
            };
            let remote_port = parts[2]
                .rsplit(':')
                .next()
                .and_then(|value| value.parse().ok())
                .unwrap_or(0);
            game.matches_socket(proto, local_port, remote_port, port)
        })
    };
    match profile {
        GameProfile::Automatic => crate::games::ALL.iter().any(|game| {
            socket_matches(*game)
                && (!game.requires_running_process() || discovery_has_process(discovery, *game))
        }),
        GameProfile::Game(_) => profile.adapter().is_some_and(|game| {
            socket_matches(game)
                && (!game.requires_running_process() || discovery_has_process(discovery, game))
        }),
        GameProfile::CustomTcp => discovery
            .sockets
            .iter()
            .any(|line| line.starts_with("SOCKET|tcp|") && line.ends_with(&format!(":{port}"))),
        GameProfile::CustomUdp => discovery
            .sockets
            .iter()
            .any(|line| line.starts_with("SOCKET|udp|") && line.ends_with(&format!(":{port}"))),
        GameProfile::Workspace => !discovery.sockets.is_empty(),
    }
}

pub fn discovery_has_process(
    discovery: &LocalDiscovery,
    game: &dyn crate::games::GameAdapter,
) -> bool {
    discovery.game_processes.iter().any(|entry| {
        let name = entry.split('|').nth(1).unwrap_or(entry.as_str());
        crate::games::process_belongs_to(name, game)
    })
}

/// Prefer the detected connection owner; never guess between multiple matching processes.
#[cfg(any(windows, test))]
pub fn frame_capture_pid(
    discovery: &LocalDiscovery,
    profile: GameProfile,
    target: Option<&Endpoint>,
) -> Option<u32> {
    if let Some(target) = target {
        let owners: std::collections::BTreeSet<_> = discovery
            .socket_owners
            .iter()
            .filter_map(|(socket, pid)| {
                let parts: Vec<_> = socket.split('|').collect();
                (parts.len() == 4
                    && parts[1] == target.transport
                    && parse_host_port(parts[3]) == Some((target.address, target.port))
                    && target.local_port.is_none_or(|port| {
                        parts[2].rsplit(':').next().and_then(|p| p.parse().ok()) == Some(port)
                    })
                    && *pid > 0)
                    .then_some(*pid)
            })
            .collect();
        if owners.len() == 1 {
            return owners.first().copied();
        }
        if !owners.is_empty() {
            return None;
        }
    }
    let profile = target.and_then(|endpoint| endpoint.game).unwrap_or(profile);
    let canonical = |name: &str| {
        name.rsplit(['/', '\\'])
            .next()
            .unwrap_or(name)
            .to_ascii_lowercase()
            .trim_end_matches(".exe")
            .to_owned()
    };
    let belongs = |name: &str, game: &dyn crate::games::GameAdapter| {
        game.process_names()
            .iter()
            .any(|needle| canonical(name) == canonical(needle))
    };
    let matches = |name: &str| match profile {
        GameProfile::Automatic => crate::games::ALL.iter().any(|game| belongs(name, *game)),
        _ => profile.adapter().is_some_and(|game| belongs(name, game)),
    };
    let candidates: std::collections::BTreeSet<_> = discovery
        .game_processes
        .iter()
        .filter_map(|entry| {
            let (pid, name) = entry.split_once('|')?;
            let pid = pid.parse::<u32>().ok()?;
            (pid > 0 && matches(name)).then_some(pid)
        })
        .collect();
    (candidates.len() == 1).then(|| *candidates.first().unwrap())
}

pub fn discovery_process_label(
    discovery: &LocalDiscovery,
    profile: GameProfile,
) -> Option<&'static str> {
    let games: Vec<&'static dyn crate::games::GameAdapter> = match profile {
        GameProfile::Automatic => {
            crate::games::adapters_where(|game| game.requires_running_process())
        }
        GameProfile::Game(_) => profile.adapter().into_iter().collect(),
        _ => return None,
    };
    games
        .into_iter()
        .find_map(|game| discovery_has_process(discovery, game).then_some(game.name()))
}

pub const QUIET_SECONDS: i64 = 60;
pub const COD_ALERT_QUIET_SECONDS: i64 = 40;

/// Coarse Call of Duty session phase for Live gating (lobby vs match vs post-match).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg(any(windows, test))]
pub enum CodSessionPhase {
    Unknown,
    Lobby,
    MatchActive,
    PostMatch,
}

#[cfg(any(windows, test))]
impl CodSessionPhase {
    #[cfg(windows)]
    pub fn api_label(self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::Lobby => "lobby",
            Self::MatchActive => "match_active",
            Self::PostMatch => "post_match",
        }
    }

    /// Lobby / post-match UI — not an active match for auto-start or MATCH ACTIVE badge.
    pub fn blocks_match_start(self) -> bool {
        matches!(self, Self::Lobby | Self::PostMatch)
    }

    /// Run OCR FPS / heavier PDH work only while we believe a match is up.
    pub fn budgets_match_collectors(self) -> bool {
        matches!(self, Self::MatchActive)
    }
}

/// How long a lobby OCR label must stick before ending a recording (brief flicker ignored).
#[cfg(any(windows, test))]
pub const COD_LOBBY_END_HOLD_SECONDS: i64 = 6;
#[cfg(any(windows, test))]
pub const COD_POSTMATCH_END_HOLD_SECONDS: i64 = 2;
#[cfg(any(windows, test))]
pub const COD_OCR_PHASE_FRESH_SECONDS: i64 = 4;

#[cfg(any(windows, test))]
pub fn classify_ocr_phase_label(label: &str) -> Option<CodSessionPhase> {
    match label {
        "Signing in" | "Searching for a match" | "Waiting for players" => {
            Some(CodSessionPhase::Lobby)
        }
        "Post-match screen" => Some(CodSessionPhase::PostMatch),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, Default)]
#[cfg(any(windows, test))]
pub struct CodPhaseEvidence {
    /// Socket / Packet Monitor / confirmed auto-session / player confirm / sustained HUD session.
    pub strong_match: bool,
    /// Fresh in-match HUD telemetry without a lobby OCR label.
    pub soft_match: bool,
    /// Recent two-way match traffic (keeps MatchActive through brief lobby OCR).
    pub recent_traffic: bool,
}

/// Tracks OCR lobby/post-match labels with hold times so brief flicker does not flip phase.
#[derive(Default)]
#[cfg(any(windows, test))]
pub struct CodPhaseTracker {
    /// (kind, first continuous sighting, last sighting)
    ocr: Option<(CodSessionPhase, Timestamp, Timestamp)>,
    label: Option<&'static str>,
}

#[cfg(any(windows, test))]
impl CodPhaseTracker {
    #[cfg(windows)]
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn observe_ocr_label(&mut self, time: Timestamp, label: &'static str) {
        let Some(kind) = classify_ocr_phase_label(label) else {
            return;
        };
        self.label = Some(label);
        self.ocr = match self.ocr {
            Some((prev, first, last))
                if prev == kind && (time - last).num_milliseconds() <= 5_000 =>
            {
                Some((kind, first, time))
            }
            _ => Some((kind, time, time)),
        };
    }

    #[cfg(windows)]
    pub fn ocr_label(&self, now: Timestamp) -> Option<&'static str> {
        self.fresh_ocr(now).and(self.label)
    }

    fn fresh_ocr(&self, now: Timestamp) -> Option<(CodSessionPhase, Timestamp, Timestamp)> {
        self.ocr.filter(|(_, _, last)| {
            (0..=COD_OCR_PHASE_FRESH_SECONDS).contains(&(now - *last).num_seconds())
        })
    }

    /// Lobby/post-match OCR held long enough to end a recording.
    pub fn held_exit_phase(&self, now: Timestamp) -> Option<(CodSessionPhase, &'static str)> {
        let (kind, first, _) = self.fresh_ocr(now)?;
        let hold = match kind {
            CodSessionPhase::PostMatch => COD_POSTMATCH_END_HOLD_SECONDS,
            CodSessionPhase::Lobby => COD_LOBBY_END_HOLD_SECONDS,
            _ => return None,
        };
        if (now - first).num_seconds() < hold {
            return None;
        }
        Some((kind, self.label?))
    }

    /// Resolve Live / collector phase from OCR + process/endpoint evidence.
    pub fn resolve(&self, now: Timestamp, evidence: CodPhaseEvidence) -> CodSessionPhase {
        if let Some((CodSessionPhase::PostMatch, first, _)) = self.fresh_ocr(now) {
            if (now - first).num_seconds() >= COD_POSTMATCH_END_HOLD_SECONDS
                || !evidence.strong_match
            {
                return CodSessionPhase::PostMatch;
            }
        }
        if evidence.strong_match {
            // Brief lobby OCR must not drop MatchActive while traffic/HUD still say match.
            if let Some((CodSessionPhase::Lobby, first, _)) = self.fresh_ocr(now) {
                if (now - first).num_seconds() >= COD_LOBBY_END_HOLD_SECONDS
                    && !evidence.recent_traffic
                {
                    return CodSessionPhase::Lobby;
                }
            }
            return CodSessionPhase::MatchActive;
        }
        // Sustained in-match HUD (ping+loss) beats lobby OCR for join-in-progress /
        // mid-match start. True pregame rarely sustains both metrics for the HUD window.
        if evidence.soft_match {
            return CodSessionPhase::MatchActive;
        }
        if let Some((kind, _, _)) = self.fresh_ocr(now) {
            return kind;
        }
        CodSessionPhase::Unknown
    }
}

#[cfg(test)]
#[test]
fn cod_phase_tracker_ignores_brief_lobby_flicker_while_match_evidence_holds() {
    let start = crate::monitor::now();
    let time = |seconds| start + chrono::Duration::seconds(seconds);
    let mut tracker = CodPhaseTracker::default();
    let strong = CodPhaseEvidence {
        strong_match: true,
        soft_match: false,
        recent_traffic: true,
    };
    assert_eq!(
        tracker.resolve(time(0), strong),
        CodSessionPhase::MatchActive
    );
    tracker.observe_ocr_label(time(1), "Searching for a match");
    // One lobby frame must not flip phase while traffic is still fresh.
    assert_eq!(
        tracker.resolve(time(2), strong),
        CodSessionPhase::MatchActive
    );
    assert!(tracker.held_exit_phase(time(2)).is_none());
    for second in 3..=8 {
        tracker.observe_ocr_label(time(second), "Searching for a match");
    }
    // Held long enough, but recent traffic still keeps MatchActive.
    assert_eq!(
        tracker.resolve(time(8), strong),
        CodSessionPhase::MatchActive
    );
    let quiet = CodPhaseEvidence {
        strong_match: true,
        soft_match: false,
        recent_traffic: false,
    };
    assert_eq!(tracker.resolve(time(8), quiet), CodSessionPhase::Lobby);
    assert_eq!(
        tracker.held_exit_phase(time(8)).map(|(phase, _)| phase),
        Some(CodSessionPhase::Lobby)
    );
}

#[cfg(test)]
#[test]
fn cod_phase_tracker_lobby_blocks_start_and_postmatch_exits_sooner() {
    let start = crate::monitor::now();
    let time = |seconds| start + chrono::Duration::seconds(seconds);
    let mut tracker = CodPhaseTracker::default();
    tracker.observe_ocr_label(time(0), "Waiting for players");
    assert!(CodSessionPhase::Lobby.blocks_match_start());
    assert!(!CodSessionPhase::Lobby.budgets_match_collectors());
    // Soft match (sustained HUD) wins so mid-match join-in is not blocked by lobby OCR.
    assert_eq!(
        tracker.resolve(
            time(1),
            CodPhaseEvidence {
                strong_match: false,
                soft_match: true,
                recent_traffic: false,
            }
        ),
        CodSessionPhase::MatchActive
    );
    // Without soft/strong evidence, lobby OCR still wins.
    assert_eq!(
        tracker.resolve(
            time(1),
            CodPhaseEvidence {
                strong_match: false,
                soft_match: false,
                recent_traffic: false,
            }
        ),
        CodSessionPhase::Lobby
    );
    tracker.observe_ocr_label(time(2), "Post-match screen");
    tracker.observe_ocr_label(time(4), "Post-match screen");
    assert_eq!(
        tracker.held_exit_phase(time(4)),
        Some((CodSessionPhase::PostMatch, "Post-match screen"))
    );
    assert_eq!(
        classify_ocr_phase_label("Signing in"),
        Some(CodSessionPhase::Lobby)
    );
    assert_eq!(classify_ocr_phase_label("PING HUD"), None);
}

#[cfg(windows)]
#[derive(Default)]
pub struct CodHud {
    since: Option<Timestamp>,
    last: Option<Timestamp>,
    suppressed: bool,
}

/// Default HUD sustain before auto-starting a recording from OCR alone.
#[cfg(windows)]
pub const COD_HUD_SUSTAIN_SECONDS: i64 = 16;
/// Faster sustain when PacketBoss launches while a match may already be running.
#[cfg(windows)]
pub const COD_HUD_JOIN_IN_SUSTAIN_SECONDS: i64 = 5;

#[cfg(windows)]
impl CodHud {
    pub fn observe(&mut self, time: Timestamp) {
        if self
            .last
            .is_none_or(|last| (time - last).num_milliseconds() > 3_000)
        {
            self.since = Some(time);
            self.suppressed = false;
        }
        self.last = Some(time);
    }

    pub fn sustained(&self, now: Timestamp) -> bool {
        self.sustained_for(now, COD_HUD_SUSTAIN_SECONDS)
    }

    pub fn sustained_for(&self, now: Timestamp, seconds: i64) -> bool {
        !self.suppressed
            && self
                .since
                .is_some_and(|time| (now - time).num_seconds() >= seconds)
            && self
                .last
                .is_some_and(|time| (now - time).num_milliseconds() <= 2_500)
    }

    pub fn suppress(&mut self) {
        self.suppressed = true;
    }
}

#[cfg(all(windows, test))]
#[test]
fn cod_hud_needs_sustained_readings_and_tolerates_brief_occlusion() {
    let start = crate::monitor::now();
    let time = |seconds| start + chrono::Duration::seconds(seconds);
    let mut hud = CodHud::default();
    for second in 0..=11 {
        hud.observe(time(second));
    }
    assert!(!hud.sustained(time(11)));
    for second in 15..=31 {
        hud.observe(time(second));
        assert_eq!(hud.sustained(time(second)), second == 31);
    }
    assert!(!hud.sustained(time(34)));
    hud.suppress();
    hud.observe(time(32));
    assert!(!hud.sustained(time(32)));
    for second in 36..=52 {
        hud.observe(time(second));
    }
    assert!(hud.sustained(time(52)));
}

#[cfg(windows)]
pub const COD_HUD_END_SECONDS: i64 = 20;

#[cfg(windows)]
#[derive(Default)]
pub struct CodMatchEnd {
    pub saw_hud: bool,
    absence: Option<(Timestamp, Timestamp)>,
}

#[cfg(windows)]
impl CodMatchEnd {
    pub fn observe_hud(&mut self, sustained: bool) {
        self.saw_hud |= sustained;
        self.absence = None;
    }

    pub fn observe_absence(&mut self, time: Timestamp) {
        if self.saw_hud {
            let start = self
                .absence
                .filter(|(_, last)| (time - *last).num_milliseconds() <= 3_000)
                .map_or(time, |(first, _)| first);
            self.absence = Some((start, time));
        }
    }

    pub fn absence_seconds(&self, now: Timestamp) -> Option<i64> {
        self.absence
            .filter(|(_, last)| (0..=3_000).contains(&(now - *last).num_milliseconds()))
            .map(|(first, last)| (last - first).num_seconds())
    }
}

#[cfg(all(windows, test))]
#[test]
fn cod_match_end_needs_continuous_foreground_frames_after_recognizing_the_hud() {
    let start = crate::monitor::now();
    let time = |seconds| start + chrono::Duration::seconds(seconds);
    let mut end = CodMatchEnd::default();
    end.observe_absence(time(0));
    assert_eq!(end.absence_seconds(time(0)), None);
    end.observe_hud(true);
    for second in 1..=9 {
        end.observe_absence(time(second));
    }
    assert_eq!(end.absence_seconds(time(9)), Some(8));
    assert_eq!(end.absence_seconds(time(14)), None);
    for second in 16..=36 {
        end.observe_absence(time(second));
    }
    assert_eq!(end.absence_seconds(time(36)), Some(COD_HUD_END_SECONDS));
    end.observe_hud(false);
    assert_eq!(end.absence_seconds(time(36)), None);
}

#[derive(Default)]
pub struct EndpointHold {
    selected: Option<Endpoint>,
    challenger: Option<(String, Timestamp)>,
}

impl EndpointHold {
    pub fn update(
        &mut self,
        time: Timestamp,
        rows: &[Endpoint],
        proposed: Option<Endpoint>,
    ) -> Option<Endpoint> {
        if let Some(current) = &mut self.selected {
            if let Some(latest) = rows
                .iter()
                .filter(|row| row.key() == current.key())
                .max_by_key(|row| row.time)
            {
                if latest.time > current.time {
                    *current = latest.clone();
                }
            }
            if (time - current.time).num_seconds() < 35 {
                self.challenger = None;
                return Some(current.clone());
            }
        }
        if let Some(next) = proposed {
            let key = next.key();
            if self.selected.is_none()
                || self
                    .challenger
                    .as_ref()
                    .is_some_and(|(candidate, first_seen)| {
                        *candidate == key && (next.time - *first_seen).num_seconds() >= 4
                    })
            {
                self.selected = Some(next);
                self.challenger = None;
            } else if self
                .challenger
                .as_ref()
                .is_none_or(|(candidate, _)| *candidate != key)
            {
                self.challenger = Some((key, next.time));
            }
        } else {
            self.challenger = None;
        }
        self.selected
            .as_ref()
            .filter(|endpoint| (time - endpoint.time).num_seconds() <= QUIET_SECONDS)
            .cloned()
    }
}

#[derive(Default)]
pub struct GameWatch {
    previous: BTreeMap<String, (Timestamp, Timestamp)>,
    counters: BTreeMap<String, (Option<u64>, Option<u64>, Option<u64>, Option<u64>)>,
    last_poll: Option<Timestamp>,
    renewals: BTreeMap<String, VecDeque<Timestamp>>,
    new_flows: BTreeMap<String, Timestamp>,
}

impl GameWatch {
    pub fn observe(&mut self, time: Timestamp, rows: &[Endpoint]) -> Vec<Endpoint> {
        if self.last_poll.is_some_and(|last| last >= time) {
            return Vec::new();
        }
        let has_baseline = self
            .last_poll
            .is_some_and(|last| (time - last).num_seconds() <= 25);
        if !has_baseline {
            self.previous.clear();
            self.new_flows.clear();
        }
        self.last_poll = Some(time);
        self.previous
            .retain(|_, (seen, _)| (time - *seen).num_seconds() <= 25);
        let mut current = BTreeMap::new();
        for endpoint in rows
            .iter()
            .filter(|row| row.time == time && !crate::games::ignore_endpoint(row.address, row.port))
        {
            let expires = time + chrono::Duration::seconds(endpoint.ttl.clamp(0, 86_400));
            current
                .entry(endpoint.key())
                .and_modify(|entry: &mut (Timestamp, Endpoint)| {
                    if expires > entry.0 {
                        *entry = (expires, endpoint.clone());
                    }
                })
                .or_insert_with(|| (expires, endpoint.clone()));
        }
        self.renewals.retain(|_, times| {
            times.retain(|seen| (time - *seen).num_seconds() <= 45);
            !times.is_empty()
        });
        self.new_flows
            .retain(|_, seen| (time - *seen).num_seconds() <= 12);
        let mut active = Vec::new();
        for (key, (expires, endpoint)) in &current {
            let Some((_, last_expiry)) = self.previous.get(key) else {
                if has_baseline {
                    self.new_flows.insert(key.clone(), time);
                }
                continue;
            };
            let counters_advanced = self.counters.get(key).is_some_and(
                |(prev_packets, prev_bytes, prev_reply_packets, prev_reply_bytes)| {
                    endpoint
                        .packets
                        .zip(*prev_packets)
                        .is_some_and(|(next, old)| next > old)
                        || endpoint
                            .bytes
                            .zip(*prev_bytes)
                            .is_some_and(|(next, old)| next > old)
                        || endpoint
                            .reply_packets
                            .zip(*prev_reply_packets)
                            .is_some_and(|(next, old)| next > old)
                        || endpoint
                            .reply_bytes
                            .zip(*prev_reply_bytes)
                            .is_some_and(|(next, old)| next > old)
                },
            );
            let strict = endpoint
                .game
                .and_then(GameProfile::adapter)
                .is_some_and(|game| game.confirmation_renewals() > 1);
            let confirmed_new = self.new_flows.remove(key).is_some() && !strict;
            // A UDP entry that only counts down can survive well beyond the match.
            let active_now = counters_advanced
                || confirmed_new
                || endpoint.transport == "tcp"
                || (*expires - *last_expiry).num_seconds() >= 2;
            if active_now {
                active.push(endpoint.clone());
            }
            let can_confirm = if strict {
                self.counters
                    .get(key)
                    .is_some_and(|(outbound, _, inbound, _)| {
                        let grew = |current: Option<u64>, previous: Option<u64>| {
                            current.zip(previous).is_some_and(|(current, previous)| {
                                current.saturating_sub(previous) >= 6
                            })
                        };
                        grew(endpoint.packets, *outbound) && grew(endpoint.reply_packets, *inbound)
                    })
            } else {
                active_now
            };
            if can_confirm {
                self.renewals
                    .entry(key.clone())
                    .or_default()
                    .push_back(time);
            } else if strict {
                self.renewals.remove(key);
            }
        }
        self.counters
            .extend(current.iter().map(|(key, (_, endpoint))| {
                (
                    key.clone(),
                    (
                        endpoint.packets,
                        endpoint.bytes,
                        endpoint.reply_packets,
                        endpoint.reply_bytes,
                    ),
                )
            }));
        self.previous.extend(
            current
                .into_iter()
                .map(|(key, (expiry, _))| (key, (time, expiry))),
        );
        active
    }

    pub fn preferred<'a>(&self, activity: &'a [Endpoint]) -> Option<&'a Endpoint> {
        let renewals_needed = |endpoint: &Endpoint| {
            endpoint
                .game
                .and_then(GameProfile::adapter)
                .map(|game| game.confirmation_renewals())
                .unwrap_or(1)
        };
        if let [endpoint] = activity {
            let needed = renewals_needed(endpoint);
            return self
                .renewals
                .get(&endpoint.key())
                .is_some_and(|times| times.len() >= needed)
                .then_some(endpoint);
        }
        let mut ranked = activity
            .iter()
            .map(|endpoint| {
                (
                    self.renewals.get(&endpoint.key()).map_or(0, VecDeque::len),
                    endpoint,
                )
            })
            .collect::<Vec<_>>();
        ranked.sort_by_key(|(count, _)| std::cmp::Reverse(*count));
        match ranked.as_slice() {
            [(first, endpoint), (next, _), ..]
                if *first >= renewals_needed(endpoint) && first > next =>
            {
                Some(endpoint)
            }
            _ => None,
        }
    }

    /// Clear observation state so the next match is detected as a fresh session.
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// Fast startup detection for games whose endpoints can be identified from one poll.
pub fn established_match_endpoint(rows: &[Endpoint]) -> Option<Endpoint> {
    let candidates: Vec<_> = rows
        .iter()
        .filter(|endpoint| {
            !endpoint.address.is_private()
                && !endpoint.address.is_loopback()
                && endpoint.port != 0
                && endpoint.game.is_some()
                && endpoint
                    .game
                    .and_then(GameProfile::adapter)
                    .is_none_or(|game| game.confirmation_renewals() <= 1)
        })
        .cloned()
        .collect();
    match candidates.as_slice() {
        [endpoint] => Some(endpoint.clone()),
        _ => None,
    }
}

pub struct AutomaticSession {
    pub endpoint: Endpoint,
    pub last_active: Timestamp,
}

impl AutomaticSession {
    pub fn follow_active_endpoint(
        &mut self,
        time: Timestamp,
        preferred: &Endpoint,
        activity: &[Endpoint],
    ) -> Option<String> {
        let previous = self.endpoint.key();
        let splits = self
            .endpoint
            .game
            .and_then(GameProfile::adapter)
            .is_some_and(|game| game.split_session_on_endpoint_change())
            && preferred
                .game
                .and_then(GameProfile::adapter)
                .is_some_and(|game| game.split_session_on_endpoint_change());
        if !splits || preferred.key() == previous {
            return None;
        }
        // Still seeing the old server means this is not a clean leave→rejoin yet.
        if activity.iter().any(|row| row.key() == previous) {
            return None;
        }
        // Old server is gone. A short settle avoids flapping on brief discovery gaps
        // while still splitting quickly when the player lands on a new match server.
        if (time - self.last_active).num_seconds() < 8 {
            return None;
        }
        self.endpoint = preferred.clone();
        self.last_active = time;
        Some(previous)
    }

    pub fn quiet(
        &mut self,
        time: Timestamp,
        activity: &[Endpoint],
        poll_rows: &[Endpoint],
    ) -> bool {
        let key = self.endpoint.key();
        let matching = |entry: &&Endpoint| entry.key() == key;
        // Same server still visible (even without counter growth) means the match is ongoing.
        let endpoint = activity
            .iter()
            .find(matching)
            .or_else(|| poll_rows.iter().find(matching));
        if let Some(endpoint) = endpoint {
            self.endpoint = endpoint.clone();
            self.last_active = time;
        }
        (time - self.last_active).num_seconds() >= QUIET_SECONDS
    }
}

/// `Some(Some(pid))` when a matching process is running, `Some(None)` when the
/// process list was read and no match was found, `None` if the snapshot failed.
#[cfg(windows)]
pub fn adapter_process_pid(
    pred: impl Fn(&dyn crate::games::GameAdapter) -> bool,
) -> Option<Option<u32>> {
    let needles = crate::games::process_needles_where(pred);
    if needles.is_empty() {
        return Some(None);
    }
    process_names_pid(&needles)
}

#[cfg(windows)]
pub fn call_of_duty_pid() -> Option<Option<u32>> {
    adapter_process_pid(|game| game.supports_overlay_ocr())
}

#[cfg(windows)]
fn process_names_pid(needles: &[&str]) -> Option<Option<u32>> {
    // The process list is sufficient here. No game process handle is needed.
    let mut found = None;
    walk_windows_processes(|pid, exe| {
        if exe_matches_needles(exe, needles) {
            found = Some(pid);
            return false;
        }
        true
    })?;
    Some(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_capture_follows_detected_game_instead_of_another_running_game() {
        let discovery = LocalDiscovery {
            game_processes: vec!["11|cod.exe".into(), "22|javaw.exe".into()],
            ..LocalDiscovery::default()
        };
        let target = parse_socket_endpoint(
            "SOCKET|tcp|192.168.1.30:52344|203.0.113.10:25565",
            GameProfile::Automatic,
            0,
            crate::monitor::now(),
        )
        .unwrap();
        assert_eq!(
            frame_capture_pid(&discovery, GameProfile::Automatic, Some(&target)),
            Some(22)
        );
        assert_eq!(
            frame_capture_pid(&discovery, GameProfile::Automatic, None),
            None
        );
        let other_edition = LocalDiscovery {
            game_processes: vec!["44|Minecraft.Windows.exe".into()],
            ..LocalDiscovery::default()
        };
        assert_eq!(
            frame_capture_pid(&other_edition, GameProfile::Automatic, Some(&target)),
            None
        );
    }

    #[test]
    fn frame_capture_prefers_socket_owner_and_rejects_ambiguous_processes() {
        let socket = "SOCKET|tcp|192.168.1.30:52344|203.0.113.10:25565";
        let mut discovery = LocalDiscovery {
            game_processes: vec!["22|javaw.exe".into(), "33|javaw.exe".into()],
            ..LocalDiscovery::default()
        };
        let target =
            parse_socket_endpoint(socket, GameProfile::Automatic, 0, crate::monitor::now())
                .unwrap();
        assert_eq!(
            frame_capture_pid(&discovery, GameProfile::Automatic, Some(&target)),
            None
        );
        discovery.socket_owners.insert(socket.into(), 33);
        assert_eq!(
            frame_capture_pid(&discovery, GameProfile::Automatic, Some(&target)),
            Some(33)
        );
        discovery.socket_owners.clear();
        assert_eq!(
            frame_capture_pid(&discovery, GameProfile::Automatic, Some(&target)),
            None
        );
    }

    #[test]
    fn discovered_socket_owner_supports_custom_profiles_without_changing_socket_format() {
        let discovery = native_discovery(
            &[(99, "othergame".into())],
            &[NativeSocket {
                proto: "tcp",
                local: "192.168.1.30:52344".parse().unwrap(),
                remote: Some("203.0.113.10:4444".parse().unwrap()),
                pid: 99,
            }],
        );
        assert_eq!(
            discovery.sockets,
            ["SOCKET|tcp|192.168.1.30:52344|203.0.113.10:4444"]
        );
        let target = parse_socket_endpoint(
            &discovery.sockets[0],
            GameProfile::CustomTcp,
            4444,
            crate::monitor::now(),
        )
        .unwrap();
        assert_eq!(
            frame_capture_pid(&discovery, GameProfile::CustomTcp, Some(&target)),
            Some(99)
        );
    }
    #[test]
    fn ip_helper_ports_and_addresses_use_network_byte_order() {
        assert_eq!(
            port_from_table(u32::from_ne_bytes([0x0c, 0x02, 0, 0])),
            3074
        );
        assert_eq!(
            port_from_table(u32::from_ne_bytes([0x63, 0xdd, 0, 0])),
            25565
        );
        assert_eq!(
            ipv4_from_table(u32::from_ne_bytes([203, 0, 113, 42])),
            Ipv4Addr::new(203, 0, 113, 42)
        );
    }

    #[test]
    fn native_process_names_match_needles_like_powershell() {
        assert_eq!(process_display_name("cod.exe"), "cod");
        assert_eq!(process_display_name("JAVAW.EXE"), "JAVAW");
        assert_eq!(
            process_display_name("Minecraft.Windows.exe"),
            "Minecraft.Windows"
        );
        assert_eq!(process_display_name("exe"), "exe");
        let needles = crate::games::process_name_needles();
        assert!(exe_matches_needles("cod.exe", &needles));
        assert!(exe_matches_needles("CS2.EXE", &needles));
        assert!(exe_matches_needles("Minecraft.Windows.exe", &needles));
        assert!(exe_matches_needles(
            "FortniteClient-Win64-Shipping.exe",
            &needles
        ));
        assert!(!exe_matches_needles("codex.exe", &needles));
        assert!(!exe_matches_needles("javascript.exe", &needles));
    }

    #[test]
    fn native_discovery_keeps_game_sockets_and_known_game_ports_only() {
        let socket = |proto, local: &str, remote: Option<&str>, pid| NativeSocket {
            proto,
            local: local.parse().unwrap(),
            remote: remote.map(|remote| remote.parse().unwrap()),
            pid,
        };
        let discovery = native_discovery(
            &[(1234, "cod".into())],
            &[
                socket("udp", "0.0.0.0:3074", None, 1234),
                socket("tcp", "192.168.1.30:50000", Some("198.51.100.7:443"), 1234),
                socket("tcp", "192.168.1.30:50000", Some("198.51.100.7:443"), 1234),
                socket("udp", "[::]:3074", None, 1234),
                socket("tcp", "192.168.1.30:52344", Some("203.0.113.10:25565"), 77),
                socket("tcp", "192.168.1.30:52345", Some("203.0.113.11:443"), 88),
                socket("udp", "0.0.0.0:3074", None, 99),
            ],
        );
        assert_eq!(discovery.game_processes, ["1234|cod"]);
        assert_eq!(
            discovery.sockets,
            [
                "SOCKET|udp|0.0.0.0:3074|*",
                "SOCKET|tcp|192.168.1.30:50000|198.51.100.7:443",
                "SOCKET|udp|[::]:3074|*",
                "SOCKET|tcp|192.168.1.30:52344|203.0.113.10:25565",
            ]
        );
        assert_eq!(discovery.socket_owners["SOCKET|udp|0.0.0.0:3074|*"], 1234);
        assert_eq!(
            discovery.socket_owners["SOCKET|tcp|192.168.1.30:52344|203.0.113.10:25565"],
            77
        );
        assert!(local_game_active(
            &discovery,
            GameProfile::Game(crate::games::CALL_OF_DUTY),
            3074
        ));
    }

    #[cfg(windows)]
    #[test]
    fn native_socket_tables_report_this_process_sockets() {
        use std::net::{SocketAddr, TcpListener, TcpStream, UdpSocket};

        let pid = std::process::id();
        let udp = UdpSocket::bind("127.0.0.1:0").unwrap();
        let udp6 = UdpSocket::bind("[::1]:0").ok();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (_server, _) = listener.accept().unwrap();
        let rows = windows_socket_rows().expect("native socket tables");
        let has = |proto: &str, local: SocketAddr, remote: Option<SocketAddr>| {
            rows.iter().any(|row| {
                row.proto == proto && row.local == local && row.remote == remote && row.pid == pid
            })
        };
        assert!(has("udp", udp.local_addr().unwrap(), None));
        if let Some(udp6) = udp6 {
            assert!(has("udp", udp6.local_addr().unwrap(), None));
        }
        assert!(has(
            "tcp",
            client.local_addr().unwrap(),
            Some(listener.local_addr().unwrap())
        ));
        assert!(rows.iter().any(|row| row.proto == "tcp"
            && row.local == listener.local_addr().unwrap()
            && row.pid == pid));
    }

    #[cfg(windows)]
    #[test]
    fn native_process_snapshot_finds_this_process() {
        let pid = std::process::id();
        let exe = std::env::current_exe().unwrap();
        let exe = exe.file_name().unwrap().to_string_lossy().into_owned();
        let mut found = None;
        walk_windows_processes(|candidate, name| {
            if candidate == pid {
                found = Some(name.to_owned());
                return false;
            }
            true
        })
        .expect("process snapshot");
        assert!(found.is_some_and(|name| name.eq_ignore_ascii_case(&exe)));
        assert_eq!(process_names_pid(&[exe.as_str()]), Some(Some(pid)));
    }

    #[cfg(windows)]
    #[test]
    fn native_discovery_attributes_live_sockets_to_their_process() {
        let pid = std::process::id();
        let udp = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let discovery = native_discovery(
            &[(pid, "packetboss-test".into())],
            &windows_socket_rows().unwrap(),
        );
        let line = format!("SOCKET|udp|{}|*", udp.local_addr().unwrap());
        assert!(discovery.sockets.contains(&line));
        assert_eq!(discovery.socket_owners.get(&line), Some(&pid));
        assert!(discover_windows().is_ok());
    }

    #[test]
    fn parses_local_tcp_socket_into_endpoint() {
        let discovery = LocalDiscovery {
            game_processes: vec!["1234|cod.exe".into()],
            sockets: vec!["SOCKET|udp|192.168.1.30:3074|203.0.113.42:3074".into()],
            ..LocalDiscovery::default()
        };
        let time = crate::monitor::now();
        let mut ticks = BTreeMap::new();
        let endpoints = endpoints_from_local(
            &discovery,
            GameProfile::Game(crate::games::CALL_OF_DUTY),
            3074,
            time,
            &mut ticks,
        );
        assert_eq!(endpoints.len(), 1);
        assert_eq!(endpoints[0].address.to_string(), "203.0.113.42");
        assert_eq!(endpoints[0].port, 3074);
    }

    #[test]
    fn established_match_endpoint_requires_a_single_public_game_flow() {
        let time = crate::monitor::now();
        let endpoint = Endpoint {
            game: Some(GameProfile::Game(crate::games::MINECRAFT_JAVA)),
            time,
            address: Ipv4Addr::new(203, 0, 113, 10),
            port: 25565,
            transport: "tcp".into(),
            ttl: 30,
            assured: true,
            local_port: Some(52344),
            packets: Some(3),
            reply_packets: None,
            bytes: None,
            reply_bytes: None,
        };
        assert_eq!(
            established_match_endpoint(std::slice::from_ref(&endpoint))
                .unwrap()
                .key(),
            "203.0.113.10:25565"
        );
        assert!(established_match_endpoint(&[endpoint.clone(), endpoint]).is_none());
    }

    #[test]
    fn minecraft_can_be_active_from_sockets_alone() {
        let discovery = LocalDiscovery {
            game_processes: Vec::new(),
            sockets: vec!["SOCKET|tcp|192.168.1.30:52344|203.0.113.10:25565".into()],
            ..LocalDiscovery::default()
        };
        assert!(local_game_active(
            &discovery,
            GameProfile::Game(crate::games::MINECRAFT_JAVA),
            25565
        ));
        assert!(!local_game_active(
            &discovery,
            GameProfile::Game(crate::games::CALL_OF_DUTY),
            3074
        ));
    }

    #[test]
    fn process_required_games_need_their_own_process() {
        let minecraft_only = LocalDiscovery {
            game_processes: vec!["4321|javaw".into()],
            sockets: vec!["SOCKET|udp|192.168.1.30:3074|203.0.113.42:33791".into()],
            ..LocalDiscovery::default()
        };
        assert!(!local_game_active(
            &minecraft_only,
            GameProfile::Game(crate::games::CALL_OF_DUTY),
            3074
        ));
        let with_cod = LocalDiscovery {
            game_processes: vec!["1111|cod.exe".into()],
            sockets: minecraft_only.sockets.clone(),
            ..LocalDiscovery::default()
        };
        assert!(local_game_active(
            &with_cod,
            GameProfile::Game(crate::games::CALL_OF_DUTY),
            3074
        ));
        assert_eq!(
            discovery_process_label(&with_cod, GameProfile::Automatic),
            Some("Call of Duty")
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn parses_ss_game_port_lines() {
        let line =
            "udp   ESTAB 0 0 192.168.1.30:3074 203.0.113.42:3074 users:((\"cod\",pid=123,fd=10))";
        assert_eq!(
            parse_ss_socket_line(line).as_deref(),
            Some("SOCKET|udp|192.168.1.30:3074|203.0.113.42:3074")
        );
    }

    #[test]
    fn call_of_duty_lobby_refreshes_need_two_sustained_two_way_packet_samples() {
        let start = crate::monitor::now();
        let mut watch = GameWatch::default();
        watch.observe(start, &[]);
        let mut row = Endpoint {
            time: start + chrono::Duration::seconds(4),
            address: "203.0.113.42".parse().unwrap(),
            port: 44998,
            game: Some(crate::monitor::GameProfile::Game(
                crate::games::CALL_OF_DUTY,
            )),
            transport: "udp".into(),
            ttl: 30,
            assured: true,
            local_port: None,
            packets: None,
            reply_packets: None,
            bytes: None,
            reply_bytes: None,
        };
        watch.observe(row.time, std::slice::from_ref(&row));
        row.time += chrono::Duration::seconds(4);
        row.ttl = 26;
        let activity = watch.observe(row.time, std::slice::from_ref(&row));
        assert!(watch.preferred(&activity).is_none());
        row.time += chrono::Duration::seconds(4);
        row.ttl = 30;
        let activity = watch.observe(row.time, std::slice::from_ref(&row));
        assert!(watch.preferred(&activity).is_none());
        row.time += chrono::Duration::seconds(4);
        for _ in 0..4 {
            row.time += chrono::Duration::seconds(4);
            let activity = watch.observe(row.time, std::slice::from_ref(&row));
            assert!(
                watch.preferred(&activity).is_none(),
                "TTL alone confirmed a match"
            );
        }
        assert!(established_match_endpoint(std::slice::from_ref(&row)).is_none());
        for (i, (sent, received)) in [(100, 100), (200, 101), (240, 140), (280, 180)]
            .into_iter()
            .enumerate()
        {
            row.time += chrono::Duration::seconds(4);
            row.packets = Some(sent);
            row.reply_packets = Some(received);
            let activity = watch.observe(row.time, std::slice::from_ref(&row));
            assert_eq!(watch.preferred(&activity).is_some(), i == 3);
        }
    }

    #[test]
    fn newly_seen_udp_flow_can_be_confirmed_on_the_next_poll() {
        let start = crate::monitor::now();
        let mut detector = GameWatch::default();
        assert!(detector.observe(start, &[]).is_empty());
        let mut row = Endpoint {
            time: start + chrono::Duration::seconds(4),
            address: "203.0.113.42".parse().unwrap(),
            port: 33791,
            game: None,
            transport: "udp".into(),
            ttl: 30,
            assured: true,
            local_port: None,
            packets: None,
            reply_packets: None,
            bytes: None,
            reply_bytes: None,
        };
        assert!(detector
            .observe(row.time, std::slice::from_ref(&row))
            .is_empty());
        row.time += chrono::Duration::seconds(4);
        row.ttl = 26;
        assert_eq!(
            detector.observe(row.time, std::slice::from_ref(&row)).len(),
            1
        );
        row.time += chrono::Duration::seconds(4);
        row.ttl = 22;
        assert!(detector
            .observe(row.time, std::slice::from_ref(&row))
            .is_empty());
    }
    #[test]
    fn router_counter_growth_is_activity_even_when_ttl_counts_down() {
        let start = crate::monitor::now();
        let mut watch = GameWatch::default();
        watch.observe(start, &[]);
        let mut row = Endpoint {
            time: start + chrono::Duration::seconds(4),
            address: "203.0.113.42".parse().unwrap(),
            port: 3074,
            game: Some(crate::monitor::GameProfile::Game(
                crate::games::CALL_OF_DUTY,
            )),
            transport: "udp".into(),
            ttl: 30,
            assured: true,
            local_port: None,
            packets: Some(10),
            reply_packets: None,
            bytes: Some(1_000),
            reply_bytes: None,
        };
        assert!(watch
            .observe(row.time, std::slice::from_ref(&row))
            .is_empty());
        row.time += chrono::Duration::seconds(4);
        row.ttl = 26;
        row.packets = Some(12);
        row.bytes = Some(1_400);
        assert_eq!(watch.observe(row.time, std::slice::from_ref(&row)).len(), 1);
    }
    #[test]
    fn udp_countdown_does_not_start_a_capture_and_quiet_ends_it() {
        let now = crate::monitor::now();
        let mut row = Endpoint {
            game: None,
            time: now,
            address: "203.0.113.42".parse().unwrap(),
            port: 3075,
            transport: "udp".into(),
            ttl: 60,
            assured: false,
            local_port: None,
            packets: None,
            reply_packets: None,
            bytes: None,
            reply_bytes: None,
        };
        let mut watch = GameWatch::default();
        assert!(watch.observe(now, &[row.clone()]).is_empty());
        row.time += chrono::Duration::seconds(8);
        row.ttl = 52;
        assert!(watch.observe(row.time, &[row.clone()]).is_empty());
        row.time += chrono::Duration::seconds(8);
        assert!(watch.observe(row.time, &[]).is_empty());
        row.time += chrono::Duration::seconds(8);
        row.ttl = 60;
        assert_eq!(watch.observe(row.time, &[row.clone()]).len(), 1);
        let mut capture = AutomaticSession {
            endpoint: row.clone(),
            last_active: row.time,
        };
        assert!(!capture.quiet(row.time + chrono::Duration::seconds(59), &[], &[]));
        assert!(capture.quiet(row.time + chrono::Duration::seconds(60), &[], &[]));
    }

    #[test]
    fn call_of_duty_keeps_recording_while_same_server_remains_visible() {
        let start = crate::monitor::now();
        let mut row = Endpoint {
            game: Some(crate::monitor::GameProfile::Game(
                crate::games::CALL_OF_DUTY,
            )),
            time: start,
            address: "203.0.113.42".parse().unwrap(),
            port: 3074,
            transport: "udp".into(),
            ttl: 30,
            assured: true,
            local_port: None,
            packets: None,
            reply_packets: None,
            bytes: None,
            reply_bytes: None,
        };
        let mut session = AutomaticSession {
            endpoint: row.clone(),
            last_active: start,
        };
        let mut alternate = row.clone();
        alternate.address = "203.0.113.43".parse().unwrap();
        let mut switching = AutomaticSession {
            endpoint: row.clone(),
            last_active: start,
        };
        // Old server still visible — do not split yet.
        let still_visible = start + chrono::Duration::seconds(12);
        assert!(switching
            .follow_active_endpoint(still_visible, &alternate, std::slice::from_ref(&row))
            .is_none());
        // Old server gone but settle window too short.
        let too_soon = start + chrono::Duration::seconds(5);
        assert!(switching
            .follow_active_endpoint(too_soon, &alternate, std::slice::from_ref(&alternate))
            .is_none());
        let after = start + chrono::Duration::seconds(10);
        assert_eq!(
            switching.follow_active_endpoint(after, &alternate, std::slice::from_ref(&alternate)),
            Some(row.key())
        );
        assert_eq!(switching.endpoint.key(), alternate.key());
        assert!(!switching.quiet(after, &[], &[]));

        // Same server still in poll_rows keeps the session alive without counter growth.
        row.time = start + chrono::Duration::seconds(40);
        row.ttl = 26;
        assert!(!session.quiet(row.time, &[], std::slice::from_ref(&row)));
        row.time = start + chrono::Duration::seconds(80);
        row.ttl = 22;
        assert!(!session.quiet(row.time, &[], std::slice::from_ref(&row)));
        assert!(!session.quiet(row.time, std::slice::from_ref(&row), &[]));

        // Endpoint gone for QUIET_SECONDS ends the session.
        let gone = row.time + chrono::Duration::seconds(QUIET_SECONDS);
        assert!(session.quiet(gone, &[], &[]));
    }

    #[test]
    fn inbound_packet_growth_counts_as_router_activity() {
        let start = crate::monitor::now();
        let mut watch = GameWatch::default();
        watch.observe(start, &[]);
        let mut row = Endpoint {
            time: start + chrono::Duration::seconds(4),
            address: "203.0.113.42".parse().unwrap(),
            port: 3074,
            game: Some(crate::monitor::GameProfile::Game(
                crate::games::CALL_OF_DUTY,
            )),
            transport: "udp".into(),
            ttl: 30,
            assured: true,
            local_port: None,
            packets: Some(10),
            reply_packets: Some(4),
            bytes: Some(1_000),
            reply_bytes: Some(900),
        };
        assert!(watch
            .observe(row.time, std::slice::from_ref(&row))
            .is_empty());
        row.time += chrono::Duration::seconds(4);
        row.ttl = 26;
        row.reply_packets = Some(7);
        assert_eq!(watch.observe(row.time, std::slice::from_ref(&row)).len(), 1);
    }

    #[test]
    fn endpoint_hold_ignores_a_short_gap_and_requires_a_challenger_on_a_later_poll() {
        let start = crate::monitor::now();
        let after = |seconds| start + chrono::Duration::seconds(seconds);
        let original = Endpoint {
            game: None,
            time: start,
            address: "203.0.113.10".parse().unwrap(),
            port: 32000,
            transport: "udp".into(),
            ttl: 30,
            assured: false,
            local_port: None,
            packets: None,
            reply_packets: None,
            bytes: None,
            reply_bytes: None,
        };
        let mut other = Endpoint {
            time: after(16),
            address: "203.0.113.20".parse().unwrap(),
            ..original.clone()
        };
        let mut hold = EndpointHold::default();
        assert_eq!(
            hold.update(start, &[], Some(original.clone()))
                .unwrap()
                .address,
            original.address
        );
        assert_eq!(
            hold.update(after(16), &[], Some(other.clone()))
                .unwrap()
                .address,
            original.address
        );
        other.time = after(36);
        assert_eq!(
            hold.update(after(36), &[], Some(other.clone()))
                .unwrap()
                .address,
            original.address
        );
        assert_eq!(
            hold.update(after(40), &[], Some(other.clone()))
                .unwrap()
                .address,
            original.address
        );
        other.time = after(44);
        assert_eq!(
            hold.update(after(44), &[], Some(other.clone()))
                .unwrap()
                .address,
            other.address
        );
    }
}
