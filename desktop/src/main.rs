#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod alerts;
mod archive;
mod case_package;
#[cfg(windows)]
mod cod_overlay;
mod debug_log;
#[cfg(any(windows, test))]
mod elevation;
#[cfg(windows)]
mod firewall;
mod games;
mod glance;
mod intelligence;
mod map;
mod memory;
mod monitor;
#[cfg(windows)]
mod packet_monitor;
mod path_health;
mod path_probes;
mod readiness;
mod redact;
mod router_wizard;
mod server;
mod session;
#[cfg(windows)]
mod startup;
mod updater;
mod web_ui;
#[cfg(windows)]
mod window_placement;

use archive::Entry;
use eframe::egui::{self, Color32};
use monitor::{
    Burst, Capture, Endpoint, Event, GameProfile, Probe, ProbeEngine, Severity, Timestamp,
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
const INK: Color32 = Color32::from_rgb(240, 246, 252);
const MUTED: Color32 = Color32::from_rgb(173, 193, 216);
const MINT: Color32 = Color32::from_rgb(101, 243, 176);
const AMBER: Color32 = Color32::from_rgb(255, 183, 76);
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
        if startup::run_saved_admin_task().is_ok() || startup::request_admin().is_ok() {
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
    if packet_monitor::elevated() {
        if preference_enabled(archive::workspace().ok().as_deref(), "launch-admin") {
            let _ = startup::install_admin_task();
        } else {
            let _ = startup::remove_admin_task();
        }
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
        .with_title(window_title())
        .with_inner_size([1480.0, 960.0])
        .with_minimize_button(true)
        .with_min_inner_size([960.0, 720.0]);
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

fn place_secondary_viewport(ctx: &egui::Context) {
    #[cfg(windows)]
    {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            let Some(place) = window_placement::secondary_inner() else {
                return;
            };
            let ppp = ctx.pixels_per_point().max(1.0);
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(
                place.x as f32 / ppp,
                place.y as f32 / ppp,
            )));
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(
                place.width as f32 / ppp,
                place.height as f32 / ppp,
            )));
        });
    }
    #[cfg(not(windows))]
    {
        let _ = ctx;
    }
}

