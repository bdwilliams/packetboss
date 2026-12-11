#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod alerts;
mod archive;
#[cfg(windows)]
mod cod_overlay;
mod dashboard_ui;
mod glance;
#[cfg(not(feature = "web-ui"))]
mod live_session_ui;
mod web_ui;
#[cfg(windows)]
mod firewall;
mod map;
mod memory;
mod monitor;
#[cfg(windows)]
mod packet_monitor;
mod server;
mod router_wizard;
mod session;
#[cfg(windows)]
mod startup;
#[cfg(windows)]
mod window_placement;

use archive::Entry;
use eframe::egui::{
    self, pos2, vec2, Align2, Color32, FontId, Frame, RichText, Sense, Stroke, StrokeKind,
};
use monitor::{
    Burst, Capture, Endpoint, Event, GameProfile, Method, Probe, ProbeEngine, Severity, Timestamp,
};
use server::{LatencyTarget, ProbeMethod};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    fs::{self, File, OpenOptions, TryLockError},
    io,
    net::Ipv4Addr,
    path::{Path, PathBuf},
    sync::mpsc,
    time::{Duration, Instant},
};

const BACKGROUND: Color32 = Color32::from_rgb(10, 19, 32);
const PANEL: Color32 = Color32::from_rgb(15, 27, 43);
const BORDER: Color32 = Color32::from_rgb(58, 79, 105);
const INK: Color32 = Color32::from_rgb(240, 246, 252);
const MUTED: Color32 = Color32::from_rgb(173, 193, 216);
const MINT: Color32 = Color32::from_rgb(101, 243, 176);
const BLUE: Color32 = Color32::from_rgb(112, 172, 237);
const TEAL: Color32 = Color32::from_rgb(84, 222, 212);
const ROUTER_BLUE: Color32 = Color32::from_rgb(154, 181, 201);
const AMBER: Color32 = Color32::from_rgb(255, 183, 76);
const RED: Color32 = Color32::from_rgb(255, 124, 130);
const APP_ICON: &[u8] = include_bytes!("../assets/packetboss.png");

fn main() -> eframe::Result {
    #[cfg(windows)]
    if let Some(code) = firewall::helper(&std::env::args().skip(1).collect::<Vec<_>>()) {
        std::process::exit(code);
    }
    #[cfg(windows)]
    if let Some(code) = packet_monitor::helper(&std::env::args().skip(1).collect::<Vec<_>>()) {
        std::process::exit(code);
    }
    #[cfg(windows)]
    let Some(mut windows_instance) = claim_windows_instance(r"Local\PacketBoss.Desktop")
        .map_err(|error| eframe::Error::AppCreation(Box::new(error)))?
    else {
        return Ok(());
    };
    #[cfg(windows)]
    if !packet_monitor::elevated()
        && !std::env::args_os().any(|arg| arg == "--admin-launch")
        && preference_enabled(archive::workspace().ok().as_deref(), "launch-admin")
    {
        // Release the guard before Windows starts the elevated copy.
        drop(windows_instance);
        if startup::request_admin().is_ok() {
            return Ok(());
        }
        let Some(instance) = claim_windows_instance(r"Local\PacketBoss.Desktop")
            .map_err(|error| eframe::Error::AppCreation(Box::new(error)))?
        else {
            return Ok(());
        };
        windows_instance = instance;
    }
    #[cfg(windows)]
    let _windows_instance = windows_instance;
    let lock_dir = dirs::data_local_dir()
        .ok_or_else(|| {
            eframe::Error::AppCreation(Box::new(io::Error::other("No local app data directory")))
        })?
        .join("PacketBoss");
    let Some(_instance_lock) =
        claim_instance(&lock_dir).map_err(|error| eframe::Error::AppCreation(Box::new(error)))?
    else {
        return Ok(());
    };
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(concat!("PacketBoss v", env!("CARGO_PKG_VERSION")))
        .with_inner_size([1240.0, 820.0])
        .with_minimize_button(true)
        .with_min_inner_size([620.0, 540.0]);
    if let Ok(icon) = eframe::icon_data::from_png_bytes(APP_ICON) {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        vsync: true,
        ..Default::default()
    };
    eframe::run_native(
        "PacketBoss",
        options,
        Box::new(|context| {
            #[cfg(windows)]
            window_placement::place_on_secondary(context);
            Ok(Box::new(Dashboard::new(&context.egui_ctx)))
        }),
    )
}

#[cfg(windows)]
fn claim_windows_instance(name: &str) -> io::Result<Option<std::os::windows::io::OwnedHandle>> {
    use std::os::windows::io::{FromRawHandle, OwnedHandle};
    use windows_sys::Win32::{
        Foundation::{GetLastError, ERROR_ALREADY_EXISTS},
        System::Threading::CreateMutexW,
    };

    let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
    // Existence of the kernel object is the guard. Holding a handle keeps it alive.
    unsafe {
        let handle = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        let code = GetLastError();
        if handle.is_null() {
            return Err(io::Error::from_raw_os_error(code as i32));
        }
        let handle = OwnedHandle::from_raw_handle(handle.cast());
        Ok((code != ERROR_ALREADY_EXISTS).then_some(handle))
    }
}

#[cfg(all(windows, test))]
#[test]
fn windows_instance_is_exclusive_until_last_handle_closes() -> io::Result<()> {
    let name = format!(r"Local\PacketBoss.LockTest.{}", std::process::id());
    let first = claim_windows_instance(&name)?.expect("first launch should succeed");
    assert!(claim_windows_instance(&name)?.is_none());
    drop(first);
    assert!(claim_windows_instance(&name)?.is_some());
    Ok(())
}

