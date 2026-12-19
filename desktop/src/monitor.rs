use chrono::{DateTime, FixedOffset, Local};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    fs::{self, File},
    io,
    net::{Ipv4Addr, SocketAddr, TcpStream},
    path::{Path, PathBuf},
    process::Command,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};

pub type Timestamp = DateTime<FixedOffset>;
pub const ROUTER_POLL_INTERVAL: Duration = Duration::from_secs(4);

pub fn now() -> Timestamp {
    Local::now().fixed_offset()
}

pub fn csv_time(time: Timestamp) -> String {
    time.format("%Y-%m-%d %H:%M:%S%.3f %:z").to_string()
}

pub fn parse_time(value: &str) -> Option<Timestamp> {
    DateTime::parse_from_rfc3339(value)
        .or_else(|_| DateTime::parse_from_str(value, "%Y-%m-%d %H:%M:%S%.f %:z"))
        .ok()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum GameProfile {
    #[default]
    Automatic,
    Workspace,
    /// Registered adapter id from [`crate::games::ALL`].
    Game(&'static str),
    CustomTcp,
    CustomUdp,
}

impl GameProfile {
    pub fn options() -> Vec<Self> {
        crate::games::profile_options()
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Automatic => "Automatic",
            Self::Workspace => "Workspace default",
            Self::Game(id) => crate::games::adapter(id)
                .map(|game| game.name())
                .unwrap_or(id),
            Self::CustomTcp => "Custom TCP",
            Self::CustomUdp => "Custom UDP",
        }
    }

    pub fn remote_port(self) -> Option<u16> {
        match self {
            Self::Game(id) => crate::games::adapter(id).and_then(|game| game.remote_port()),
            _ => None,
        }
    }

    pub fn accepts_custom_port(self) -> bool {
        match self {
            Self::Game(id) => {
                crate::games::adapter(id).is_some_and(|game| game.accepts_custom_port())
            }
            Self::CustomTcp | Self::CustomUdp => true,
            _ => false,
        }
    }

    pub fn adapter(self) -> Option<&'static dyn crate::games::GameAdapter> {
        crate::games::adapter_for(self)
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(default)]
pub struct Settings {
    #[serde(skip)]
    automatic: bool,
    #[serde(skip)]
    selected_game: Option<&'static str>,
    pub router: Ipv4Addr,
    pub isp_first_hop: Option<Ipv4Addr>,
    pub isp_upstream: Option<Ipv4Addr>,
    pub client: Ipv4Addr,
    pub ssh_user: String,
    pub ssh_port: u16,
    pub ssh_private_key: Option<PathBuf>,
    pub ssh_known_hosts: Option<PathBuf>,
    pub transport: String,
    pub local_port: Option<u16>,
    pub remote_port: Option<u16>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            automatic: false,
            selected_game: None,
            router: Ipv4Addr::new(192, 168, 50, 1),
            isp_first_hop: None,
            isp_upstream: None,
            client: Ipv4Addr::new(192, 168, 50, 23),
            ssh_user: "routeradmin".into(),
            ssh_port: 22,
            ssh_private_key: None,
            ssh_known_hosts: None,
            transport: "udp".into(),
            local_port: Some(3074),
            remote_port: None,
        }
    }
}

impl Settings {
    pub fn for_game(mut self, profile: GameProfile, port: u16) -> Self {
        self.automatic = profile == GameProfile::Automatic;
        self.selected_game = match profile {
            GameProfile::Game(id) => Some(id),
            _ => None,
        };
        match profile {
            GameProfile::Automatic => {}
            GameProfile::Workspace => self.automatic = false,
            GameProfile::Game(id) => {
                if let Some(game) = crate::games::adapter(id) {
                    self.transport = game.transport().into();
                    self.local_port = game.local_port();
                    self.remote_port = if game.accepts_custom_port() {
                        Some(port)
                    } else {
                        game.remote_port()
                    };
                }
            }
            GameProfile::CustomTcp => {
                self.transport = "tcp".into();
                self.local_port = None;
                self.remote_port = Some(port);
            }
            GameProfile::CustomUdp => {
                self.transport = "udp".into();
                self.local_port = None;
                self.remote_port = Some(port);
            }
        }
        self
    }

    pub fn write(workspace: &Path, settings: &Self) -> Result<(), String> {
        let work = workspace.join("work");
        fs::create_dir_all(&work).map_err(|error| error.to_string())?;
        let json = serde_json::to_string_pretty(settings).map_err(|error| error.to_string())?;
        fs::write(work.join("packetboss-settings.json"), json).map_err(|error| error.to_string())
    }

    pub fn read(workspace: &Path) -> Result<Self, String> {
        let work = workspace.join("work");
        match fs::read(work.join("packetboss-settings.json")) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map_err(|error| format!("Invalid monitor settings: {error}")),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                let mut settings = Self::default();
                if work.join("routeradmin_ed25519").is_file() {
                    settings.isp_first_hop = Some(Ipv4Addr::new(23, 236, 20, 1));
                    settings.isp_upstream = Some(Ipv4Addr::new(64, 19, 97, 137));
                } else if let Some(gateway) = system_gateway() {
                    settings.router = gateway;
                }
                Ok(settings)
            }
            Err(error) => Err(error.to_string()),
        }
    }
}