fn window_title() -> String {
    #[cfg(windows)]
    {
        let privilege = if packet_monitor::elevated() {
            "Admin"
        } else {
            "Not admin"
        };
        format!("PacketBoss v{} · {privilege}", env!("CARGO_PKG_VERSION"))
    }
    #[cfg(not(windows))]
    {
        format!("PacketBoss v{}", env!("CARGO_PKG_VERSION"))
    }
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
    PathHealth,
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
    endpoint_source: String,
    endpoint_override: Option<Endpoint>,
    match_ping_ms: VecDeque<f64>,
    /// Timestamped game-reported ping for the Live chart (last few minutes).
    game_ping_history: VecDeque<(Timestamp, f64)>,
    debug_logging: bool,
    #[cfg(windows)]
    packet_monitor_request: Option<
        mpsc::Receiver<(
            String,
            io::Result<(packet_monitor::Flow, Option<packet_monitor::UdpRttEstimate>)>,
        )>,
    >,
    #[cfg(windows)]
    packet_monitor_status: String,
    #[cfg(windows)]
    last_idle_packet_check: Option<Instant>,
    #[cfg(windows)]
    last_server_confirm: Option<Instant>,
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
    /// First-run wizard step: welcome | path | options | router | done.
    onboarding_step: String,
    setup_complete: bool,
    readiness: readiness::Readiness,
    update_status: String,
    update_request: Option<mpsc::Receiver<Result<String, String>>>,
    link_capacity: Option<intelligence::link_capacity::LinkCapacityBaseline>,
    speedtest_status: String,
    speedtest_progress_pct: Option<u8>,
    speedtest_request: Option<mpsc::Receiver<intelligence::link_capacity::SpeedtestUpdate>>,
    clip_export_request: Option<mpsc::Receiver<Result<PathBuf, String>>>,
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
    cod_pid: Option<u32>,
    /// True while a different window owns focus than the detected game process.
    game_unfocused: bool,
    #[cfg(windows)]
    last_cod_check: Option<Instant>,
    /// Debounce while Confirm would be offered — auto-join without requiring OCR.
    #[cfg(windows)]
    join_in_eligible_since: Option<Instant>,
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
    /// When set, OCR stays failed until this Instant, then retries automatically.
    #[cfg(windows)]
    cod_ocr_retry_after: Option<Instant>,
    /// Backoff between automatic OCR restarts (seconds); resets after a healthy sample.
    #[cfg(windows)]
    cod_ocr_backoff_secs: u64,
    #[cfg(windows)]
    cod_ocr_phase: Option<(Timestamp, &'static str)>,
    #[cfg(windows)]
    cod_phase: session::CodPhaseTracker,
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
    path_health_window: String,
    path_health_days: i64,
    pin: bool,
    pin_pending: bool,
    clear: bool,
    entries: Vec<Entry>,
    stamps: Vec<String>,
    query: String,
    selected_entry: Option<usize>,
    history_endpoint: Option<String>,
    history_replays_only: bool,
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
    live_session_details: bool,
    web_live: web_ui::LiveWebHost,
    spike_banner: Option<(Timestamp, String, Severity)>,
    location_attempts: BTreeSet<Ipv4Addr>,
    server_message: String,
    observed_since: BTreeMap<String, (Timestamp, Timestamp)>,
    map_period: map::Period,
    live_map_points: Vec<map::Point>,
    map_lookup: Option<mpsc::Receiver<Vec<(Ipv4Addr, server::Location)>>>,
    map_message: String,
    server_memory: memory::ServerMemory,
    memory_warned: BTreeSet<String>,
    /// Endpoints whose Live bad-server alert was dismissed this run.
    bad_server_alert_dismissed: BTreeSet<String>,
    #[cfg(windows)]
    firewall_pending: Option<(firewall::Action, String)>,
    started_at: Instant,
    startup_match_checked: bool,
    pending_restart: Option<Endpoint>,
    diagnosis: intelligence::DiagnosisEngine,
    baselines: intelligence::baselines::BaselineStore,
    reputation: intelligence::reputation::ReputationStore,
    bandwidth: intelligence::bandwidth::BandwidthMonitor,
    system_perf: intelligence::system_perf::SystemPerfMonitor,
    replays: intelligence::replay::ReplayController,
    #[cfg(windows)]
    hotkey_f8_down: bool,
}

impl Dashboard {
    fn new(ctx: &egui::Context) -> Self {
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
        let pin = preference_enabled(workspace.as_deref(), "always-on-top");
        let router_enrichment = router_enrichment_enabled(workspace.as_deref());
        #[cfg(windows)]
        let launch_admin = preference_enabled(workspace.as_deref(), "launch-admin");
        let debug_logging = workspace
            .as_ref()
            .and_then(|root| {
                fs::read_to_string(root.join("work/packetboss-debug-logging.txt")).ok()
            })
            .is_some_and(|value| value.trim() == "true");
        let path_health_days = path_health::load_retention_days(workspace.as_deref());
        let mut setup_complete = preference_enabled_exact(workspace.as_deref(), "setup-complete");
        // Existing installs that already have path probes configured skip the first-run wizard.
        if !setup_complete
            && probe_engine.is_some()
            && !path_router.trim().is_empty()
            && workspace.is_some()
        {
            if let Some(root) = workspace.as_ref() {
                let _ = fs::create_dir_all(root.join("work"));
                if fs::write(root.join("work/packetboss-setup-complete.txt"), "true").is_ok() {
                    setup_complete = true;
                }
            }
        }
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
            workspace: workspace.clone(),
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
            endpoint_source: String::new(),
            endpoint_override: None,
            match_ping_ms: VecDeque::new(),
            game_ping_history: VecDeque::new(),
            debug_logging,
            #[cfg(windows)]
            packet_monitor_request: None,
            #[cfg(windows)]
            packet_monitor_status: String::new(),
            #[cfg(windows)]
            last_idle_packet_check: None,
            #[cfg(windows)]
            last_server_confirm: None,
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
            onboarding_step: if setup_complete {
                String::new()
            } else {
                "welcome".into()
            },
            setup_complete,
            readiness: readiness::Readiness::default(),
            update_status: String::new(),
            update_request: None,
            link_capacity: None,
            speedtest_status: String::new(),
            speedtest_progress_pct: None,
            speedtest_request: None,
            clip_export_request: None,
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
            cod_pid: None,
            game_unfocused: false,
            #[cfg(windows)]
            last_cod_check: None,
            #[cfg(windows)]
            join_in_eligible_since: None,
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
            cod_ocr_retry_after: None,
            #[cfg(windows)]
            cod_ocr_backoff_secs: 8,
            #[cfg(windows)]
            cod_ocr_phase: None,
            #[cfg(windows)]
            cod_phase: session::CodPhaseTracker::default(),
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
            path_health_window: "24h".into(),
            path_health_days,
            pin,
            pin_pending: true,
            clear: false,
            entries: Vec::new(),
            stamps: Vec::new(),
            query: String::new(),
            selected_entry: None,
            history_endpoint: None,
            history_replays_only: false,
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
            live_session_details: false,
            web_live: web_ui::LiveWebHost::new(),
            spike_banner: None,
            location_attempts: BTreeSet::new(),
            server_message: String::new(),
            observed_since: BTreeMap::new(),
            map_period: map::Period::All,
            live_map_points: Vec::new(),
            map_lookup: None,
            map_message: String::new(),
            server_memory,
            memory_warned: BTreeSet::new(),
            bad_server_alert_dismissed: BTreeSet::new(),
            #[cfg(windows)]
            firewall_pending: None,
            started_at: Instant::now(),
            startup_match_checked: false,
            pending_restart: None,
            diagnosis: intelligence::DiagnosisEngine::default(),
            baselines: workspace
                .as_deref()
                .map(intelligence::baselines::BaselineStore::load)
                .unwrap_or_default(),
            reputation: workspace
                .as_deref()
                .map(intelligence::reputation::ReputationStore::load)
                .unwrap_or_default(),
            bandwidth: intelligence::bandwidth::BandwidthMonitor::default(),
            system_perf: intelligence::system_perf::SystemPerfMonitor::default(),
            replays: {
                let mut ctrl = intelligence::replay::ReplayController::new(
                    intelligence::replay::ReplayConfig::default(),
                );
                if let Some(root) = workspace.as_deref() {
                    ctrl.clips = intelligence::replay::ReplayController::load_index(root);
                    // Video capture defaults off unless explicitly enabled.
                    ctrl.config.video_enabled =
                        preference_enabled_exact(Some(root), "video-capture");
                    ctrl.config.auto_record_incidents =
                        preference_enabled(Some(root), "auto-record-incidents");
                    ctrl.config.hotkey = intelligence::replay::load_hotkey(Some(root));
                }
                ctrl
            },
            #[cfg(windows)]
            hotkey_f8_down: false,
        };
        if let Some(root) = workspace.as_deref() {
            if let Some(cap) = intelligence::link_capacity::load(root) {
                app.speedtest_status = cap.summary();
                app.bandwidth
                    .set_link_capacity_mbps(Some(cap.download_mbps), cap.upload_mbps);
                app.link_capacity = Some(cap);
            }
        }
        debug_log::set_enabled(app.debug_logging);
        debug_log::write(&format!("PacketBoss started · {}", debug_log::build_id()));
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
        self.readiness.poll();
        if let Some(result) = self
            .path_test_request
            .as_ref()
            .map(mpsc::Receiver::try_recv)
        {
            match result {
                Ok(status) => {
                    self.path_test_request = None;
                    if let Some(rest) = status.strip_prefix("SUGGEST|") {
                        let mut parts = rest.split('|');
                        if let Some(first) = parts.next() {
                            self.path_isp_first = first.to_owned();
                            self.path_isp_upstream = parts.next().unwrap_or_default().to_owned();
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
        if let Some(result) = self.update_request.as_ref().map(mpsc::Receiver::try_recv) {
            match result {
                Ok(Ok(status)) => {
                    self.update_request = None;
                    self.update_status = status.clone();
                    self.message = status;
                }
                Ok(Err(error)) => {
                    self.update_request = None;
                    self.update_status = error.clone();
                    self.message = error;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.update_request = None;
                    self.update_status = "Update check stopped unexpectedly.".into();
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(rx) = self.speedtest_request.take() {
            let mut keep = true;
            loop {
                match rx.try_recv() {
                    Ok(intelligence::link_capacity::SpeedtestUpdate::Progress { pct, status }) => {
                        self.speedtest_progress_pct = Some(pct);
                        self.speedtest_status = status;
                    }
                    Ok(intelligence::link_capacity::SpeedtestUpdate::Done(Ok(baseline))) => {
                        keep = false;
                        self.speedtest_progress_pct = None;
                        self.bandwidth.set_link_capacity_mbps(
                            Some(baseline.download_mbps),
                            baseline.upload_mbps,
                        );
                        self.speedtest_status = baseline.summary();
                        self.message = baseline.summary();
                        if let Some(root) = &self.workspace {
                            if let Err(error) = intelligence::link_capacity::save(root, &baseline) {
                                self.message = format!(
                                    "{}; could not save baseline: {error}",
                                    baseline.summary()
                                );
                            }
                        }
                        self.link_capacity = Some(baseline);
                        break;
                    }
                    Ok(intelligence::link_capacity::SpeedtestUpdate::Done(Err(error))) => {
                        keep = false;
                        self.speedtest_progress_pct = None;
                        self.speedtest_status = error.clone();
                        self.message = error;
                        break;
                    }
                    Err(mpsc::TryRecvError::Disconnected) => {
                        keep = false;
                        self.speedtest_progress_pct = None;
                        self.speedtest_status = "Speedtest stopped unexpectedly.".into();
                        break;
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                }
            }
            if keep {
                self.speedtest_request = Some(rx);
            }
        }
        if let Some(rx) = self.clip_export_request.take() {
            match rx.try_recv() {
                Ok(Ok(path)) => self.message = format!("Shareable clip saved: {}", path.display()),
                Ok(Err(error)) => self.message = format!("Shareable clip failed: {error}"),
                Err(mpsc::TryRecvError::Empty) => self.clip_export_request = Some(rx),
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.message = "Shareable clip export stopped unexpectedly.".into();
                }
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
                                self.server_memory
                                    .set_blocked(&key, matches!(action, firewall::Action::Block));
                                self.persist_server_memory();
                                self.server_message = match action {
                                    firewall::Action::Block => {
                                        format!("Blocked and remembered {key}.")
                                    }
                                    firewall::Action::Unblock => {
                                        format!(
                                            "Unblocked {key}. Remembrance cleared of block flag."
                                        )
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
        if let Some(result) = self
            .router_ping_request
            .as_ref()
            .map(mpsc::Receiver::try_recv)
        {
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
                        Ok((entry, _html)) => {
                            if entry.outcome.as_deref() == Some("spike") {
                                if let Some(endpoint) = entry.endpoint.as_deref() {
                                    self.server_memory.note_spike(endpoint, &entry.title);
                                    self.persist_server_memory();
                                }
                            }
                            // Successful archives stay quiet on Live; failures still surface.
                            String::new()
                        }
                        Err(error) => {
                            format!("Raw capture retained. Archive update failed: {error}")
                        }
                    };
                    self.reload();
                    if let Some(endpoint) = self.pending_restart.take().filter(|endpoint| {
                        self.auto_detect
                            && !self.close_after_save
                            && self.auto_capture_allowed(endpoint)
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
                let mut rows = Vec::new();
                if let Ok(snapshot) = capture.snapshot.lock() {
                    rows = snapshot.endpoints.iter().cloned().collect();
                    self.router_status = snapshot.router_status.clone();
                    router_polled = snapshot.router_polled;
                }
                if self.candidate.is_none() {
                    rows.extend(self.ingest_pc_endpoints(time));
                }
                self.endpoints = rows;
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
        if self.capture.is_some() && self.router_enrichment && !self.router_status.is_empty() {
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
            let wants_endpoint = self.auto_session.is_none()
                && self.candidate.is_none()
                && (self.manual_cod_match || self.cod_hud_session || self.match_is_active(polled));
            if wants_endpoint {
                let cod_match = |endpoint: &Endpoint| {
                    endpoint
                        .game
                        .and_then(GameProfile::adapter)
                        .is_some_and(|game| game.uses_packet_monitor())
                        || self
                            .game_profile
                            .adapter()
                            .is_some_and(|game| game.uses_packet_monitor())
                        || self.game_profile == GameProfile::Automatic
                };
                let confirmed = self
                    .watch
                    .preferred(&activity)
                    .filter(|endpoint| cod_match(endpoint))
                    .cloned()
                    .or_else(|| {
                        monitor::candidate(self.endpoints.as_slice(), polled)
                            .filter(|endpoint| cod_match(endpoint))
                            .cloned()
                    })
                    .or_else(|| {
                        let cod: Vec<_> = activity.iter().filter(|e| cod_match(e)).collect();
                        if cod.len() == 1 {
                            Some(cod[0].clone())
                        } else {
                            None
                        }
                    });
                if let Some(endpoint) = confirmed {
                    self.session_candidates.insert(endpoint.key());
                    self.endpoint_source = if self.router_enrichment {
                        "Router conntrack".into()
                    } else {
                        "PC socket activity".into()
                    };
                    self.auto_session = Some(session::AutomaticSession {
                        endpoint: endpoint.clone(),
                        last_active: polled,
                    });
                    debug_log::write(&format!(
                        "endpoint confirmed via {} · {}",
                        self.endpoint_source,
                        endpoint.key()
                    ));
                    self.add_event(
                        "Game server confirmed".into(),
                        Severity::Info,
                        format!(
                            "{} with {} confirmed the endpoint.",
                            self.endpoint_source,
                            endpoint.key()
                        ),
                    );
                }
            }
            // Confirm / Packet Monitor sessions still need server-change splits when the
            // player leaves one match and joins another host.
            if self.auto_session.is_none() {
                if let Some(candidate) = self.candidate.clone() {
                    self.auto_session = Some(session::AutomaticSession {
                        endpoint: candidate,
                        last_active: polled,
                    });
                }
            }
            if let Some(preferred) = self.watch.preferred(&activity).cloned() {
                if let Some(previous) = self.auto_session.as_mut().and_then(|session| {
                    session.follow_active_endpoint(polled, &preferred, &activity)
                }) {
                    let next = preferred.key();
                    self.add_event(
                        "Session boundary".into(),
                        Severity::Info,
                        format!(
                            "Game server changed from {previous} to {next}. Archiving this session and starting a new one."
                        ),
                    );
                    self.endpoint_override = None;
                    self.pending_restart = Some(preferred);
                    self.finish();
                    return;
                }
            }
            if !self.manual_cod_match
                && self
                    .auto_session
                    .as_mut()
                    .is_some_and(|session| session.quiet(polled, &activity, &poll_rows))
            {
                #[cfg(windows)]
                let keep_for_ocr = self.session_supports_overlay_ocr()
                    && (self.cod_telemetry_fresh(polled)
                        || (self.cod_hud_session && self.cod_hud.sustained(polled)));
                #[cfg(not(windows))]
                let keep_for_ocr = false;
                if !keep_for_ocr {
                    let detail = if self.router_enrichment {
                        format!(
                            "The router no longer showed the detected game endpoint for at least {} seconds.",
                            session::QUIET_SECONDS
                        )
                    } else {
                        format!(
                            "This PC no longer showed the detected game endpoint for at least {} seconds.",
                            session::QUIET_SECONDS
                        )
                    };
                    self.add_event("Automatic recording ended".into(), Severity::Info, detail);
                    #[cfg(windows)]
                    if self.session_uses_packet_monitor() {
                        self.last_idle_packet_check = None;
                    }
                    self.pending_restart = None;
                    self.finish();
                    return;
                }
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
            if self.endpoint_source.is_empty() {
                self.endpoint_source = "Packet Monitor".into();
            }
            Some(endpoint.clone())
        } else if let Some(session) = &self.auto_session {
            Some(session.endpoint.clone())
        } else if self.manual_cod_match {
            None
        } else if self.cod_hud_session || self.match_is_active(time) {
            let proposed = monitor::candidate(&self.endpoints, time).cloned();
            if proposed.is_some() && self.endpoint_source.is_empty() {
                self.endpoint_source = if self.router_enrichment {
                    "Router candidate".into()
                } else {
                    "Traffic candidate".into()
                };
            }
            proposed
        } else if self.capture.is_some() || self.external.is_some() {
            let held = self.endpoint_hold.update(
                time,
                &self.endpoints,
                monitor::candidate(&self.endpoints, time).cloned(),
            );
            if held.is_some() && self.endpoint_source.is_empty() {
                self.endpoint_source = "Traffic hold".into();
            }
            held
        } else {
            self.endpoint_hold = session::EndpointHold::default();
            None
        };
        if self.candidate.is_none() {
            self.endpoint_source.clear();
        }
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
            let (full_detail, hops, missed_count, total_count) = {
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
                            LatencyTarget::from_key(&endpoint.key(), &endpoint.transport)
                                == Some(*target)
                        })
                }).map_or_else(String::new, |(_, reply, _, _)| match reply {
                    Some(ms) => format!(" The direct server probe replied in {ms:.1} ms within the same window."),
                    None => " The direct server probe also missed. A server probe can be filtered or rate-limited.".into(),
                });
                (
                    format!("{detail} {correlation}{endpoint_evidence}"),
                    path_health::hop_tags(&self.probes, time),
                    missed.len(),
                    recent.len(),
                )
            };
            let kind_key = match kind {
                Burst::MultipleTargetsLost => "multiple_targets_lost",
                Burst::RepeatedMisses => "repeated_misses",
                Burst::LatencyIncrease => "latency_increase",
            };
            let in_match = self.capture.is_some()
                || self.external.is_some()
                || self.match_is_active_for_api(time);
            let incident = path_health::Incident {
                time,
                kind: kind_key.into(),
                severity: severity.label().into(),
                hops: hops.iter().map(|hop| (*hop).to_owned()).collect(),
                missed: missed_count,
                total: total_count,
                summary: kind.summary().to_owned(),
                detail: full_detail.clone(),
                in_match,
            };
            self.add_event(kind.summary().to_owned(), severity, full_detail);
            if let Some(root) = &self.workspace {
                if let Err(error) = path_health::append(root, &incident, self.path_health_days) {
                    debug_log::write(&format!("path health journal · {error}"));
                }
            }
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
        self.tick_intelligence(time);
    }

    fn tick_intelligence(&mut self, time: Timestamp) {
        self.poll_replay_hotkey();
        let match_active = self.match_is_active_for_api(time);
        #[cfg(windows)]
        let collectors_match = if self.session_supports_overlay_ocr() {
            self.cod_session_phase(time).budgets_match_collectors()
        } else {
            match_active
        };
        #[cfg(not(windows))]
        let collectors_match = match_active;
        // Prefer explicit CoD phase so lobby OCR does not keep PDH/GPU on a match cadence.
        self.system_perf.set_match_active(collectors_match);
        #[cfg(windows)]
        {
            let fresh_discovery = self
                .last_pc_observation
                .is_some_and(|last| (0..=10).contains(&(time - last).num_seconds()));
            let target = self
                .candidate
                .as_ref()
                .or_else(|| self.auto_session.as_ref().map(|session| &session.endpoint));
            let game_pid = fresh_discovery
                .then(|| {
                    session::frame_capture_pid(&self.local_discovery, self.game_profile, target)
                })
                .flatten();
            self.system_perf.set_game_pid(game_pid);
            self.bandwidth.set_game_pid(game_pid);
            self.game_unfocused = Self::game_unfocused_now(game_pid);
            if self.session_supports_overlay_ocr() {
                self.system_perf.set_game_overlay(
                    self.cod_ocr_latest.fps(time),
                    self.cod_ocr_latest.vram_pct(time),
                    self.cod_ocr_latest.vram_used_mb(time),
                );
            } else {
                self.system_perf.set_game_overlay(None, None, None);
            }
        }
        self.bandwidth.tick();
        self.system_perf.tick();
        if let Some(root) = self.workspace.clone() {
            self.replays.sync_capture(match_active, &root);
        }
        for error in self.replays.finish_pending(time) {
            self.message = format!("Replay post-event capture failed: {error}");
        }
        let input = intelligence::snapshot_input(self, time);
        let bandwidth = self.bandwidth.snapshot().unwrap_or_default();
        self.replays
            .push_sample(intelligence::replay::TelemetrySample {
                t_mono_ms: 0,
                wall: time,
                game_latency_ms: input.game_latency_ms,
                game_loss_pct: input.game_loss_pct,
                server_latency_ms: input.server.latest_ms.or(input.server.median_ms),
                server_loss_pct: input.server.loss_pct(),
                router_latency_ms: input.router.latest_ms.or(input.router.median_ms),
                public_latency_ms: input.public.latest_ms.or(input.public.median_ms),
                jitter_ms: input.jitter_ms,
                download_mbps: input.download_mbps,
                upload_mbps: input.upload_mbps,
                bandwidth_adapter: bandwidth.adapter,
                bandwidth_processes: bandwidth.processes.into_iter().take(8).collect(),
                fps: input.system.fps,
                frame_time_ms: input.system.frame_time_ms,
                frame_source: self
                    .system_perf
                    .snapshot()
                    .frames
                    .frame_time_ms
                    .source
                    .clone(),
                frame_time_max_ms: self.system_perf.snapshot().frames.frame_time_max_ms.value,
                frame_time_p95_ms: input.system.frame_time_p95_ms,
                low_1pct_fps: self.system_perf.snapshot().frames.low_1pct.value,
                cpu_pct: input.system.cpu_pct,
                gpu_pct: input.system.gpu_pct,
                vram_pressure_pct: input.system.vram_pressure_pct,
                ram_used_pct: input.system.ram_used_pct,
                incident_id: self.diagnosis.active().map(|i| i.id.clone()),
            });
        let incident = self.diagnosis.evaluate(&input).cloned();
        if let Some(incident) = incident.as_ref().filter(|i| i.active) {
            if let Some(root) = self.workspace.clone() {
                if let Some(Err(error)) = self.replays.maybe_auto_clip(time, incident, &root) {
                    self.message = format!("Replay bookmark failed: {error}");
                }
            }
        }
    }

    pub(crate) fn save_replay_bookmark(&mut self, note: Option<String>) {
        let time = monitor::now();
        let input = intelligence::snapshot_input(self, time);
        let incident = self.diagnosis.bookmark(time, &input, note).clone();
        if let Some(root) = self.workspace.clone() {
            match self.replays.bookmark(time, &incident, &root) {
                Ok(bundle) => {
                    self.message = if bundle.meta.has_video {
                        format!("Replay saved with video ({})", incident.headline)
                    } else if self.replays.config.video_enabled {
                        format!(
                            "Replay bookmark saved ({}) · video unavailable this time",
                            incident.headline
                        )
                    } else {
                        format!("Replay bookmark saved ({})", incident.headline)
                    };
                    self.add_event(
                        "Replay bookmark".into(),
                        Severity::Info,
                        incident.summary.clone(),
                    );
                }
                Err(error) => self.message = format!("Replay bookmark failed: {error}"),
            }
        }
    }

    fn poll_replay_hotkey(&mut self) {
        #[cfg(windows)]
        {
            use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
            let Some(vk) = intelligence::replay::parse_hotkey_vk(&self.replays.config.hotkey)
            else {
                self.hotkey_f8_down = false;
                return;
            };
            let down = unsafe { GetAsyncKeyState(vk) } as u16 & 0x8000 != 0;
            if down && !self.hotkey_f8_down {
                self.save_replay_bookmark(Some("Manual hotkey bookmark".into()));
            }
            self.hotkey_f8_down = down;
        }
        #[cfg(not(windows))]
        {
            // Global hotkeys outside the focused window are Windows-first for now.
        }
    }

    fn record_session_intelligence(&mut self, started: Timestamp, ended: Timestamp) {
        let game = self.session_game().to_owned();
        let endpoint = self.candidate.as_ref().map(|e| e.key());
        let region = self.candidate.as_ref().and_then(|e| {
            self.locations.get(&e.address).map(|loc| {
                [loc.city.as_str(), loc.region.as_str()]
                    .into_iter()
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(", ")
            })
        });
        let hostname = self
            .candidate
            .as_ref()
            .and_then(|e| self.hostnames.get(&e.address).cloned());
        let gameplay_secs = (ended - started).num_seconds().max(0) as f64;
        let median_ping = self.match_ping_average();
        let game_loss = self
            .notes
            .iter()
            .any(|e| e.summary.contains("Game-reported"));
        let local_network = self.diagnosis.history().iter().any(|i| {
            matches!(
                i.classification,
                intelligence::types::Classification::LocalNetwork
            )
        }) || self.diagnosis.active().is_some_and(|i| {
            matches!(
                i.classification,
                intelligence::types::Classification::LocalNetwork
            )
        });
        let server_or_route = self.diagnosis.history().iter().any(|i| {
            matches!(
                i.classification,
                intelligence::types::Classification::GameServerOrRoute
                    | intelligence::types::Classification::GameReportedOnly
            )
        });
        let corroborated = self.diagnosis.history().iter().any(|i| {
            matches!(
                i.classification,
                intelligence::types::Classification::IspOrUpstream
                    | intelligence::types::Classification::GameServerOrRoute
                    | intelligence::types::Classification::MultipleFactors
            )
        });
        let affected_secs: f64 = self
            .diagnosis
            .history()
            .iter()
            .chain(self.diagnosis.active())
            .map(|i| i.duration_secs(ended) as f64)
            .sum();
        let input = intelligence::snapshot_input(self, ended);
        self.baselines.ingest_sample(
            &game,
            endpoint.as_deref(),
            region.as_deref(),
            input.game_latency_ms,
            input.server.median_ms.or(input.public.median_ms),
            input.jitter_ms,
            input.game_loss_pct,
            input.server.loss_pct().or(input.public.loss_pct()),
        );
        if let Some(endpoint) = endpoint.as_deref() {
            self.reputation.record_match(
                endpoint,
                region.as_deref(),
                hostname.as_deref(),
                gameplay_secs,
                median_ping,
                input.jitter_ms,
                game_loss,
                corroborated,
                local_network,
                server_or_route,
                affected_secs,
                &ended.to_rfc3339(),
                Some(&game),
            );
        }
        if let Some(root) = &self.workspace {
            let _ = self.baselines.save(root);
            let _ = self.reputation.save(root);
        }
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
        if self
            .server_memory
            .get(&endpoint.key())
            .is_some_and(|entry| entry.suppress_auto)
        {
            return false;
        }
        let game = endpoint
            .game
            .and_then(GameProfile::adapter)
            .or_else(|| self.game_profile.adapter());
        let Some(game) = game.filter(|game| game.requires_running_process()) else {
            return true;
        };
        #[cfg(windows)]
        {
            let now = monitor::now();
            // Phase already folds lobby OCR + sustained HUD; don't double-gate with
            // cod_pre_match_phase or brief lobby OCR blocks mid-match join-in.
            if session::discovery_has_process(&self.local_discovery, game) {
                return !self.cod_session_phase(now).blocks_match_start();
            }
            return self.cod_running == Some(true)
                && !self.cod_session_phase(now).blocks_match_start()
                && (self
                    .game_profile
                    .adapter()
                    .is_none_or(|selected| selected.id() == game.id())
                    || self.game_profile == GameProfile::Automatic);
        }
        #[cfg(not(windows))]
        {
            let _ = game;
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
        if self.endpoint_source.is_empty() {
            self.endpoint_source = if self.router_enrichment {
                "Router conntrack".into()
            } else {
                "PC discovery".into()
            };
        }
        self.candidate = Some(endpoint.clone());
        self.session_candidates.insert(endpoint.key());
        debug_log::write(&format!("auto session · {} · {detail}", endpoint.key()));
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
        if self.profile_tracks_game_process() {
            self.refresh_cod_process();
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
        let endpoint = self.watch.preferred(&activity).cloned().or_else(|| {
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
                let name = endpoint
                    .game
                    .and_then(GameProfile::adapter)
                    .map(|game| game.name())
                    .unwrap_or_else(|| self.tracked_game_label());
                let message = format!("Waiting for {name} match confirmation");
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
            || !self.profile_tracks_game_process()
        {
            return;
        }
        let Some(capture) = self.capture.as_ref() else {
            return;
        };
        let stamp = capture.stamp.clone();
        let name = self.tracked_game_label();
        self.request_packet_confirmation(
            stamp,
            &format!("Identifying {name} server from this PC…"),
        );
    }

    #[cfg(windows)]
    fn retry_server_identification(&mut self) {
        if self.capture.is_none()
            || self.candidate.is_some()
            || self.packet_monitor_request.is_some()
            || !self.profile_tracks_game_process()
        {
            return;
        }
        let now = monitor::now();
        if !self.cod_hud_session && !self.manual_cod_match && !self.cod_telemetry_fresh(now) {
            return;
        }
        let due = self
            .last_server_confirm
            .is_none_or(|last| last.elapsed() >= Duration::from_secs(25));
        if !due {
            return;
        }
        self.last_server_confirm = Some(Instant::now());
        if self.packet_monitor_elevated {
            self.maybe_auto_confirm_server();
        }
    }

    #[cfg(windows)]
    fn packet_monitor_live_snippet(&self) -> Option<&str> {
        let status = self.packet_monitor_status.trim();
        if status.is_empty()
            || status == "Packet Monitor recording this match"
            || status.starts_with("Starting full-match Packet Monitor")
        {
            return None;
        }
        Some(status)
    }

    #[cfg(windows)]
    pub(crate) fn cod_detection_text(&self, now: Timestamp) -> String {
        let mut parts = Vec::new();
        match self.cod_session_phase(now) {
            session::CodSessionPhase::Lobby => {
                if let Some(label) = self.cod_phase.ocr_label(now) {
                    parts.push(label.into());
                } else {
                    parts.push("Lobby".into());
                }
            }
            session::CodSessionPhase::PostMatch => parts.push("Post-match".into()),
            session::CodSessionPhase::MatchActive => {}
            session::CodSessionPhase::Unknown => {}
        }
        // Keep Live glanceable — skip steady-state "recording this match" noise.
        if let Some(status) = self.packet_monitor_live_snippet() {
            parts.push(status.to_owned());
        }
        if !self.pc_detection_status.is_empty() {
            parts.push(self.pc_detection_status.clone());
        }
        if self.router_enrichment && !self.router_status.is_empty() {
            parts.push(self.router_status.clone());
        }
        if self.capture.is_some() && self.candidate.is_none() && !self.packet_monitor_elevated {
            parts.push("Server unconfirmed · run as admin for Packet Monitor".into());
        } else if self.capture.is_some() && self.candidate.is_none() {
            parts.push("Server unconfirmed · waiting on Packet Monitor".into());
        }
        if let Some(ocr) = self.cod_ocr_live_snippet(now) {
            parts.push(ocr);
        }
        if parts.is_empty() {
            format!(
                "Watching {} traffic and telemetry.",
                self.tracked_game_label()
            )
        } else {
            parts.join(" · ")
        }
    }

    #[cfg(windows)]
    fn cod_ocr_live_snippet(&self, now: Timestamp) -> Option<String> {
        if !self.cod_ocr_enabled {
            return None;
        }
        if self.cod_running != Some(true) {
            return None;
        }
        if self.cod_ocr_failed {
            let status = self.cod_ocr_status.trim();
            if status.is_empty() {
                return Some("OCR offline · retrying".into());
            }
            if status.to_ascii_lowercase().contains("retry") {
                return Some(status.to_owned());
            }
            return Some(format!("{status} · retrying"));
        }
        if self.cod_ocr_worker.is_none() {
            return Some("OCR starting…".into());
        }
        let status = self.cod_ocr_status.trim();
        if status.is_empty() {
            return None;
        }
        let lower = status.to_ascii_lowercase();
        if lower.contains("no supported metric")
            || lower.contains("could not")
            || lower.contains("stopped")
            || lower.contains("unavailable")
            || lower.contains("waiting for readable")
        {
            return Some(status.to_owned());
        }
        // Fresh samples stay quiet on Live; stale collector with no recent HUD is noisy enough.
        if self
            .cod_ocr_latest
            .newest_time()
            .is_none_or(|time| (now - time).num_seconds() > 20)
            && (lower.contains("collector running") || lower.contains("starting windows ocr"))
        {
            return Some("OCR running · no telemetry yet".into());
        }
        None
    }

    pub(crate) fn game_server_status_detail(&self, now: Timestamp) -> String {
        if self.candidate.is_some() {
            let source = if self.endpoint_source.is_empty() {
                "confirmed"
            } else {
                self.endpoint_source.as_str()
            };
            let (latency, _) = self.server_latency_primary(now);
            return format!("{latency} · {source}");
        }
        let recent = self
            .endpoints
            .iter()
            .filter(|row| (now - row.time).num_seconds() <= 25)
            .count();
        #[cfg(windows)]
        if self.packet_monitor_request.is_some() {
            return "Packet Monitor…".into();
        }
        #[cfg(windows)]
        if !self.packet_monitor_elevated && self.profile_tracks_game_process() {
            return "Needs admin".into();
        }
        if self.router_enrichment {
            if self.router_online == Some(false) {
                return "Router offline".into();
            }
            if recent == 0 {
                return "Waiting on router".into();
            }
            return format!("Watching · {recent} flows");
        }
        if recent == 0 {
            return "No endpoint yet".into();
        }
        format!("Watching · {recent} flows")
    }

    pub(crate) fn match_ping_average(&self) -> Option<f64> {
        if self.match_ping_ms.is_empty() {
            return None;
        }
        let sum: f64 = self.match_ping_ms.iter().sum();
        Some(sum / self.match_ping_ms.len() as f64)
    }

    #[cfg(windows)]
    fn record_match_ping(&mut self, ms: f64) {
        if !(0.0..=9_999.0).contains(&ms) {
            return;
        }
        self.match_ping_ms.push_back(ms);
        while self.match_ping_ms.len() > 240 {
            self.match_ping_ms.pop_front();
        }
    }

    pub(crate) fn game_ping_history(&self) -> &VecDeque<(Timestamp, f64)> {
        &self.game_ping_history
    }

    #[cfg_attr(not(windows), allow(dead_code))]
    fn record_game_ping_sample(&mut self, time: Timestamp, ms: f64) {
        if !(0.0..=9_999.0).contains(&ms) {
            return;
        }
        self.game_ping_history.push_back((time, ms));
        let cutoff = time - chrono::Duration::seconds(200);
        while self
            .game_ping_history
            .front()
            .is_some_and(|(t, _)| *t < cutoff)
        {
            self.game_ping_history.pop_front();
        }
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
        let confirm_match = self.packet_monitor_elevated
            && (stamp.is_empty() || self.cod_hud_session || self.manual_cod_match);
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
        if self.profile_tracks_game_process() {
            self.pc_game_streak = 0;
            let name = self
                .game_profile
                .adapter()
                .map(|game| game.name())
                .unwrap_or_else(|| self.tracked_game_label());
            self.pc_detection_status = format!("{name} is open · no match endpoint confirmed");
            return;
        }
        if self.pc_game_streak < 2
            || !session::local_game_active(&self.local_discovery, self.game_profile, self.game_port)
            || !self.auto_capture_allowed_by_process()
        {
            return;
        }
        self.pc_detection_status =
            "Game traffic on this PC · starting capture while identifying server".into();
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
            if self.profile_tracks_game_process() {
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

    pub(crate) fn debug_dump(&self) -> String {
        let now = monitor::now();
        let candidate = self
            .candidate
            .as_ref()
            .map(Endpoint::key)
            .unwrap_or_else(|| "(none)".into());
        let extra = format!(
            "phase hints: match_active={} recording={} router_enrichment={} elevated={}\ncandidate={} source={}\nrouter_status={}\npc_detection={}\npacket_monitor={}\nendpoints_recent={}",
            self.match_is_active_for_api(now),
            self.capture.is_some() || self.external.is_some(),
            self.router_enrichment,
            {
                #[cfg(windows)]
                {
                    self.packet_monitor_elevated
                }
                #[cfg(not(windows))]
                {
                    false
                }
            },
            candidate,
            if self.endpoint_source.is_empty() {
                "(unset)"
            } else {
                self.endpoint_source.as_str()
            },
            self.router_status,
            self.pc_detection_status,
            {
                #[cfg(windows)]
                {
                    self.packet_monitor_status.as_str()
                }
                #[cfg(not(windows))]
                {
                    "(n/a)"
                }
            },
            self.endpoints
                .iter()
                .filter(|row| (now - row.time).num_seconds() <= 25)
                .count()
        );
        debug_log::dump(&extra)
    }

    pub(crate) fn add_event(&mut self, summary: String, severity: Severity, detail: String) {
        debug_log::write(&format!("event · {summary} · {detail}"));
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
                    self.match_ping_ms.clear();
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
        if self.session_supports_overlay_ocr() {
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
            && self.profile_tracks_game_process()
            && self.capture.is_none()
            && self.external.is_none()
            && self.saving.is_none()
            && self.settings.is_some()
            && self.probe_engine.is_some()
            && !self.close_after_save
    }

    #[cfg(windows)]
    fn confirm_cod_match(&mut self) -> bool {
        self.confirm_cod_match_with_detail(
            "Match manually confirmed",
            "Recording began at the player's request. Waiting for evidence to identify the server.",
        )
    }

    #[cfg(windows)]
    fn confirm_cod_match_with_detail(&mut self, headline: &str, detail: &str) -> bool {
        if self.capture.is_some() {
            if !self.session_supports_overlay_ocr() {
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
        self.add_event(headline.into(), Severity::Info, detail.into());
        true
    }

    pub(crate) fn report_not_in_game(&mut self) {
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
        let ended = monitor::now();
        self.record_session_intelligence(capture.started, ended);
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
        #[cfg(windows)]
        self.cod_phase.clear();
        self.candidate = None;
        self.endpoint_source.clear();
        self.endpoint_override = None;
        self.match_ping_ms.clear();
        self.watch.reset();
        self.pc_game_streak = 0;
        self.session_candidates.clear();
        self.memory_warned.clear();
        self.bad_server_alert_dismissed.clear();
        let events = std::mem::take(&mut self.events);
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

    pub(crate) fn session_adapter(&self) -> Option<&'static dyn games::GameAdapter> {
        if self.manual_cod_match || self.cod_hud_session {
            return games::adapter(games::CALL_OF_DUTY);
        }
        self.candidate
            .as_ref()
            .and_then(|endpoint| endpoint.game)
            .and_then(GameProfile::adapter)
            .or_else(|| {
                self.auto_session
                    .as_ref()
                    .and_then(|session| session.endpoint.game)
                    .and_then(GameProfile::adapter)
            })
            .or_else(|| self.game_profile.adapter())
    }

    pub(crate) fn session_supports_overlay_ocr(&self) -> bool {
        self.session_adapter()
            .is_some_and(|game| game.supports_overlay_ocr())
    }

    #[cfg(windows)]
    pub(crate) fn session_uses_packet_monitor(&self) -> bool {
        self.session_adapter()
            .is_some_and(|game| game.uses_packet_monitor())
            || (self.game_profile == GameProfile::Automatic
                && games::ALL.iter().any(|game| game.uses_packet_monitor()))
            || self
                .game_profile
                .adapter()
                .is_some_and(|game| game.uses_packet_monitor())
    }

    pub(crate) fn profile_tracks_game_process(&self) -> bool {
        matches!(self.game_profile, GameProfile::Automatic)
            || self
                .game_profile
                .adapter()
                .is_some_and(|game| game.requires_running_process())
    }

    fn tracked_game_label(&self) -> &'static str {
        session::discovery_process_label(&self.local_discovery, self.game_profile)
            .or_else(|| {
                self.game_profile
                    .adapter()
                    .filter(|game| game.requires_running_process())
                    .map(|game| game.name())
            })
            .or_else(|| {
                games::adapters_where(|game| game.requires_running_process())
                    .first()
                    .map(|game| game.name())
            })
            .unwrap_or("Game")
    }

    #[cfg(windows)]
    fn overlay_ocr_game_name(&self) -> &'static str {
        games::adapters_where(|game| game.supports_overlay_ocr())
            .first()
            .map(|game| game.name())
            .unwrap_or("Game")
    }

    fn cod_match_quiet(&self, time: Timestamp) -> bool {
        !self.manual_cod_match
            && self.session_supports_overlay_ocr()
            && self.auto_session.as_ref().is_some_and(|session| {
                let quiet_for = session
                    .endpoint
                    .game
                    .and_then(GameProfile::adapter)
                    .map(|game| game.match_quiet_seconds())
                    .unwrap_or(session::COD_ALERT_QUIET_SECONDS);
                (time - session.last_active).num_seconds() >= quiet_for
            })
    }

    pub(crate) fn session_game(&self) -> &'static str {
        if self.manual_cod_match || self.cod_hud_session {
            return games::adapter(games::CALL_OF_DUTY)
                .map(|game| game.name())
                .unwrap_or("Call of Duty");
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

    #[cfg(windows)]
    pub(crate) fn request_firewall_change(
        &mut self,
        action: firewall::Action,
        target: LatencyTarget,
    ) {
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

    pub(crate) fn bad_server_command(&mut self, command: &str) -> Result<(), String> {
        let key = self
            .candidate
            .as_ref()
            .map(Endpoint::key)
            .ok_or_else(|| "No active game server to act on.".to_owned())?;
        match command {
            "dismiss" => {
                self.bad_server_alert_dismissed.insert(key);
                Ok(())
            }
            "suppress-auto" => {
                self.auto_suppressed = Some(key.clone());
                self.server_memory.set_suppress_auto(&key, true);
                self.persist_server_memory();
                self.bad_server_alert_dismissed.insert(key.clone());
                self.message = format!("Won't auto-record {key} (remembered for future matches).");
                Ok(())
            }
            "block" => {
                #[cfg(windows)]
                {
                    let transport = self
                        .candidate
                        .as_ref()
                        .filter(|endpoint| endpoint.key() == key)
                        .map(|endpoint| endpoint.transport.as_str())
                        .unwrap_or("udp");
                    let target = LatencyTarget::from_key(&key, transport)
                        .ok_or_else(|| "Invalid game server endpoint.".to_owned())?;
                    self.selected_server = Some(key.clone());
                    self.request_firewall_change(firewall::Action::Block, target);
                    self.message = format!("Requesting Windows Firewall block for {key}…");
                }
                #[cfg(not(windows))]
                {
                    self.server_memory
                        .mark_bad(&key, "Marked blocked (firewall blocking is Windows-only).");
                    self.persist_server_memory();
                    self.bad_server_alert_dismissed.insert(key.clone());
                    self.message = format!(
                        "Remembered {key} as blocked. Firewall rules are Windows-only on this build."
                    );
                }
                Ok(())
            }
            _ => Err("Unknown bad-server action.".into()),
        }
    }

    pub(crate) fn request_ping(&mut self, target: LatencyTarget) {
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
        if let Some(sampler) = &self.udp_rtt_sampler {
            match sampler.updates.try_recv() {
                Ok(Ok(estimate)) => {
                    self.udp_flow_rtt =
                        Some((monitor::now(), estimate.median_ms, estimate.samples));
                    self.udp_rtt_status =
                        format!("UDP flow RTT from {} paired replies", estimate.samples);
                }
                Ok(Err(error)) => {
                    self.udp_rtt_status = error;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.udp_rtt_sampler = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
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
            if let Some((_time, ms, _)) = self
                .udp_flow_rtt
                .filter(|(time, _, _)| (end - *time).num_seconds() <= 45)
            {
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
        ("Waiting for server RTT".into(), "Measuring from this PC")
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

    /// True when a game PID is known and another window owns focus.
    #[cfg(windows)]
    fn game_unfocused_now(game_pid: Option<u32>) -> bool {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetForegroundWindow, GetWindowThreadProcessId,
        };
        let Some(game_pid) = game_pid else {
            return false;
        };
        let mut focused_pid = 0u32;
        // SAFETY: GetForegroundWindow takes no arguments; the out-pointer is a valid u32.
        unsafe {
            let window = GetForegroundWindow();
            if window.is_null() {
                return false;
            }
            GetWindowThreadProcessId(window, &mut focused_pid);
        }
        focused_pid != 0 && focused_pid != game_pid
    }

    fn match_is_active(&self, _now: Timestamp) -> bool {
        if self.manual_cod_match {
            return true;
        }
        if self.auto_session.is_some() {
            return true;
        }
        #[cfg(windows)]
        {
            if self.cod_hud_session && !self.cod_match_quiet(_now) {
                return true;
            }
            // Lobby / post-match OCR must not keep "match active" from telemetry alone.
            if self.cod_session_phase(_now).blocks_match_start() {
                return false;
            }
        }
        self.overlay_latency().is_some()
    }

    #[cfg(windows)]
    fn cod_telemetry_fresh(&self, now: Timestamp) -> bool {
        self.cod_ocr_enabled
            && (self.cod_ocr_latest.latency(now).is_some()
                || self.cod_ocr_latest.loss(now).is_some())
    }

    #[cfg(windows)]
    pub(crate) fn cod_session_phase(&self, now: Timestamp) -> session::CodSessionPhase {
        if self.cod_running == Some(false) {
            return session::CodSessionPhase::Unknown;
        }
        let recent_traffic = self
            .auto_session
            .as_ref()
            .is_some_and(|session| (0..8).contains(&(now - session.last_active).num_seconds()));
        let strong_match = self.manual_cod_match
            || self.auto_session.is_some()
            || (self.cod_hud_session && !self.cod_match_quiet(now))
            || (self.candidate.is_some() && recent_traffic);
        // Do not require a clear OCR lobby label — sustained ping/loss is enough to
        // treat the session as MatchActive for join-in-progress detection.
        let soft_match = self.cod_telemetry_fresh(now) && self.cod_hud.sustained(now);
        self.cod_phase.resolve(
            now,
            session::CodPhaseEvidence {
                strong_match,
                soft_match,
                recent_traffic,
            },
        )
    }

    pub(crate) fn match_is_active_for_api(&self, now: Timestamp) -> bool {
        let recording = self.capture.is_some() || self.external.is_some();
        if !recording {
            return false;
        }
        #[cfg(windows)]
        {
            // OCR phase applies only to a game with that telemetry adapter.
            if self.session_supports_overlay_ocr() {
                match self.cod_session_phase(now) {
                    session::CodSessionPhase::MatchActive => return true,
                    session::CodSessionPhase::Lobby | session::CodSessionPhase::PostMatch => {
                        return false;
                    }
                    session::CodSessionPhase::Unknown => {}
                }
            }
        }
        if self.match_is_active(now) {
            return true;
        }
        #[cfg(windows)]
        {
            if self.cod_running == Some(true)
                && self.profile_tracks_game_process()
                && self.cod_telemetry_fresh(now)
                && !self.cod_session_phase(now).blocks_match_start()
            {
                return true;
            }
            if self.candidate.is_some() && !self.cod_match_quiet(now) {
                return true;
            }
        }
        false
    }

    #[cfg(windows)]
    pub(crate) fn can_keep_cod_match(&self, now: Timestamp) -> bool {
        self.capture.is_some()
            && self.cod_running == Some(true)
            && self.profile_tracks_game_process()
            && !self.match_is_active_for_api(now)
            && self.cod_match_quiet(now)
    }

    #[cfg(windows)]
    fn refresh_cod_process(&mut self) {
        match session::call_of_duty_pid() {
            Some(Some(pid)) => {
                self.cod_running = Some(true);
                self.cod_pid = Some(pid);
            }
            Some(None) => {
                self.cod_running = Some(false);
                self.cod_pid = None;
            }
            None => {
                self.cod_running = None;
            }
        }
        self.last_cod_check = Some(Instant::now());
    }

    #[cfg(windows)]
    fn refresh_cod_overlay(&mut self) {
        if self
            .last_cod_check
            .is_none_or(|last| last.elapsed() >= Duration::from_secs(4))
        {
            self.refresh_cod_process();
        }
        if self.cod_running == Some(false) {
            self.cod_hud = session::CodHud::default();
            self.cod_ocr_latest = cod_overlay::Latest::default();
            self.cod_ocr_phase = None;
            self.cod_phase.clear();
            self.cod_ocr_loss = None;
            self.cod_ocr_failed = false;
            self.last_idle_packet_check = None;
            if self.capture.is_some() && self.session_supports_overlay_ocr() {
                self.pending_restart = None;
                let name = self.overlay_ocr_game_name();
                self.add_event(
                    format!("{name} closed"),
                    Severity::Info,
                    "Windows confirmed the game process exited. PacketBoss ended the recording."
                        .into(),
                );
                self.finish();
            }
        }
        let now = monitor::now();
        let ocr_profile = self.game_profile == GameProfile::Automatic
            || self
                .game_profile
                .adapter()
                .is_some_and(|game| game.supports_overlay_ocr());
        if !ocr_profile {
            self.cod_ocr_worker = None;
            self.cod_ocr_loss = None;
            self.cod_ocr_status = "Not used for this detection profile.".into();
            self.cod_ocr_failed = false;
            self.cod_ocr_retry_after = None;
            self.cod_ocr_backoff_secs = 8;
            return;
        }
        if !self.cod_ocr_enabled {
            self.cod_ocr_worker = None;
            self.cod_ocr_loss = None;
            self.cod_ocr_status = "Disabled in Settings.".into();
            self.cod_ocr_failed = false;
            self.cod_ocr_retry_after = None;
            self.cod_ocr_backoff_secs = 8;
            return;
        }
        if self.cod_running != Some(true) {
            self.cod_ocr_worker = None;
            self.cod_ocr_failed = false;
            self.cod_ocr_retry_after = None;
            self.cod_ocr_backoff_secs = 8;
            let name = self.overlay_ocr_game_name();
            self.cod_ocr_status = match self.cod_running {
                Some(false) => format!("Waiting for {name} process."),
                None => format!("{name} process discovery unavailable."),
                Some(true) => unreachable!(),
            };
            return;
        }
        if self.cod_ocr_failed {
            let due = self
                .cod_ocr_retry_after
                .is_none_or(|after| Instant::now() >= after);
            if !due {
                return;
            }
            self.cod_ocr_failed = false;
            self.cod_ocr_worker = None;
            self.cod_ocr_retry_after = None;
            self.cod_ocr_status = "Retrying Windows OCR…".into();
        }
        if self.cod_ocr_worker.is_none() {
            match cod_overlay::Worker::start() {
                Ok(worker) => {
                    self.cod_ocr_worker = Some(worker);
                    self.cod_ocr_status = "Starting Windows OCR…".into();
                }
                Err(error) => {
                    self.mark_cod_ocr_failed(format!("Could not start Windows OCR: {error}"));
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
                        self.mark_cod_ocr_failed("Windows OCR stopped.".into());
                        break;
                    }
                }
            }
        }
        for reading in readings {
            match reading {
                cod_overlay::Reading::Ready if !self.cod_ocr_failed => {
                    let name = self.overlay_ocr_game_name();
                    self.cod_ocr_status =
                        format!("Collector running · waiting for readable {name} telemetry.");
                }
                cod_overlay::Reading::Ready => {}
                cod_overlay::Reading::Phase(time, label) => {
                    self.cod_ocr_phase = Some((time, label));
                    self.cod_phase.observe_ocr_label(time, label);
                }
                cod_overlay::Reading::HudAbsent(time) => {
                    if self.capture.is_some()
                        && self.session_supports_overlay_ocr()
                        && (0..=4).contains(&(now - time).num_seconds())
                    {
                        self.cod_match_end.observe_absence(time);
                    }
                }
                cod_overlay::Reading::Error(error) => {
                    self.mark_cod_ocr_failed(error);
                }
                cod_overlay::Reading::Sample(sample) => {
                    if (0..=4).contains(&(now - sample.time).num_seconds()) {
                        self.record_cod_overlay(sample);
                        self.cod_ocr_backoff_secs = 8;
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
    fn mark_cod_ocr_failed(&mut self, status: String) {
        self.cod_ocr_status = status;
        self.cod_ocr_failed = true;
        self.cod_ocr_worker = None;
        let wait = self.cod_ocr_backoff_secs.max(8);
        self.cod_ocr_retry_after = Some(Instant::now() + Duration::from_secs(wait));
        self.cod_ocr_backoff_secs = (wait.saturating_mul(2)).min(60);
    }

    #[cfg(windows)]
    fn record_cod_overlay(&mut self, sample: cod_overlay::Sample) {
        self.cod_ocr_latest.update(sample);
        if let Some(ms) = sample
            .latency
            .filter(|_| self.cod_pre_match_phase(sample.time).is_none())
        {
            self.record_game_ping_sample(sample.time, ms);
            if self.capture.is_some() {
                self.record_match_ping(ms);
            }
        }
        // Accumulate HUD sustain from ping/loss. During join-in, either metric is
        // enough so a partial OCR read can still arm auto-start without admin PM.
        let both = self.cod_ocr_latest.latency(sample.time).is_some()
            && self.cod_ocr_latest.loss(sample.time).is_some();
        let join_in_partial = self.started_at.elapsed() < Duration::from_secs(90)
            && (sample.latency.is_some() || sample.loss.is_some())
            && (self.cod_ocr_latest.latency(sample.time).is_some()
                || self.cod_ocr_latest.loss(sample.time).is_some());
        if both || join_in_partial {
            self.cod_hud.observe(sample.time);
        }
        if self.capture.is_some()
            && self.session_supports_overlay_ocr()
            && (sample.latency.is_some() || sample.loss.is_some())
        {
            self.cod_match_end
                .observe_hud(self.cod_hud.sustained(sample.time));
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
                self.message = format!("Game overlay telemetry log: {error}");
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
        let game = self.overlay_ocr_game_name();
        let detail = format!(
            "{game} reported {loss:.1}% loss and {latency} latency at {}. Independent checks in the preceding 15 seconds: {evidence}. Passive router counters: {traffic}.",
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
        return (self.cod_ocr_enabled && self.session_supports_overlay_ocr())
            .then(|| self.cod_ocr_latest.latency(monitor::now()))
            .flatten();
        #[cfg(not(windows))]
        None
    }

    pub(crate) fn apply_path_targets(&mut self) -> Result<(), String> {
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

    pub(crate) fn start_isp_hop_suggest(&mut self) {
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

    #[cfg(windows)]
    fn cod_pre_match_phase(&self, now: Timestamp) -> Option<&'static str> {
        if !self.cod_ocr_enabled || self.cod_running != Some(true) {
            return None;
        }
        // Fresh lobby/post-match OCR blocks auto-start even before the end-hold elapses.
        self.cod_phase.ocr_label(now).or_else(|| {
            self.cod_ocr_phase
                .filter(|(time, _)| {
                    (0..=session::COD_OCR_PHASE_FRESH_SECONDS)
                        .contains(&(now - *time).num_seconds())
                })
                .map(|(_, label)| label)
        })
    }

    #[cfg(windows)]
    fn refresh_cod_match_end(&mut self, now: Timestamp) {
        let Some(capture) = self.capture.as_ref() else {
            return;
        };
        if !self.session_supports_overlay_ocr() || !self.cod_ocr_enabled {
            return;
        }
        let ocr_after_start = self
            .cod_ocr_phase
            .is_some_and(|(time, _)| time > capture.started);
        let recent_traffic = self
            .auto_session
            .as_ref()
            .is_some_and(|session| (0..8).contains(&(now - session.last_active).num_seconds()));
        // Require sustained lobby/post-match OCR so a one-frame lobby flicker cannot end the match.
        let held = ocr_after_start
            .then(|| self.cod_phase.held_exit_phase(now))
            .flatten();
        let (label, reason) = if let Some((session::CodSessionPhase::PostMatch, label)) = held {
            (label, "OCR recognized the post-match screen.")
        } else if let Some((session::CodSessionPhase::Lobby, _)) = held {
            // End on lobby OCR after a real HUD, or after a Confirm/auto-join with no traffic.
            if !recent_traffic && (self.cod_match_end.saw_hud || self.manual_cod_match) {
                (
                    "Back in lobby",
                    "OCR recognized a pre-match screen while no match traffic was active.",
                )
            } else {
                return;
            }
        } else if !recent_traffic
            && self
                .cod_match_end
                .absence_seconds(now)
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
        let phase = self.cod_session_phase(now);
        let join_in = self.started_at.elapsed() < Duration::from_secs(90);
        let sustain_secs = if join_in {
            session::COD_HUD_JOIN_IN_SUSTAIN_SECONDS
        } else {
            session::COD_HUD_SUSTAIN_SECONDS
        };
        // Lobby / post-match without sustained HUD must never start a recording.
        // Sustained ping+loss (soft_match → MatchActive) is enough for join-in-progress.
        if !self.auto_detect
            || !self.cod_ocr_enabled
            || self.cod_running != Some(true)
            || !self.profile_tracks_game_process()
            || self.capture.is_some()
            || self.external.is_some()
            || self.saving.is_some()
            || self.close_after_save
            || phase.blocks_match_start()
            || !self.cod_hud.sustained_for(now, sustain_secs)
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
                if join_in {
                    "Joined an in-progress match from game HUD telemetry. The game server is unconfirmed.".into()
                } else {
                    "Sustained ping and packet-loss readings started the recording. The game server is unconfirmed.".into()
                },
            );
            if self.packet_monitor_elevated {
                self.request_packet_confirmation(
                    stamp,
                    "Game HUD detected · checking for a server…",
                );
            }
        }
    }

    /// Auto-join when in-match evidence appears. Live HUD ping/loss is enough even if
    /// lobby OCR briefly lies; CoD running alone still is not. Confirm stays manual.
    /// Empty joins without follow-up evidence are cleaned up by maybe_end_empty_auto_join.
    #[cfg(windows)]
    fn maybe_auto_join_in_progress(&mut self, now: Timestamp) {
        if !self.auto_detect || !self.can_confirm_cod_match() {
            self.join_in_eligible_since = None;
            return;
        }
        let telemetry = self.cod_telemetry_fresh(now);
        let (need, detail) = if telemetry {
            // Fresh HUD overrides a false lobby/post-match OCR label for join-in.
            (
                Duration::from_secs(3),
                "Game HUD ping/loss was visible while Call of Duty was running, so recording started automatically.",
            )
        } else if self.cod_session_phase(now).blocks_match_start() {
            self.join_in_eligible_since = None;
            return;
        } else if self.mid_match_traffic_evidence(now) {
            (
                Duration::from_secs(8),
                "Sustained game traffic was visible while Call of Duty was running, so recording started automatically.",
            )
        } else {
            self.join_in_eligible_since = None;
            return;
        };
        let since = self.join_in_eligible_since.get_or_insert_with(Instant::now);
        if since.elapsed() < need {
            return;
        }
        if !self.confirm_cod_match_with_detail("Joined in-progress match", detail) {
            return;
        }
        self.pc_detection_status = "Joined in-progress match".into();
        if !self.router_enrichment {
            self.router_status = self.pc_detection_status.clone();
        }
        self.startup_match_checked = true;
        self.join_in_eligible_since = None;
        if self.packet_monitor_elevated {
            if let Some(stamp) = self.capture.as_ref().map(|c| c.stamp.clone()) {
                self.request_packet_confirmation(
                    stamp,
                    "Joined in-progress match · checking for a server…",
                );
            }
        }
    }

    /// Socket / watch evidence of an in-progress match without relying on OCR.
    #[cfg(windows)]
    fn mid_match_traffic_evidence(&mut self, now: Timestamp) -> bool {
        if self.candidate.is_some() || self.auto_session.is_some() {
            return true;
        }
        let rows = self.ingest_pc_endpoints(now);
        if session::established_match_endpoint(&rows).is_some() {
            return true;
        }
        let activity = self.watch.observe(now, &rows);
        self.watch.preferred(&activity).is_some()
    }

    /// Drop false auto-joins: Confirm-style sessions with no HUD, no server, no traffic.
    #[cfg(windows)]
    fn maybe_end_empty_auto_join(&mut self, now: Timestamp) {
        if !self.manual_cod_match || self.cod_hud_session {
            return;
        }
        let Some(capture) = &self.capture else { return };
        if (now - capture.started).num_seconds() < 15 {
            return;
        }
        let recent_traffic = self
            .auto_session
            .as_ref()
            .is_some_and(|session| (0..12).contains(&(now - session.last_active).num_seconds()));
        if recent_traffic || self.candidate.is_some() || self.cod_telemetry_fresh(now) {
            return;
        }
        if self.cod_session_phase(now).blocks_match_start()
            || (now - capture.started).num_seconds() >= 20
        {
            self.pending_restart = None;
            self.suppress_current_endpoint();
            self.cod_ended_label = Some("No match evidence");
            self.add_event(
                "Match ended".into(),
                Severity::Info,
                "Automatic join found no game HUD or server traffic, so recording stopped.".into(),
            );
            self.finish();
        }
    }

    #[cfg(windows)]
    fn check_for_existing_match(&mut self) {
        let now = monitor::now();
        let hud_visible = self.cod_ocr_enabled
            && self.cod_ocr_latest.latency(now).is_some()
            && self.cod_ocr_latest.loss(now).is_some();
        let interval = Duration::from_secs(if hud_visible { 15 } else { 32 });
        if self
            .last_idle_packet_check
            .is_some_and(|last| last.elapsed() < interval)
            || self.capture.is_some()
            || !self.auto_detect
            || !self.packet_monitor_elevated
            || self.cod_running != Some(true)
            || self.external.is_some()
            || self.saving.is_some()
            || self.packet_monitor_request.is_some()
            || self.cod_session_phase(now).blocks_match_start()
            || !self.profile_tracks_game_process()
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
                    let now = monitor::now();
                    if !self.auto_detect
                        || self.capture.is_some()
                        || self.external.is_some()
                        || self.saving.is_some()
                        || self.cod_running != Some(true)
                        || self.cod_session_phase(now).blocks_match_start()
                        || !self.profile_tracks_game_process()
                    {
                        self.packet_monitor_status.clear();
                        return;
                    }
                    let (flow, _) = match &result {
                        Ok(result) => result,
                        Err(error) => {
                            self.packet_monitor_status = if error.kind() == io::ErrorKind::NotFound
                            {
                                "No match confirmed by the traffic check.".into()
                            } else {
                                format!("Packet Monitor: {error}")
                            };
                            return;
                        }
                    };
                    if self.auto_suppressed.as_deref()
                        == Some(format!("{}:{}", flow.address, flow.port).as_str())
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
                                game: Some(GameProfile::Game(crate::games::CALL_OF_DUTY)),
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
                        let next_key = endpoint.key();
                        // Leave→rejoin on a different host: archive the old match first.
                        if let Some(prev) = previous.as_ref() {
                            if prev != &next_key && !startup_check && self.capture.is_some() {
                                self.add_event(
                                    "Session boundary".into(),
                                    Severity::Info,
                                    format!(
                                        "Game server changed from {prev} to {next_key}. Archiving this session and starting a new one."
                                    ),
                                );
                                self.endpoint_override = None;
                                self.pending_restart = Some(endpoint);
                                self.finish();
                                return;
                            }
                        }
                        self.session_candidates.clear();
                        self.session_candidates.insert(next_key.clone());
                        if let Some(active) = &mut self.auto_session {
                            active.endpoint = endpoint.clone();
                            active.last_active = time;
                        } else if startup_check || self.cod_hud_session || self.manual_cod_match {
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
                        self.endpoint_source = "Packet Monitor".into();
                        self.endpoint_override = Some(endpoint.clone());
                        self.candidate = Some(endpoint);
                        debug_log::write(&format!(
                            "endpoint confirmed via Packet Monitor · {}:{}",
                            flow.address, flow.port
                        ));
                        if let Some(estimate) = rtt {
                            self.udp_flow_rtt = Some((time, estimate.median_ms, estimate.samples));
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
                                if startup_check
                                    || (self.cod_hud_session && self.packet_monitor_elevated)
                                {
                                    packet_monitor::MATCH_CHECK_SECONDS
                                } else {
                                    20
                                }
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
            && self.session_uses_packet_monitor()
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
        self.session_uses_packet_monitor()
            && self.capture.is_some()
            && self.packet_monitor_request.is_none()
            && self.full_packet_capture.is_none()
    }

    #[cfg(windows)]
    fn check_match_server(&mut self) {
        if self.can_check_match_server() {
            if let Some(capture) = &self.capture {
                self.request_packet_confirmation(
                    capture.stamp.clone(),
                    "Waiting for a match traffic sample…",
                );
            }
        }
    }

    pub(crate) fn spike_summary_text(&self) -> String {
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
}

impl eframe::App for Dashboard {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        egui::Color32::from_rgb(13, 17, 20).to_normalized_gamma_f32()
    }

    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        place_secondary_viewport(ctx);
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
        self.router_wizard.poll_test();
        #[cfg(windows)]
        {
            self.refresh_cod_overlay();
            self.refresh_cod_match_end(monitor::now());
            self.check_packet_monitor();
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
            let now = monitor::now();
            self.refresh_cod_hud_session(now);
            self.maybe_auto_join_in_progress(now);
            self.maybe_end_empty_auto_join(now);
            self.check_for_existing_match();
            self.retry_server_identification();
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
        if let Err(error) = self.web_live.ensure(frame, ctx) {
            web_ui::startup_error(ctx, &error);
            return;
        }
        let mut acted = false;
        while let Some(action) = self.web_live.next_action() {
            web_ui::dispatch_web_action(ctx, self, action);
            acted = true;
        }
        self.web_live.sync(ctx, self, monitor::now(), acted);
    }
}

#[cfg(windows)]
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

#[cfg(windows)]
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

/// Opt-in preferences that default off unless the workspace file is exactly `true`.
fn preference_enabled_exact(workspace: Option<&Path>, name: &str) -> bool {
    workspace
        .map(|root| root.join(format!("work/packetboss-{name}.txt")))
        .and_then(|path| fs::read_to_string(path).ok())
        .is_some_and(|value| value.trim() == "true")
}

pub(crate) fn mark_setup_complete(app: &mut Dashboard) -> Result<(), String> {
    if let Some(root) = &app.workspace {
        fs::create_dir_all(root.join("work")).map_err(|error| error.to_string())?;
        fs::write(root.join("work/packetboss-setup-complete.txt"), "true")
            .map_err(|error| error.to_string())?;
    }
    app.setup_complete = true;
    app.onboarding_step.clear();
    Ok(())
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
    let time = entry
        .title
        .rsplit_once(" capture - ")
        .and_then(|(_, date)| Timestamp::parse_from_str(date, "%Y-%m-%d %H:%M %:z").ok())
        .or_else(|| {
            entry.stamp.as_deref().and_then(|stamp| {
                let local =
                    chrono::NaiveDateTime::parse_from_str(stamp, "%Y-%m-%d_%H%M%S-%3f").ok()?;
                chrono::TimeZone::from_local_datetime(&chrono::Local, &local)
                    .earliest()
                    .map(|time| time.fixed_offset())
            })
        })
        .or_else(|| entry.events.first().map(|event| event.time));
    let Some(time) = time else {
        return entry.title.clone();
    };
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

pub(crate) fn matches_session(entry: &Entry, query: &str, endpoint: Option<&str>) -> bool {
    endpoint.is_none_or(|key| entry.endpoint.as_deref() == Some(key)) && matches_entry(entry, query)
}

pub(crate) fn session_has_replay(app: &Dashboard, entry: &Entry) -> bool {
    entry
        .stamp
        .as_deref()
        .is_some_and(|stamp| !app.replays.clips_for_session(stamp).is_empty())
}

fn parse_required_ipv4(value: &str, label: &str) -> Result<Ipv4Addr, String> {
    value.trim().parse().map_err(|_| format!("Invalid {label}"))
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