fn claim_instance(directory: &Path) -> io::Result<Option<File>> {
    fs::create_dir_all(directory)?;
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(directory.join("instance.lock"))?;
    match lock.try_lock() {
        Ok(()) => Ok(Some(lock)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

#[cfg(test)]
#[test]
fn instance_lock_prevents_a_second_claim_and_releases_on_close() -> io::Result<()> {
    let directory = std::env::temp_dir().join(format!(
        "packetboss-lock-test-{}-{}",
        std::process::id(),
        monitor::now().timestamp_nanos_opt().unwrap_or_default()
    ));
    let first = claim_instance(&directory)?.expect("first launch should succeed");
    assert!(claim_instance(&directory)?.is_none());
    drop(first);
    let next =
        claim_instance(&directory)?.expect("launch should succeed after the first app closes");
    drop(next);
    fs::remove_file(directory.join("instance.lock"))?;
    fs::remove_dir(directory)
}

#[derive(PartialEq, Eq)]
enum View {
    Live,
    History,
    Map,
    Events,
    Settings,
}

type SaveResult = Result<(Entry, Option<String>), String>;
type RouterPoll = (GameProfile, u16, Timestamp, Result<Vec<Endpoint>, String>);

#[derive(Clone, Copy)]
struct ServerProbeSample {
    target: LatencyTarget,
    ms: Option<f64>,
    time: Timestamp,
    method: ProbeMethod,
}

struct Dashboard {
    #[allow(dead_code)]
    icon: Option<egui::TextureHandle>,
    workspace: Option<PathBuf>,
    settings: Option<monitor::Settings>,
    probe_engine: Option<ProbeEngine>,
    game_profile: GameProfile,
    game_port: u16,
    capture: Option<Capture>,
    external: Option<String>,
    saving: Option<mpsc::Receiver<SaveResult>>,
    close_after_save: bool,
    probes: Vec<Probe>,
    endpoints: Vec<Endpoint>,
    candidate: Option<Endpoint>,
    endpoint_override: Option<Endpoint>,
    #[cfg(windows)]
    packet_monitor_request:
        Option<mpsc::Receiver<(String, io::Result<(packet_monitor::Flow, Option<packet_monitor::UdpRttEstimate>)>)>>,
    #[cfg(windows)]
    packet_monitor_status: String,
    #[cfg(windows)]
    last_idle_packet_check: Option<Instant>,
    #[cfg(windows)]
    full_packet_capture_enabled: bool,
    #[cfg(windows)]
    full_packet_capture: Option<packet_monitor::MatchCapture>,
    #[cfg(windows)]
    packet_monitor_elevated: bool,
    #[cfg(windows)]
    launch_admin: bool,
    session_candidates: BTreeSet<String>,
    auto_detect: bool,
    router_enrichment: bool,
    router_wizard: router_wizard::RouterWizard,
    path_router: String,
    path_isp_first: String,
    path_isp_upstream: String,
    path_test_request: Option<mpsc::Receiver<String>>,
    path_test_status: String,
    auto_poll: Option<mpsc::Receiver<RouterPoll>>,
    last_auto_poll: Instant,
    last_router_observation: Option<Timestamp>,
    last_pc_observation: Option<Timestamp>,
    pc_flow_ticks: BTreeMap<String, u64>,
    pc_detection_status: String,
    pc_game_streak: u8,
    local_discovery: session::LocalDiscovery,
    local_discovery_status: String,
    local_discovery_request: Option<mpsc::Receiver<Result<session::LocalDiscovery, String>>>,
    last_local_discovery: Instant,
    watch: session::GameWatch,
    endpoint_hold: session::EndpointHold,
    auto_session: Option<session::AutomaticSession>,
    #[cfg(windows)]
    cod_running: Option<bool>,
    #[cfg(windows)]
    last_cod_check: Option<Instant>,
    #[cfg(windows)]
    cod_ocr_enabled: bool,
    #[cfg(windows)]
    start_with_windows: io::Result<bool>,
    #[cfg(windows)]
    cod_ocr_worker: Option<cod_overlay::Worker>,
    #[cfg(windows)]
    cod_ocr_latest: cod_overlay::Latest,
    #[cfg(windows)]
    cod_ocr_counts: [usize; 3],
    #[cfg(windows)]
    cod_ocr_loss: Option<Timestamp>,
    #[cfg(windows)]
    cod_ocr_status: String,
    #[cfg(windows)]
    cod_ocr_failed: bool,
    #[cfg(windows)]
    cod_ocr_phase: Option<(Timestamp, &'static str)>,
    auto_suppressed: Option<String>,
    manual_cod_match: bool,
    cod_hud_session: bool,
    #[cfg(windows)]
    cod_hud: session::CodHud,
    #[cfg(windows)]
    cod_match_end: session::CodMatchEnd,
    #[cfg(windows)]
    cod_ended_label: Option<&'static str>,
    events: Vec<Event>,
    notes: VecDeque<Event>,
    active_burst: Option<Burst>,
    event_filter: Option<Severity>,
    desktop_alerts: bool,
    pending_attention: bool,
    audio_alerts: bool,
    audio_gate: alerts::AudioGate,
    router_status: String,
    router_online: Option<bool>,
    router_last_verified: Option<Timestamp>,
    router_live_verified: Option<Timestamp>,
    message: String,
    last_refresh: Instant,
    view: View,
    pin: bool,
    pin_pending: bool,
    #[cfg_attr(feature = "web-ui", allow(dead_code))]
    reported: f32,
    clear: bool,
    show_transport: Method,
    entries: Vec<Entry>,
    stamps: Vec<String>,
    query: String,
    selected_entry: Option<usize>,
    history_endpoint: Option<String>,
    selected_capture: Option<String>,
    history_probe: Vec<Probe>,
    selected_server: Option<String>,
    #[cfg(windows)]
    firewall_result: Option<mpsc::Receiver<Result<(), String>>>,
    server_ping: Option<(LatencyTarget, Option<f64>, Timestamp, ProbeMethod)>,
    server_probe_history: VecDeque<ServerProbeSample>,
    ping_request: Option<mpsc::Receiver<(LatencyTarget, Option<f64>, Timestamp, ProbeMethod)>>,
    router_server_ping: Option<(Ipv4Addr, Option<f64>, Timestamp)>,
    router_ping_request: Option<mpsc::Receiver<(Ipv4Addr, Option<f64>, Timestamp)>>,
    last_router_server_ping: Instant,
    #[cfg(windows)]
    udp_flow_rtt: Option<(Timestamp, f64, usize)>,
    #[cfg(windows)]
    udp_rtt_sampler: Option<packet_monitor::UdpRttSampler>,
    #[cfg(windows)]
    udp_rtt_status: String,
    location_request: Option<mpsc::Receiver<(Ipv4Addr, Result<server::Location, String>)>>,
    locations: BTreeMap<Ipv4Addr, server::Location>,
    hostnames: BTreeMap<Ipv4Addr, String>,
    no_hostname: BTreeSet<Ipv4Addr>,
    hostname_request: Option<mpsc::Receiver<(Ipv4Addr, Option<String>)>>,
    auto_locate: bool,
    glance_mode: bool,
    glance_density: glance::GlanceDensity,
    live_session_details: bool,
    #[cfg(feature = "web-ui")]
    web_live: web_ui::LiveWebHost,
    spike_banner: Option<(Timestamp, String, Severity)>,
    location_attempts: BTreeSet<Ipv4Addr>,
    server_message: String,
    observed_since: BTreeMap<String, (Timestamp, Timestamp)>,
    map_period: map::Period,
    #[cfg_attr(feature = "web-ui", allow(dead_code))]
    map_heat: bool,
    live_map_all: bool,
    live_map_points: Vec<map::Point>,
    #[cfg_attr(feature = "web-ui", allow(dead_code))]
    map_camera: map::Camera,
    #[cfg_attr(feature = "web-ui", allow(dead_code))]
    map_selected: Option<String>,
    map_lookup: Option<mpsc::Receiver<Vec<(Ipv4Addr, server::Location)>>>,
    map_message: String,
    server_memory: memory::ServerMemory,
    memory_warned: BTreeSet<String>,
    #[cfg(windows)]
    firewall_pending: Option<(firewall::Action, String)>,
    started_at: Instant,
    startup_match_checked: bool,
    pending_restart: Option<Endpoint>,
}

impl Dashboard {
    fn new(ctx: &egui::Context) -> Self {
        dashboard_ui::install_counter_font(ctx);
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = BACKGROUND;
        visuals.window_fill = PANEL;
        visuals.override_text_color = Some(INK);
        visuals.widgets.inactive.bg_fill = Color32::from_rgb(30, 47, 67);
        visuals.widgets.hovered.bg_fill = Color32::from_rgb(38, 61, 81);
        visuals.selection.bg_fill = Color32::from_rgb(28, 65, 69);
        ctx.set_visuals(visuals);
        let (workspace, settings, message) = match archive::workspace() {
            Ok(path) => match monitor::Settings::read(&path) {
                Ok(settings) => (Some(path), Some(settings), String::new()),
                Err(error) => (Some(path), None, error),
            },
            Err(error) => (None, None, error),
        };
        let locations = workspace
            .as_deref()
            .map(server::load_locations)
            .unwrap_or_default();
        let hostnames = workspace
            .as_deref()
            .map(server::load_hostnames)
            .unwrap_or_default();
        let server_memory = workspace
            .as_deref()
            .map(memory::ServerMemory::load)
            .unwrap_or_default();
        let auto_locate = preference_enabled(workspace.as_deref(), "auto-locate");
        let router_last_verified = workspace
            .as_ref()
            .and_then(|root| {
                fs::read_to_string(root.join("work/packetboss-router-verified.txt")).ok()
            })
            .and_then(|text| text.trim().parse().ok());
        let probe_engine = settings.clone().map(ProbeEngine::start);
        let path_router = settings
            .as_ref()
            .map(|value| value.router.to_string())
            .unwrap_or_default();
        let path_isp_first = settings
            .as_ref()
            .and_then(|value| value.isp_first_hop)
            .map(|address| address.to_string())
            .unwrap_or_default();
        let path_isp_upstream = settings
            .as_ref()
            .and_then(|value| value.isp_upstream)
            .map(|address| address.to_string())
            .unwrap_or_default();
        let audio_alerts = preference_enabled(workspace.as_deref(), "audio-alerts");
        let desktop_alerts = preference_enabled(workspace.as_deref(), "desktop-alerts");
        #[cfg(windows)]
        let cod_ocr_enabled = preference_enabled(workspace.as_deref(), "cod-ocr");
        #[cfg(windows)]
        let full_packet_capture_enabled =
            preference_enabled(workspace.as_deref(), "full-packet-capture");
        let glance_mode = preference_enabled(workspace.as_deref(), "glance-mode");
        let glance_density = workspace
            .as_ref()
            .and_then(|root| fs::read_to_string(root.join("work/packetboss-glance-density.txt")).ok())
            .map(|text| glance::GlanceDensity::from_pref(text.trim()))
            .unwrap_or_default();
        let pin = preference_enabled(workspace.as_deref(), "always-on-top");
        let router_enrichment = router_enrichment_enabled(workspace.as_deref());
        #[cfg(windows)]
        let launch_admin = preference_enabled(workspace.as_deref(), "launch-admin");
        let mut app = Self {
            icon: eframe::icon_data::from_png_bytes(APP_ICON)
                .ok()
                .map(|icon| {
                    ctx.load_texture(
                        "PacketBoss mark",
                        egui::ColorImage::from_rgba_unmultiplied(
                            [icon.width as usize, icon.height as usize],
                            &icon.rgba,
                        ),
                        egui::TextureOptions::LINEAR,
                    )
                }),
            workspace,
            settings,
            probe_engine,
            game_profile: GameProfile::default(),
            game_port: 25565,
            message,
            capture: None,
            external: None,
            saving: None,
            close_after_save: false,
            probes: Vec::new(),
            endpoints: Vec::new(),
            candidate: None,
            endpoint_override: None,
            #[cfg(windows)]
            packet_monitor_request: None,
            #[cfg(windows)]
            packet_monitor_status: String::new(),
            #[cfg(windows)]
            last_idle_packet_check: None,
            #[cfg(windows)]
            full_packet_capture_enabled,
            #[cfg(windows)]
            full_packet_capture: None,
            #[cfg(windows)]
            packet_monitor_elevated: packet_monitor::elevated(),
            #[cfg(windows)]
            launch_admin,
            session_candidates: BTreeSet::new(),
            auto_detect: true,
            router_enrichment,
            router_wizard: router_wizard::RouterWizard::default(),
            path_router: path_router.clone(),
            path_isp_first: path_isp_first.clone(),
            path_isp_upstream: path_isp_upstream.clone(),
            path_test_request: None,
            path_test_status: String::new(),
            auto_poll: None,
            last_auto_poll: Instant::now() - monitor::ROUTER_POLL_INTERVAL,
            last_router_observation: None,
            last_pc_observation: None,
            pc_flow_ticks: BTreeMap::new(),
            pc_detection_status: "Watching this PC for game traffic.".into(),
            pc_game_streak: 0,
            local_discovery: session::LocalDiscovery::default(),
            local_discovery_status: "Waiting for first local process/socket scan.".into(),
            local_discovery_request: None,
            last_local_discovery: Instant::now() - Duration::from_secs(10),
            watch: session::GameWatch::default(),
            endpoint_hold: session::EndpointHold::default(),
            auto_session: None,
            #[cfg(windows)]
            cod_running: None,
            #[cfg(windows)]
            last_cod_check: None,
            #[cfg(windows)]
            cod_ocr_enabled,
            #[cfg(windows)]
            start_with_windows: startup::enabled(),
            #[cfg(windows)]
            cod_ocr_worker: None,
            #[cfg(windows)]
            cod_ocr_latest: cod_overlay::Latest::default(),
            #[cfg(windows)]
            cod_ocr_counts: [0; 3],
            #[cfg(windows)]
            cod_ocr_loss: None,
            #[cfg(windows)]
            cod_ocr_status: String::new(),
            #[cfg(windows)]
            cod_ocr_failed: false,
            #[cfg(windows)]
            cod_ocr_phase: None,
            auto_suppressed: None,
            manual_cod_match: false,
            cod_hud_session: false,
            #[cfg(windows)]
            cod_hud: session::CodHud::default(),
            #[cfg(windows)]
            cod_match_end: session::CodMatchEnd::default(),
            #[cfg(windows)]
            cod_ended_label: None,
            events: Vec::new(),
            notes: VecDeque::new(),
            active_burst: None,
            event_filter: None,
            desktop_alerts,
            pending_attention: false,
            audio_alerts,
            audio_gate: alerts::AudioGate::default(),
            router_status: String::new(),
            router_online: None,
            router_last_verified,
            router_live_verified: None,
            last_refresh: Instant::now() - Duration::from_secs(5),
            view: View::Live,
            pin,
            pin_pending: true,
            reported: 0.0,
            clear: false,
            show_transport: Method::Icmp,
            entries: Vec::new(),
            stamps: Vec::new(),
            query: String::new(),
            selected_entry: None,
            history_endpoint: None,
            selected_capture: None,
            history_probe: Vec::new(),
            selected_server: None,
            #[cfg(windows)]
            firewall_result: None,
            server_ping: None,
            server_probe_history: VecDeque::new(),
            ping_request: None,
            router_server_ping: None,
            router_ping_request: None,
            last_router_server_ping: Instant::now() - Duration::from_secs(30),
            #[cfg(windows)]
            udp_flow_rtt: None,
            #[cfg(windows)]
            udp_rtt_sampler: None,
            #[cfg(windows)]
            udp_rtt_status: String::new(),
            location_request: None,
            locations,
            hostnames,
            no_hostname: BTreeSet::new(),
            hostname_request: None,
            auto_locate,
            glance_mode,
            glance_density,
            live_session_details: false,
            #[cfg(feature = "web-ui")]
            web_live: web_ui::LiveWebHost::new(),
            spike_banner: None,
            location_attempts: BTreeSet::new(),
            server_message: String::new(),
            observed_since: BTreeMap::new(),
            map_period: map::Period::All,
            map_heat: false,
            live_map_all: false,
            live_map_points: Vec::new(),
            map_camera: map::Camera::default(),
            map_selected: None,
            map_lookup: None,
            map_message: String::new(),
            server_memory,
            memory_warned: BTreeSet::new(),
            #[cfg(windows)]
            firewall_pending: None,
            started_at: Instant::now(),
            startup_match_checked: false,
            pending_restart: None,
        };
        app.reload();
        app
    }

    fn reload(&mut self) {
        if let Some(root) = &self.workspace {
            match archive::entries(root) {
                Ok(entries) => self.entries = entries,
                Err(error) => self.message = format!("History unavailable: {error}"),
            }
            self.stamps = archive::stamps(root);
            self.server_memory.sync_from_entries(&self.entries);
            if let Err(error) = self.server_memory.save(root) {
                self.message = format!("Could not save server memory: {error}");
            }
        }
        self.refresh_live_map_points();
    }

    fn persist_server_memory(&mut self) {
        if let Some(root) = &self.workspace {
            if let Err(error) = self.server_memory.save(root) {
                self.message = format!("Could not save server memory: {error}");
            }
        }
    }

    fn warn_remembered_server(&mut self, endpoint: &str) {
        let Some(warning) = self.server_memory.warning(endpoint) else {
            return;
        };
        if !self.memory_warned.insert(endpoint.to_owned()) {
            return;
        }
        let blocked = self
            .server_memory
            .get(endpoint)
            .is_some_and(|entry| entry.blocked);
        self.add_event(
            if blocked {
                "Remembered bad server".into()
            } else {
                "Remembered lossy server".into()
            },
            if blocked {
                Severity::Warning
            } else {
                Severity::Info
            },
            format!("{warning}. Endpoint {endpoint}."),
        );
    }

    fn refresh_live_map_points(&mut self) {
        self.live_map_points =
            map::aggregate(&self.entries, &self.locations, map::Period::All).points;
    }

    fn refresh(&mut self) {
        if let Some(result) = self.path_test_request.as_ref().map(mpsc::Receiver::try_recv) {
            match result {
                Ok(status) => {
                    self.path_test_request = None;
                    if let Some(rest) = status.strip_prefix("SUGGEST|") {
                        let mut parts = rest.split('|');
                        if let Some(first) = parts.next() {
                            self.path_isp_first = first.to_owned();
                            self.path_isp_upstream =
                                parts.next().unwrap_or_default().to_owned();
                            self.path_test_status = match self.path_isp_upstream.is_empty() {
                                true => format!(
                                    "Suggested ISP first hop {first}. Review and save path targets."
                                ),
                                false => format!(
                                    "Suggested ISP first hop {first} and upstream {}. Review and save path targets.",
                                    self.path_isp_upstream
                                ),
                            };
                        } else {
                            self.path_test_status = "Could not parse ISP hop suggestion.".into();
                        }
                    } else {
                        self.path_test_status = status;
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.path_test_status = "Path probe test stopped unexpectedly.".into();
                    self.path_test_request = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(result) = self
            .local_discovery_request
            .as_ref()
            .map(mpsc::Receiver::try_recv)
        {
            match result {
                Ok(Ok(discovery)) => {
                    self.local_discovery_status = format!(
                        "{} game process(es), {} owned socket(s)",
                        discovery.game_processes.len(),
                        discovery.sockets.len()
                    );
                    self.local_discovery = discovery;
                    self.local_discovery_request = None;
                    let time = monitor::now();
                    let rows = session::endpoints_from_local(
                        &self.local_discovery,
                        self.game_profile,
                        self.game_port,
                        time,
                        &mut self.pc_flow_ticks,
                    );
                    self.last_pc_observation = Some(time);
                    if self.capture.is_none() && self.external.is_none() {
                        self.endpoints = rows.clone();
                        let status = if rows.is_empty() {
                            "Watching this PC for game traffic"
                        } else {
                            "Watching game sockets on this PC"
                        };
                        self.process_auto_detection(time, rows, status, false);
                    }
                }
                Ok(Err(error)) => {
                    self.local_discovery_status = error;
                    self.local_discovery_request = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.local_discovery_status = "Local discovery worker stopped.".into();
                    self.local_discovery_request = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if self.local_discovery_request.is_none()
            && self.last_local_discovery.elapsed() >= Duration::from_secs(4)
        {
            let (tx, rx) = mpsc::channel();
            self.local_discovery_request = Some(rx);
            self.last_local_discovery = Instant::now();
            std::thread::spawn(move || {
                let _ = tx.send(session::discover_local_game());
            });
        }
        if let Some(result) = self.hostname_request.as_ref().map(mpsc::Receiver::try_recv) {
            match result {
                Ok((address, hostname)) => {
                    self.hostname_request = None;
                    if let Some(hostname) = hostname {
                        self.hostnames.insert(address, hostname);
                        if let Some(root) = &self.workspace {
                            if let Err(error) = server::save_hostnames(root, &self.hostnames) {
                                self.message = format!("Could not save server hostnames: {error}");
                            }
                        }
                    } else {
                        self.no_hostname.insert(address);
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.hostname_request = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        #[cfg(windows)]
        if let Some(result) = self.firewall_result.as_ref().map(mpsc::Receiver::try_recv) {
            match result {
                Ok(result) => {
                    match result {
                        Ok(()) => {
                            if let Some((action, key)) = self.firewall_pending.take() {
                                self.server_memory.set_blocked(
                                    &key,
                                    matches!(action, firewall::Action::Block),
                                );
                                self.persist_server_memory();
                                self.server_message = match action {
                                    firewall::Action::Block => {
                                        format!("Blocked and remembered {key}.")
                                    }
                                    firewall::Action::Unblock => {
                                        format!("Unblocked {key}. Remembrance cleared of block flag.")
                                    }
                                };
                            } else {
                                self.server_message = "Windows Firewall updated.".into();
                            }
                        }
                        Err(error) => {
                            self.firewall_pending = None;
                            self.server_message = format!("Firewall change failed: {error}");
                        }
                    }
                    self.firewall_result = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.firewall_result = None;
                    self.firewall_pending = None;
                    self.server_message = "Firewall request ended without confirmation.".into();
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(result) = self.map_lookup.as_ref().map(mpsc::Receiver::try_recv) {
            match result {
                Ok(locations) => {
                    self.map_message =
                        format!("Resolved {} archived IP locations.", locations.len());
                    self.locations.extend(locations);
                    self.refresh_live_map_points();
                    if let Some(error) = self
                        .workspace
                        .as_deref()
                        .and_then(|root| server::save_locations(root, &self.locations).err())
                    {
                        self.map_message = error;
                    }
                    self.map_lookup = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.map_lookup = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(result) = self.router_ping_request.as_ref().map(mpsc::Receiver::try_recv) {
            match result {
                Ok(ping) => {
                    self.router_server_ping = Some(ping);
                    self.router_ping_request = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => self.router_ping_request = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(result) = self.ping_request.as_ref().map(mpsc::Receiver::try_recv) {
            match result {
                Ok(ping) => {
                    self.server_probe_history.push_back(ServerProbeSample {
                        target: ping.0,
                        ms: ping.1,
                        time: ping.2,
                        method: ping.3,
                    });
                    while self.server_probe_history.len() > 600 {
                        self.server_probe_history.pop_front();
                    }
                    if let Some(capture) = &self.capture {
                        if self.candidate.as_ref().and_then(|endpoint| {
                            LatencyTarget::from_key(&endpoint.key(), &endpoint.transport)
                        }) == Some(ping.0)
                        {
                            if let Err(error) =
                                server::record_latency(capture, ping.0, ping.1, ping.3, ping.2)
                            {
                                self.message = format!("Server latency log: {error}");
                            }
                        }
                    }
                    self.server_ping = Some(ping);
                    self.ping_request = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.ping_request = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(result) = self.location_request.as_ref().map(mpsc::Receiver::try_recv) {
            match result {
                Ok((address, Ok(location))) => {
                    self.locations.insert(address, location);
                    self.refresh_live_map_points();
                    self.server_message = self
                        .workspace
                        .as_deref()
                        .and_then(|root| server::save_locations(root, &self.locations).err())
                        .unwrap_or_default();
                    self.location_request = None;
                }
                Ok((_, Err(error))) => {
                    self.server_message = error;
                    self.location_request = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.location_request = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(receiver) = &self.saving {
            match receiver.try_recv() {
                Ok(result) => {
                    self.saving = None;
                    self.message = match result {
                        Ok((entry, html)) => {
                            if entry.outcome.as_deref() == Some("spike") {
                                if let Some(endpoint) = entry.endpoint.as_deref() {
                                    self.server_memory.note_spike(endpoint, &entry.title);
                                    self.persist_server_memory();
                                }
                            }
                            format!("Session archived. {}", html.unwrap_or_default())
                        }
                        Err(error) => {
                            format!("Raw capture retained. Archive update failed: {error}")
                        }
                    };
                    self.reload();
                    if let Some(endpoint) = self.pending_restart.take().filter(|endpoint| {
                        self.auto_detect && !self.close_after_save && self.auto_capture_allowed(endpoint)
                    }) {
                        let time = monitor::now();
                        self.begin_auto_session(
                            endpoint.clone(),
                            time,
                            format!(
                                "Started a new session for {} after the previous match was archived.",
                                endpoint.key()
                            ),
                        );
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.saving = None;
                    self.message = "Archive worker exited. Raw capture files are retained.".into();
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if self.last_refresh.elapsed() < Duration::from_secs(1) {
            return;
        }
        self.last_refresh = Instant::now();
        let mut router_polled = None;
        if let Some(engine) = &self.probe_engine {
            let (probes, error) = engine.latest();
            self.probes = probes;
            if let Some(error) = error {
                self.message = error;
            }
        }
        let time = monitor::now();
        if let Some(capture) = &self.capture {
            if self.router_enrichment {
                if let Ok(snapshot) = capture.snapshot.lock() {
                    self.endpoints = snapshot.endpoints.iter().cloned().collect();
                    self.router_status = snapshot.router_status.clone();
                    router_polled = snapshot.router_polled;
                }
            } else {
                self.endpoints = self.ingest_pc_endpoints(time);
                self.router_status = self.pc_detection_status.clone();
                router_polled = self.last_pc_observation;
            }
            self.external = None;
        } else if let Some(root) = &self.workspace {
            self.external = if self.saving.is_none() {
                archive::current_external(root)
            } else {
                None
            };
            if let Some(stamp) = &self.external {
                self.probes = archive::capture_probes(root, stamp, true);
                self.endpoints = archive::capture_endpoints(root, stamp, true);
                self.router_status = "Existing capture".into();
            } else {
                self.endpoints = self.ingest_pc_endpoints(time);
                if !self.router_enrichment {
                    self.router_status = self.pc_detection_status.clone();
                } else {
                    self.endpoints.clear();
                }
            }
        }
        if self.capture.is_some()
            && self.router_enrichment
            && !self.router_status.is_empty()
        {
            if self.router_status == "Router connected" {
                if let Some(polled) = router_polled {
                    self.router_verified(polled);
                }
            } else {
                self.router_online = Some(false);
            }
        }
        if self.capture.is_none() && !self.close_after_save {
            self.watch_idle();
        } else if let Some(polled) = router_polled
            .filter(|poll| Some(*poll) != self.last_router_observation)
            .or_else(|| {
                if self.router_enrichment {
                    None
                } else {
                    self.last_pc_observation
                        .filter(|poll| Some(*poll) != self.last_router_observation)
                }
            })
        {
            self.last_router_observation = Some(polled);
            let activity = self.watch.observe(polled, &self.endpoints);
            let poll_rows: Vec<_> = self
                .endpoints
                .iter()
                .filter(|row| row.time == polled)
                .cloned()
                .collect();
            if (self.manual_cod_match || self.cod_hud_session) && self.auto_session.is_none() {
                if let Some(endpoint) = self.watch.preferred(&activity).filter(|endpoint| {
                    endpoint.game == Some(GameProfile::CallOfDuty)
                        || self.game_profile == GameProfile::CallOfDuty
                }) {
                    self.session_candidates.insert(endpoint.key());
                    self.auto_session = Some(session::AutomaticSession {
                        endpoint: endpoint.clone(),
                        last_active: polled,
                    });
                    self.add_event(
                        "Game server confirmed".into(),
                        Severity::Info,
                        format!(
                            "Repeated router activity with {} confirmed the endpoint.",
                            endpoint.key()
                        ),
                    );
                }
            }
            if self.endpoint_override.is_none() {
                if let Some(preferred) = self.watch.preferred(&activity).cloned() {
                    if let Some(previous) = self.auto_session.as_mut().and_then(|session| {
                        session.follow_active_cod_endpoint(polled, &preferred, &activity)
                    }) {
                        let next = preferred.key();
                        self.add_event(
                            "Session boundary".into(),
                            Severity::Info,
                            format!(
                                "Game server changed from {previous} to {next}. Archiving this session and starting a new one."
                            ),
                        );
                        self.pending_restart = Some(preferred);
                        self.finish();
                        return;
                    }
                }
            }
            if !self.manual_cod_match
                && self
                    .auto_session
                    .as_mut()
                    .is_some_and(|session| session.quiet(polled, &activity, &poll_rows))
            {
                let detail = if self.router_enrichment {
                    format!(
                        "The router no longer showed traffic refreshes for the detected game endpoint for at least {} seconds.",
                        session::QUIET_SECONDS
                    )
                } else {
                    format!(
                        "This PC no longer showed active game sockets for the detected endpoint for at least {} seconds.",
                        session::QUIET_SECONDS
                    )
                };
                self.add_event("Automatic recording ended".into(), Severity::Info, detail);
                #[cfg(windows)]
                if self.session_game() == "Call of Duty" {
                    self.last_idle_packet_check = None;
                }
                self.pending_restart = None;
                self.finish();
                return;
            }
        }
        self.observed_since
            .retain(|_, (_, last)| (time - *last).num_seconds() <= 60);
        for endpoint in self
            .endpoints
            .iter()
            .filter(|endpoint| (time - endpoint.time).num_seconds() <= 26)
        {
            let age = self
                .observed_since
                .entry(endpoint.key())
                .or_insert((endpoint.time, endpoint.time));
            if endpoint.time > age.1 {
                if (endpoint.time - age.1).num_seconds() > 25 {
                    age.0 = endpoint.time;
                }
                age.1 = endpoint.time;
            }
        }
        self.candidate = if let Some(endpoint) = &self.endpoint_override {
            Some(endpoint.clone())
        } else if let Some(session) = &self.auto_session {
            Some(session.endpoint.clone())
        } else if self.manual_cod_match || self.cod_hud_session {
            None
        } else if self.capture.is_some() || self.external.is_some() {
            self.endpoint_hold.update(
                time,
                &self.endpoints,
                monitor::candidate(&self.endpoints, time).cloned(),
            )
        } else {
            self.endpoint_hold = session::EndpointHold::default();
            None
        };
        if let Some(key) = self.candidate.as_ref().map(Endpoint::key) {
            self.warn_remembered_server(&key);
        }
        if let Some(address) = self.candidate.as_ref().map(|endpoint| endpoint.address) {
            self.request_hostname(address);
            if self.auto_locate
                && self.location_request.is_none()
                && !self.locations.contains_key(&address)
                && self.location_attempts.insert(address)
            {
                self.request_location(address);
            }
        }
        if let Some(endpoint) = self.candidate.as_ref().filter(|_| self.capture.is_some()) {
            self.session_candidates.insert(endpoint.key());
            if self.router_enrichment
                && self.capture.is_some()
                && self.router_ping_request.is_none()
                && self.last_router_server_ping.elapsed() >= Duration::from_secs(5)
            {
                self.request_router_server_ping(endpoint.address);
            }
        }
        if let Some(target) = self
            .candidate
            .as_ref()
            .and_then(|endpoint| LatencyTarget::from_key(&endpoint.key(), &endpoint.transport))
        {
            let fresh = self.server_ping.is_some_and(|(previous, _, measured, _)| {
                previous == target && (time - measured).num_milliseconds() < 1_000
            });
            if !fresh {
                self.request_ping(target);
            }
        }
        let burst = monitor::detect_burst(&self.probes, time);
        if let Some(kind) = burst.filter(|kind| Some(*kind) != self.active_burst) {
            let severity = if kind == Burst::MultipleTargetsLost {
                Severity::High
            } else {
                Severity::Warning
            };
            let recent: Vec<_> = self
                .probes
                .iter()
                .filter(|row| monitor::public(row) && (time - row.time).num_seconds() <= 10)
                .collect();
            let missed: Vec<_> = recent.iter().filter(|row| row.ms.is_none()).collect();
            let affected: BTreeSet<_> = missed
                .iter()
                .map(|row| format!("{} {}", row.method.label(), row.target))
                .collect();
            let peak = recent
                .iter()
                .filter_map(|row| row.ms)
                .max_by(f64::total_cmp)
                .map(|ms| format!("{ms:.1} ms"))
                .unwrap_or_else(|| "unavailable".into());
            let detail = format!(
                "10-second window: {}/{} public probes missed. Slowest reply: {peak}.{}",
                missed.len(),
                recent.len(),
                if affected.is_empty() {
                    String::new()
                } else {
                    format!(
                        " Missed targets: {}.",
                        affected.into_iter().collect::<Vec<_>>().join(", ")
                    )
                }
            );
            let correlation = monitor::correlate_burst(&self.probes, time);
            let endpoint_evidence = self.server_ping.filter(|(target, _, measured, _)| {
                (0..=10).contains(&(time - *measured).num_seconds())
                    && self.candidate.as_ref().is_some_and(|endpoint| {
                        LatencyTarget::from_key(&endpoint.key(), &endpoint.transport) == Some(*target)
                    })
            }).map_or_else(String::new, |(_, reply, _, _)| match reply {
                Some(ms) => format!(" The direct server probe replied in {ms:.1} ms within the same window."),
                None => " The direct server probe also missed. A server probe can be filtered or rate-limited.".into(),
            });
            self.add_event(
                kind.summary().to_owned(),
                severity,
                format!("{detail} {correlation}{endpoint_evidence}"),
            );
            let alert_during_session =
                (self.capture.is_some() || self.external.is_some()) && !self.cod_match_quiet(time);
            if self.desktop_alerts && alert_during_session {
                self.pending_attention = true;
            }
            if self.audio_gate.allow(
                self.audio_alerts,
                alert_during_session,
                kind,
                Instant::now(),
            ) {
                alerts::play_loss_alert();
            }
        }
        self.active_burst = burst;
    }

    fn router_verified(&mut self, time: Timestamp) {
        self.router_online = Some(true);
        self.router_live_verified = Some(time);
        if self
            .router_last_verified
            .is_none_or(|last| (time - last).num_minutes() >= 5)
        {
            self.router_last_verified = Some(time);
            if let Some(root) = &self.workspace {
                let _ = fs::write(
                    root.join("work/packetboss-router-verified.txt"),
                    time.to_rfc3339(),
                );
            }
        }
    }

    fn auto_capture_allowed(&self, endpoint: &Endpoint) -> bool {
        let call_of_duty = endpoint.game == Some(GameProfile::CallOfDuty)
            || self.game_profile == GameProfile::CallOfDuty;
        if !call_of_duty {
            return true;
        }
        #[cfg(windows)]
        {
            return self.cod_running == Some(true)
                && self.cod_pre_match_phase(monitor::now()).is_none();
        }
        #[cfg(not(windows))]
        {
            let _ = endpoint;
            true
        }
    }

    fn ingest_pc_endpoints(&mut self, time: Timestamp) -> Vec<Endpoint> {
        let rows = session::endpoints_from_local(
            &self.local_discovery,
            self.game_profile,
            self.game_port,
            time,
            &mut self.pc_flow_ticks,
        );
        self.last_pc_observation = Some(time);
        rows
    }

    fn begin_auto_session(&mut self, endpoint: Endpoint, time: Timestamp, detail: String) {
        self.start();
        if self.capture.is_none() {
            return;
        }
        self.auto_session = Some(session::AutomaticSession {
            endpoint: endpoint.clone(),
            last_active: time,
        });
        self.candidate = Some(endpoint.clone());
        self.session_candidates.insert(endpoint.key());
        self.add_event("Game detected".into(), Severity::Info, detail);
        self.startup_match_checked = true;
    }

    fn check_for_existing_match_pc(&mut self) {
        if self.startup_match_checked
            || self.capture.is_some()
            || self.external.is_some()
            || self.saving.is_some()
            || !self.auto_detect
            || self.started_at.elapsed() > Duration::from_secs(45)
        {
            return;
        }
        let time = monitor::now();
        let rows = self.ingest_pc_endpoints(time);
        let Some(endpoint) = session::established_match_endpoint(&rows) else {
            return;
        };
        if self.auto_suppressed.as_ref() == Some(&endpoint.key()) {
            return;
        }
        if !self.auto_capture_allowed(&endpoint) {
            return;
        }
        // Give GameWatch one observation so later quiet/end logic has a baseline.
        let _ = self.watch.observe(time, &rows);
        self.begin_auto_session(
            endpoint.clone(),
            time,
            format!(
                "Found an already-active game endpoint {} while PacketBoss was starting.",
                endpoint.key()
            ),
        );
        self.pc_detection_status = format!("Joined in-progress match on {}", endpoint.key());
        if !self.router_enrichment {
            self.router_status = self.pc_detection_status.clone();
        }
    }

    fn process_auto_detection(
        &mut self,
        time: Timestamp,
        rows: Vec<Endpoint>,
        status_idle: &str,
        from_router: bool,
    ) {
        if !self.auto_detect
            || self.external.is_some()
            || self.saving.is_some()
            || self.capture.is_some()
        {
            return;
        }
        #[cfg(windows)]
        if matches!(
            self.game_profile,
            GameProfile::Automatic | GameProfile::CallOfDuty
        ) {
            self.cod_running = session::call_of_duty_running();
            self.last_cod_check = Some(Instant::now());
        }
        if from_router {
            self.router_verified(time);
        }
        if !rows.is_empty() {
            self.pc_game_streak = self.pc_game_streak.saturating_add(1);
        }
        if from_router {
            self.router_status = "Watching router for game activity".into();
        } else {
            self.pc_detection_status = status_idle.into();
            if !self.router_enrichment {
                self.router_status = status_idle.into();
            }
        }
        if self
            .auto_suppressed
            .as_ref()
            .is_some_and(|key| !rows.iter().any(|row| row.key() == *key))
        {
            self.auto_suppressed = None;
        }
        let activity = self.watch.observe(time, &rows);
        let startup = self.started_at.elapsed() < Duration::from_secs(45);
        let endpoint = self
            .watch
            .preferred(&activity)
            .cloned()
            .or_else(|| {
                startup
                    .then(|| session::established_match_endpoint(&rows))
                    .flatten()
                    .filter(|_| activity.len() <= 1)
            });
        if let Some(endpoint) = endpoint {
            if self.auto_suppressed.as_ref() == Some(&endpoint.key()) {
                return;
            }
            if !self.auto_capture_allowed(&endpoint) {
                let message = "Waiting for Call of Duty match confirmation".to_string();
                if from_router {
                    self.router_status = message;
                } else {
                    self.pc_detection_status = message;
                }
                return;
            }
            let detail = if startup && activity.is_empty() {
                format!(
                    "Found an already-active game endpoint {} while PacketBoss was starting.",
                    endpoint.key()
                )
            } else if from_router {
                format!(
                    "Repeated router activity with {} triggered the capture.",
                    endpoint.key()
                )
            } else {
                format!(
                    "Repeated game socket activity on this PC for {} triggered the capture.",
                    endpoint.key()
                )
            };
            self.begin_auto_session(endpoint, time, detail);
            return;
        }
        if activity.len() > 1 {
            let message = "Multiple active endpoints · waiting for a clearer match".to_string();
            if from_router {
                self.router_status = message;
            } else {
                self.pc_detection_status = message.clone();
                if !self.router_enrichment {
                    self.router_status = message;
                }
            }
        } else if !rows.is_empty() {
            let message = "Game traffic seen · identifying server".to_string();
            if from_router {
                self.router_status = message;
            } else {
                self.pc_detection_status = message.clone();
                if !self.router_enrichment {
                    self.router_status = message;
                }
            }
        } else if session::local_game_active(
            &self.local_discovery,
            self.game_profile,
            self.game_port,
        ) {
            self.pc_game_streak = self.pc_game_streak.saturating_add(1);
            self.try_pc_only_auto_start(time);
        } else {
            self.pc_game_streak = 0;
        }
    }

    #[cfg(windows)]
    fn maybe_auto_confirm_server(&mut self) {
        if self.capture.is_none()
            || self.candidate.is_some()
            || !self.packet_monitor_elevated
            || self.packet_monitor_request.is_some()
            || self.full_packet_capture.is_some()
            || !matches!(
                self.game_profile,
                GameProfile::Automatic | GameProfile::CallOfDuty
            )
        {
            return;
        }
        let Some(capture) = self.capture.as_ref() else {
            return;
        };
        let stamp = capture.stamp.clone();
        self.request_packet_confirmation(stamp, "Identifying Call of Duty server from this PC…");
    }

    #[cfg(windows)]
    fn request_packet_confirmation(&mut self, stamp: String, status: &str) {
        let folder = std::env::temp_dir().join(format!(
            "PacketBoss-PktMon-{}",
            monitor::now().timestamp_nanos_opt().unwrap_or_default()
        ));
        let (sender, receiver) = mpsc::channel();
        self.packet_monitor_request = Some(receiver);
        self.packet_monitor_status = status.into();
        let confirm_match = stamp.is_empty() || (self.cod_hud_session && self.packet_monitor_elevated);
        std::thread::spawn(move || {
            let result = if confirm_match {
                packet_monitor::confirm_match(&folder)
            } else {
                packet_monitor::capture(&folder)
            };
            let _ = sender.send((stamp, result));
        });
    }

    fn try_pc_only_auto_start(&mut self, time: Timestamp) {
        if matches!(self.game_profile, GameProfile::Automatic | GameProfile::CallOfDuty) {
            self.pc_game_streak = 0;
            self.pc_detection_status = "Call of Duty is open · no match endpoint confirmed".into();
            return;
        }
        if self.pc_game_streak < 2
            || !session::local_game_active(
                &self.local_discovery,
                self.game_profile,
                self.game_port,
            )
            || !self.auto_capture_allowed_by_process()
        {
            return;
        }
        self.pc_detection_status =
            "Call of Duty traffic on this PC · starting capture while identifying server".into();
        if !self.router_enrichment {
            self.router_status = self.pc_detection_status.clone();
        }
        self.start();
        if self.capture.is_some() {
            self.add_event(
                "Game detected".into(),
                Severity::Info,
                "Game process and local game port activity on this PC triggered the capture. Packet Monitor may identify the server when available.".into(),
            );
            #[cfg(windows)]
            self.maybe_auto_confirm_server();
        }
        let _ = time;
    }

    fn auto_capture_allowed_by_process(&self) -> bool {
        #[cfg(windows)]
        {
            if matches!(
                self.game_profile,
                GameProfile::Automatic | GameProfile::CallOfDuty
            ) {
                return self.cod_running == Some(true);
            }
        }
        true
    }

    fn watch_idle(&mut self) {
        if let Some(result) = self.auto_poll.as_ref().map(mpsc::Receiver::try_recv) {
            match result {
                Ok((profile, port, time, result)) => {
                    self.auto_poll = None;
                    if self.auto_detect
                        && self.external.is_none()
                        && self.saving.is_none()
                        && profile == self.game_profile
                        && port == self.game_port
                    {
                        match result {
                            Ok(rows) => {
                                self.process_auto_detection(
                                    time,
                                    rows,
                                    "Watching router for game activity",
                                    true,
                                );
                            }
                            Err(error) => {
                                self.router_online = Some(false);
                                self.router_status = error;
                            }
                        }
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.auto_poll = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if !self.router_enrichment
            || self.capture.is_some()
            || self.external.is_some()
            || self.saving.is_some()
            || !self.auto_detect
            || self.auto_poll.is_some()
            || self.last_auto_poll.elapsed() < monitor::ROUTER_POLL_INTERVAL
        {
            return;
        }
        let (Some(root), Some(settings)) = (&self.workspace, &self.settings) else {
            return;
        };
        let profile = self.game_profile;
        let port = self.game_port;
        let settings = settings.clone().for_game(profile, port);
        let work = root.join("work");
        let (tx, rx) = mpsc::channel();
        self.auto_poll = Some(rx);
        self.last_auto_poll = Instant::now();
        std::thread::spawn(move || {
            let time = monitor::now();
            let result = monitor::poll_router(&work, &settings, time);
            let _ = tx.send((profile, port, time, result));
        });
    }

    pub(crate) fn add_event(&mut self, summary: String, severity: Severity, detail: String) {
        if glance::event_is_spike_worthy(&summary, severity) {
            self.spike_banner = Some((monitor::now(), format!("{summary} — {detail}"), severity));
        }
        let event = Event {
            time: monitor::now(),
            summary,
            endpoint: self.candidate.as_ref().map(Endpoint::key),
            severity,
            detail,
        };
        if let Some(capture) = &self.capture {
            if let Err(error) = capture.record_event(&event) {
                self.message = format!("Event file: {error}");
            }
            self.events.push(event.clone());
        }
        self.notes.push_front(event);
        while self.notes.len() > 30 {
            self.notes.pop_back();
        }
    }

    pub(crate) fn start(&mut self) {
        if let (Some(root), Some(settings), Some(probes)) =
            (&self.workspace, &self.settings, &self.probe_engine)
        {
            match Capture::start(
                root,
                settings.clone().for_game(self.game_profile, self.game_port),
                probes,
                self.router_enrichment,
            ) {
                Ok(capture) => {
                    self.auto_poll = None;
                    self.capture = Some(capture);
                    #[cfg(windows)]
                    {
                        self.packet_monitor_status.clear();
                        self.cod_ocr_latest = cod_overlay::Latest::default();
                        self.cod_ocr_loss = None;
                        self.cod_ocr_counts = [0; 3];
                        self.cod_match_end = session::CodMatchEnd::default();
                        self.cod_ended_label = None;
                    }
                    self.events.clear();
                    self.notes.clear();
                    self.session_candidates.clear();
                    self.server_ping = None;
                    self.server_probe_history.clear();
                    self.router_server_ping = None;
                    self.router_ping_request = None;
                    #[cfg(windows)]
                    {
                        self.udp_flow_rtt = None;
                        self.udp_rtt_sampler = None;
                        self.udp_rtt_status.clear();
                    }
                    self.clear = false;
                    self.active_burst = None;
                    self.message.clear();
                }
                Err(error) => self.message = error.to_string(),
            }
        }
    }

    pub(crate) fn suppress_current_endpoint(&mut self) {
        #[cfg(windows)]
        if self.session_game() == "Call of Duty" {
            self.cod_hud.suppress();
        }
        self.auto_suppressed = self
            .auto_session
            .as_ref()
            .map(|session| session.endpoint.key())
            .or_else(|| self.candidate.as_ref().map(Endpoint::key));
    }

    #[cfg(windows)]
    fn can_confirm_cod_match(&self) -> bool {
        self.cod_running == Some(true)
            && matches!(self.game_profile, GameProfile::Automatic | GameProfile::CallOfDuty)
            && self.capture.is_none()
            && self.external.is_none()
            && self.saving.is_none()
            && self.settings.is_some()
            && self.probe_engine.is_some()
            && !self.close_after_save
    }

    #[cfg(windows)]
    fn confirm_cod_match(&mut self) -> bool {
        if self.capture.is_some() {
            if self.session_game() != "Call of Duty" {
                return false;
            }
            self.manual_cod_match = true;
            self.add_event(
                "Match confirmed by player".into(),
                Severity::Info,
                "The player confirmed gameplay is still in progress. Recording will continue until finished manually.".into(),
            );
            return true;
        }
        if !self.can_confirm_cod_match() {
            return false;
        }
        self.start();
        if self.capture.is_none() {
            return false;
        }
        self.manual_cod_match = true;
        self.add_event(
            "Match manually confirmed".into(),
            Severity::Info,
            "Recording began at the player's request. Waiting for evidence to identify the server.".into(),
        );
        true
    }

    #[cfg(any(feature = "web-ui", windows))]
    fn report_not_in_game(&mut self) {
        self.pending_restart = None;
        self.suppress_current_endpoint();
        self.add_event(
            "Not in a game".into(),
            Severity::Info,
            "The player reported that this recording was outside a match.".into(),
        );
        self.finish();
    }

    pub(crate) fn finish(&mut self) {
        let (Some(capture), Some(root)) = (self.capture.take(), self.workspace.clone()) else {
            return;
        };
        if let Some(probes) = &self.probe_engine {
            probes.stop_recording();
        }
        let game = self.session_game();
        let candidate = if self.session_candidates.len() == 1 {
            self.session_candidates.first().cloned()
        } else {
            None
        };
        self.manual_cod_match = false;
        self.cod_hud_session = false;
        self.candidate = None;
        self.endpoint_override = None;
        self.watch.reset();
        self.pc_game_streak = 0;
        self.session_candidates.clear();
        self.memory_warned.clear();
        let events = std::mem::take(&mut self.events);
        let ended = monitor::now();
        #[cfg(windows)]
        let full_packet_capture = self.full_packet_capture.take();
        self.auto_session = None;
        let clear = self.clear;
        let (tx, rx) = mpsc::channel();
        self.saving = Some(rx);
        std::thread::spawn(move || {
            #[cfg(windows)]
            let events = if let Some(packet_capture) = full_packet_capture {
                let mut events = events;
                let event = match packet_capture.finish() {
                    Ok(flow) => {
                        let folder = capture
                            .output
                            .join(format!("PacketBoss Packet Monitor - {}", capture.stamp));
                        let rtt = packet_monitor::estimate_udp_rtt_file(
                            &folder.join("match.pcapng"),
                            flow.address,
                            flow.port,
                        )
                        .ok()
                        .flatten()
                        .map(|estimate| {
                            format!(
                                " Median UDP RTT {:.0} ms from {} paired replies.",
                                estimate.median_ms, estimate.samples
                            )
                        })
                        .unwrap_or_default();
                        Event {
                            time: ended,
                            summary: "Full-match Packet Monitor summary".into(),
                            endpoint: Some(format!("{}:{}", flow.address, flow.port)),
                            severity: Severity::Info,
                            detail: format!(
                                "{} inbound / {} outbound UDP packets in the retained capture. Longest inbound arrival gap: {}.{rtt} Capture files are in PacketBoss Packet Monitor - {}.",
                                flow.incoming,
                                flow.outgoing,
                                flow.longest_inbound_gap_ms
                                    .map_or_else(|| "unavailable".into(), |gap| format!("{gap:.0} ms")),
                                capture.stamp,
                            ),
                        }
                    }
                    Err(error) => Event {
                        time: ended,
                        summary: "Full-match Packet Monitor unavailable".into(),
                        endpoint: None,
                        severity: Severity::Info,
                        detail: error.to_string(),
                    },
                };
                let _ = capture.record_event(&event);
                events.push(event);
                events
            } else {
                events
            };
            let result = archive::save(&root, capture, ended, events, clear, candidate, game)
                .map(|entry| (entry, archive::update_legacy_dashboard(&root)));
            let _ = tx.send(result);
        });
    }

    fn cod_match_quiet(&self, time: Timestamp) -> bool {
        !self.manual_cod_match
            && self.session_game() == "Call of Duty"
            && self.auto_session.as_ref().is_some_and(|session| {
                (time - session.last_active).num_seconds() >= session::COD_ALERT_QUIET_SECONDS
            })
    }

    fn session_game(&self) -> &'static str {
        if self.manual_cod_match || self.cod_hud_session {
            return "Call of Duty";
        }
        match self.game_profile {
            GameProfile::Automatic => self
                .auto_session
                .as_ref()
                .map(|session| &session.endpoint)
                .or(self.candidate.as_ref())
                .and_then(|endpoint| endpoint.game)
                .map_or("Online game", GameProfile::name),
            GameProfile::Workspace => "Online game",
            profile => profile.name(),
        }
    }

    fn session_header(&mut self, ui: &mut egui::Ui) {
        panel().show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new("Likely gameplay endpoint")
                        .color(MUTED)
                        .size(15.0),
                );
                ui.separator();
                let key = self
                    .candidate
                    .as_ref()
                    .map(Endpoint::key)
                    .unwrap_or_else(|| "Waiting for a candidate".into());
                ui.label(RichText::new(key).size(23.0).strong());
                if let Some(candidate) = &self.candidate {
                    ui.separator();
                    ui.label(
                        RichText::new(format!(
                            "{} {}",
                            if candidate.assured {
                                "Bidirectional"
                            } else {
                                "Router observed"
                            },
                            candidate.transport.to_uppercase()
                        ))
                        .color(MUTED),
                    );
                    if ui.button("Server details").clicked() {
                        self.selected_server = Some(candidate.key());
                        self.server_message.clear();
                    }
                } else if let Some(endpoint) = self
                    .endpoints
                    .iter()
                    .rev()
                    .find(|endpoint| (monitor::now() - endpoint.time).num_seconds() <= 25)
                {
                    if ui.button("Observed servers").clicked() {
                        self.selected_server = Some(endpoint.key());
                        self.server_message.clear();
                    }
                }
                ui.label(RichText::new(&self.router_status).color(MUTED).small());
                self.copy_spike_button(ui);
            });
            if let Some(endpoint) = &self.candidate {
                let key = endpoint.key();
                if let Some(warning) = self.server_memory.warning(&key) {
                    ui.label(RichText::new(warning).color(AMBER).strong());
                }
            }
        });
    }

    #[cfg(not(feature = "web-ui"))]
    fn show_server(&mut self, ui: &mut egui::Ui) {
        let Some(mut key) = self.selected_server.clone() else {
            return;
        };
        if ui.button("Back").clicked() {
            self.selected_server = None;
            return;
        }
        ui.heading("Server details");
        let mut open_server_history = false;
        let active: std::collections::BTreeSet<_> = self
            .endpoints
            .iter()
            .filter(|endpoint| (monitor::now() - endpoint.time).num_seconds() <= 25)
            .map(Endpoint::key)
            .collect();
        ui.scope(|ui| {
                egui::ComboBox::from_id_salt("active_server")
                    .selected_text(&key)
                    .show_ui(ui, |ui| {
                        for choice in &active {
                            ui.selectable_value(&mut key, choice.clone(), choice);
                        }
                    });
                if self.capture.is_some() {
                    if let Some(endpoint) = self.endpoints.iter().rev()
                        .find(|endpoint| endpoint.key() == key && active.contains(&key))
                        .cloned()
                    {
                        if ui.button("Use as session endpoint").clicked() {
                            self.endpoint_override = Some(endpoint.clone());
                            self.candidate = Some(endpoint);
                            self.add_event("Server override".into(), Severity::Info,
                                "Selected manually for telemetry. Automatic recording still follows the detected connection.".into());
                        }
                    }
                    if self.endpoint_override.is_some() && ui.button("Use automatic endpoint").clicked() {
                        self.endpoint_override = None;
                    }
                }
                let transport = self
                    .endpoints
                    .iter()
                    .rev()
                    .find(|endpoint| endpoint.key() == key)
                    .map(|endpoint| endpoint.transport.as_str())
                    .or_else(|| {
                        server::associated(&self.entries, &key)
                            .find_map(|entry| entry.server_transport.as_deref())
                    })
                    .unwrap_or("udp");
                let Some(target) = LatencyTarget::from_key(&key, transport) else {
                    return;
                };
                let ip = target.address;
                self.request_hostname(ip);
                self.show_hostname(ui, ip);
                if let Some((start, last)) = self.observed_since.get(&key) {
                    if (monitor::now() - *last).num_seconds() <= 25 {
                        ui.label(format!(
                            "Observed for {} · last seen {}",
                            format_duration((*last - *start).num_seconds()),
                            last.format("%H:%M:%S")
                        ));
                    } else {
                        ui.label("This endpoint is no longer being observed.");
                    }
                } else {
                    ui.label("No current router observation for this endpoint.");
                }
                if let Some(location) = self.locations.get(&ip) {
                    ui.label(format!("Estimated location: {}", location.label()));
                    if !location.network.is_empty() {
                        ui.label(format!("Network: {}", location.network));
                    }
                } else {
                    ui.label("Estimated location: unavailable");
                    if ui
                        .add_enabled(
                            self.location_request.is_none(),
                            egui::Button::new("Look up with IPinfo"),
                        )
                        .clicked()
                    {
                        self.request_location(ip);
                    }
                }
                ui.label(
                    RichText::new(
                        "IP geolocation is approximate. Lookup sends this endpoint IP to IPinfo.",
                    )
                    .color(MUTED)
                    .small(),
                );
                if let Some((_, reply, time, method)) = self
                    .server_ping
                    .filter(|(previous, _, _, _)| *previous == target)
                {
                    let result = reply
                        .map(|ms| format!("{ms:.1} ms"))
                        .unwrap_or_else(|| "No reply".into());
                    ui.label(format!(
                        "{}: {result} · {}",
                        method.label(),
                        time.format("%H:%M:%S")
                    ));
                } else {
                    ui.label("No latency measurement");
                }
                if ui
                    .add_enabled(
                        self.ping_request.is_none(),
                        egui::Button::new("Test endpoint latency"),
                    )
                    .clicked()
                {
                    self.request_ping(target);
                }
                ui.label(
                    RichText::new("Tries ICMP echo first, then TCP on the same IP and port. UDP-only servers may ignore both.")
                        .color(MUTED)
                        .small(),
                );
                #[cfg(windows)]
                self.firewall_controls(ui, target);
                self.memory_controls(ui, &key);
                if !self.server_message.is_empty() {
                    ui.label(RichText::new(&self.server_message).color(AMBER));
                }
                ui.separator();
                let entries: Vec<_> = server::associated(&self.entries, &key).collect();
                let spikes = entries
                    .iter()
                    .filter(|entry| entry.outcome.as_deref() == Some("spike"))
                    .count();
                let clear = entries
                    .iter()
                    .filter(|entry| entry.outcome.as_deref() == Some("clear"))
                    .count();
                ui.heading("Previous sessions");
                if ui.button("Open same-server sessions").clicked() {
                    open_server_history = true;
                }
                ui.label(format!(
                    "{} reviewed · {spikes} with reported loss · {clear} reported clear",
                    entries.len()
                ));
                egui::ScrollArea::vertical()
                    .id_salt("server_history")
                    .max_height(150.0)
                    .show(ui, |ui| {
                        for entry in entries {
                            ui.label(format!(
                                "{} · {}",
                                entry.title,
                                entry.outcome.as_deref().unwrap_or("unreported")
                            ));
                        }
                    });
            });
        if open_server_history {
            self.open_server_history(key);
        } else {
            self.selected_server = Some(key);
        }
    }

    #[cfg(windows)]
    fn request_firewall_change(&mut self, action: firewall::Action, target: LatencyTarget) {
        if self.firewall_result.is_some() {
            return;
        }
        let key = format!("{}:{}", target.address, target.port);
        let (tx, rx) = mpsc::channel();
        self.firewall_result = Some(rx);
        self.firewall_pending = Some((action, key));
        self.server_message = "Waiting for Windows Firewall confirmation…".into();
        std::thread::spawn(move || {
            let _ = tx.send(firewall::change(action, target).map_err(|error| error.to_string()));
        });
    }

    #[cfg(windows)]
    fn firewall_controls(&mut self, ui: &mut egui::Ui, target: LatencyTarget) {
        use firewall::Action;
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(self.firewall_result.is_none(), |ui| {
                let block = ui.button("Block endpoint").on_hover_text(
                    "Blocks outbound traffic to this IP, port, and protocol. The game may fail to connect if it assigns this server again."
                ).clicked();
                let unblock = ui.button("Unblock endpoint").on_hover_text(
                    "Removes the matching PacketBoss Windows Firewall rule."
                ).clicked();
                if block || unblock {
                    let action = if block { Action::Block } else { Action::Unblock };
                    self.request_firewall_change(action, target);
                }
            });
        });
    }

    #[cfg(not(feature = "web-ui"))]
    fn memory_controls(&mut self, ui: &mut egui::Ui, key: &str) {
        let remembered = self.server_memory.get(key).cloned();
        if let Some(entry) = &remembered {
            ui.label(
                RichText::new(if entry.blocked {
                    format!(
                        "Remembered as bad · {} loss session{}",
                        entry.spikes,
                        if entry.spikes == 1 { "" } else { "s" }
                    )
                } else {
                    format!(
                        "Remembered · {} loss session{}",
                        entry.spikes,
                        if entry.spikes == 1 { "" } else { "s" }
                    )
                })
                .color(AMBER),
            );
            if !entry.note.is_empty() {
                ui.label(RichText::new(&entry.note).small().color(MUTED));
            }
        }
        ui.horizontal_wrapped(|ui| {
            if remembered.as_ref().is_none_or(|entry| !entry.blocked)
                && ui
                    .button("Mark as bad server")
                    .on_hover_text("Remember this endpoint and warn if it returns.")
                    .clicked()
            {
                self.server_memory
                    .mark_bad(key, "Marked as a bad server.");
                self.persist_server_memory();
                self.server_message = format!("Remembered {key} as a bad server.");
            }
            if remembered.is_some()
                && ui
                    .button("Forget server")
                    .on_hover_text("Clear remembered spike and block history for this endpoint.")
                    .clicked()
            {
                self.server_memory.forget(key);
                self.memory_warned.remove(key);
                self.persist_server_memory();
                self.server_message = format!("Forgot remembered history for {key}.");
            }
        });
    }

    fn request_ping(&mut self, target: LatencyTarget) {
        if self.ping_request.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.ping_request = Some(rx);
        std::thread::spawn(move || {
            let (ms, method) = target.measure();
            let _ = tx.send((target, ms, monitor::now(), method));
        });
    }

    fn request_router_server_ping(&mut self, address: Ipv4Addr) {
        if !self.router_enrichment || self.router_ping_request.is_some() {
            return;
        }
        let (Some(root), Some(settings)) = (&self.workspace, &self.settings) else {
            return;
        };
        let work = root.join("work");
        let settings = settings.clone();
        let (tx, rx) = mpsc::channel();
        self.router_ping_request = Some(rx);
        self.last_router_server_ping = Instant::now();
        std::thread::spawn(move || {
            let time = monitor::now();
            let ms = monitor::ping_from_router(&work, &settings, address);
            let _ = tx.send((address, ms.ok().flatten(), time));
        });
    }

    #[cfg(windows)]
    fn refresh_udp_rtt_sampler(&mut self) {
        let Some(endpoint) = self.candidate.clone() else {
            self.udp_rtt_sampler = None;
            return;
        };
        let active = self.capture.is_some()
            && endpoint.transport == "udp"
            && self.packet_monitor_elevated
            && self.full_packet_capture.is_none()
            && self.packet_monitor_request.is_none();
        if !active {
            self.udp_rtt_sampler = None;
            return;
        }
        if self.udp_rtt_sampler.is_none() {
            self.udp_rtt_sampler = Some(packet_monitor::UdpRttSampler::start(
                endpoint.address,
                endpoint.port,
            ));
            self.udp_rtt_status = "Sampling UDP flow RTT every 30 seconds…".into();
        }
        while let Some(sampler) = &self.udp_rtt_sampler {
            match sampler.updates.try_recv() {
                Ok(Ok(estimate)) => {
                    self.udp_flow_rtt =
                        Some((monitor::now(), estimate.median_ms, estimate.samples));
                    self.udp_rtt_status =
                        format!("UDP flow RTT from {} paired replies", estimate.samples);
                    break;
                }
                Ok(Err(error)) => {
                    self.udp_rtt_status = error;
                    break;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.udp_rtt_sampler = None;
                    break;
                }
                Err(mpsc::TryRecvError::Empty) => break,
            }
        }
    }

    fn router_path_median(&self, seconds: i64) -> Option<f64> {
        let end = monitor::now();
        median(
            self.probes
                .iter()
                .filter(|probe| {
                    probe.target == "Router"
                        && probe.method == Method::Icmp
                        && (end - probe.time).num_seconds() <= seconds
                })
                .filter_map(|probe| probe.ms),
        )
    }

    pub(crate) fn server_latency_primary(&self, end: Timestamp) -> (String, &'static str) {
        let target = self
            .candidate
            .as_ref()
            .and_then(|endpoint| LatencyTarget::from_key(&endpoint.key(), &endpoint.transport));
        if let Some(target) = target {
            if let Some((seen, reply, time, method)) = self.server_ping {
                if seen == target && (end - time).num_seconds() <= 20 {
                    if let Some(ms) = reply {
                        return (format!("{ms:.0} ms"), method.label());
                    }
                    if method != ProbeMethod::Unmeasurable {
                        return ("No probe response".into(), method.label());
                    }
                }
            }
            #[cfg(windows)]
            if let Some(ms) = self.overlay_latency() {
                return (format!("{ms:.0} ms"), "Game overlay (same reading)");
            }
            #[cfg(windows)]
            if let Some((time, ms, _)) = self.udp_flow_rtt.filter(|(time, _, _)| {
                (end - *time).num_seconds() <= 45
            }) {
                return (format!("{ms:.0} ms"), "UDP flow RTT (Packet Monitor)");
            }
            if let Some((address, Some(ms), time)) = self.router_server_ping {
                if self
                    .candidate
                    .as_ref()
                    .is_some_and(|endpoint| endpoint.address == address)
                    && (end - time).num_seconds() <= 20
                {
                    return (format!("{ms:.0} ms"), "Router ICMP to server");
                }
            }
            if self.server_ping.is_some_and(|(seen, _, time, method)| {
                seen == target
                    && method == ProbeMethod::Unmeasurable
                    && (end - time).num_seconds() <= 20
            }) {
                return (
                    "Server RTT unavailable".into(),
                    "Game server blocks direct ICMP",
                );
            }
        }
        if let Some((_, Some(ms), _, method)) = self.server_ping {
            return (format!("{ms:.0} ms"), method.label());
        }
        (
            "Waiting for server RTT".into(),
            "Measuring from this PC",
        )
    }

    fn server_latency_for_map(&self) -> (String, &'static str) {
        let end = monitor::now();
        let (value, source) = self.server_latency_primary(end);
        (value, source)
    }

    fn request_location(&mut self, ip: Ipv4Addr) {
        let (tx, rx) = mpsc::channel();
        self.location_request = Some(rx);
        self.server_message = "Looking up endpoint location…".into();
        std::thread::spawn(move || {
            let _ = tx.send((ip, server::lookup(ip)));
        });
    }

    fn request_hostname(&mut self, ip: Ipv4Addr) {
        if self.hostname_request.is_some()
            || self.hostnames.contains_key(&ip)
            || self.no_hostname.contains(&ip)
        {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.hostname_request = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send((ip, server::reverse_dns(ip)));
        });
    }

    fn show_hostname(&self, ui: &mut egui::Ui, ip: Ipv4Addr) {
        let text = if let Some(host) = self.hostnames.get(&ip) {
            format!("Hostname: {host}")
        } else if self.no_hostname.contains(&ip) {
            "Hostname: no reverse DNS result".into()
        } else {
            "Hostname: resolving…".into()
        };
        ui.label(RichText::new(text).color(MUTED)).on_hover_text(
            "The network operator can publish a reverse DNS name for this IP. It does not verify who runs the game server."
        );
    }

    fn live_server(&mut self, ui: &mut egui::Ui) {
        panel().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new("Current server").size(21.0).strong());
            let Some(endpoint) = self.candidate.clone() else {
                let note = if self.capture.is_some() || self.external.is_some() {
                    "Waiting for a likely gameplay endpoint."
                } else {
                    "Monitoring network. Waiting for game activity."
                };
                ui.label(RichText::new(note).color(MUTED));
                return;
            };
            let key = endpoint.key();
            self.show_hostname(ui, endpoint.address);
            let location = self.locations.get(&endpoint.address);
            if let Some(location) = location {
                ui.label(RichText::new(location.label()).size(16.0).strong());
                if !location.network.is_empty() {
                    ui.label(RichText::new(&location.network).color(MUTED));
                }
            } else {
                ui.label("Location unavailable for this endpoint");
                if ui
                    .add_enabled(
                        self.location_request.is_none(),
                        egui::Button::new("Look up with IPinfo"),
                    )
                    .on_hover_text("Sends the current endpoint IP to IPinfo.")
                    .clicked()
                {
                    self.request_location(endpoint.address);
                }
                if !self.server_message.is_empty() {
                    ui.label(RichText::new(&self.server_message).color(MUTED).small());
                }
            }
            let Some(target) = LatencyTarget::from_key(&key, &endpoint.transport) else {
                return;
            };
            let end = monitor::now();
            let (latency, source) = self.server_latency_primary(end);
            let observed = self
                .observed_since
                .get(&key)
                .map(|(first, last)| format_duration((*last - *first).num_seconds()))
                .unwrap_or_else(|| "—".into());
            ui.horizontal_wrapped(|ui| {
                ui.label(format!("Server RTT: {latency} · {source}"))
                    .on_hover_text(
                        "Uses the best available server-path measurement. Path probes to router and the public internet stay separate.",
                    );
                ui.separator();
                ui.label(format!("Observed: {observed}"))
                    .on_hover_text("Time between the first and latest recent router observations.");
            });
            let cutoff = monitor::now() - chrono::Duration::seconds(180);
            let attempts = self.server_probe_history.iter().filter(|sample| {
                sample.target == target && sample.time >= cutoff
            }).collect::<Vec<_>>();
            let replies = attempts.iter().filter_map(|sample| sample.ms).collect::<Vec<_>>();
            let measurable: Vec<_> = attempts
                .iter()
                .filter(|sample| sample.method.counts_as_probe_miss())
                .collect();
            let missed = measurable.iter().filter(|sample| sample.ms.is_none()).count();
            if !measurable.is_empty() {
                ui.label(
                    RichText::new(format!(
                        "Direct probe loss {:.1}% · {missed}/{} measurable attempts missed · {}",
                        missed as f64 * 100.0 / measurable.len() as f64,
                        measurable.len(),
                        measurable
                            .last()
                            .map_or("unknown", |sample| sample.method.label())
                    ))
                    .color(if missed == 0 { MINT } else { AMBER })
                    .small(),
                )
                .on_hover_text(
                    "Only measurable direct attempts are included. UDP game servers without ICMP replies are reported separately and do not count as probe loss.",
                );
            }
            if let Some((grade, median, count)) = server::latency_grade(replies) {
                let color = match grade { "A" | "B" => MINT, "C" => AMBER, _ => RED };
                ui.label(RichText::new(format!("Latency grade {grade} · median {median:.0} ms")).color(color).strong())
                    .on_hover_text(format!("{count} replies in the last 3 minutes. A ≤30 ms, B ≤60 ms, C ≤100 ms, D >100 ms. Grades latency only."));
            } else {
                ui.label(RichText::new("Latency grade pending · needs 3 replies").color(MUTED).small());
            }
            if ui.button("Previous sessions on this endpoint").clicked() {
                self.open_server_history(key);
            }
        });
    }

    fn match_is_active(&self, _now: Timestamp) -> bool {
        if self.manual_cod_match {
            return true;
        }
        if self.auto_session.is_some() {
            return true;
        }
        #[cfg(windows)]
        if self.cod_hud_session && !self.cod_match_quiet(_now) {
            return true;
        }
        self.overlay_latency().is_some()
    }

    #[cfg(all(windows, feature = "web-ui"))]
    fn cod_telemetry_fresh(&self, now: Timestamp) -> bool {
        self.cod_ocr_enabled
            && (self.cod_ocr_latest.latency(now).is_some()
                || self.cod_ocr_latest.loss(now).is_some())
    }

    #[cfg(feature = "web-ui")]
    pub(crate) fn match_is_active_for_api(&self, now: Timestamp) -> bool {
        let recording = self.capture.is_some() || self.external.is_some();
        if !recording {
            return false;
        }
        if self.match_is_active(now) {
            return true;
        }
        #[cfg(windows)]
        {
            if self.cod_running == Some(true)
                && matches!(
                    self.game_profile,
                    monitor::GameProfile::Automatic | monitor::GameProfile::CallOfDuty
                )
                && self.cod_telemetry_fresh(now)
            {
                return true;
            }
            if self.candidate.is_some() && !self.cod_match_quiet(now) {
                return true;
            }
        }
        false
    }

    #[cfg(all(windows, feature = "web-ui"))]
    pub(crate) fn can_keep_cod_match(&self, now: Timestamp) -> bool {
        self.capture.is_some()
            && self.cod_running == Some(true)
            && matches!(
                self.game_profile,
                monitor::GameProfile::Automatic | monitor::GameProfile::CallOfDuty
            )
            && !self.match_is_active_for_api(now)
            && self.cod_match_quiet(now)
    }

    #[cfg(not(feature = "web-ui"))]
    fn live_session_phase(&self, now: Timestamp) -> live_session_ui::Phase {
        let recording = self.capture.is_some() || self.external.is_some();
        if recording && self.match_is_active(now) {
            live_session_ui::Phase::MatchActive
        } else {
            live_session_ui::Phase::Waiting
        }
    }

    #[cfg(not(feature = "web-ui"))]
    pub(crate) fn render_session_details(&mut self, ui: &mut egui::Ui) {
        ui.label(RichText::new("Session details").size(18.0).strong());
        ui.add_space(8.0);
        if self.glance_mode
            && dashboard_ui::glance_density_picker(ui, &mut self.glance_density)
        {
            self.save_glance_density();
        }
        self.connection_comparison(ui);
        #[cfg(windows)]
        {
            self.game_capture_health(ui);
            self.packet_monitor_controls(ui);
            if self.session_game() == "Call of Duty" {
                self.glance_cod_session_bar(ui);
            }
        }
        ui.add_space(12.0);
        self.telemetry(ui);
        egui::CollapsingHeader::new("Server map")
            .default_open(false)
            .show(ui, |ui| self.live_server_map(ui));
        ui.add_space(12.0);
        egui::CollapsingHeader::new("Endpoint details")
            .default_open(false)
            .show(ui, |ui| {
                self.session_header(ui);
                self.live_server(ui);
            });
        ui.add_space(12.0);
        egui::CollapsingHeader::new("Collector details")
            .default_open(false)
            .show(ui, |ui| {
                self.diagnostics_inspector(ui);
                ui.horizontal_wrapped(|ui| self.window_controls(ui));
                self.manual_recording(ui);
                if !self.message.is_empty() {
                    ui.label(&self.message);
                }
            });
    }

    #[cfg(not(feature = "web-ui"))]
    fn live(&mut self, ui: &mut egui::Ui) {
        if self.saving.is_some() {
            dashboard_ui::hero(ui, "LIVE SESSION", "Saving session", "");
            ui.label(RichText::new("Archiving probes and events before returning to standby.").color(MUTED));
            return;
        }
        if self.settings.is_none() || self.probe_engine.is_none() {
            self.standby_dashboard(ui);
            return;
        }
        if self.glance_in_game_overlay() {
            self.glance_live_dashboard(ui);
            return;
        }
        let now = monitor::now();
        let phase = self.live_session_phase(now);
        let mut details_open = self.live_session_details;
        live_session_ui::prepare(ui.ctx());
        live_session_ui::render(self, ui, phase, &mut details_open);
        self.live_session_details = details_open;
    }

    #[cfg(windows)]
    fn refresh_cod_overlay(&mut self) {
        if self
            .last_cod_check
            .is_none_or(|last| last.elapsed() >= Duration::from_secs(4))
        {
            self.cod_running = session::call_of_duty_running();
            self.last_cod_check = Some(Instant::now());
        }
        if self.cod_running == Some(false) {
            self.cod_hud = session::CodHud::default();
            self.cod_ocr_latest = cod_overlay::Latest::default();
            self.cod_ocr_phase = None;
            self.cod_ocr_loss = None;
            self.cod_ocr_failed = false;
            self.last_idle_packet_check = None;
            if self.capture.is_some() && self.session_game() == "Call of Duty" {
                self.pending_restart = None;
                self.add_event(
                    "Call of Duty closed".into(),
                    Severity::Info,
                    "Windows confirmed the game process exited. PacketBoss ended the recording.".into(),
                );
                self.finish();
            }
        }
        let now = monitor::now();
        if !self.cod_ocr_enabled {
            self.cod_ocr_worker = None;
            self.cod_ocr_loss = None;
            self.cod_ocr_status = "Disabled in Settings.".into();
            self.cod_ocr_failed = false;
            return;
        }
        if self.cod_running != Some(true) {
            self.cod_ocr_worker = None;
            self.cod_ocr_status = match self.cod_running {
                Some(false) => "Waiting for Call of Duty process.".into(),
                None => "Call of Duty process discovery unavailable.".into(),
                Some(true) => unreachable!(),
            };
            return;
        }
        if self.cod_ocr_failed {
            return;
        }
        if self.cod_ocr_worker.is_none() {
            match cod_overlay::Worker::start() {
                Ok(worker) => {
                    self.cod_ocr_worker = Some(worker);
                    self.cod_ocr_status = "Starting Windows OCR…".into();
                }
                Err(error) => {
                    self.cod_ocr_status = format!("Could not start Windows OCR: {error}");
                    self.cod_ocr_failed = true;
                }
            }
            return;
        }
        let mut readings = Vec::new();
        if let Some(worker) = &self.cod_ocr_worker {
            loop {
                match worker.readings.try_recv() {
                    Ok(reading) => readings.push(reading),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.cod_ocr_failed = true;
                        self.cod_ocr_status = "Windows OCR stopped.".into();
                        break;
                    }
                }
            }
        }
        for reading in readings {
            match reading {
                cod_overlay::Reading::Ready if !self.cod_ocr_failed => {
                    self.cod_ocr_status =
                        "Collector running · waiting for readable Call of Duty telemetry.".into();
                }
                cod_overlay::Reading::Ready => {}
                cod_overlay::Reading::Phase(time, label) => {
                    self.cod_ocr_phase = Some((time, label));
                }
                cod_overlay::Reading::HudAbsent(time) => {
                    if self.capture.is_some()
                        && self.session_game() == "Call of Duty"
                        && (0..=4).contains(&(now - time).num_seconds())
                    {
                        self.cod_match_end.observe_absence(time);
                    }
                }
                cod_overlay::Reading::Error(error) => {
                    self.cod_ocr_status = error;
                    self.cod_ocr_failed = true;
                }
                cod_overlay::Reading::Sample(sample) => {
                    if (0..=4).contains(&(now - sample.time).num_seconds()) {
                        self.record_cod_overlay(sample);
                        self.cod_ocr_status = if sample.latency.is_some() || sample.loss.is_some() {
                            "Fresh telemetry sample received.".into()
                        } else {
                            "Capture succeeded but no supported metric was recognized.".into()
                        };
                    }
                }
            }
        }
        if self.cod_ocr_failed {
            self.cod_ocr_worker = None;
        }
    }

    #[cfg(windows)]
    fn record_cod_overlay(&mut self, sample: cod_overlay::Sample) {
        self.cod_ocr_latest.update(sample);
        if self.cod_pre_match_phase(sample.time).is_none()
            && (sample.latency.is_some() || sample.loss.is_some())
            && self.cod_ocr_latest.latency(sample.time).is_some()
            && self.cod_ocr_latest.loss(sample.time).is_some()
        {
            self.cod_hud.observe(sample.time);
        }
        if self.capture.is_some()
            && self.session_game() == "Call of Duty"
            && (sample.latency.is_some() || sample.loss.is_some())
        {
            self.cod_match_end.observe_hud(self.cod_hud.sustained(sample.time));
        }
        if let Some(capture) = &self.capture {
            self.cod_ocr_counts[0] += 1;
            self.cod_ocr_counts[1] += usize::from(sample.latency.is_some());
            self.cod_ocr_counts[2] += usize::from(sample.loss.is_some());
            let endpoint = self
                .candidate
                .as_ref()
                .map(Endpoint::key)
                .unwrap_or_default();
            if let Err(error) = cod_overlay::record(capture, &endpoint, sample) {
                self.message = format!("Call of Duty telemetry log: {error}");
            }
        }
        let Some(loss) = sample.loss else { return };
        if loss == 0.0 {
            self.cod_ocr_loss = None;
            return;
        }
        let already_reported = self
            .cod_ocr_loss
            .is_some_and(|previous| (sample.time - previous).num_seconds() <= 5);
        self.cod_ocr_loss = Some(sample.time);
        if already_reported {
            return;
        }
        let latency = sample
            .latency
            .map_or_else(|| "unavailable".into(), |value| format!("{value:.0} ms"));
        let evidence = network_check_labels(&self.probes, sample.time)
            .map(|(name, value)| format!("{name} {value}"))
            .join(", ");
        let traffic = passive_traffic(&self.endpoints, self.candidate.as_ref(), sample.time);
        let detail = format!(
            "Call of Duty reported {loss:.1}% loss and {latency} latency at {}. Independent checks in the preceding 15 seconds: {evidence}. Passive router counters: {traffic}.",
            sample.time.format("%H:%M:%S"),
        );
        self.add_event(
            "Game-reported packet loss".into(),
            if loss >= 10.0 {
                Severity::High
            } else {
                Severity::Warning
            },
            detail,
        );
        if self.desktop_alerts {
            self.pending_attention = true;
        }
        if self.audio_gate.allow(
            self.audio_alerts,
            true,
            Burst::RepeatedMisses,
            Instant::now(),
        ) {
            alerts::play_loss_alert();
        }
    }

    fn overlay_latency(&self) -> Option<f64> {
        #[cfg(windows)]
        return (self.cod_ocr_enabled && self.session_game() == "Call of Duty")
            .then(|| self.cod_ocr_latest.latency(monitor::now()))
            .flatten();
        #[cfg(not(windows))]
        None
    }

    fn is_standby_page(&self) -> bool {
        self.view == View::Live && self.selected_server.is_none() && self.capture.is_none() && self.external.is_none()
    }

    #[cfg(not(feature = "web-ui"))]
    fn glance_in_game_overlay(&self) -> bool {
        self.glance_mode
            && self.view == View::Live
            && self.selected_server.is_none()
            && (self.capture.is_some() || self.external.is_some())
            && self.glance_density != glance::GlanceDensity::Full
    }

    fn save_glance_density(&mut self) {
        if let Some(root) = &self.workspace {
            if let Err(error) = fs::write(
                root.join("work/packetboss-glance-density.txt"),
                self.glance_density.to_pref(),
            ) {
                self.message = format!("Could not save glance size: {error}");
            }
        }
    }

    fn window_controls(&mut self, ui: &mut egui::Ui) {
        if ui.checkbox(&mut self.pin, "Always on top").changed() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::WindowLevel(if self.pin {
                egui::WindowLevel::AlwaysOnTop
            } else {
                egui::WindowLevel::Normal
            }));
            if let Some(root) = &self.workspace {
                if let Err(error) = fs::write(
                    root.join("work/packetboss-always-on-top.txt"),
                    self.pin.to_string(),
                ) {
                    self.message =
                        format!("Could not save always-on-top preference: {error}");
                }
            }
        }
        if ui.button("Minimize to taskbar").on_hover_text("Keep monitoring in the background.").clicked() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }
    }

    fn apply_path_targets(&mut self) -> Result<(), String> {
        let Some(root) = &self.workspace else {
            return Err("Workspace settings are not available.".into());
        };
        let mut settings = self.settings.clone().unwrap_or_default();
        let router = parse_required_ipv4(&self.path_router, "router LAN IP")?;
        let isp_first = parse_optional_ipv4(&self.path_isp_first, "ISP first hop")?;
        let isp_upstream = parse_optional_ipv4(&self.path_isp_upstream, "ISP upstream")?;
        settings.router = router;
        settings.isp_first_hop = isp_first;
        settings.isp_upstream = isp_upstream;
        monitor::Settings::write(root, &settings)?;
        self.probe_engine = Some(ProbeEngine::start(settings.clone()));
        self.settings = Some(settings);
        Ok(())
    }

    fn start_path_target_test(&mut self) {
        let router = parse_required_ipv4(&self.path_router, "router LAN IP");
        let isp_first = parse_optional_ipv4(&self.path_isp_first, "ISP first hop");
        let isp_upstream = parse_optional_ipv4(&self.path_isp_upstream, "ISP upstream");
        let (router, isp_first, isp_upstream) = match (router, isp_first, isp_upstream) {
            (Ok(router), Ok(isp_first), Ok(isp_upstream)) => (router, isp_first, isp_upstream),
            (Err(error), _, _) | (_, Err(error), _) | (_, _, Err(error)) => {
                self.path_test_status = error;
                return;
            }
        };
        let (tx, rx) = mpsc::channel();
        self.path_test_request = Some(rx);
        self.path_test_status = "Testing path targets…".into();
        std::thread::spawn(move || {
            let format_ping = |label: &str, address: Ipv4Addr| match monitor::ping(address) {
                Some(ms) => format!("{label} {address}: {ms:.1} ms"),
                None => format!("{label} {address}: no reply"),
            };
            let mut lines = vec![format_ping("Router", router)];
            match isp_first {
                Some(address) => lines.push(format_ping("ISP first hop", address)),
                None => lines.push("ISP first hop: not set".into()),
            }
            match isp_upstream {
                Some(address) => lines.push(format_ping("ISP upstream", address)),
                None => lines.push("ISP upstream: not set".into()),
            }
            let _ = tx.send(lines.join(" · "));
        });
    }

    #[cfg(not(feature = "web-ui"))]
    fn path_probe_controls(&mut self, ui: &mut egui::Ui) {
        ui.label(RichText::new("Path probe targets").strong());
        ui.label(
            RichText::new(
                "Router is required. Set ISP hops so the ISP KPI can separate first-hop and upstream loss from the public internet.",
            )
            .small()
            .color(MUTED),
        );
        egui::Grid::new("path_probe_targets")
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                ui.label("Router LAN IP");
                ui.add(
                    egui::TextEdit::singleline(&mut self.path_router).desired_width(160.0),
                );
                ui.end_row();
                ui.label("ISP first hop");
                ui.add(
                    egui::TextEdit::singleline(&mut self.path_isp_first)
                        .hint_text("optional")
                        .desired_width(160.0),
                );
                ui.end_row();
                ui.label("ISP upstream");
                ui.add(
                    egui::TextEdit::singleline(&mut self.path_isp_upstream)
                        .hint_text("optional")
                        .desired_width(160.0),
                );
                ui.end_row();
            });
        ui.horizontal_wrapped(|ui| {
            if ui
                .button("Save path targets")
                .on_hover_text("Writes these addresses and restarts continuous path probes.")
                .clicked()
            {
                match self.apply_path_targets() {
                    Ok(()) => {
                        self.message =
                            "Path targets saved. Continuous probes now use the new addresses.".into();
                        self.path_test_status.clear();
                    }
                    Err(error) => self.message = error,
                }
            }
            let testing = self.path_test_request.is_some();
            if ui
                .add_enabled(!testing, egui::Button::new("Test path targets"))
                .on_hover_text("ICMP each configured address once.")
                .clicked()
            {
                self.start_path_target_test();
            }
            if ui
                .add_enabled(!testing, egui::Button::new("Suggest ISP hops"))
                .on_hover_text(
                    "Runs a short traceroute toward 1.1.1.1 and fills the first public hops.",
                )
                .clicked()
            {
                self.start_isp_hop_suggest();
            }
        });
        if !self.path_test_status.is_empty() {
            ui.label(RichText::new(&self.path_test_status).small().color(MUTED));
        }
        ui.add_space(8.0);
    }

    fn start_isp_hop_suggest(&mut self) {
        let router = parse_optional_ipv4(&self.path_router, "router LAN IP")
            .ok()
            .flatten()
            .or_else(|| self.settings.as_ref().map(|settings| settings.router));
        let (tx, rx) = mpsc::channel();
        self.path_test_request = Some(rx);
        self.path_test_status = "Tracing path for ISP hop suggestions…".into();
        std::thread::spawn(move || {
            let message = match monitor::suggest_isp_hops(router) {
                Ok((first, upstream)) => {
                    let mut text = format!("SUGGEST|{first}");
                    if let Some(upstream) = upstream {
                        text.push('|');
                        text.push_str(&upstream.to_string());
                    }
                    text
                }
                Err(error) => error,
            };
            let _ = tx.send(message);
        });
    }

    #[cfg(not(feature = "web-ui"))]
    fn setup_controls(&mut self, ui: &mut egui::Ui) {
        self.path_probe_controls(ui);
        #[cfg(windows)]
        if ui.checkbox(&mut self.launch_admin, "Request administrator access on launch")
            .on_hover_text("Windows asks for approval when PacketBoss opens. If declined, PacketBoss opens as a standard user.")
            .changed()
        {
            if let Some(root) = &self.workspace {
                if let Err(error) = fs::write(root.join("work/packetboss-launch-admin.txt"), self.launch_admin.to_string()) {
                    self.message = format!("Could not save administrator launch preference: {error}");
                }
            }
        }
        if ui
            .checkbox(
                &mut self.glance_mode,
                "Glance layout for second monitor (live session)",
            )
            .on_hover_text(
                "Shows large health, game, and path status during recording. Full charts stay under Full session details.",
            )
            .changed()
        {
            if let Some(root) = &self.workspace {
                if let Err(error) = fs::write(
                    root.join("work/packetboss-glance-mode.txt"),
                    self.glance_mode.to_string(),
                ) {
                    self.message = format!("Could not save glance layout preference: {error}");
                }
            }
        }
        if self.glance_mode {
            ui.indent("glance_density", |ui| {
                if dashboard_ui::glance_density_picker(ui, &mut self.glance_density) {
                    self.save_glance_density();
                }
            });
        }
        #[cfg(windows)]
        {
            if ui.checkbox(&mut self.full_packet_capture_enabled, "Capture Call of Duty matches with Packet Monitor")
                .on_hover_text("Saves a bounded 128 MB circular packet trace per recording. Launch PacketBoss as administrator once for automatic capture across matches.")
                .changed() {
                if let Some(root) = &self.workspace {
                    if let Err(error) = fs::write(root.join("work/packetboss-full-packet-capture.txt"), self.full_packet_capture_enabled.to_string()) {
                        self.message = format!("Could not save Packet Monitor preference: {error}");
                    }
                }
            }
            if self.full_packet_capture_enabled && !self.packet_monitor_elevated {
                ui.label(RichText::new("For full-match capture, close PacketBoss and reopen it using Run as administrator.").small().color(AMBER));
            }
        }
        #[cfg(windows)]
        {
            let mut enabled = self.start_with_windows.as_ref().copied().unwrap_or(false);
            if ui
                .checkbox(&mut enabled, "Start with Windows")
                .on_hover_text("Opens this PacketBoss executable when you sign in to Windows.")
                .changed()
            {
                match startup::set_enabled(enabled) {
                    Ok(()) => self.start_with_windows = Ok(enabled),
                    Err(error) => {
                        self.message = format!("Could not update Windows startup: {error}")
                    }
                }
            }
            if let Err(error) = &self.start_with_windows {
                ui.label(
                    RichText::new(format!("Could not read Windows startup: {error}")).color(AMBER),
                );
            }
        }
        #[cfg(windows)]
        if ui.checkbox(&mut self.cod_ocr_enabled, "Read Call of Duty telemetry (OCR)")
            .on_hover_text("Reads the top of the foreground Call of Duty window locally about once per second during a detected match. Enable Ping and Packet Loss in the game.")
            .changed()
        {
            if let Some(root) = &self.workspace {
                if let Err(error) = fs::write(
                    root.join("work/packetboss-cod-ocr.txt"),
                    self.cod_ocr_enabled.to_string(),
                ) {
                    self.message = format!("Could not save OCR preference: {error}");
                }
            }
        }
        ui.horizontal_wrapped(|ui| {
            ui.label("Detection profile");
            let can_edit =
                self.capture.is_none() && self.saving.is_none() && self.external.is_none();
            ui.add_enabled_ui(can_edit, |ui| {
                let previous = self.game_profile;
                let old_port = self.game_port;
                egui::ComboBox::from_id_salt("game_profile")
                    .selected_text(previous.name())
                    .show_ui(ui, |ui| {
                        for profile in GameProfile::OPTIONS {
                            ui.selectable_value(&mut self.game_profile, profile, profile.name());
                        }
                    });
                if self.game_profile != previous {
                    if let Some(port) = self.game_profile.remote_port() {
                        self.game_port = port;
                    }
                }
                if self.game_profile.accepts_custom_port() {
                    ui.label("Server port");
                    ui.add(egui::DragValue::new(&mut self.game_port).range(1..=65535));
                }
                if self.game_profile != previous || self.game_port != old_port {
                    self.watch = session::GameWatch::default();
                    self.auto_suppressed = None;
                }
                if ui
                    .checkbox(&mut self.auto_detect, "Auto-detect games")
                    .changed()
                {
                    self.watch = session::GameWatch::default();
                }
            });
            ui.separator();
            ui.label(RichText::new("Server detection").strong());
            ui.label(
                RichText::new("PC-first: local game sockets, direct probes, and (on Windows) Packet Monitor.")
                    .small()
                    .color(MUTED),
            );
            if ui
                .checkbox(
                    &mut self.router_enrichment,
                    "Router enrichment (SSH conntrack)",
                )
                .on_hover_text(
                    "Optional. Read game flows from your router and ICMP from the WAN side when the PC cannot reach the server.",
                )
                .changed()
            {
                if let Some(root) = &self.workspace {
                    let value = if self.router_enrichment { "true" } else { "false" };
                    if let Err(error) = fs::write(
                        root.join("work/packetboss-router-enrichment.txt"),
                        value,
                    ) {
                        self.message =
                            format!("Could not save router enrichment preference: {error}");
                    }
                }
            }
            if ui.button("Set up router SSH…").clicked() {
                if let Some(settings) = &self.settings {
                    self.router_wizard.open_with_settings(settings);
                } else {
                    self.message = "Workspace settings are not available.".into();
                }
            }
            if ui
                .checkbox(&mut self.auto_locate, "Auto-locate servers")
                .on_hover_text(
                    "Sends detected public server IPs to IPinfo to show estimated locations.",
                )
                .changed()
            {
                if let Some(root) = &self.workspace {
                    if let Err(error) = fs::write(
                        root.join("work/packetboss-auto-locate.txt"),
                        self.auto_locate.to_string(),
                    ) {
                        self.message = format!("Could not save location preference: {error}");
                    }
                }
            }
            if ui.checkbox(&mut self.desktop_alerts, "Desktop attention alerts")
                .on_hover_text("Requests attention in the Dock or taskbar for new probe issues during a session.")
                .changed()
            {
                if let Some(root) = &self.workspace {
                    if let Err(error) = fs::write(root.join("work/packetboss-desktop-alerts.txt"), self.desktop_alerts.to_string()) {
                        self.message = format!("Could not save desktop alert preference: {error}");
                    }
                }
            }
            if ui
                .checkbox(&mut self.audio_alerts, "Audible loss alerts")
                .on_hover_text(
                    "Plays the PacketBoss chime when a new probe or game-reported loss event occurs during a capture.",
                )
                .changed()
            {
                if let Some(root) = &self.workspace {
                    if let Err(error) = fs::write(
                        root.join("work/packetboss-audio-alerts.txt"),
                        self.audio_alerts.to_string(),
                    ) {
                        self.message = format!("Could not save sound preference: {error}");
                    }
                }
            }
            if ui.button("Test sound").clicked() {
                alerts::play_loss_alert();
            }
        });
    }

    fn connection_comparison(&self, ui: &mut egui::Ui) {
        let now = monitor::now();
        #[cfg(windows)]
        let game_loss = (self.cod_ocr_enabled && self.session_game() == "Call of Duty")
            .then(|| self.cod_ocr_latest.loss_sample(now))
            .flatten();
        #[cfg(not(windows))]
        let game_loss: Option<(Timestamp, f64)> = None;
        let end = game_loss.map_or(now, |(time, _)| time);
        let start = end - chrono::Duration::seconds(15);
        let checks = network_check_counts(&self.probes, end);
        let missed: usize = checks.iter().map(|(missed, _)| missed).sum();
        let total: usize = checks.iter().map(|(_, total)| total).sum();
        let target = self
            .candidate
            .as_ref()
            .and_then(|endpoint| LatencyTarget::from_key(&endpoint.key(), &endpoint.transport));
        let direct =
            self.server_probe_history.iter().rev().find(|sample| {
                Some(sample.target) == target && (start..=end).contains(&sample.time)
            });
        let direct_ping = match direct {
            Some(sample) if sample.ms.is_some() => {
                format!("{} · {}", format_ms(sample.ms), sample.method.label())
            }
            Some(sample) if sample.method == ProbeMethod::Unmeasurable => {
                "ICMP unavailable from this PC".into()
            }
            Some(_) => "No probe response".into(),
            None if target.is_none() => "Server unconfirmed".into(),
            None => "Waiting for a fresh result".into(),
        };
        let (primary_latency, primary_source) = self.server_latency_primary(end);
        let router_path = self
            .router_path_median(15)
            .map_or_else(|| "—".into(), |ms| format!("{ms:.0} ms"));
        #[cfg(windows)]
        let udp_flow = self
            .udp_flow_rtt
            .filter(|(time, _, _)| (end - *time).num_seconds() <= 45)
            .map(|(_, ms, samples)| format!("{ms:.0} ms ({samples} pairs)"));
        #[cfg(not(windows))]
        let udp_flow: Option<String> = None;
        let router_to_server = self
            .router_server_ping
            .filter(|(ip, _, time)| {
                self.candidate
                    .as_ref()
                    .is_some_and(|endpoint| endpoint.address == *ip)
                    && (end - *time).num_seconds() <= 20
            })
            .map(|(_, ms, _)| match ms {
                Some(value) => format!("{value:.0} ms"),
                None => "No router ICMP reply".into(),
            });
        let (summary, color) = match game_loss {
            None => ("Game loss reading unavailable", MUTED),
            Some(_) if total == 0 => ("Waiting for independent network checks", MUTED),
            Some((_, 0.0)) if missed > 0 => {
                ("Game reports 0% loss · some network checks missed", AMBER)
            }
            Some((_, 0.0)) => (
                "Game reports 0% loss · sampled network checks replied",
                MINT,
            ),
            Some(_) if missed > 0 => ("Game reports loss · some network checks also missed", AMBER),
            Some(_) => ("Game reports loss · sampled network checks replied", AMBER),
        };
        panel().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let metric = |ui: &mut egui::Ui, value: String, label, color| {
                ui.label(RichText::new(value).size(32.0).strong().color(color));
                ui.label(RichText::new(label).color(MUTED));
            };
            let game = |ui: &mut egui::Ui| {
                ui.strong("Server path latency");
                if let Some(target) = target {
                    ui.label(RichText::new(format!("Match endpoint · {}:{}", target.address, target.port)).small().monospace());
                }
                metric(&mut *ui, primary_latency.clone(), primary_source, MINT);
                ui.label(
                    RichText::new(match target {
                        Some(target) if target.tcp => format!("PC checks · ICMP {} / TCP {}:{} · {direct_ping}", target.address, target.address, target.port),
                        Some(target) => format!("PC check · ICMP {} · {direct_ping}", target.address),
                        None => format!("PC check · {direct_ping}"),
                    })
                        .small()
                        .color(MUTED),
                )
                .on_hover_text(
                    "When ICMP to the game server is blocked, PacketBoss prefers game overlay, UDP flow RTT, then router ICMP to the server.",
                );
                match udp_flow.as_ref() {
                    Some(value) => {
                        ui.label(
                            RichText::new(format!("UDP flow RTT · {value}"))
                                .small()
                                .color(MUTED),
                        );
                    }
                    #[cfg(windows)]
                    None if !self.udp_rtt_status.is_empty() => {
                        ui.label(RichText::new(&self.udp_rtt_status).small().color(MUTED));
                    }
                    _ => {}
                }
                if let Some(value) = router_to_server.clone() {
                    ui.label(
                        RichText::new(format!("Router ICMP to server · {value}"))
                            .small()
                            .color(MUTED),
                    );
                }
                ui.add_space(6.0);
                ui.strong("Game reports");
                ui.columns(2, |columns| {
                    metric(
                        &mut columns[0],
                        format_ms(self.overlay_latency()),
                        "Latency",
                        INK,
                    );
                    metric(
                        &mut columns[1],
                        game_loss.map_or_else(|| "—".into(), |(_, loss)| format!("{loss:.1}%")),
                        "Packet loss",
                        if game_loss.is_some_and(|(_, loss)| loss > 0.0) {
                            AMBER
                        } else {
                            INK
                        },
                    );
                });
                #[cfg(windows)]
                if self.session_game() == "Call of Duty" && !self.cod_ocr_enabled {
                    ui.label(
                        RichText::new(
                            "Enable Call of Duty telemetry OCR in Settings for overlay latency when direct ICMP fails.",
                        )
                        .small()
                        .color(MUTED),
                    );
                }
            };
            let probes = |ui: &mut egui::Ui| {
                ui.strong("Path probes (independent)");
                metric(&mut *ui, router_path, "Router ICMP median · 15 s", TEAL);
                for (name, value) in network_check_labels(&self.probes, end) {
                    ui.label(format!("{name} · {value}"));
                }
            };
            if ui.available_width() >= 640.0 {
                ui.columns(2, |columns| {
                    panel().show(&mut columns[0], game);
                    panel().show(&mut columns[1], probes);
                });
            } else {
                panel().show(ui, game);
                ui.add_space(8.0);
                panel().show(ui, probes);
            }
            ui.add_space(8.0);
            panel().fill(if color == AMBER { Color32::from_rgb(56, 40, 19) } else { PANEL }).stroke(Stroke::new(1.0_f32, color)).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new(summary).size(18.0).color(color).strong());
                });
            });
            let window = if game_loss.is_some() {
                format!(
                    "Network checks cover the 15 seconds ending at the game loss reading ({}).",
                    end.format("%H:%M:%S")
                )
            } else {
                "Network checks cover the latest 15 seconds.".into()
            };
            ui.label(RichText::new(window).small().color(MUTED));
            ui.label(format!("Passive game traffic · {}", passive_traffic(&self.endpoints, self.candidate.as_ref(), end)))
                .on_hover_text("Packet counter changes seen by the router for one flow. Offloading may hide traffic. Counters do not measure latency or packet loss.");
        });
    }

    #[cfg(windows)]
    fn cod_pre_match_phase(&self, now: Timestamp) -> Option<&'static str> {
        if !self.cod_ocr_enabled || self.cod_running != Some(true) {
            return None;
        }
        self.cod_ocr_phase
            .filter(|(time, _)| (0..=4).contains(&(now - *time).num_seconds()))
            .map(|(_, label)| label)
    }

    #[cfg(windows)]
    fn refresh_cod_match_end(&mut self, now: Timestamp) {
        let Some(capture) = self.capture.as_ref() else { return };
        if self.session_game() != "Call of Duty" || !self.cod_ocr_enabled {
            return;
        }
        let phase = self.cod_pre_match_phase(now).filter(|_| {
            self.cod_ocr_phase.is_some_and(|(time, _)| time > capture.started)
        });
        let recent_traffic = self.auto_session.as_ref().is_some_and(|session| {
            (0..8).contains(&(now - session.last_active).num_seconds())
        });
        let (label, reason) = if phase == Some("Post-match screen") {
            ("Post-match screen", "OCR recognized the post-match screen.")
        } else if self.cod_match_end.saw_hud && phase.is_some() && !recent_traffic {
            ("Back in lobby", "OCR recognized a pre-match screen after the game HUD was visible.")
        } else if !recent_traffic && self.cod_match_end.absence_seconds(now)
            .is_some_and(|seconds| seconds >= session::COD_HUD_END_SECONDS)
        {
            ("Match ended · game open", "The HUD was absent in foreground game frames for 20 seconds, with no recent match traffic.")
        } else {
            return;
        };

        self.pending_restart = None;
        self.suppress_current_endpoint();
        self.cod_ended_label = Some(label);
        self.add_event("Match ended".into(), Severity::Info, reason.into());
        self.finish();
    }

    #[cfg(windows)]
    fn refresh_cod_hud_session(&mut self, now: Timestamp) {
        let pre_match = self.cod_pre_match_phase(now).is_some();
        if !self.auto_detect
            || !self.cod_ocr_enabled
            || self.cod_running != Some(true)
            || !matches!(self.game_profile, GameProfile::Automatic | GameProfile::CallOfDuty)
            || self.capture.is_some()
            || self.external.is_some()
            || self.saving.is_some()
            || self.close_after_save
            || pre_match
            || !self.cod_hud.sustained(now)
        {
            return;
        }
        // Let an in-flight traffic check finish so it can still provide the server.
        if self.packet_monitor_request.is_some() {
            return;
        }
        self.start();
        if let Some(stamp) = self.capture.as_ref().map(|capture| capture.stamp.clone()) {
            self.cod_hud_session = true;
            self.cod_match_end.observe_hud(true);
            self.add_event(
                "Game HUD detected".into(),
                Severity::Info,
                "Sustained ping and packet-loss readings started the recording. The game server is unconfirmed.".into(),
            );
            if self.packet_monitor_elevated {
                self.request_packet_confirmation(stamp, "Game HUD detected · checking for a server…");
            }
        }
    }

    #[cfg(windows)]
    fn check_for_existing_match(&mut self) {
        let now = monitor::now();
        let hud_visible = self.cod_ocr_enabled
            && self.cod_ocr_latest.latency(now).is_some()
            && self.cod_ocr_latest.loss(now).is_some();
        let interval = Duration::from_secs(if hud_visible { 15 } else { 32 });
        if self.last_idle_packet_check.is_some_and(|last| last.elapsed() < interval)
            || self.capture.is_some()
            || !self.auto_detect
            || !self.packet_monitor_elevated
            || self.cod_running != Some(true)
            || self.external.is_some()
            || self.saving.is_some()
            || self.packet_monitor_request.is_some()
            || self.cod_pre_match_phase(now).is_some()
            || !matches!(self.game_profile, GameProfile::Automatic | GameProfile::CallOfDuty)
        {
            return;
        }
        self.last_idle_packet_check = Some(Instant::now());
        let status = if hud_visible {
            "Game telemetry visible · verifying match traffic…"
        } else {
            "Checking for sustained match traffic…"
        };
        self.request_packet_confirmation(String::new(), status);
    }

    #[cfg(windows)]
    fn check_packet_monitor(&mut self) {
        let Some(result) = self
            .packet_monitor_request
            .as_ref()
            .map(mpsc::Receiver::try_recv)
        else {
            return;
        };
        match result {
            Ok((stamp, result)) => {
                self.packet_monitor_request = None;
                let startup_check = stamp.is_empty();
                if startup_check {
                    if !self.auto_detect || self.capture.is_some() || self.external.is_some()
                        || self.saving.is_some() || self.cod_running != Some(true)
                        || self.cod_pre_match_phase(monitor::now()).is_some()
                        || !matches!(self.game_profile, GameProfile::Automatic | GameProfile::CallOfDuty)
                    {
                        self.packet_monitor_status.clear();
                        return;
                    }
                    let (flow, _) = match &result {
                        Ok(result) => result,
                        Err(error) => {
                            self.packet_monitor_status = if error.kind() == io::ErrorKind::NotFound {
                                "No match confirmed by the traffic check.".into()
                            } else {
                                format!("Packet Monitor: {error}")
                            };
                            return;
                        }
                    };
                    if self.auto_suppressed.as_deref() == Some(format!("{}:{}", flow.address, flow.port).as_str())
                    {
                        self.packet_monitor_status = "No sustained match flow found.".into();
                        return;
                    }
                    self.start();
                    self.startup_match_checked = true;
                }
                let Some(capture) = &self.capture else { return };
                if !startup_check && capture.stamp != stamp {
                    return;
                }
                if self.cod_hud_session && self.cod_pre_match_phase(monitor::now()).is_some() {
                    return;
                }
                match result {
                    Ok((flow, rtt)) => {
                        let time = monitor::now();
                        let endpoint = self
                            .endpoints
                            .iter()
                            .rev()
                            .find(|endpoint| {
                                endpoint.address == flow.address
                                    && endpoint.port == flow.port
                                    && endpoint.transport == "udp"
                            })
                            .cloned()
                            .unwrap_or(Endpoint {
                                game: Some(GameProfile::CallOfDuty),
                                time,
                                address: flow.address,
                                port: flow.port,
                                transport: "udp".into(),
                                ttl: 0,
                                assured: true,
                                local_port: Some(3074),
                                packets: None,
                                reply_packets: None,
                                bytes: None,
                                reply_bytes: None,
                            });
                        let previous = self.candidate.as_ref().map(Endpoint::key);
                        self.session_candidates.clear();
                        self.session_candidates.insert(endpoint.key());
                        if let Some(active) = &mut self.auto_session {
                            active.endpoint = endpoint.clone();
                            active.last_active = time;
                        } else if startup_check || self.cod_hud_session {
                            self.auto_session = Some(session::AutomaticSession {
                                endpoint: endpoint.clone(),
                                last_active: time,
                            });
                            self.add_event(
                                "Game detected".into(),
                                Severity::Info,
                                format!(
                                    "Packet Monitor confirmed sustained two-way gameplay traffic on {}.",
                                    endpoint.key()
                                ),
                            );
                        }
                        self.startup_match_checked = true;
                        self.endpoint_override = Some(endpoint.clone());
                        self.candidate = Some(endpoint);
                        if let Some(estimate) = rtt {
                            self.udp_flow_rtt =
                                Some((time, estimate.median_ms, estimate.samples));
                        }
                        self.packet_monitor_status = format!(
                            "Capture: {}:{} · {} incoming / {} outgoing UDP packets{}",
                            flow.address,
                            flow.port,
                            flow.incoming,
                            flow.outgoing,
                            rtt.map_or_else(String::new, |estimate| format!(
                                " · median UDP RTT {:.0} ms ({} pairs)",
                                estimate.median_ms, estimate.samples
                            ))
                        );
                        let previous = previous.as_deref().unwrap_or("unconfirmed");
                        self.add_event(
                            "Endpoint checked with Packet Monitor".into(),
                            Severity::Info,
                            format!(
                                "{} in {} seconds. Previous endpoint: {previous}.",
                                self.packet_monitor_status,
                                if startup_check || (self.cod_hud_session && self.packet_monitor_elevated) { packet_monitor::MATCH_CHECK_SECONDS } else { 20 }
                            ),
                        );
                    }
                    Err(error) => self.packet_monitor_status = format!("Packet Monitor: {error}"),
                }
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.packet_monitor_request = None;
                self.packet_monitor_status = "Packet Monitor worker exited.".into();
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }

    #[cfg(windows)]
    fn refresh_full_packet_capture(&mut self) {
        if let Some(capture) = &self.full_packet_capture {
            if let Some(result) = capture.ready() {
                self.packet_monitor_status = match result {
                    Ok(()) => "Packet Monitor recording this match".into(),
                    Err(error) => format!("Packet Monitor could not start: {error}"),
                };
            }
            return;
        }
        if self.full_packet_capture_enabled
            && self.packet_monitor_elevated
            && self.packet_monitor_request.is_none()
            && self.session_game() == "Call of Duty"
        {
            if let Some(capture) = &self.capture {
                let folder = capture
                    .output
                    .join(format!("PacketBoss Packet Monitor - {}", capture.stamp));
                self.full_packet_capture = Some(packet_monitor::MatchCapture::start(folder));
                self.packet_monitor_status = "Starting full-match Packet Monitor…".into();
            }
        }
    }

    #[cfg(windows)]
    fn can_check_match_server(&self) -> bool {
        self.session_game() == "Call of Duty" && self.capture.is_some()
            && self.packet_monitor_request.is_none() && self.full_packet_capture.is_none()
    }

    #[cfg(windows)]
    fn check_match_server(&mut self) {
        if self.can_check_match_server() {
            if let Some(capture) = &self.capture {
                self.request_packet_confirmation(
                    capture.stamp.clone(), "Waiting for a Call of Duty traffic sample…",
                );
            }
        }
    }

    #[cfg(windows)]
    fn packet_monitor_controls(&mut self, ui: &mut egui::Ui) {
        if self.session_game() != "Call of Duty" {
            return;
        }
        if self.capture.is_some() {
            if ui.add_enabled(self.can_check_match_server(), egui::Button::new("Confirm server with Packet Monitor"))
                .on_hover_text("Captures 20 seconds of Call of Duty UDP traffic on port 3074. Windows asks for administrator approval.")
                .clicked()
            {
                self.check_match_server();
            }
        }
        if !self.packet_monitor_status.is_empty() {
            ui.label(
                RichText::new(&self.packet_monitor_status)
                    .small()
                    .color(MUTED),
            );
        }
    }

    fn spike_summary_text(&self) -> String {
        if let Some((time, message, severity)) = &self.spike_banner {
            let endpoint = self
                .candidate
                .as_ref()
                .map(Endpoint::key)
                .unwrap_or_else(|| "server unconfirmed".into());
            return format!(
                "PacketBoss spike · {} · {} · {} · endpoint {endpoint}",
                time.format("%Y-%m-%d %H:%M:%S %:z"),
                severity.label(),
                message
            );
        }
        self.notes
            .iter()
            .find(|event| glance::event_is_spike_worthy(&event.summary, event.severity))
            .map(|event| {
                let endpoint = event
                    .endpoint
                    .clone()
                    .or_else(|| self.candidate.as_ref().map(Endpoint::key))
                    .unwrap_or_else(|| "server unconfirmed".into());
                format!(
                    "PacketBoss spike · {} · {} · {}{} · endpoint {endpoint}",
                    event.time.format("%Y-%m-%d %H:%M:%S %:z"),
                    event.severity.label(),
                    event.summary,
                    if event.detail.is_empty() {
                        String::new()
                    } else {
                        format!(" — {}", event.detail)
                    }
                )
            })
            .unwrap_or_else(|| "No recent spike summary available.".into())
    }

    fn copy_spike_button(&mut self, ui: &mut egui::Ui) {
        let available = self.spike_banner.is_some()
            || self
                .notes
                .iter()
                .any(|event| glance::event_is_spike_worthy(&event.summary, event.severity));
        if ui
            .add_enabled(available, egui::Button::new("Copy last spike"))
            .on_hover_text("Copy the latest loss or probe spike summary for a quick paste.")
            .clicked()
        {
            ui.ctx().copy_text(self.spike_summary_text());
            self.message = if available {
                "Copied spike summary.".into()
            } else {
                "No recent spike summary available.".into()
            };
        }
    }

    fn glance_match_label(&self, _time: Timestamp) -> (&'static str, Color32) {
        if self.manual_cod_match {
            return ("In match", MINT);
        }
        #[cfg(windows)]
        if self.cod_match_quiet(_time) {
            return ("Match uncertain", AMBER);
        }
        if self.auto_session.is_some() {
            return ("Server detected", TEAL);
        }
        if self.cod_hud_session {
            return ("Game HUD detected", MINT);
        }
        if self.candidate.is_none() {
            return ("Finding server", AMBER);
        }
        ("Recording", TEAL)
    }

    #[cfg(windows)]
    fn game_capture_health(&mut self, ui: &mut egui::Ui) {
        if self.session_game() != "Call of Duty" { return; }
        ui.horizontal_wrapped(|ui| {
            let [frames, ping, loss] = self.cod_ocr_counts;
            if !self.cod_ocr_enabled {
                ui.label(RichText::new("Game overlay capture is off · enable it in Settings").small().color(MUTED));
                return;
            }
            let now = monitor::now();
            let fresh_ping = self.cod_ocr_latest.latency(now).is_some();
            let fresh_loss = self.cod_ocr_latest.loss(now).is_some();
            let status = match (fresh_ping, fresh_loss) {
                (true, true) => "Game overlay · live",
                (true, false) => "Game overlay · packet loss unreadable",
                (false, true) => "Game overlay · ping unreadable",
                (false, false) => "Game overlay · no fresh reading",
            };
            ui.label(RichText::new(status).small().color(if fresh_ping && fresh_loss { MINT } else { AMBER }))
                .on_hover_text(&self.cod_ocr_status);
            ui.label(RichText::new(format!("Capture coverage · Ping {ping}/{frames} · Loss {loss}/{frames}"))
                .small().color(MUTED));
            if (!fresh_ping || !fresh_loss) && ui.small_button("Retry OCR").clicked() {
                self.cod_ocr_worker = None;
                self.cod_ocr_failed = false;
            }
        });
    }

    #[cfg(windows)]
    fn glance_cod_session_bar(&mut self, ui: &mut egui::Ui) {
        if self.session_game() != "Call of Duty" {
            return;
        }
        let quiet = self.cod_match_quiet(monitor::now());
        panel()
            .inner_margin(egui::Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                let status = RichText::new("Call of Duty session").strong().color(MUTED);
                self.cod_session_actions(ui, status, quiet);
                self.cod_detection_status(ui, monitor::now());
            });
    }

    #[cfg(windows)]
    fn cod_session_actions(&mut self, ui: &mut egui::Ui, status: RichText, quiet: bool) {
        let ended = ui
            .horizontal(|ui| {
                let width = ui.available_width();
                let button_width = width.min(126.0);
                let label_width = width - button_width - ui.spacing().item_spacing.x;
                if label_width > 0.0 {
                    ui.allocate_ui_with_layout(
                        vec2(label_width, 26.0),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.set_width(label_width);
                            ui.add(egui::Label::new(status).truncate());
                        },
                    );
                }
                ui.add_sized([button_width, 26.0], egui::Button::new("Not in a game").truncate())
                    .clicked()
            })
            .inner;
        if ended {
            self.report_not_in_game();
        } else if quiet && ui.button("Still in match · keep recording").clicked() {
            self.manual_cod_match = true;
            self.add_event(
                "Match confirmed by player".into(),
                Severity::Info,
                "The player confirmed gameplay continued after the router signal went quiet. Recording will continue until finished manually.".into(),
            );
        }
    }

    fn glance_live_dashboard(&mut self, ui: &mut egui::Ui) {
        let now = monitor::now();
        if self
            .spike_banner
            .as_ref()
            .is_some_and(|(time, _, _)| (now - *time).num_seconds() > 45)
        {
            self.spike_banner = None;
        }
        let path = glance::path_snapshot(&self.probes, now, 15);
        #[cfg(windows)]
        let game_loss = (self.cod_ocr_enabled && self.session_game() == "Call of Duty")
            .then(|| self.cod_ocr_latest.loss_sample(now))
            .flatten();
        #[cfg(not(windows))]
        let game_loss: Option<(Timestamp, f64)> = None;
        let game_loss_recent = game_loss.is_some();
        let game_loss_value = game_loss.map(|(_, loss)| loss);
        let match_uncertain = {
            #[cfg(windows)]
            {
                self.cod_match_quiet(now)
            }
            #[cfg(not(windows))]
            {
                false
            }
        };
        let endpoint_ready = self.candidate.is_some();
        let (health, health_detail) = glance::compute_health(
            &path,
            match_uncertain,
            endpoint_ready,
            self.active_burst,
            game_loss_recent,
            game_loss_value,
        );
        let (match_label, _) = self.glance_match_label(now);
        let game = self.session_game();
        let duration = self
            .capture
            .as_ref()
            .map(|capture| format_duration((now - capture.started).num_seconds()))
            .unwrap_or_default();
        let game_ping = self.overlay_latency();
        let ping_text = format_ms(game_ping);
        let loss_text = game_loss_value.map_or_else(|| "—".into(), |loss| format!("{loss:.1}%"));
        let loss_color = game_loss_value
            .map(|loss| if loss > 0.0 { AMBER } else { MINT })
            .unwrap_or(MUTED);
        match self.glance_density {
            glance::GlanceDensity::Compact | glance::GlanceDensity::Minimized => {
                let minimized = self.glance_density == glance::GlanceDensity::Minimized;
                let path_pings = (!minimized)
                    .then(|| dashboard_ui::recent_path_pings(&self.probes, now));
                let actions = dashboard_ui::glance_overlay_bar(
                    ui,
                    minimized,
                    health,
                    &ping_text,
                    &loss_text,
                    loss_color,
                    &path,
                    path_pings,
                    &duration,
                    &mut self.glance_density,
                );
                if actions.density.is_some() {
                    self.save_glance_density();
                }
                if actions.finish_session {
                    self.suppress_current_endpoint();
                    self.finish();
                }
                if !minimized {
                    let mut dismiss_spike = false;
                    let mut copy_spike = false;
                    if let Some((time, message, severity)) = self.spike_banner.clone() {
                        ui.add_space(6.0);
                        dashboard_ui::glance_spike_banner(
                            ui,
                            time,
                            &message,
                            severity,
                            &mut dismiss_spike,
                            &mut copy_spike,
                        );
                        if copy_spike {
                            ui.ctx().copy_text(self.spike_summary_text());
                            self.message = "Copied spike summary.".into();
                        }
                        if dismiss_spike {
                            self.spike_banner = None;
                        }
                    }
                    #[cfg(windows)]
                    {
                        ui.add_space(6.0);
                        self.glance_cod_session_bar(ui);
                    }
                }
                return;
            }
            glance::GlanceDensity::Full => {}
        }

        if dashboard_ui::glance_density_picker(ui, &mut self.glance_density) {
            self.save_glance_density();
        }
        ui.add_space(6.0);
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), 0.0),
            egui::Layout::top_down(egui::Align::Center),
            |ui| {
                ui.set_width(ui.available_width());
                let content_w = ui.available_width().min(960.0);
                ui.allocate_ui_with_layout(
                    vec2(content_w, 0.0),
                    egui::Layout::top_down(egui::Align::Center),
                    |ui| {
                        ui.set_width(content_w);
                        dashboard_ui::glance_status_card(
                            ui,
                            health,
                            &health_detail,
                            match_label,
                            &duration,
                            game,
                            true,
                        );
                        ui.add_space(12.0);
                        let mut dismiss_spike = false;
                        let mut copy_spike = false;
                        if let Some((time, message, severity)) = self.spike_banner.clone() {
                            dashboard_ui::glance_spike_banner(
                                ui,
                                time,
                                &message,
                                severity,
                                &mut dismiss_spike,
                                &mut copy_spike,
                            );
                            if copy_spike {
                                ui.ctx().copy_text(self.spike_summary_text());
                                self.message = "Copied spike summary.".into();
                            }
                            if dismiss_spike {
                                self.spike_banner = None;
                            }
                            ui.add_space(10.0);
                        }
                        #[cfg(windows)]
                        self.glance_cod_session_bar(ui);
                        #[cfg(windows)]
                        if self.session_game() == "Call of Duty" {
                            ui.add_space(8.0);
                        }
                        self.network_kpis(ui, now);
                        #[cfg(windows)]
                        if self.session_game() == "Call of Duty" {
                            ui.add_space(8.0);
                            self.game_capture_health(ui);
                        }
                    },
                );
            },
        );
        ui.add_space(8.0);
        let recent: Vec<_> = self
            .notes
            .iter()
            .filter(|event| glance::event_is_spike_worthy(&event.summary, event.severity))
            .take(3)
            .map(|event| (event.time, event.summary.clone(), event.severity))
            .collect();
        dashboard_ui::glance_recent_signals(ui, &recent);
        ui.add_space(12.0);
        egui::CollapsingHeader::new("Full session details")
            .default_open(false)
            .show(ui, |ui| {
                self.connection_comparison(ui);
                #[cfg(windows)]
                self.packet_monitor_controls(ui);
                ui.add_space(12.0);
                self.telemetry(ui);
                egui::CollapsingHeader::new("Server map").show(ui, |ui| self.live_server_map(ui));
                ui.add_space(12.0);
                egui::CollapsingHeader::new("Endpoint details").show(ui, |ui| {
                    self.session_header(ui);
                    self.live_server(ui);
                });
            });
    }

    #[allow(dead_code)]
    fn active_dashboard(&mut self, ui: &mut egui::Ui) {
        if self.glance_mode {
            self.glance_live_dashboard(ui);
            return;
        }
        self.network_kpis(ui, monitor::now());
        ui.add_space(10.0);
        dashboard_ui::page_heading(ui, &format!("{} · Live session", self.session_game()));
        egui::CollapsingHeader::new("Game and network details").show(ui, |ui| {
            self.connection_comparison(ui);
        });
        #[cfg(windows)]
        {
            self.game_capture_health(ui);
            self.packet_monitor_controls(ui);
        }
        ui.add_space(12.0);
        self.telemetry(ui);
        egui::CollapsingHeader::new("Server map").show(ui, |ui| self.live_server_map(ui));
        ui.add_space(20.0);
        egui::CollapsingHeader::new("Current server and endpoint details").show(ui, |ui| {
            self.session_header(ui);
            ui.add_space(10.0);
            self.live_server(ui);
        });
    }

    fn live_server_map(&mut self, ui: &mut egui::Ui) {
        let endpoint = self.candidate.clone();
        let ip = endpoint.as_ref().map(|endpoint| endpoint.address);
        let location = ip.and_then(|ip| self.locations.get(&ip));
        let current = endpoint
            .as_ref()
            .zip(location)
            .map(|(endpoint, location)| (location, endpoint.key()));
        let rect = map::draw_live(ui, &self.live_map_points, current, self.live_map_all);
        let overlay = egui::Rect::from_min_size(
            rect.min + vec2(14.0, 14.0),
            vec2(
                (rect.width() * 0.46).clamp(225.0, 400.0),
                rect.height() - 28.0,
            ),
        );
        {
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("map_overlay")
                    .max_rect(overlay),
            );
            let ui = &mut child;
            ui.set_max_width(overlay.width());
            Frame::new()
                .fill(Color32::from_rgba_unmultiplied(23, 34, 43, 245))
                .stroke(Stroke::new(1.0_f32, Color32::from_rgb(74, 100, 114)))
                .inner_margin(13)
                .corner_radius(10)
                .show(ui, |ui| {
                    ui.set_width((overlay.width() - 28.0).max(1.0));
                    ui.label(
                        RichText::new(format!("LIVE · {}", self.session_game()))
                            .color(TEAL)
                            .strong(),
                    );
                    if let Some(endpoint) = &endpoint {
                        let hostname = self.hostnames.get(&endpoint.address);
                        let name = hostname.map(String::as_str).unwrap_or_else(|| {
                            if self.no_hostname.contains(&endpoint.address) {
                                "No DNS hostname"
                            } else {
                                "Resolving hostname…"
                            }
                        });
                        ui.add(
                            egui::Label::new(RichText::new(name).size(19.0).strong()).truncate(),
                        )
                        .on_hover_text(name);
                        ui.label(RichText::new(endpoint.key()).color(INK).monospace());
                        let location_name = self
                            .locations
                            .get(&endpoint.address)
                            .map(server::Location::label);
                        if let Some(name) = &location_name {
                            ui.label(RichText::new(name).color(MINT).strong())
                                .on_hover_text("Estimated from the server IP address.");
                        } else {
                            ui.label(RichText::new("Location unknown").color(MUTED));
                            if ui
                                .add_enabled(
                                    self.location_request.is_none(),
                                    egui::Button::new("Find and pin location"),
                                )
                                .on_hover_text("Sends this server IP to IPinfo.")
                                .clicked()
                            {
                                self.request_location(endpoint.address);
                            }
                            if !self.server_message.is_empty() {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&self.server_message).small().color(MUTED),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(&self.server_message);
                            }
                        }
                        let _target = LatencyTarget::from_key(&endpoint.key(), &endpoint.transport);
                        let (latency, source) = self.server_latency_for_map();
                        ui.label(format!("Server RTT · {latency} ({source})"));
                    } else {
                        ui.label(RichText::new("Locating gameplay endpoint…").strong());
                    }
                    #[cfg(windows)]
                    if self.cod_ocr_enabled && self.session_game() == "Call of Duty" {
                        if let Some(loss) = self.cod_ocr_latest.loss(monitor::now()) {
                            ui.label(
                                RichText::new(format!("Packet Loss · {loss:.1}%"))
                                    .color(if loss > 0.0 { AMBER } else { MUTED }),
                            )
                            .on_hover_text("Packet loss reported by the Call of Duty overlay.");
                        } else if !self.cod_ocr_status.is_empty() {
                            ui.label(RichText::new(&self.cod_ocr_status).small().color(MUTED));
                        }
                    }
                    if let Some(capture) = &self.capture {
                        ui.label(
                            RichText::new(format_duration(
                                (monitor::now() - capture.started).num_seconds(),
                            ))
                            .color(TEAL)
                            .monospace(),
                        );
                    }
                });
        }
        let controls = egui::Rect::from_min_size(
            egui::pos2(rect.right() - 214.0, rect.top() + 14.0),
            vec2(200.0, 36.0),
        );
        {
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("map_controls")
                    .max_rect(controls),
            );
            let ui = &mut child;
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                for (label, show_all) in [("All locations", true), ("Nearby", false)] {
                    let active = self.live_map_all == show_all;
                    let button = egui::Button::new(RichText::new(label).color(if active {
                        BACKGROUND
                    } else {
                        INK
                    }))
                    .fill(if active { TEAL } else { PANEL });
                    if ui.add(button).clicked() {
                        self.live_map_all = show_all;
                    }
                }
            });
        }
        let legend = egui::Rect::from_min_size(
            egui::pos2(rect.right() - 162.0, rect.bottom() - 52.0),
            vec2(148.0, 38.0),
        );
        {
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("map_legend")
                    .max_rect(legend),
            );
            let ui = &mut child;
            Frame::new()
                .fill(PANEL)
                .inner_margin(6)
                .corner_radius(6)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        for (label, color) in [
                            ("Current", MINT),
                            ("Previous", Color32::from_rgb(139, 145, 159)),
                        ] {
                            let (dot, _) = ui.allocate_exact_size(vec2(8.0, 12.0), Sense::hover());
                            ui.painter().circle_filled(dot.center(), 3.0, color);
                            ui.label(RichText::new(label).small());
                        }
                    });
                });
        }
    }

    fn telemetry(&mut self, ui: &mut egui::Ui) {
        let now = monitor::now();
        let last = now - chrono::Duration::seconds(60);
        let recent: Vec<_> = self.probes.iter().filter(|row| row.time >= last).collect();
        let public_rtt = median(
            recent
                .iter()
                .copied()
                .filter(|row| row.method == Method::Icmp && monitor::public(row))
                .filter_map(|row| row.ms),
        );
        let router_rtt = median(
            recent
                .iter()
                .copied()
                .filter(|row| row.target == "Router")
                .filter_map(|row| row.ms),
        );
        let loss_cutoff = now - chrono::Duration::seconds(15);
        let loss_window = recent.iter().filter(|row| row.time >= loss_cutoff);
        let check_count = loss_window.clone().count();
        let missed_count = loss_window.filter(|row| row.ms.is_none()).count();
        let target = self
            .candidate
            .as_ref()
            .and_then(|endpoint| LatencyTarget::from_key(&endpoint.key(), &endpoint.transport));
        let server_loss_attempts: Vec<_> = self
            .server_probe_history
            .iter()
            .filter(|sample| {
                Some(sample.target) == target
                    && sample.time >= loss_cutoff
                    && sample.method.counts_as_probe_miss()
            })
            .collect();
        let server_check_count = server_loss_attempts.len();
        let server_missed_count = server_loss_attempts
            .iter()
            .filter(|sample| sample.ms.is_none())
            .count();
        let server_loss = if server_check_count == 0 {
            "—".into()
        } else {
            format!(
                "{:.1}%",
                100.0 * server_missed_count as f64 / server_check_count as f64
            )
        };
        let server_points: Vec<_> = self
            .server_probe_history
            .iter()
            .filter(|sample| Some(sample.target) == target && sample.time >= last)
            .filter_map(|sample| sample.ms.map(|ms| (sample.time, ms)))
            .collect();
        let (server_value, server_method) = {
            let end = monitor::now();
            let (value, source) = self.server_latency_primary(end);
            (value, source.to_owned())
        };

        let jitter = if server_points.len() >= 2 {
            Some(
                server_points
                    .windows(2)
                    .map(|pair| (pair[1].1 - pair[0].1).abs())
                    .sum::<f64>()
                    / (server_points.len() - 1) as f64,
            )
        } else {
            None
        };
        let elevated = server_loss
            .strip_suffix('%')
            .and_then(|value| value.parse::<f64>().ok())
            .is_some_and(|value| value >= 2.0);
        let mut previous_public = BTreeMap::new();
        let (mut public_variation, mut public_pairs) = (0.0_f64, 0usize);
        for row in recent
            .iter()
            .filter(|row| row.method == Method::Icmp && monitor::public(row))
        {
            if let Some(ms) = row.ms {
                if let Some(previous) = previous_public.insert(row.address, ms) {
                    public_variation += (ms - previous).abs();
                    public_pairs += 1;
                }
            }
        }
        let (jitter_label, jitter_value, jitter_detail, jitter_help) = if let Some(ms) = jitter {
            ("Server jitter", format!("{ms:.1} ms"), format!("{} replies · 60 s", server_points.len()),
                "Mean absolute change between successive successful direct latency samples to the detected endpoint.")
        } else {
            let shown = if public_pairs == 0 {
                "Waiting".into()
            } else {
                format!("{:.1} ms", public_variation / public_pairs as f64)
            };
            ("Internet jitter", shown, "Public ICMP · 60 s".into(),
                "Variation between successful pings to the same public target. Server jitter needs two direct replies and is unavailable.")
        };
        let loss_detail = format!("{server_missed_count} of {server_check_count} missed");
        #[cfg(windows)]
        let udp_flow = self
            .udp_flow_rtt
            .map(|(_, ms, samples)| format!("{ms:.0} ms · {samples} pairs"));
        #[cfg(not(windows))]
        let udp_flow: Option<String> = None;
        let router_server = self
            .router_server_ping
            .and_then(|(_, ms, _)| ms.map(|value| format!("{value:.0} ms")));
        let cards = [
            (
                "Server path RTT",
                server_value,
                server_method.as_str(),
                MINT,
                "Best available latency on the game path: direct probe, game overlay, UDP flow RTT, or router ICMP to the server.",
            ),
            (
                "Server probe loss · 15 s",
                server_loss,
                loss_detail.as_str(),
                if elevated { RED } else { MINT },
                "Rolling loss for measurable direct attempts only. Unmeasurable UDP servers are excluded.",
            ),
            (
                "Router path · 60 s",
                format_ms(router_rtt),
                "ICMP to your router",
                TEAL,
                "Independent local-path latency. This is not the game server RTT.",
            ),
            (
                "Internet latency",
                format_ms(public_rtt),
                "Public ICMP median · 60 s",
                MINT,
                "Median of successful public ICMP round trips in the last 60 seconds.",
            ),
        ];
        let extra = [
            (
                "UDP flow RTT",
                udp_flow.unwrap_or_else(|| "—".into()),
                "Packet Monitor paired replies",
                MINT,
                "Passive RTT from Call of Duty UDP traffic when administrator capture is available.",
            ),
            (
                "Router to server",
                router_server.unwrap_or_else(|| "—".into()),
                "ICMP from router",
                TEAL,
                "Ping from the router toward the detected game server IP.",
            ),
            (jitter_label, jitter_value, jitter_detail.as_str(), MINT, jitter_help),
        ];
        let count = if ui.available_width() < 620.0 { 2 } else { 4 };
        egui::CollapsingHeader::new("Additional network metrics").show(ui, |ui| {
        for row in cards.chunks(count) {
            ui.columns(count, |columns| {
                for (column, (label, value, detail, color, tooltip)) in columns.iter_mut().zip(row)
                {
                    dashboard_ui::reading(column, label, value, *color, detail, tooltip);
                }
            });
            ui.add_space(8.0);
        }
        for row in extra.chunks(count) {
            ui.columns(count, |columns| {
                for (column, (label, value, detail, color, tooltip)) in columns.iter_mut().zip(row)
                {
                    dashboard_ui::reading(column, label, value, *color, detail, tooltip);
                }
            });
            ui.add_space(8.0);
        }
        ui.label(
            RichText::new(format!(
                "Router latency {}  ·  All-target probe misses {missed_count}/{check_count}  ·  Game-reported loss (manual) {}",
                format_ms(router_rtt),
                self.notes
                    .iter()
                    .find_map(|event| event.summary.strip_prefix("Reported in-game loss "))
                    .unwrap_or("Not marked")
            ))
            .color(MUTED),
        );
        ui.collapsing("Internet probe targets", |ui| {
            dashboard_ui::internet_probe_readings(ui, &self.probes, last)
        });
        });
        ui.add_space(8.0);
        let observations: Vec<_> = self
            .notes
            .iter()
            .filter(|event| {
                self.event_filter
                    .is_none_or(|value| value == event.severity)
            })
            .cloned()
            .collect();
        let charts = |app: &mut Self, ui: &mut egui::Ui| {
            panel().inner_margin(16).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Last 60 seconds").strong().size(18.0));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.selectable_value(&mut app.show_transport, Method::Tcp, "TCP");
                        ui.selectable_value(&mut app.show_transport, Method::Icmp, "ICMP");
                    });
                });
                chart(
                    ui,
                    &app.probes,
                    &observations,
                    app.show_transport,
                    false,
                    170.0,
                    Some((last, &server_points)),
                );
                egui::CollapsingHeader::new("Probe loss chart").show(ui, |ui| {
                    chart(
                        ui,
                        &app.probes,
                        &observations,
                        app.show_transport,
                        true,
                        86.0,
                        Some((last, &[])),
                    );
                });
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(
                        TEAL,
                        if app.show_transport == Method::Icmp {
                            "Public ICMP RTT"
                        } else {
                            "Public TCP connect time"
                        },
                    );
                    if app.show_transport == Method::Icmp {
                        ui.colored_label(ROUTER_BLUE, "Router RTT");
                    }
                    if target.is_some() {
                        ui.colored_label(MINT, "Game server probe");
                    }
                    ui.colored_label(MUTED, "Dashed lines mark events");
                });
            })
        };
        if ui.available_width() >= 680.0 {
            ui.columns(2, |columns| {
                charts(self, &mut columns[0]);
                self.timeline(&mut columns[1], 245.0);
            });
        } else {
            charts(self, ui);
            ui.add_space(12.0);
            self.timeline(ui, 190.0);
        }
    }

    fn timeline(&mut self, ui: &mut egui::Ui, height: f32) {
        panel().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.set_min_height(height);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Recent events").size(22.0).strong());
                let issues = self
                    .notes
                    .iter()
                    .filter(|event| event.severity != Severity::Info)
                    .count();
                if issues > 0 {
                    ui.colored_label(AMBER, format!("{issues} issues"));
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut self.event_filter, None, "All");
                for severity in [Severity::Info, Severity::Warning, Severity::High] {
                    ui.selectable_value(&mut self.event_filter, Some(severity), severity.label());
                }
            });
            ui.add_space(8.0);
            if !self.notes.iter().any(|event| {
                self.event_filter
                    .is_none_or(|value| value == event.severity)
            }) {
                let text = if self.probes.is_empty() {
                    "Probe results will appear here once monitoring starts."
                } else {
                    "No matching events."
                };
                ui.label(RichText::new(text).color(MUTED));
            }
            egui::ScrollArea::vertical()
                .id_salt("timeline")
                .max_height(height - 68.0)
                .show(ui, |ui| {
                    for (index, event) in self.notes.iter().enumerate().filter(|(_, event)| {
                        self.event_filter
                            .is_none_or(|value| value == event.severity)
                    }) {
                        let (color, fill) = match event.severity {
                            Severity::Info => (BLUE, Color32::from_rgb(26, 43, 62)),
                            Severity::Warning => (AMBER, Color32::from_rgb(48, 34, 24)),
                            Severity::High => (RED, Color32::from_rgb(56, 30, 38)),
                        };
                        Frame::new()
                            .fill(fill)
                            .stroke(Stroke::new(1.0_f32, color.gamma_multiply(0.65)))
                            .corner_radius(6)
                            .inner_margin(9)
                            .show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                let header = format!(
                                    "{} · {} · {}",
                                    event.time.format("%H:%M:%S"),
                                    event.severity.label(),
                                    event.summary
                                );
                                let id =
                                    ui.make_persistent_id((event.time.timestamp_millis(), index));
                                egui::collapsing_header::CollapsingState::load_with_default_open(
                                    ui.ctx(),
                                    id,
                                    false,
                                )
                                .show_header(ui, |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&header).strong().color(color),
                                        )
                                        .truncate(),
                                    )
                                    .on_hover_text(&header);
                                })
                                .body(|ui| {
                                    ui.label(
                                        RichText::new(
                                            event.time.format("%H:%M:%S %:z").to_string(),
                                        )
                                        .color(MUTED),
                                    );
                                    if let Some(endpoint) = &event.endpoint {
                                        ui.label(endpoint);
                                    }
                                    if !event.detail.is_empty() {
                                        ui.add(egui::Label::new(&event.detail).wrap());
                                    }
                                });
                            });
                        ui.add_space(6.0);
                    }
                });
        });
    }

    fn open_server_history(&mut self, endpoint: String) {
        self.selected_entry = self
            .selected_entry
            .filter(|&index| {
                self.entries
                    .get(index)
                    .and_then(|entry| entry.endpoint.as_deref())
                    == Some(endpoint.as_str())
            })
            .or_else(|| {
                self.entries
                    .iter()
                    .position(|entry| entry.endpoint.as_deref() == Some(endpoint.as_str()))
            });
        self.query.clear();
        self.selected_capture = None;
        self.selected_server = None;
        self.history_endpoint = Some(endpoint);
        self.view = View::History;
    }

    #[cfg(not(feature = "web-ui"))]
    fn history(&mut self, ui: &mut egui::Ui) {
        dashboard_ui::hero(
            ui,
            "ARCHIVE",
            "Sessions",
            "Review a match or compare sessions on the same server.",
        );
        let mut focus = None;
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.query)
                    .hint_text("Search dates, endpoints, or findings"),
            );
            let export = ui
                .button("Export ISP report")
                .on_hover_text("Save a Markdown report framed for ISP investigation.")
                .clicked();
            let copy = ui
                .button("Copy ISP report")
                .on_hover_text("Copy the ISP investigation report to the clipboard.")
                .clicked();
            if export || copy {
                let selected: Vec<_> = self
                    .entries
                    .iter()
                    .filter(|entry| {
                        matches_session(entry, &self.query, self.history_endpoint.as_deref())
                    })
                    .cloned()
                    .collect();
                if selected.is_empty() {
                    self.message = if export {
                        "No matching sessions to export.".into()
                    } else {
                        "No matching sessions to copy.".into()
                    };
                } else if copy {
                    ui.ctx()
                        .copy_text(archive::isp_report_markdown(&selected));
                    self.message = format!(
                        "Copied ISP report for {} session{}.",
                        selected.len(),
                        if selected.len() == 1 { "" } else { "s" }
                    );
                } else if let Some(root) = &self.workspace {
                    self.message = archive::report(root, &selected)
                        .map(|path| format!("Saved {}", path.display()))
                        .unwrap_or_else(|error| error.to_string());
                }
            }
        });
        if let Some(endpoint) = self.history_endpoint.clone() {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(format!("Server filter: {endpoint}"))
                        .color(MINT)
                        .strong(),
                );
                if ui.button("Show all servers").clicked() {
                    self.history_endpoint = None;
                }
            });
        }
        let mut counts = BTreeMap::new();
        for endpoint in self
            .entries
            .iter()
            .filter_map(|entry| entry.endpoint.as_deref())
        {
            *counts.entry(endpoint).or_insert(0usize) += 1;
        }
        let indices: Vec<_> = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| {
                matches_session(entry, &self.query, self.history_endpoint.as_deref())
            })
            .map(|(index, _)| index)
            .collect();
        if self.selected_capture.is_none()
            && !self
                .selected_entry
                .is_some_and(|index| indices.contains(&index))
        {
            self.selected_entry = indices.first().copied();
        }
        ui.add_space(8.0);
        panel().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.heading(format!("{} matching sessions", indices.len()));
            if indices.is_empty() {
                ui.label("No saved sessions match this filter.");
            } else {
                egui::ScrollArea::vertical()
                    .id_salt("session_table")
                    .max_height(340.0)
                    .show(ui, |ui| {
                        let fixed = 62.0 + 48.0 + 86.0;
                        let remaining = (ui.available_width() - fixed - 60.0).max(120.0);
                        let widths = [remaining * 0.46, remaining * 0.54, 62.0, 48.0, 86.0];
                        egui::Grid::new("session_columns")
                            .spacing(vec2(8.0, 5.0))
                            .striped(true)
                            .show(ui, |ui| {
                                for (label, width) in ["When", "Server", "Outcome", "Events", "Sessions"].into_iter().zip(widths) {
                                    ui.add_sized([width, 20.0], egui::Label::new(RichText::new(label).strong().color(MUTED)).truncate());
                                }
                                ui.end_row();
                                for index in indices {
                                    let entry = &self.entries[index];
                                    let endpoint = entry.endpoint.as_deref();
                                    let age = session_time_ago(entry);
                                    let selected = self.selected_entry == Some(index);
                                    if ui.add_sized([widths[0], 26.0], egui::Button::new(age).selected(selected).truncate())
                                        .on_hover_text(&entry.title).clicked()
                                    {
                                        self.selected_entry = Some(index);
                                        self.selected_capture = None;
                                    }
                                    let server_label = endpoint.unwrap_or("Unidentified");
                                    let context = endpoint.and_then(server::endpoint_address).map(|ip| {
                                        self.locations.get(&ip).map(server::Location::label).into_iter()
                                            .chain(self.hostnames.get(&ip).cloned()).collect::<Vec<_>>().join(" · ")
                                    }).filter(|text| !text.is_empty());
                                    ui.add_sized([widths[1], 26.0],
                                        egui::Label::new(RichText::new(server_label).monospace()).truncate(),
                                    ).on_hover_text(context.map_or_else(|| server_label.to_owned(), |text| format!("{server_label} · {text}")));
                                    let (outcome, color) = session_outcome(entry);
                                    ui.add_sized([widths[2], 26.0], egui::Label::new(RichText::new(outcome).color(color)).truncate())
                                        .on_hover_text(outcome);
                                    ui.label(entry.events.len().to_string());
                                    if let Some(key) = endpoint {
                                        let count = counts.get(key).copied().unwrap_or(1);
                                        if ui.small_button(format!("{count} on server")).on_hover_text("Show sessions on this server").clicked() {
                                            focus = Some(key.to_owned());
                                        }
                                    } else {
                                        ui.label("—");
                                    }
                                    ui.end_row();
                                }
                            });
                    });
            }
                if self.history_endpoint.is_none() {
                    ui.collapsing("Raw probe captures", |ui| {
                        for stamp in self
                            .stamps
                            .iter()
                            .filter(|stamp| stamp.contains(self.query.trim()))
                        {
                            if ui
                                .selectable_label(
                                    self.selected_capture.as_ref() == Some(stamp),
                                    stamp,
                                )
                                .clicked()
                            {
                                self.selected_entry = None;
                                self.selected_capture = Some(stamp.clone());
                                if let Some(root) = &self.workspace {
                                    self.history_probe =
                                        archive::capture_probes(root, stamp, false);
                                }
                            }
                        }
                    });
                }
            });
        if let Some(endpoint) = self.history_endpoint.clone() {
            let compare = archive::compare_same_server(&self.entries, &endpoint);
            ui.add_space(10.0);
            panel().show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.heading("Same-server comparison");
                ui.label(
                    RichText::new(&compare.endpoint)
                        .size(20.0)
                        .strong()
                        .color(MINT)
                        .monospace(),
                );
                ui.label(format!(
                    "{} visits · {} reported loss · {} clear · {} unreported · {} game-loss events",
                    compare.visits,
                    compare.spikes,
                    compare.clears,
                    compare.unknown,
                    compare.total_loss_events
                ));
                if compare.visits > 0 {
                    let width = ui.available_width().max(40.0);
                    let (rect, _) =
                        ui.allocate_exact_size(vec2(width, 14.0), Sense::hover());
                    let segment = rect.width() / compare.visits as f32;
                    for (index, row) in compare.rows.iter().enumerate() {
                        let color = match row.outcome {
                            "spike" => AMBER,
                            "clear" => MINT,
                            _ => MUTED,
                        };
                        let left = rect.left() + segment * index as f32;
                        ui.painter().rect_filled(
                            egui::Rect::from_min_max(
                                pos2(left + 1.0, rect.top()),
                                pos2(left + segment - 1.0, rect.bottom()),
                            ),
                            2.0,
                            color.gamma_multiply(0.85),
                        );
                    }
                    ui.label(
                        RichText::new("Visit strip · amber = reported loss · mint = clear · muted = unreported")
                            .small()
                            .color(MUTED),
                    );
                }
                ui.add_space(6.0);
                egui::Grid::new("same_server_compare")
                    .spacing([10.0, 6.0])
                    .striped(true)
                    .show(ui, |ui| {
                        for label in ["When", "Outcome", "Loss", "Probes", "Headline"] {
                            ui.label(RichText::new(label).strong().color(MUTED));
                        }
                        ui.end_row();
                        for row in &compare.rows {
                            let matched = self.entries.iter().enumerate().find_map(|(index, entry)| {
                                (entry.endpoint.as_deref() == Some(endpoint.as_str())
                                    && entry.title == row.title)
                                    .then_some(index)
                            });
                            let selected = matched == self.selected_entry;
                            if ui
                                .add(
                                    egui::Button::new(RichText::new(&row.title).small())
                                        .selected(selected),
                                )
                                .clicked()
                            {
                                if let Some(index) = matched {
                                    self.selected_entry = Some(index);
                                    self.selected_capture = None;
                                }
                            }
                            let (label, color) = match row.outcome {
                                "spike" => ("Reported loss", AMBER),
                                "clear" => ("Reported clear", MINT),
                                _ => ("Unreported", MUTED),
                            };
                            ui.label(RichText::new(label).color(color));
                            ui.label(row.loss_events.to_string());
                            ui.label(row.probe_events.to_string());
                            ui.label(RichText::new(&row.headline).small());
                            ui.end_row();
                        }
                    });
            });
        }
        ui.add_space(10.0);
        panel().show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                if let Some(entry) = self
                    .selected_entry
                    .and_then(|index| self.entries.get(index))
                {
                    ui.heading(&entry.title);
                    if let Some(endpoint) = &entry.endpoint {
                        ui.label(RichText::new(endpoint).size(22.0).strong().color(MINT));
                        ui.horizontal_wrapped(|ui| {
                            if ui.button("Same-server sessions").clicked() {
                                focus = Some(endpoint.clone());
                            }
                            if ui.button("Server details").clicked() {
                                self.selected_server = Some(endpoint.clone());
                                self.server_message.clear();
                            }
                        });
                    } else {
                        ui.label(RichText::new("Server not identified").color(MUTED));
                    }
                    for detail in &entry.details {
                        ui.label(detail);
                    }
                } else if let Some(stamp) = &self.selected_capture {
                    ui.heading(stamp);
                    chart(
                        ui,
                        &self.history_probe,
                        self.entries
                            .iter()
                            .find(|entry| entry.stamp.as_ref() == Some(stamp))
                            .map_or(&[][..], |entry| entry.events.as_slice()),
                        Method::Icmp,
                        false,
                        125.0,
                        None,
                    );
                    for detail in archive::summarize(&self.history_probe) {
                        ui.label(detail);
                    }
                } else {
                    ui.label("Select a session or capture to view its details.");
                }
        });
        if let Some(endpoint) = focus {
            self.open_server_history(endpoint);
        }
    }

    fn diagnostics_inspector(&self, ui: &mut egui::Ui) {
        let now = monitor::now();
        let age = |time: Option<Timestamp>| {
            time.map(|time| format!("{}s ago", (now - time).num_seconds().max(0)))
                .unwrap_or_else(|| "no sample".into())
        };
        let latest_probe = self.probes.iter().map(|probe| probe.time).max();
        let latest_server = self.server_probe_history.back().map(|sample| sample.time);
        panel().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.heading("Data source inspector");
            ui.label(RichText::new("Collector cadence, freshness and last known state. Collection continues regardless of the selected screen.").color(MUTED));
            let router_ping = self.router_server_ping.map(|(_, ms, time)| {
                format!(
                    "{} · {}",
                    ms.map_or_else(|| "no reply".into(), |value| format!("{value:.0} ms")),
                    age(Some(time))
                )
            });
            #[cfg(windows)]
            let udp_flow = self.udp_flow_rtt.map(|(time, ms, samples)| {
                format!("{ms:.0} ms · {samples} pairs · {}", age(Some(time)))
            });
            #[cfg(not(windows))]
            let udp_flow: Option<String> = None;
            let rows = [
                ("Network probes", "2 s", age(latest_probe), format!("{} retained samples", self.probes.len())),
                (
                    "Router conntrack",
                    "4 s",
                    age(self.last_router_observation),
                    if self.router_enrichment {
                        self.router_status.clone()
                    } else {
                        "Optional. Enable router enrichment in Settings to use SSH.".into()
                    },
                ),
                ("Direct game server", "1 s", age(latest_server), format!("{} attempts retained", self.server_probe_history.len())),
                ("Router ICMP to server", "5 s", router_ping.clone().unwrap_or_else(|| "idle".into()), router_ping.unwrap_or_else(|| "Waiting for a detected server.".into())),
                ("UDP flow RTT", "30 s", udp_flow.clone().unwrap_or_else(|| "no sample".into()), udp_flow.unwrap_or_else(|| {
                    #[cfg(windows)]
                    {
                        if self.udp_rtt_status.is_empty() {
                            "Run PacketBoss as administrator during Call of Duty captures.".into()
                        } else {
                            self.udp_rtt_status.clone()
                        }
                    }
                    #[cfg(not(windows))]
                    {
                        "Windows only.".into()
                    }
                })),
                ("Local process/socket discovery", "4 s", format!("{}s ago", self.last_local_discovery.elapsed().as_secs()), self.local_discovery_status.clone()),
            ];
            for (name, cadence, freshness, detail) in rows {
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(name).strong());
                    ui.label(RichText::new(format!("cadence {cadence} · {freshness}")).color(MUTED));
                });
                ui.label(RichText::new(if detail.is_empty() { "No status reported" } else { &detail }).small().color(MUTED));
            }
            #[cfg(windows)]
            {
                ui.separator();
                let freshness = self.cod_ocr_latest.newest_time();
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Call of Duty OCR").strong());
                    ui.label(RichText::new(format!("cadence 1 s · {}", age(freshness))).color(MUTED));
                });
                ui.label(RichText::new(&self.cod_ocr_status).small().color(MUTED));
            }
            if !self.local_discovery.sockets.is_empty() {
                ui.collapsing("Discovered game sockets", |ui| {
                    for socket in self.local_discovery.sockets.iter().take(20) {
                        ui.monospace(socket);
                    }
                });
            }
        });
    }

    #[cfg(feature = "web-ui")]
    fn lookup_web_map_locations(&mut self) {
        let data = map::aggregate(&self.entries, &self.locations, self.map_period);
        self.lookup_map_locations(data.missing);
    }

    fn lookup_map_locations(&mut self, addresses: BTreeSet<Ipv4Addr>) {
        let missing: Vec<_> = addresses.into_iter().take(12).collect();
        if missing.is_empty() || self.map_lookup.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.map_lookup = Some(rx);
        self.map_message = format!("Looking up {} archived IPs…", missing.len());
        std::thread::spawn(move || {
            let locations = missing
                .into_iter()
                .filter_map(|ip| server::lookup(ip).ok().map(|location| (ip, location)))
                .collect();
            let _ = tx.send(locations);
        });
    }

    #[cfg(not(feature = "web-ui"))]
    fn map(&mut self, ui: &mut egui::Ui) {
        ui.heading(RichText::new("Server locations").size(33.0).strong());
        ui.label(
            RichText::new("Estimated IP locations for the current game and reviewed sessions.")
                .color(MUTED),
        );
        ui.add_space(8.0);
        let previous_period = self.map_period;
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.map_period, map::Period::All, "All time");
            ui.selectable_value(&mut self.map_period, map::Period::Month, "30 days");
            ui.selectable_value(&mut self.map_period, map::Period::Week, "7 days");
            ui.separator();
            ui.selectable_value(&mut self.map_heat, false, "Pins");
            ui.selectable_value(&mut self.map_heat, true, "Density");
            ui.separator();
            if ui.button("−").on_hover_text("Zoom out").clicked() {
                self.map_camera.zoom_by(1.0 / 1.5);
            }
            if ui.button("+").on_hover_text("Zoom in").clicked() {
                self.map_camera.zoom_by(1.5);
            }
            if ui.button("Fit all pins").clicked() {
                self.map_camera = map::Camera::default();
            }
        });
        if self.map_period != previous_period {
            self.map_camera = map::Camera::default();
        }
        let mut data = map::aggregate(&self.entries, &self.locations, self.map_period);
        if let Some(endpoint) = &self.candidate {
            if let Some(location) = self.locations.get(&endpoint.address) {
                map::include_current(&mut data.points, location, endpoint.key());
            }
        }
        panel().show(ui, |ui| {
            if let Some(index) = map::draw(ui, &data.points, self.map_heat, &self.map_camera) {
                self.map_selected = Some(data.points[index].label.clone());
            }
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(MINT, "Current server");
                ui.colored_label(Color32::from_rgb(154, 166, 181), "Saved locations");
                ui.label(format!(
                    "{} mapped · {} missing a location",
                    data.mapped_sessions, data.unmapped_sessions
                ));
            });
        });
        if !data.missing.is_empty() {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        self.map_lookup.is_none(),
                        egui::Button::new("Look up unmapped IPs with IPinfo"),
                    )
                    .clicked()
                {
                    self.lookup_map_locations(data.missing.clone());
                }
                ui.label(
                    RichText::new("Sends up to 12 archived endpoint IPs per click.")
                        .color(MUTED)
                        .small(),
                );
            });
        }
        if !self.map_message.is_empty() {
            ui.label(&self.map_message);
        }
        for point in &data.points {
            let expanded = self.map_selected.as_deref() == Some(&point.label);
            ui.horizontal_wrapped(|ui| {
                let text = format!(
                    "{}{} · {} saved sessions · {} with reported loss",
                    point.label,
                    if point.current { " · Current" } else { "" },
                    point.sessions,
                    point.spikes
                );
                if ui.selectable_label(expanded, text).clicked() {
                    self.map_selected = if expanded {
                        None
                    } else {
                        Some(point.label.clone())
                    };
                }
                if expanded {
                    if ui.button("Zoom here").clicked() {
                        self.map_camera.focus(point);
                    }
                    for key in &point.endpoints {
                        let label = server::endpoint_address(key)
                            .and_then(|ip| self.hostnames.get(&ip))
                            .map(|hostname| format!("{key} · {hostname}"))
                            .unwrap_or_else(|| key.clone());
                        if ui.button(label).clicked() {
                            self.selected_server = Some(key.clone());
                            self.server_message.clear();
                        }
                    }
                }
            });
        }
        ui.label(RichText::new("Basemap: Natural Earth").color(MUTED).small());
    }
}