fn system_gateway() -> Option<Ipv4Addr> {
    #[cfg(target_os = "windows")]
    let (program, arguments) = ("route", &["PRINT", "-4"][..]);
    #[cfg(target_os = "macos")]
    let (program, arguments) = ("route", &["-n", "get", "default"][..]);
    #[cfg(target_os = "linux")]
    let (program, arguments) = ("ip", &["-4", "route", "show", "default"][..]);
    let output = quiet(program).args(arguments).output().ok()?;
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        let parts: Vec<_> = line.split_whitespace().collect();
        let candidate = match parts.as_slice() {
            ["0.0.0.0", "0.0.0.0", gateway, ..] => gateway,
            ["gateway:", gateway, ..] | ["default", "via", gateway, ..] => gateway,
            _ => continue,
        };
        if let Ok(address) = candidate.parse() {
            return Some(address);
        }
    }
    None
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Icmp,
    Tcp,
}

impl Method {
    pub fn label(self) -> &'static str {
        match self {
            Self::Icmp => "ICMP",
            Self::Tcp => "TCP",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Probe {
    pub time: Timestamp,
    pub method: Method,
    pub target: String,
    pub address: Ipv4Addr,
    pub ms: Option<f64>,
}

#[derive(Clone, Debug)]
pub struct Endpoint {
    pub game: Option<GameProfile>,
    pub time: Timestamp,
    pub address: Ipv4Addr,
    pub port: u16,
    pub transport: String,
    pub ttl: i64,
    pub assured: bool,
    pub local_port: Option<u16>,
    pub packets: Option<u64>,
    pub reply_packets: Option<u64>,
    pub bytes: Option<u64>,
    pub reply_bytes: Option<u64>,
}

impl Endpoint {
    pub fn key(&self) -> String {
        format!("{}:{}", self.address, self.port)
    }
}

#[derive(Default)]
pub struct Snapshot {
    pub endpoints: VecDeque<Endpoint>,
    pub router_status: String,
    pub router_polled: Option<Timestamp>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Event {
    pub time: Timestamp,
    pub summary: String,
    pub endpoint: Option<String>,
    #[serde(default)]
    pub severity: Severity,
    #[serde(default)]
    pub detail: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Severity {
    #[default]
    Info,
    Warning,
    High,
}

impl Severity {
    pub fn label(self) -> &'static str {
        match self {
            Self::Info => "Info",
            Self::Warning => "Warning",
            Self::High => "High",
        }
    }
}

pub struct Capture {
    pub started: Timestamp,
    pub stamp: String,
    pub snapshot: Arc<Mutex<Snapshot>>,
    pub output: PathBuf,
    pub transport: String,
    stop: Arc<AtomicBool>,
    workers: Vec<thread::JoinHandle<()>>,
}

impl Capture {
    pub fn start(
        workspace: &Path,
        settings: Settings,
        probes: &ProbeEngine,
        router_enrichment: bool,
    ) -> io::Result<Self> {
        let started = now();
        let stamp = started.format("%Y-%m-%d_%H%M%S-%3f").to_string();
        let output = workspace.join("outputs");
        fs::create_dir_all(&output)?;
        let endpoint = File::create(output.join(format!("Warzone Endpoints - {stamp}.csv")))?;
        probes.record(&output, &stamp)?;
        let snapshot = Arc::new(Mutex::new(Snapshot::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let transport = settings.transport.clone();
        let reader_snapshot = Arc::clone(&snapshot);
        let reader_stop = Arc::clone(&stop);
        let work = workspace.join("work");
        let workers = if router_enrichment {
            vec![thread::spawn(move || {
                if let Err(error) =
                    sample_router(settings, work, endpoint, &reader_snapshot, &reader_stop)
                {
                    reader_snapshot.lock().unwrap().router_status = error.to_string();
                }
            })]
        } else {
            Vec::new()
        };
        Ok(Self {
            started,
            stamp,
            snapshot,
            output,
            transport,
            stop,
            workers,
        })
    }

    pub fn record_event(&self, event: &Event) -> Result<(), Box<dyn std::error::Error>> {
        let path = self
            .output
            .join(format!("PacketBoss Events - {}.csv", self.stamp));
        let new_file = !path.exists();
        let file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)?;
        let mut writer = csv::Writer::from_writer(file);
        if new_file {
            writer.write_record(["Timestamp", "Event", "Endpoint", "Severity", "Detail"])?;
        }
        writer.write_record([
            csv_time(event.time).as_str(),
            &event.summary,
            event.endpoint.as_deref().unwrap_or(""),
            event.severity.label(),
            &event.detail,
        ])?;
        writer.flush()?;
        Ok(())
    }

    pub fn stop(mut self) {
        self.stop.store(true, Ordering::Release);
        for worker in self.workers.drain(..) {
            let _ = worker.join();
        }
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

#[derive(Clone)]
struct Target(&'static str, Ipv4Addr, Method);

type ProbeFiles = (csv::Writer<File>, csv::Writer<File>);

#[derive(Default)]
struct ProbeBuffer {
    rows: VecDeque<Probe>,
    files: Option<ProbeFiles>,
    error: Option<String>,
}

pub struct ProbeEngine {
    buffer: Arc<Mutex<ProbeBuffer>>,
    stop: Arc<AtomicBool>,
}

impl ProbeEngine {
    pub fn start(settings: Settings) -> Self {
        let buffer = Arc::new(Mutex::new(ProbeBuffer::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let worker_buffer = Arc::clone(&buffer);
        let worker_stop = Arc::clone(&stop);
        thread::spawn(move || sample_probes(settings, &worker_buffer, &worker_stop));
        Self { buffer, stop }
    }

    pub fn latest(&self) -> (Vec<Probe>, Option<String>) {
        let state = self.buffer.lock().unwrap();
        (state.rows.iter().cloned().collect(), state.error.clone())
    }

    fn record(&self, output: &Path, stamp: &str) -> io::Result<()> {
        let mut ping = csv::Writer::from_path(output.join(format!("Expanded ICMP - {stamp}.csv")))?;
        let mut tcp = csv::Writer::from_path(output.join(format!("Expanded TCP - {stamp}.csv")))?;
        ping.write_record(["Timestamp", "Target", "Address", "Status", "RoundTripMs"])?;
        tcp.write_record([
            "Timestamp",
            "Target",
            "Address",
            "Port",
            "Status",
            "ConnectMs",
        ])?;
        ping.flush()?;
        tcp.flush()?;
        let mut state = self.buffer.lock().unwrap();
        state.files = Some((ping, tcp));
        state.error = None;
        Ok(())
    }

    pub fn stop_recording(&self) {
        self.buffer.lock().unwrap().files = None;
    }
}

impl Drop for ProbeEngine {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

pub const INTERNET_PROBE_TARGETS: [(&str, Ipv4Addr); 2] = [
    ("Cloudflare", Ipv4Addr::new(1, 1, 1, 1)),
    ("Google", Ipv4Addr::new(8, 8, 8, 8)),
];

fn sample_probes(settings: Settings, buffer: &Mutex<ProbeBuffer>, stop: &AtomicBool) {
    let mut targets = vec![
        Target("Router", settings.router, Method::Icmp),
        Target("Google", Ipv4Addr::new(8, 8, 8, 8), Method::Tcp),
        Target(
            "Dallas-Psychz",
            Ipv4Addr::new(108, 181, 89, 251),
            Method::Tcp,
        ),
        Target(
            "Dallas-InnoScale",
            Ipv4Addr::new(208, 93, 20, 22),
            Method::Tcp,
        ),
    ];
    targets.splice(
        1..1,
        INTERNET_PROBE_TARGETS.map(|(name, address)| Target(name, address, Method::Icmp)),
    );
    if let Some(address) = settings.isp_first_hop {
        targets.push(Target("ISPFirstHop", address, Method::Icmp));
    }
    if let Some(address) = settings.isp_upstream {
        targets.push(Target("ISPUpstream", address, Method::Icmp));
    }
    while !stop.load(Ordering::Acquire) {
        let cycle = Instant::now();
        let time = now();
        let samples = thread::scope(|scope| {
            let tasks: Vec<_> = targets
                .iter()
                .map(|target| scope.spawn(move || measure(target, time)))
                .collect();
            tasks
                .into_iter()
                .filter_map(|task| task.join().ok())
                .collect::<Vec<_>>()
        });
        {
            let mut view = buffer.lock().unwrap();
            if let Some(files) = &mut view.files {
                if let Err(error) = write_probes(files, &samples) {
                    view.error = Some(format!("Probe archive: {error}"));
                    view.files = None;
                }
            }
            view.rows.extend(samples);
            while view.rows.len() > 640 {
                view.rows.pop_front();
            }
        }
        sleep_until(stop, cycle + Duration::from_secs(3));
    }
}

fn write_probes((ping, tcp): &mut ProbeFiles, samples: &[Probe]) -> csv::Result<()> {
    for row in samples {
        let timestamp = csv_time(row.time);
        let addr = row.address.to_string();
        let ms = row.ms.map(|ms| format!("{ms:.2}")).unwrap_or_default();
        match row.method {
            Method::Icmp => ping.write_record([
                timestamp.as_str(),
                &row.target,
                &addr,
                if row.ms.is_some() {
                    "Success"
                } else {
                    "TimedOut"
                },
                &ms,
            ])?,
            Method::Tcp => tcp.write_record([
                timestamp.as_str(),
                &row.target,
                &addr,
                "443",
                if row.ms.is_some() {
                    "Connected"
                } else {
                    "Timeout"
                },
                &ms,
            ])?,
        }
    }
    ping.flush()?;
    tcp.flush()?;
    Ok(())
}

fn measure(target: &Target, time: Timestamp) -> Probe {
    let Target(name, address, method) = *target;
    let ms = match method {
        Method::Icmp => ping(address),
        Method::Tcp => tcp_time(address, 443),
    };
    Probe {
        time,
        method,
        target: name.into(),
        address,
        ms,
    }
}

pub fn tcp_time(address: Ipv4Addr, port: u16) -> Option<f64> {
    let started = Instant::now();
    TcpStream::connect_timeout(
        &SocketAddr::from((address, port)),
        Duration::from_millis(500),
    )
    .ok()
    .map(|_| started.elapsed().as_secs_f64() * 1000.0)
}

/// OpenSSH client tools. On Windows they come from System32, never a user-writable PATH entry.
pub fn openssh(name: &str) -> std::ffi::OsString {
    #[cfg(windows)]
    {
        crate::elevation::openssh_tool(name).into_os_string()
    }
    #[cfg(not(windows))]
    {
        name.into()
    }
}

pub fn quiet(program: impl AsRef<std::ffi::OsStr>) -> Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut command = Command::new(program);
        command.creation_flags(0x08000000);
        command
    }
    #[cfg(not(windows))]
    {
        Command::new(program)
    }
}

#[cfg(windows)]
pub fn ping(address: Ipv4Addr) -> Option<f64> {
    use std::ffi::c_void;
    #[link(name = "iphlpapi")]
    extern "system" {
        fn IcmpCreateFile() -> *mut c_void;
        fn IcmpCloseHandle(handle: *mut c_void) -> i32;
        fn IcmpSendEcho(
            handle: *mut c_void,
            dest: u32,
            request: *const u8,
            size: u16,
            options: *const c_void,
            reply: *mut u64,
            reply_size: u32,
            timeout: u32,
        ) -> u32;
    }
    let mut reply = [0_u64; 32];
    // The reply begins with the IPv4 address, status and RTT as three ULONGs.
    unsafe {
        let handle = IcmpCreateFile();
        if handle.is_null() || handle as usize == usize::MAX {
            return None;
        }
        let packet = [0_u8; 12];
        let count = IcmpSendEcho(
            handle,
            u32::from_ne_bytes(address.octets()),
            packet.as_ptr(),
            packet.len() as u16,
            std::ptr::null(),
            reply.as_mut_ptr(),
            std::mem::size_of_val(&reply) as u32,
            800,
        );
        IcmpCloseHandle(handle);
        let fields = reply.as_ptr().cast::<u32>();
        (count != 0 && *fields.add(1) == 0).then(|| f64::from(*fields.add(2)))
    }
}

/// Probe a short traceroute toward a public target and return likely ISP hops.
/// First public hop after the LAN/router is `first`; the next distinct public hop is `upstream`.
pub fn suggest_isp_hops(router: Option<Ipv4Addr>) -> Result<(Ipv4Addr, Option<Ipv4Addr>), String> {
    let output = traceroute_probe().map_err(|error| error.to_string())?;
    if !output.status.success() && output.stdout.is_empty() {
        return Err(format!(
            "traceroute failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let hops = parse_traceroute_hops(&String::from_utf8_lossy(&output.stdout));
    pick_isp_hops(&hops, router).ok_or_else(|| {
        "Could not find a public hop beyond the LAN. Try again or enter ISP hops manually.".into()
    })
}

fn traceroute_probe() -> io::Result<std::process::Output> {
    #[cfg(windows)]
    {
        return quiet("tracert")
            .args(["-d", "-h", "8", "-w", "800", "1.1.1.1"])
            .output();
    }
    #[cfg(target_os = "macos")]
    {
        return quiet("traceroute")
            .env("LC_ALL", "C")
            .args(["-n", "-m", "8", "-w", "1", "1.1.1.1"])
            .output();
    }
    #[cfg(target_os = "linux")]
    {
        match quiet("traceroute")
            .env("LC_ALL", "C")
            .args(["-n", "-m", "8", "-w", "1", "1.1.1.1"])
            .output()
        {
            Ok(output) if output.status.success() || !output.stdout.is_empty() => Ok(output),
            _ => quiet("tracepath")
                .env("LC_ALL", "C")
                .args(["-n", "-m", "8", "1.1.1.1"])
                .output(),
        }
    }
}

pub fn parse_traceroute_hops(text: &str) -> Vec<Ipv4Addr> {
    let mut hops = Vec::new();
    for line in text.lines() {
        for token in line.split_whitespace() {
            let candidate = token.trim_matches(|c: char| !c.is_ascii_digit() && c != '.');
            if let Ok(address) = candidate.parse::<Ipv4Addr>() {
                if hops.last() != Some(&address) {
                    hops.push(address);
                }
                break;
            }
        }
    }
    hops
}

pub fn pick_isp_hops(
    hops: &[Ipv4Addr],
    router: Option<Ipv4Addr>,
) -> Option<(Ipv4Addr, Option<Ipv4Addr>)> {
    let public: Vec<_> = hops
        .iter()
        .copied()
        .filter(|address| {
            Some(*address) != router
                && !address.is_private()
                && !address.is_loopback()
                && !address.is_link_local()
                && !address.is_unspecified()
                && *address != Ipv4Addr::new(1, 1, 1, 1)
        })
        .collect();
    let first = *public.first()?;
    let upstream = public.iter().copied().find(|address| *address != first);
    Some((first, upstream))
}

#[cfg(not(windows))]
pub fn ping(address: Ipv4Addr) -> Option<f64> {
    #[cfg(target_os = "macos")]
    const TIMEOUT: &str = "800";
    #[cfg(target_os = "linux")]
    const TIMEOUT: &str = "1";
    let output = quiet("ping")
        .env("LC_ALL", "C")
        .args(["-n", "-c", "1", "-W", TIMEOUT])
        .arg(address.to_string())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    if text.contains("time<") {
        return Some(0.5);
    }
    text.split("time=")
        .nth(1)?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}

fn sleep_until(stop: &AtomicBool, until: Instant) {
    while !stop.load(Ordering::Acquire) {
        let remaining = until.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break;
        }
        thread::sleep(remaining.min(Duration::from_millis(150)));
    }
}

fn sample_router(
    settings: Settings,
    work: PathBuf,
    file: File,
    snapshot: &Mutex<Snapshot>,
    stop: &AtomicBool,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut writer = csv::Writer::from_writer(file);
    writer.write_record([
        "Timestamp",
        "RemoteIP",
        "RemotePort",
        "Bidirectional",
        "SessionTTL",
        "PingStatus",
        "RoundTripMs",
        "Transport",
        "Observation",
        "LocalPort",
        "OutboundPackets",
        "InboundPackets",
    ])?;
    writer.flush()?;
    while !stop.load(Ordering::Acquire) {
        let started = Instant::now();
        let time = now();
        let result = poll_router(&work, &settings, time);
        let (status, endpoints, polled) = match result {
            Ok(endpoints) => ("Router connected".into(), endpoints, Some(time)),
            Err(error) => (error, Vec::new(), None),
        };
        for endpoint in &endpoints {
            writer.write_record([
                csv_time(time),
                endpoint.address.to_string(),
                endpoint.port.to_string(),
                if endpoint.assured { "True" } else { "False" }.into(),
                endpoint.ttl.to_string(),
                "Skipped".into(),
                String::new(),
                endpoint.transport.clone(),
                if endpoint.assured {
                    "Assured"
                } else {
                    "Accelerated"
                }
                .into(),
                endpoint
                    .local_port
                    .map(|n| n.to_string())
                    .unwrap_or_default(),
                endpoint.packets.map(|n| n.to_string()).unwrap_or_default(),
                endpoint
                    .reply_packets
                    .map(|n| n.to_string())
                    .unwrap_or_default(),
            ])?;
        }
        writer.flush()?;
        {
            let mut view = snapshot.lock().unwrap();
            view.router_status = status;
            if polled.is_some() {
                view.router_polled = polled;
            }
            view.endpoints.extend(endpoints);
            while view.endpoints.len() > 512
                || view
                    .endpoints
                    .front()
                    .is_some_and(|entry| (time - entry.time).num_seconds() > 90)
            {
                view.endpoints.pop_front();
            }
        }
        sleep_until(stop, started + ROUTER_POLL_INTERVAL);
    }
    Ok(())
}

pub fn router_ssh_configured(work: &Path, settings: &Settings) -> bool {
    let key = settings
        .ssh_private_key
        .as_ref()
        .map(|path| work.join(path))
        .unwrap_or_else(|| work.join("routeradmin_ed25519"));
    let hosts = settings
        .ssh_known_hosts
        .as_ref()
        .map(|path| work.join(path))
        .unwrap_or_else(|| work.join("router_known_hosts"));
    key.is_file() && hosts.is_file()
}

/// Verifies SSH, conntrack access, and client filter on the router.
pub fn test_router_connection(work: &Path, settings: &Settings) -> Result<String, String> {
    poll_router(work, settings, now()).map(|rows| {
        if rows.is_empty() {
            format!(
                "Router SSH succeeded but no active {} flows matched {} yet. Play online or confirm the game PC IP.",
                settings.transport, settings.client
            )
        } else {
            format!(
                "Router connected. Saw {} matching flow(s) for {}.",
                rows.len(),
                settings.client
            )
        }
    })
}

pub fn poll_router(
    work: &Path,
    settings: &Settings,
    time: Timestamp,
) -> Result<Vec<Endpoint>, String> {
    let command = format!(
        "for f in /proc/net/nf_conntrack /proc/net/ip_conntrack; do if test -r \"$f\"; then grep 'src={} ' \"$f\"; exit 0; fi; done; exit 2",
        settings.client
    );
    let output = router_ssh(work, settings, &command)?;
    Ok(parse_router(&output, settings, time))
}

/// ICMP echo from the router toward a remote host (WAN-side perspective).
pub fn ping_from_router(
    work: &Path,
    settings: &Settings,
    address: Ipv4Addr,
) -> Result<Option<f64>, String> {
    let command = format!(
        "if command -v ping >/dev/null 2>&1; then ping -c 1 -W 2 {address} 2>&1; \
         elif command -v /bin/ping >/dev/null 2>&1; then /bin/ping -c 1 -W 2 {address} 2>&1; \
         else exit 127; fi"
    );
    let output = router_ssh(work, settings, &command)?;
    Ok(parse_router_ping_ms(&output))
}

fn parse_router_ping_ms(text: &str) -> Option<f64> {
    text.lines()
        .find_map(|line| line.split_once("time="))
        .and_then(|(_, rest)| {
            rest.split_whitespace()
                .next()?
                .trim_end_matches("ms")
                .parse()
                .ok()
        })
}

fn router_ssh(work: &Path, settings: &Settings, remote_command: &str) -> Result<String, String> {
    let key = settings
        .ssh_private_key
        .as_ref()
        .map(|path| work.join(path))
        .unwrap_or_else(|| work.join("routeradmin_ed25519"));
    let hosts = settings
        .ssh_known_hosts
        .as_ref()
        .map(|path| work.join(path))
        .unwrap_or_else(|| work.join("router_known_hosts"));
    if !key.is_file() || !hosts.is_file() {
        return Err("Router SSH is not configured".into());
    }
    if !matches!(settings.transport.as_str(), "udp" | "tcp")
        || settings.ssh_user.is_empty()
        || settings.ssh_port == 0
        || !settings
            .ssh_user
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Err("Invalid router transport or SSH username".into());
    }
    let output = quiet(openssh("ssh"))
        .arg("-i")
        .arg(&key)
        .arg("-p")
        .arg(settings.ssh_port.to_string())
        .args([
            "-o",
            "IdentitiesOnly=yes",
            "-o",
            "BatchMode=yes",
            "-o",
            "ConnectTimeout=3",
            "-o",
            "StrictHostKeyChecking=yes",
            "-o",
            "ServerAliveInterval=3",
            "-o",
            "ServerAliveCountMax=1",
        ])
        .arg("-o")
        .arg(format!(
            "UserKnownHostsFile=\"{}\"",
            hosts.display().to_string().replace('\\', "/")
        ))
        .arg(format!("{}@{}", settings.ssh_user, settings.router))
        .arg(remote_command)
        .output()
        .map_err(|error| format!("Router SSH unavailable: {error}"))?;
    if !output.status.success() {
        let body = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        if remote_command.contains("ping ") {
            return Ok(body);
        }
        return Err(if body.trim().is_empty() {
            "Router SSH check failed".into()
        } else {
            body.trim().into()
        });
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn parse_router(text: &str, settings: &Settings, time: Timestamp) -> Vec<Endpoint> {
    text.lines()
        .filter_map(|line| {
            let fields: Vec<_> = line.split_whitespace().collect();
            let protocol = fields
                .iter()
                .position(|part| matches!(*part, "tcp" | "udp"))?;
            let transport = fields[protocol];
            let assured = fields.contains(&"[ASSURED]");
            let accelerated = fields.iter().any(|field| {
                field
                    .strip_prefix("hwaccel=")
                    .or_else(|| field.strip_prefix("swaccel="))
                    .and_then(|value| value.parse::<u32>().ok())
                    .is_some_and(|value| value > 0)
            });
            if fields.contains(&"[UNREPLIED]")
                || !(assured || accelerated)
                || (transport == "tcp" && !fields.contains(&"ESTABLISHED"))
            {
                return None;
            }
            let field = |name| fields.iter().find_map(|part| part.strip_prefix(name));
            let client: Ipv4Addr = field("src=")?.parse().ok()?;
            let local: u16 = field("sport=")?.parse().ok()?;
            let port: u16 = field("dport=")?.parse().ok()?;
            let address = field("dst=")?.parse().ok()?;
            let workspace_match = transport == settings.transport
                && settings.local_port.is_none_or(|value| value == local)
                && settings.remote_port.is_none_or(|value| value == port);
            let game = if settings.automatic {
                crate::games::identify_socket(transport, local, port, 0).map(|game| game.profile())
            } else if let Some(id) = settings.selected_game {
                workspace_match
                    .then(|| crate::games::adapter(id).map(|game| game.profile()))
                    .flatten()
            } else {
                None
            };
            if client != settings.client || !(workspace_match || game.is_some()) {
                return None;
            }
            let mut packet_counts = fields
                .iter()
                .filter_map(|field| field.strip_prefix("packets="));
            let packets = packet_counts.next().and_then(|value| value.parse().ok());
            let reply_packets = packet_counts.next().and_then(|value| value.parse().ok());
            let mut byte_counts = fields
                .iter()
                .filter_map(|field| field.strip_prefix("bytes="));
            let bytes = byte_counts.next().and_then(|value| value.parse().ok());
            let reply_bytes = byte_counts.next().and_then(|value| value.parse().ok());
            Some(Endpoint {
                game,
                time,
                address,
                port,
                transport: transport.into(),
                ttl: fields.get(protocol + 2)?.parse().ok()?,
                assured,
                local_port: Some(local),
                packets,
                reply_packets,
                bytes,
                reply_bytes,
            })
        })
        .collect()
}

pub fn candidate(endpoints: &[Endpoint], time: Timestamp) -> Option<&Endpoint> {
    let mut grouped: BTreeMap<String, Vec<&Endpoint>> = BTreeMap::new();
    for endpoint in endpoints.iter().filter(|entry| {
        (time - entry.time).num_seconds() <= 25
            && !crate::games::ignore_endpoint(entry.address, entry.port)
    }) {
        grouped.entry(endpoint.key()).or_default().push(endpoint);
    }
    let mut ranked: Vec<_> = grouped.values().collect();
    ranked.sort_by_key(|group| std::cmp::Reverse(group.len()));
    let first = ranked.first()?;
    if first.len() < 2
        || ranked
            .get(1)
            .is_some_and(|second| second.len() == first.len())
    {
        return None;
    }
    first.iter().copied().max_by_key(|item| item.time)
}

pub fn public(probe: &Probe) -> bool {
    !matches!(
        probe.target.as_str(),
        "Router" | "ISPFirstHop" | "ISPUpstream"
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Burst {
    MultipleTargetsLost,
    RepeatedMisses,
    LatencyIncrease,
}

impl Burst {
    pub fn summary(self) -> &'static str {
        match self {
            Self::MultipleTargetsLost => "Probe-loss burst across public targets",
            Self::RepeatedMisses => "Three consecutive missed probes at a public target",
            Self::LatencyIncrease => "Sustained public-target latency increase",
        }
    }

    pub fn is_loss(self) -> bool {
        self != Self::LatencyIncrease
    }
}

pub fn detect_burst(probes: &[Probe], time: Timestamp) -> Option<Burst> {
    let recent: Vec<_> = probes
        .iter()
        .filter(|row| public(row) && (time - row.time).num_seconds() <= 10)
        .collect();
    let failed: Vec<_> = recent
        .iter()
        .copied()
        .filter(|row| row.ms.is_none())
        .collect();
    if failed.iter().any(|sample| {
        failed
            .iter()
            .filter(|other| (other.time - sample.time).num_seconds().abs() <= 3)
            .map(|other| other.address)
            .collect::<BTreeSet<_>>()
            .len()
            >= 2
    }) {
        return Some(Burst::MultipleTargetsLost);
    }
    let mut by_target: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for probe in recent {
        by_target
            .entry((probe.method.label(), &probe.target))
            .or_default()
            .push(probe);
    }
    let mut latency_increase = false;
    for mut group in by_target.into_values() {
        group.sort_by_key(|row| std::cmp::Reverse(row.time));
        if group.iter().take(3).filter(|row| row.ms.is_none()).count() == 3 {
            return Some(Burst::RepeatedMisses);
        }
        let latest = group.iter().take(3);
        let mut base: Vec<_> = probes
            .iter()
            .filter(|row| {
                row.target == group[0].target
                    && row.method == group[0].method
                    && (time - row.time).num_seconds() > 10
            })
            .filter_map(|row| row.ms)
            .collect();
        base.sort_by(f64::total_cmp);
        if base.len() >= 8
            && latest
                .filter(|row| {
                    row.ms
                        .is_some_and(|ms| ms >= (base[base.len() / 2] * 3.0).max(80.0))
                })
                .count()
                == 3
        {
            latency_increase = true;
        }
    }
    latency_increase.then_some(Burst::LatencyIncrease)
}

/// Correlate repeated failures within the public burst window. A hop can rate-limit
/// probes, so these observations are evidence about scope, never fault attribution.
pub fn correlate_burst(probes: &[Probe], time: Timestamp) -> &'static str {
    let health = |target| {
        let mut recent = probes.iter().filter(|row| {
            row.target == target
                && row.method == Method::Icmp
                && (0..=10).contains(&(time - row.time).num_seconds())
        });
        let failed = recent.clone().filter(|row| row.ms.is_none()).count() >= 2;
        (failed, recent.any(|row| row.ms.is_some()))
    };
    let (router_misses, router_replied) = health("Router");
    if router_misses {
        "Router probes also missed during the burst. Check the local link or router."
    } else if router_replied && (health("ISPFirstHop").0 || health("ISPUpstream").0) {
        "Router replies continued while ISP-hop probes also missed. An upstream issue is possible."
    } else if router_replied {
        "The router replied during the burst. The public probe evidence does not isolate the ISP or game server."
    } else {
        "There were too few router observations to localize the issue."
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_public_isp_hops_after_the_router() {
        let hops = [
            Ipv4Addr::new(192, 168, 1, 1),
            Ipv4Addr::new(10, 0, 0, 1),
            Ipv4Addr::new(23, 236, 20, 1),
            Ipv4Addr::new(64, 19, 97, 137),
            Ipv4Addr::new(1, 1, 1, 1),
        ];
        let (first, upstream) =
            pick_isp_hops(&hops, Some(Ipv4Addr::new(192, 168, 1, 1))).expect("hops");
        assert_eq!(first, Ipv4Addr::new(23, 236, 20, 1));
        assert_eq!(upstream, Some(Ipv4Addr::new(64, 19, 97, 137)));
    }

    #[test]
    fn parses_traceroute_style_lines() {
        let text = "\
  1    <1 ms    <1 ms    <1 ms  192.168.50.1
  2     4 ms     3 ms     3 ms  23.236.20.1
  3     8 ms     7 ms     8 ms  64.19.97.137
";
        assert_eq!(
            parse_traceroute_hops(text),
            vec![
                Ipv4Addr::new(192, 168, 50, 1),
                Ipv4Addr::new(23, 236, 20, 1),
                Ipv4Addr::new(64, 19, 97, 137),
            ]
        );
    }

    #[test]
    fn rolling_probes_only_write_after_a_session_attaches() -> io::Result<()> {
        let directory = std::env::temp_dir().join(format!(
            "packetboss-probes-{}-{}",
            std::process::id(),
            now().timestamp_nanos_opt().unwrap_or_default()
        ));
        fs::create_dir(&directory)?;
        let engine = ProbeEngine {
            buffer: Arc::new(Mutex::new(ProbeBuffer::default())),
            stop: Arc::new(AtomicBool::new(false)),
        };
        let sample = Probe {
            time: now(),
            method: Method::Icmp,
            target: "Router".into(),
            address: Ipv4Addr::LOCALHOST,
            ms: Some(1.0),
        };
        engine.buffer.lock().unwrap().rows.push_back(sample.clone());
        assert_eq!(engine.latest().0.len(), 1);
        assert!(fs::read_dir(&directory)?.next().is_none());
        engine.record(&directory, "test")?;
        write_probes(
            engine.buffer.lock().unwrap().files.as_mut().unwrap(),
            &[sample],
        )?;
        engine.stop_recording();
        assert!(engine.buffer.lock().unwrap().files.is_none());
        assert_eq!(engine.latest().0.len(), 1);
        let ping = directory.join("Expanded ICMP - test.csv");
        assert!(fs::read_to_string(&ping)?.contains("Router,127.0.0.1,Success,1.00"));
        fs::remove_file(ping)?;
        fs::remove_file(directory.join("Expanded TCP - test.csv"))?;
        fs::remove_dir(directory)
    }
    #[test]
    fn prefixed_accelerated_rows_work_without_assured_but_unreplied_rows_do_not() {
        let rows = "ipv4 2 udp 17 23 src=192.168.50.23 dst=203.0.113.42 sport=3074 dport=33771 packets=42 bytes=4096 src=203.0.113.42 dst=192.0.2.4 sport=33771 dport=3074 packets=19 bytes=1200 swaccel=2 hwaccel=2\n\
                    ipv4 2 udp 17 23 src=192.168.50.23 dst=203.0.113.43 sport=3074 dport=33771 [UNREPLIED] hwaccel=2\n\
                    ipv4 2 udp 17 23 src=192.168.50.23 dst=203.0.113.44 sport=3074 dport=33771 swaccel=0 hwaccel=0";
        let parsed = parse_router(rows, &Settings::default(), now());
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].ttl, 23);
        assert_eq!(
            (parsed[0].local_port, parsed[0].reply_packets),
            (Some(3074), Some(19))
        );
        assert_eq!(parsed[0].key(), "203.0.113.42:33771");
        assert!(!parsed[0].assured);
        assert_eq!((parsed[0].packets, parsed[0].bytes), (Some(42), Some(4096)));
        assert_eq!(parsed[0].reply_bytes, Some(1200));
    }
    #[test]
    fn java_filters_remote_tcp_port_and_measures_it() {
        let settings =
            Settings::default().for_game(GameProfile::Game(crate::games::MINECRAFT_JAVA), 25565);
        let rows = "tcp 6 120 ESTABLISHED src=192.168.50.23 dst=203.0.113.42 sport=49200 dport=25565 [ASSURED]\n\
                    tcp 6 120 TIME_WAIT src=192.168.50.23 dst=203.0.113.45 sport=49201 dport=25565 [ASSURED]\n\
                    udp 17 80 src=192.168.50.23 dst=203.0.113.43 sport=3074 dport=25565 [ASSURED]\n\
                    tcp 6 120 ESTABLISHED src=192.168.50.23 dst=203.0.113.44 sport=49200 dport=25566 [ASSURED]";
        let observations = parse_router(rows, &settings, now());
        assert_eq!(observations.len(), 1);
        assert_eq!(observations[0].key(), "203.0.113.42:25565");
        let listener = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        assert!(tcp_time(Ipv4Addr::LOCALHOST, listener.local_addr().unwrap().port()).is_some());
        let bedrock =
            Settings::default().for_game(GameProfile::Game(crate::games::MINECRAFT_BEDROCK), 19132);
        assert_eq!(bedrock.transport, "udp");
        assert_eq!(bedrock.remote_port, Some(19132));
        assert_eq!(bedrock.local_port, None);
    }
    #[test]
    fn automatic_matches_known_games_and_the_workspace_rule_in_one_poll() {
        let settings = Settings {
            local_port: Some(30000),
            ..Settings::default()
        };
        let settings = settings.for_game(GameProfile::Automatic, 25565);
        let rows = [
            "tcp 6 120 ESTABLISHED src=192.168.50.23 dst=203.0.113.41 sport=49200 dport=25565 [ASSURED]",
            "udp 17 50 src=192.168.50.23 dst=203.0.113.42 sport=49201 dport=19132 [ASSURED]",
            "udp 17 50 src=192.168.50.23 dst=203.0.113.43 sport=3074 dport=33791 [ASSURED]",
            "udp 17 50 src=192.168.50.23 dst=203.0.113.44 sport=30000 dport=33791 [ASSURED]",
            "tcp 6 120 ESTABLISHED src=192.168.50.23 dst=203.0.113.45 sport=49200 dport=443 [ASSURED]",
        ].join("\n");
        let matches: Vec<_> = parse_router(&rows, &settings, now())
            .into_iter()
            .map(|endpoint| endpoint.game)
            .collect();
        assert_eq!(
            matches,
            [
                Some(GameProfile::Game(crate::games::MINECRAFT_JAVA)),
                Some(GameProfile::Game(crate::games::MINECRAFT_BEDROCK)),
                Some(GameProfile::Game(crate::games::CALL_OF_DUTY)),
                None
            ]
        );
    }

    #[test]
    fn router_filters_client_and_port() {
        let data =
            "udp 17 100 src=192.168.50.23 dst=203.0.113.42 sport=3074 dport=33791 [ASSURED]\n\
                    udp 17 100 src=192.168.50.24 dst=203.0.113.43 sport=3074 dport=33792 [ASSURED]";
        let entries = parse_router(data, &Settings::default(), now());
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].key(), "203.0.113.42:33791");
    }

    #[test]
    fn router_ping_output_parsing() {
        assert_eq!(
            parse_router_ping_ms(
                "64 bytes from 203.0.113.42: seq=0 ttl=54 time=12.3 ms\n1 packets transmitted, 1 received"
            ),
            Some(12.3)
        );
        assert_eq!(parse_router_ping_ms("no reply"), None);
    }

    #[test]
    fn loss_threshold_requires_distinct_destinations() {
        let time = now();
        let first = Probe {
            time,
            method: Method::Icmp,
            target: "Google".into(),
            address: Ipv4Addr::new(8, 8, 8, 8),
            ms: None,
        };
        let second = Probe {
            time,
            method: Method::Tcp,
            ..first.clone()
        };
        assert_eq!(detect_burst(&[first.clone(), second], time), None);
        let distinct = Probe {
            time,
            method: Method::Icmp,
            target: "Cloudflare".into(),
            address: Ipv4Addr::new(1, 1, 1, 1),
            ms: None,
        };
        assert!(detect_burst(&[first, distinct], time).is_some());
    }
}