impl eframe::App for Dashboard {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        #[cfg(feature = "web-ui")]
        return egui::Color32::from_rgb(9, 11, 15).to_normalized_gamma_f32();
        #[cfg(not(feature = "web-ui"))]
        egui::Color32::from_rgba_unmultiplied(12, 12, 12, 180).to_normalized_gamma_f32()
    }

    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        #[cfg(not(feature = "web-ui"))]
        let _ = frame;
        if self.pin_pending {
            self.pin_pending = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(if self.pin {
                egui::WindowLevel::AlwaysOnTop
            } else {
                egui::WindowLevel::Normal
            }));
        }
        if ctx.input(|input| input.viewport().close_requested())
            && (self.capture.is_some() || self.saving.is_some())
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.close_after_save = true;
            if self.capture.is_some() {
                self.finish();
            }
            self.message = "Saving session before closing…".into();
        }
        #[cfg(not(feature = "web-ui"))]
        self.router_wizard.ui(
            ctx,
            self.workspace.as_deref(),
            &mut self.settings,
            &mut self.router_enrichment,
            &mut self.message,
        );
        #[cfg(feature = "web-ui")]
        self.router_wizard.poll_test();
        #[cfg(windows)]
        {
            self.refresh_cod_overlay();
            self.refresh_cod_match_end(monitor::now());
        }
        self.refresh();
        if self.close_after_save {
            if self.saving.is_none() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                return;
            }
            ctx.request_repaint_after(Duration::from_millis(150));
        }
        self.check_for_existing_match_pc();
        #[cfg(windows)]
        {
            self.check_packet_monitor();
            self.refresh_cod_hud_session(monitor::now());
            self.check_for_existing_match();
            self.refresh_full_packet_capture();
            self.refresh_udp_rtt_sampler();
            if self.cod_ocr_worker.is_some() {
                ctx.request_repaint_after(Duration::from_secs(1));
            }
        }
        if std::mem::take(&mut self.pending_attention) {
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(
                egui::UserAttentionType::Informational,
            ));
        }
        ctx.request_repaint_after(Duration::from_secs(1));
        if ctx.input(|input| input.viewport().minimized == Some(true)) {
            return;
        }
        #[cfg(feature = "web-ui")]
        {
            if let Err(error) = self.web_live.ensure(frame, ctx) {
                web_ui::startup_error(ctx, &error);
                return;
            }
            while let Some(action) = self.web_live.next_action() {
                web_ui::dispatch_web_action(ctx, self, action);
            }
            self.web_live.sync(self, monitor::now());
        }
        #[cfg(not(feature = "web-ui"))]
        {
        let glance_overlay = self.glance_in_game_overlay();
        if !glance_overlay {
            live_session_ui::sidebar_nav(self, ctx);
        }
        let standby = self.is_standby_page();
        let on_live_layout = self.view == View::Live
            && self.selected_server.is_none()
            && !glance_overlay
            && self.settings.is_some()
            && self.probe_engine.is_some();
        if !standby && !glance_overlay && !on_live_layout {
        egui::TopBottomPanel::bottom("controls")
            .frame(Frame::new().fill(PANEL).inner_margin(12))
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    self.window_controls(ui);
                    ui.separator();
                    if self.capture.is_some() {
                        ui.add(
                            egui::DragValue::new(&mut self.reported)
                                .range(0.0..=100.0)
                                .speed(0.2)
                                .suffix("%"),
                        );
                        if ui.button("Mark in-game loss").clicked() {
                            let severity = if self.reported >= 10.0 { Severity::High } else { Severity::Warning };
                            self.add_event(format!("Reported in-game loss {:.1}%", self.reported), severity,
                                "Manually recorded from the game's telemetry. This percentage is separate from PacketBoss probes.".into());
                        }
                        ui.checkbox(&mut self.clear, "Session felt clear");
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let button = |label| {
                            egui::Button::new(RichText::new(label).color(BACKGROUND).strong())
                                .fill(MINT)
                        };
                        if self.capture.is_some() {
                            if ui.add(button("Finish session")).clicked() {
                                self.suppress_current_endpoint();
                                self.finish();
                            }
                        }
                    });
                });
                if !self.message.is_empty() {
                    ui.label(RichText::new(&self.message).color(MUTED).small());
                }
            });
        }
        let live_margin = if glance_overlay {
            egui::Margin::symmetric(6, 4)
        } else if on_live_layout {
            egui::Margin::symmetric(32, 28)
        } else if standby {
            egui::Margin::symmetric(16, 12)
        } else {
            egui::Margin::symmetric(20, 16)
        };
        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(if glance_overlay {
                        Color32::from_rgb(8, 14, 22)
                    } else if on_live_layout || standby {
                        Color32::from_rgb(11, 14, 18)
                    } else {
                        BACKGROUND
                    })
                    .inner_margin(live_margin),
            )
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                let mut show_view = |ui: &mut egui::Ui| {
                    if self.selected_server.is_some() {
                        self.show_server(ui);
                        return;
                    }
                    match self.view {
                        View::Live => self.live(ui),
                        View::History => self.history(ui),
                        View::Map => self.map(ui),
                        View::Events => self.timeline(ui, ui.available_height().max(320.0)),
                        View::Settings => {
                            ui.heading("Settings");
                            ui.horizontal(|ui| {
                                if ui.button("Events timeline").clicked() {
                                    self.view = View::Events;
                                }
                                if ui.button("Server map").clicked() {
                                    self.view = View::Map;
                                }
                            });
                            ui.add_space(8.0);
                            self.readiness(ui, false);
                            ui.add_space(12.0);
                            self.diagnostics_inspector(ui);
                            ui.add_space(12.0);
                            self.setup_controls(ui);
                            self.manual_recording(ui);
                            ui.collapsing("Font license", |ui| {
                                ui.label(include_str!("../assets/Barlow-OFL.txt"));
                            });
                        }
                    }
                };
                if glance_overlay {
                    show_view(ui);
                } else {
                    egui::ScrollArea::vertical().show(ui, show_view);
                }
            });
        }
    }
}

fn panel() -> Frame {
    Frame::new()
        .fill(PANEL)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .corner_radius(9)
        .inner_margin(12)
}

fn passive_traffic(observations: &[Endpoint], target: Option<&Endpoint>, end: Timestamp) -> String {
    let Some(target) = target else {
        return "Server unconfirmed".into();
    };
    let mut rows = observations.iter().rev().filter(|row| {
        row.address == target.address
            && row.port == target.port
            && row.transport == target.transport
            && row.local_port == target.local_port
            && (0..=15).contains(&(end - row.time).num_seconds())
    });
    let Some(latest) = rows.next() else {
        return "No fresh router observation".into();
    };
    let Some(outbound) = latest.packets else {
        return "Router packet counters unavailable".into();
    };
    let Some(previous) = rows.find(|row| row.time < latest.time) else {
        return "Waiting for a second router sample".into();
    };
    let Some(delta_out) = previous.packets.and_then(|old| outbound.checked_sub(old)) else {
        return "Outbound counter reset or unavailable".into();
    };
    let delta_in = latest
        .reply_packets
        .zip(previous.reply_packets)
        .and_then(|(new, old)| new.checked_sub(old));
    let delta_in_bytes = latest
        .reply_bytes
        .zip(previous.reply_bytes)
        .and_then(|(new, old)| new.checked_sub(old));
    let inbound = match (delta_in, delta_in_bytes) {
        (Some(packets), Some(bytes)) => format!("{packets} pkts / {bytes} B"),
        (Some(packets), None) => format!("{packets} pkts"),
        (None, Some(bytes)) => format!("{bytes} B"),
        (None, None) => "inbound unavailable".into(),
    };
    let delta_out_bytes = latest
        .bytes
        .zip(previous.bytes)
        .and_then(|(new, old)| new.checked_sub(old));
    let outbound = match delta_out_bytes {
        Some(bytes) => format!("{delta_out} pkts / {bytes} B"),
        None => format!("{delta_out} pkts"),
    };
    let elapsed = (latest.time - previous.time).num_milliseconds() as f64 / 1000.0;
    format!("{outbound} out · {inbound} in {elapsed:.1} s")
}

pub(crate) fn network_check_counts(probes: &[Probe], end: Timestamp) -> [(usize, usize); 3] {
    let start = end - chrono::Duration::seconds(15);
    let mut counts = [(0, 0); 3];
    for probe in probes
        .iter()
        .filter(|probe| (start..=end).contains(&probe.time))
    {
        let group = match probe.target.as_str() {
            "Router" => 0,
            "ISPFirstHop" | "ISPUpstream" => 1,
            _ => 2,
        };
        counts[group].0 += usize::from(probe.ms.is_none());
        counts[group].1 += 1;
    }
    counts
}

fn network_check_labels(probes: &[Probe], end: Timestamp) -> [(&'static str, String); 3] {
    let counts = network_check_counts(probes, end);
    std::array::from_fn(|i| {
        let (missed, total) = counts[i];
        let value = if total == 0 {
            "no samples".into()
        } else {
            format!("{missed}/{total} missed")
        };
        (["Router", "ISP hops", "Public targets"][i], value)
    })
}

fn router_enrichment_enabled(workspace: Option<&Path>) -> bool {
    let Some(root) = workspace else {
        return false;
    };
    let flag = root.join("work/packetboss-router-enrichment.txt");
    if let Ok(value) = fs::read_to_string(&flag) {
        return value.trim() == "true";
    }
    let work = root.join("work");
    let settings = monitor::Settings::read(root).unwrap_or_default();
    monitor::router_ssh_configured(&work, &settings)
}

fn preference_enabled(workspace: Option<&Path>, name: &str) -> bool {
    workspace
        .map(|root| root.join(format!("work/packetboss-{name}.txt")))
        .and_then(|path| fs::read_to_string(path).ok())
        .map(|value| value.trim() != "false")
        .unwrap_or(true)
}

fn format_ms(ms: Option<f64>) -> String {
    ms.map(|value| format!("{value:.0} ms"))
        .unwrap_or_else(|| "—".into())
}

fn format_duration(seconds: i64) -> String {
    let seconds = seconds.max(0);
    format!(
        "{:02}:{:02}:{:02}",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60
    )
}

fn median(values: impl Iterator<Item = f64>) -> Option<f64> {
    let mut values: Vec<_> = values.collect();
    values.sort_by(f64::total_cmp);
    values.get(values.len() / 2).copied()
}

fn session_time_ago(entry: &Entry) -> String {
    let time = entry.title.rsplit_once(" capture - ")
        .and_then(|(_, date)| Timestamp::parse_from_str(date, "%Y-%m-%d %H:%M %:z").ok())
        .or_else(|| entry.stamp.as_deref().and_then(|stamp| {
            let local = chrono::NaiveDateTime::parse_from_str(stamp, "%Y-%m-%d_%H%M%S-%3f").ok()?;
            chrono::TimeZone::from_local_datetime(&chrono::Local, &local).earliest().map(|time| time.fixed_offset())
        }))
        .or_else(|| entry.events.first().map(|event| event.time));
    let Some(time) = time else { return entry.title.clone() };
    let seconds = (monitor::now() - time).num_seconds().max(0);
    match seconds {
        0..=59 => "Just now".into(),
        60..=3599 => format!("{} min ago", seconds / 60),
        3600..=86399 => format!("{} hr ago", seconds / 3600),
        _ => format!("{} days ago", seconds / 86_400),
    }
}

fn matches_entry(entry: &Entry, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    query.is_empty()
        || entry.title.to_lowercase().contains(&query)
        || entry
            .endpoint
            .as_deref()
            .is_some_and(|endpoint| endpoint.contains(&query))
        || entry
            .details
            .iter()
            .any(|detail| detail.to_lowercase().contains(&query))
}

fn matches_session(entry: &Entry, query: &str, endpoint: Option<&str>) -> bool {
    endpoint.is_none_or(|key| entry.endpoint.as_deref() == Some(key)) && matches_entry(entry, query)
}

fn parse_required_ipv4(value: &str, label: &str) -> Result<Ipv4Addr, String> {
    value
        .trim()
        .parse()
        .map_err(|_| format!("Invalid {label}"))
}

fn parse_optional_ipv4(value: &str, label: &str) -> Result<Option<Ipv4Addr>, String> {
    let value = value.trim();
    if value.is_empty() {
        return Ok(None);
    }
    value
        .parse()
        .map(Some)
        .map_err(|_| format!("Invalid {label}"))
}

#[cfg(test)]
#[test]
fn same_server_filter_matches_the_exact_ip_and_port() {
    let entry = Entry {
        title: "Minecraft session".into(),
        endpoint: Some("192.0.2.1:25565".into()),
        ..Entry::default()
    };
    assert!(matches_session(
        &entry,
        "minecraft",
        Some("192.0.2.1:25565")
    ));
    assert!(!matches_session(&entry, "", Some("192.0.2.1:25566")));
    assert!(!matches_session(&entry, "warzone", Some("192.0.2.1:25565")));
    assert!(!matches_session(
        &Entry::default(),
        "",
        Some("192.0.2.1:25565")
    ));
}

fn session_outcome(entry: &Entry) -> (&'static str, Color32) {
    match entry.outcome.as_deref() {
        Some("spike") => ("Reported loss", AMBER),
        Some("clear") => ("Reported clear", MINT),
        _ => ("Outcome unreported", MUTED),
    }
}

fn chart(
    ui: &mut egui::Ui,
    samples: &[Probe],
    events: &[Event],
    method: Method,
    missed: bool,
    height: f32,
    live_window: Option<(Timestamp, &[(Timestamp, f64)])>,
) {
    let width = ui.available_width().max(100.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let painter = ui.painter_at(rect);
    let plot = egui::Rect::from_min_max(
        pos2(rect.left() + 41.0, rect.top() + 18.0),
        pos2(rect.right() - 8.0, rect.bottom() - 20.0),
    );
    let chosen: Vec<_> = samples
        .iter()
        .filter(|row| {
            row.method == method && live_window.is_none_or(|(start, _)| row.time >= start)
        })
        .collect();
    let server_points = live_window.map_or(&[][..], |(_, samples)| samples);
    let caption = if missed {
        "Probe loss (%)"
    } else if method == Method::Icmp {
        "RTT (ms)"
    } else {
        "Connect time (ms)"
    };
    painter.text(
        rect.left_top(),
        Align2::LEFT_TOP,
        caption,
        FontId::proportional(11.0),
        MUTED,
    );
    let Some(first) = live_window
        .map(|(start, _)| start)
        .or_else(|| chosen.iter().map(|row| row.time).min())
    else {
        painter.text(
            plot.center(),
            Align2::CENTER_CENTER,
            "Waiting for probe samples",
            FontId::proportional(12.0),
            MUTED,
        );
        return;
    };
    let span = if live_window.is_some() {
        60.0
    } else {
        (chosen.iter().map(|row| row.time).max().unwrap_or(first) - first)
            .num_seconds()
            .max(15) as f32
    };
    let bucket = ((span / 100.0).ceil() as i64).max(5);
    let mut groups: BTreeMap<i64, Vec<&Probe>> = BTreeMap::new();
    for row in chosen {
        groups
            .entry((row.time - first).num_seconds() / bucket * bucket)
            .or_default()
            .push(row);
    }
    let points: Vec<_> = groups
        .into_iter()
        .map(|(x, rows)| {
            let public = median(
                rows.iter()
                    .filter(|row| monitor::public(row))
                    .filter_map(|row| row.ms),
            );
            let router = median(
                rows.iter()
                    .filter(|row| row.target == "Router")
                    .filter_map(|row| row.ms),
            );
            let missed = 100.0 * rows.iter().filter(|row| row.ms.is_none()).count() as f64
                / rows.len() as f64;
            (x, public, router, missed)
        })
        .collect();
    let top = if missed {
        100.0
    } else {
        (points
            .iter()
            .flat_map(|(_, public, router, _)| [*public, *router])
            .flatten()
            .chain(server_points.iter().map(|(_, ms)| *ms))
            .fold(0.0_f64, f64::max)
            / 10.0)
            .ceil()
            .max(2.0)
            * 10.0
    };
    let scale_x = |seconds: i64| plot.left() + seconds as f32 / span * plot.width();
    let scale_y = |value: f64| plot.bottom() - (value / top) as f32 * plot.height();
    let grids = if missed { 2 } else { 4 };
    for tick in 0..=grids {
        let value = top * tick as f64 / grids as f64;
        let y = scale_y(value);
        painter.hline(plot.x_range(), y, Stroke::new(1.0_f32, BORDER));
        painter.text(
            pos2(plot.left() - 5.0, y),
            Align2::RIGHT_CENTER,
            format!("{value:.0}"),
            FontId::monospace(10.0),
            MUTED,
        );
    }
    for tick in 0..=4 {
        let offset = (span * tick as f32 / 4.0) as i64;
        let x = scale_x(offset);
        painter.vline(x, plot.y_range(), Stroke::new(1.0_f32, BORDER));
        painter.text(
            pos2(x, plot.bottom() + 6.0),
            match tick {
                0 => Align2::LEFT_TOP,
                4 => Align2::RIGHT_TOP,
                _ => Align2::CENTER_TOP,
            },
            (first + chrono::Duration::seconds(offset))
                .format("%H:%M:%S")
                .to_string(),
            FontId::monospace(9.0),
            MUTED,
        );
    }
    if missed {
        let bar = (plot.width() / points.len().max(1) as f32 * 0.53).clamp(2.0, 9.0);
        for (x, _, _, miss) in &points {
            if *miss == 0.0 {
                continue;
            }
            let x = scale_x(*x);
            painter.rect_filled(
                egui::Rect::from_min_max(
                    pos2(x - bar / 2.0, scale_y(*miss)),
                    pos2(x + bar / 2.0, plot.bottom()),
                ),
                1,
                AMBER,
            );
        }
    } else {
        for (selection, color) in [(1, TEAL), (2, ROUTER_BLUE)] {
            let mut previous: Option<(i64, egui::Pos2)> = None;
            for (x, public, router, _) in &points {
                let value = if selection == 1 { *public } else { *router };
                if let Some(y) = value {
                    let point = pos2(scale_x(*x), scale_y(y));
                    if let Some((prev_time, prev)) = previous.filter(|(time, _)| x - time <= bucket)
                    {
                        let _ = prev_time;
                        painter.line_segment([prev, point], Stroke::new(2.0_f32, color));
                    }
                    painter.circle_filled(point, 2.0, color);
                    previous = Some((*x, point));
                } else {
                    previous = None;
                }
            }
        }
    }
    let mut previous: Option<(Timestamp, egui::Pos2)> = None;
    for (time, ms) in server_points {
        let point = pos2(scale_x((*time - first).num_seconds()), scale_y(*ms));
        if let Some((previous_time, previous_point)) = previous {
            if (*time - previous_time).num_seconds() <= 25 {
                painter.line_segment([previous_point, point], Stroke::new(2.0_f32, MINT));
            }
        }
        painter.circle_filled(point, 2.5, MINT);
        previous = Some((*time, point));
    }
    for event in events {
        let offset = (event.time - first).num_seconds();
        if offset < 0 || offset as f32 > span {
            continue;
        }
        let x = scale_x(offset);
        let mut y = plot.top();
        while y < plot.bottom() {
            painter.line_segment(
                [pos2(x, y), pos2(x, (y + 5.0).min(plot.bottom()))],
                Stroke::new(
                    1.5_f32,
                    match event.severity {
                        Severity::Info => BLUE,
                        Severity::Warning => AMBER,
                        Severity::High => RED,
                    },
                ),
            );
            y += 9.0;
        }
    }
    painter.rect_stroke(plot, 0, Stroke::new(1.0_f32, BORDER), StrokeKind::Inside);
}
