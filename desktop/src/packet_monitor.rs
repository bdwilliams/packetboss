use crate::{firewall, monitor};
use std::{
    collections::{BTreeMap, VecDeque},
    fs, io,
    net::Ipv4Addr,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    thread,
    time::Duration,
};

pub const GAME_UDP_PORT: u16 = 3074;
const PORT: u16 = GAME_UDP_PORT;
const CAPTURE_SECONDS: u64 = 20;
pub const MATCH_CHECK_SECONDS: u64 = 15;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UdpRttEstimate {
    pub median_ms: f64,
    pub samples: usize,
}

pub struct Flow {
    pub address: Ipv4Addr,
    pub port: u16,
    pub incoming: usize,
    pub outgoing: usize,
    pub longest_inbound_gap_ms: Option<f64>,
}

/// Elevated captures write into a folder only administrators can open, so a standard process
/// cannot swap it for a link between creation and the trace write.
fn create_capture_dir(folder: &Path) -> io::Result<()> {
    if elevated() {
        crate::elevation::create_private_dir(folder)
    } else {
        fs::create_dir(folder)
    }
}

pub fn capture(folder: &Path) -> io::Result<(Flow, Option<UdpRttEstimate>)> {
    create_capture_dir(folder)?;
    let command = format!("--packet-monitor \"{}\"", folder.display());
    let result = if elevated() {
        capture_elevated(folder, CAPTURE_SECONDS)
    } else {
        firewall::run_elevated(&command)
    };
    if let Ok(error) = fs::read_to_string(folder.join("capture-error.txt")) {
        return Err(io::Error::other(error));
    }
    result?;
    let data = fs::read(folder.join("match.pcapng"))?;
    let flow = strongest_flow(&data).ok_or_else(|| {
        io::Error::other("No single two-way Call of Duty flow dominated the capture.")
    })?;
    let rtt = estimate_udp_rtt(&data, flow.address, flow.port);
    Ok((flow, rtt))
}

pub fn confirm_match(folder: &Path) -> io::Result<(Flow, Option<UdpRttEstimate>)> {
    create_capture_dir(folder)?;
    let result = (|| {
        capture_elevated(folder, MATCH_CHECK_SECONDS)?;
        let data = fs::read(folder.join("match.pcapng"))?;
        let no_match =
            || io::Error::new(io::ErrorKind::NotFound, "No sustained two-way match flow.");
        let events = collect_packet_events(&data).ok_or_else(no_match)?;
        let Some(flow) = strongest_flow_from_events(&events).filter(|flow| flow.port != PORT)
        else {
            return Err(no_match());
        };
        if !sustained_match_traffic(&events, &flow) && flow.incoming.min(flow.outgoing) < 8 {
            return Err(no_match());
        }
        let rtt = median_reply_rtt(&events, flow.address, flow.port);
        Ok((flow, rtt))
    })();
    let _ = fs::remove_dir_all(folder);
    result
}

fn sustained_match_traffic(events: &[PacketEvent], flow: &Flow) -> bool {
    let mut seconds = BTreeMap::<u64, (usize, usize)>::new();
    for event in events
        .iter()
        .filter(|event| event.address == flow.address && event.port == flow.port)
    {
        let counts = seconds.entry((event.time_ms / 1_000.0) as u64).or_default();
        if event.incoming {
            counts.0 += 1;
        } else {
            counts.1 += 1;
        }
    }
    let mut previous = None;
    let mut consecutive = 0;
    for (second, (inbound, outbound)) in seconds {
        if inbound >= 3 && outbound >= 3 {
            consecutive = if previous.is_some_and(|last| last + 1 == second) {
                consecutive + 1
            } else {
                1
            };
            if consecutive >= 4 {
                return true;
            }
            previous = Some(second);
        }
    }
    false
}

pub fn helper(args: &[String]) -> Option<i32> {
    if args.first().map(String::as_str) != Some("--packet-monitor") {
        return None;
    }
    let [_, path] = args else { return Some(2) };
    let folder = Path::new(path);
    let allowed = folder
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.strip_prefix("PacketBoss-PktMon-"))
        .is_some_and(|suffix| {
            !suffix.is_empty() && suffix.bytes().all(|byte| byte.is_ascii_digit())
        });
    // A junction here would redirect the elevated trace write elsewhere.
    let linked = fs::symlink_metadata(folder).map_or(true, |meta| meta.file_type().is_symlink());
    if !allowed
        || linked
        || folder.parent() != Some(std::env::temp_dir().as_path())
        || !folder.is_dir()
    {
        return Some(2);
    }
    match capture_elevated(folder, CAPTURE_SECONDS) {
        Ok(()) => Some(0),
        Err(error) => {
            let _ = fs::write(folder.join("capture-error.txt"), error.to_string());
            Some(1)
        }
    }
}

fn pktmon(args: &[&str]) -> io::Result<String> {
    let program = crate::elevation::system_path("pktmon.exe")?;
    let program = program
        .to_str()
        .ok_or_else(|| io::Error::other("Invalid system path"))?;
    let output = monitor::quiet(program).args(args).output()?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    if !output.status.success() {
        return Err(io::Error::other(format!(
            "{} {}",
            stdout.trim(),
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(stdout.into_owned())
}

fn capture_lock() -> io::Result<fs::File> {
    let directory = dirs::data_local_dir()
        .ok_or_else(|| io::Error::other("No local app data directory"))?
        .join("PacketBoss");
    fs::create_dir_all(&directory)?;
    let file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(directory.join("packet-monitor.lock"))?;
    file.lock()?;
    Ok(file)
}

fn owns_packet_filter(filters: &str) -> bool {
    let rows: Vec<_> = filters
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>())
        .filter(|parts| {
            parts
                .first()
                .is_some_and(|first| first.parse::<u32>().is_ok())
        })
        .collect();
    matches!(rows.as_slice(), [row] if row.as_slice() == ["1", "PacketBoss-CoD", "UDP", "3074"])
}

fn start_trace(folder: &Path, capacity_mb: &str) -> io::Result<()> {
    let status = pktmon(&["status"])?.to_ascii_lowercase();
    let idle = ["not running", "stopped", "not active", "none"]
        .into_iter()
        .any(|word| status.contains(word));
    let mut filters = pktmon(&["filter", "list"])?;
    // The application-wide capture lock is held by the caller. An owned filter
    // with no live PacketBoss capture worker can be left behind by a prior exit.
    if owns_packet_filter(&filters) {
        if !idle {
            pktmon(&["stop"])?;
        }
        pktmon(&["filter", "remove"])?;
        filters = pktmon(&["filter", "list"])?;
    } else if !idle {
        return Err(io::Error::other(
            "Another Packet Monitor capture is active.",
        ));
    }
    if filters.split_whitespace().collect::<Vec<_>>().join(" ") != "Packet Filters: None" {
        return Err(io::Error::other(
            "Packet Monitor already has filters configured.",
        ));
    }
    let trace = folder.join("match.etl");
    let trace = trace
        .to_str()
        .ok_or_else(|| io::Error::other("Invalid capture path"))?;
    pktmon(&[
        "filter",
        "add",
        "PacketBoss-CoD",
        "-t",
        "UDP",
        "-p",
        &PORT.to_string(),
    ])?;
    let result = pktmon(&[
        "start",
        "--capture",
        "--comp",
        "nics",
        "--type",
        "flow",
        "--pkt-size",
        "64",
        "--file-size",
        capacity_mb,
        "--log-mode",
        "circular",
        "--file-name",
        trace,
    ]);
    if result.is_err() {
        let _ = pktmon(&["filter", "remove"]);
    }
    result.map(|_| ())
}

fn finish_trace(folder: &Path) -> io::Result<()> {
    pktmon(&["stop"])?;
    pktmon(&["filter", "remove"])?;
    let trace = folder.join("match.etl");
    let capture = folder.join("match.pcapng");
    let trace = trace
        .to_str()
        .ok_or_else(|| io::Error::other("Invalid capture path"))?;
    let capture = capture
        .to_str()
        .ok_or_else(|| io::Error::other("Invalid capture path"))?;
    pktmon(&["etl2pcap", trace, "--out", capture]).map(|_| ())
}

fn capture_elevated(folder: &Path, seconds: u64) -> io::Result<()> {
    let _lock = capture_lock()?;
    start_trace(folder, "16")?;
    thread::sleep(Duration::from_secs(seconds));
    finish_trace(folder)
}

pub fn elevated() -> bool {
    // Uses the current effective Windows token.
    unsafe { windows_sys::Win32::UI::Shell::IsUserAnAdmin() != 0 }
}

pub struct MatchCapture {
    stop: mpsc::Sender<()>,
    ready: mpsc::Receiver<Result<(), String>>,
    result: mpsc::Receiver<io::Result<Flow>>,
}

impl MatchCapture {
    pub fn start(folder: PathBuf) -> Self {
        let (stop, wait_stop) = mpsc::channel();
        let (ready_tx, ready) = mpsc::channel();
        let (result_tx, result) = mpsc::channel();
        thread::spawn(move || {
            let outcome = (|| {
                let attempt = capture_lock().and_then(|lock| {
                    create_capture_dir(&folder)?;
                    start_trace(&folder, "128")?;
                    Ok(lock)
                });
                let _ = ready_tx.send(
                    attempt
                        .as_ref()
                        .map(|_| ())
                        .map_err(|error| error.to_string()),
                );
                let _lock = attempt?;
                let _ = wait_stop.recv();
                finish_trace(&folder)?;
                strongest_flow(&fs::read(folder.join("match.pcapng"))?).ok_or_else(|| {
                    io::Error::other("No single two-way Call of Duty flow dominated the capture.")
                })
            })();
            let _ = result_tx.send(outcome);
        });
        Self {
            stop,
            ready,
            result,
        }
    }

    pub fn ready(&self) -> Option<Result<(), String>> {
        self.ready.try_recv().ok()
    }

    pub fn finish(self) -> io::Result<Flow> {
        let _ = self.stop.send(());
        self.result.recv().map_err(io::Error::other)?
    }
}

fn read_u32(data: &[u8], index: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        data.get(index..index + 4)?.try_into().ok()?,
    ))
}

fn endpoint(frame: &[u8]) -> Option<(Ipv4Addr, u16, bool)> {
    let mut ip = 14;
    let mut ethernet = frame.get(12..14)?;
    if ethernet == [0x81, 0x00] {
        ethernet = frame.get(16..18)?;
        ip += 4;
    }
    if ethernet != [0x08, 0x00] || *frame.get(ip + 9)? != 17 {
        return None;
    }
    let header = usize::from(*frame.get(ip)? & 15) * 4;
    if header < 20 || u16::from_be_bytes(frame.get(ip + 6..ip + 8)?.try_into().ok()?) & 0x1fff != 0
    {
        return None;
    }
    let udp = ip + header;
    let source = u16::from_be_bytes(frame.get(udp..udp + 2)?.try_into().ok()?);
    let destination = u16::from_be_bytes(frame.get(udp + 2..udp + 4)?.try_into().ok()?);
    let (index, port, incoming) = match (source == PORT, destination == PORT) {
        (true, false) => (ip + 16, destination, false),
        (false, true) => (ip + 12, source, true),
        _ => return None,
    };
    let address = Ipv4Addr::from(<[u8; 4]>::try_from(frame.get(index..index + 4)?).ok()?);
    Some((address, port, incoming))
}

#[derive(Clone, Copy)]
struct PacketEvent {
    time_ms: f64,
    address: Ipv4Addr,
    port: u16,
    incoming: bool,
}

fn collect_packet_events(data: &[u8]) -> Option<Vec<PacketEvent>> {
    let mut flows = BTreeMap::<_, (usize, usize)>::new();
    let mut interfaces = Vec::new();
    let mut events = Vec::new();
    let mut remaining = data;
    while remaining.len() >= 12 {
        let kind = read_u32(remaining, 0)?;
        let len = read_u32(remaining, 4)? as usize;
        if len < 12 {
            return None;
        }
        let block = remaining.get(..len)?;
        if read_u32(block, len - 4)? as usize != len {
            return None;
        }
        match kind {
            0x0a0d0d0a if read_u32(block, 8)? == 0x1a2b3c4d => interfaces.clear(),
            1 => {
                let mut scale = 1_000_000.0_f64;
                let mut offset = 16;
                while offset + 4 <= len - 4 {
                    let option = u16::from_le_bytes(block[offset..offset + 2].try_into().ok()?);
                    let size =
                        u16::from_le_bytes(block[offset + 2..offset + 4].try_into().ok()?) as usize;
                    if option == 0 {
                        break;
                    }
                    if option == 9 && size == 1 {
                        let power = *block.get(offset + 4)?;
                        scale = if power & 128 == 0 {
                            10.0_f64.powi(i32::from(power))
                        } else {
                            2.0_f64.powi(i32::from(power & 127))
                        };
                    }
                    offset += 4 + size.next_multiple_of(4);
                }
                interfaces.push((block.get(8..10)? == [1, 0]).then_some(scale));
            }
            6 => {
                let scale = interfaces
                    .get(read_u32(block, 8)? as usize)
                    .copied()
                    .flatten();
                if let Some(scale) = scale {
                    let size = read_u32(block, 20)? as usize;
                    if let Some((address, port, incoming)) =
                        block.get(28..28 + size).and_then(endpoint)
                    {
                        let counts = flows.entry((address, port)).or_default();
                        if incoming {
                            counts.0 += 1;
                        } else {
                            counts.1 += 1;
                        }
                        let timestamp = (u64::from(read_u32(block, 12)?) << 32)
                            | u64::from(read_u32(block, 16)?);
                        events.push(PacketEvent {
                            time_ms: timestamp as f64 * 1_000.0 / scale,
                            address,
                            port,
                            incoming,
                        });
                    }
                }
            }
            _ => {}
        }
        remaining = &remaining[len..];
    }
    let _ = dominant(flows)?;
    Some(events)
}

fn median_reply_rtt(events: &[PacketEvent], server: Ipv4Addr, port: u16) -> Option<UdpRttEstimate> {
    let mut pending = VecDeque::new();
    let mut rtts = Vec::new();
    let mut ordered: Vec<_> = events
        .iter()
        .filter(|event| event.address == server && event.port == port)
        .copied()
        .collect();
    ordered.sort_by(|left, right| left.time_ms.total_cmp(&right.time_ms));
    for event in ordered {
        if event.incoming {
            while pending
                .front()
                .is_some_and(|sent| event.time_ms - *sent > 500.0)
            {
                pending.pop_front();
            }
            if let Some(sent) = pending.pop_front() {
                let rtt = event.time_ms - sent;
                if (1.0..500.0).contains(&rtt) {
                    rtts.push(rtt);
                }
            }
        } else {
            pending.push_back(event.time_ms);
        }
    }
    if rtts.is_empty() {
        return None;
    }
    rtts.sort_by(f64::total_cmp);
    Some(UdpRttEstimate {
        median_ms: rtts[rtts.len() / 2],
        samples: rtts.len(),
    })
}

pub fn estimate_udp_rtt(data: &[u8], server: Ipv4Addr, port: u16) -> Option<UdpRttEstimate> {
    let events = collect_packet_events(data)?;
    median_reply_rtt(&events, server, port)
}

pub fn estimate_udp_rtt_file(
    path: &Path,
    server: Ipv4Addr,
    port: u16,
) -> io::Result<Option<UdpRttEstimate>> {
    let data = fs::read(path)?;
    Ok(estimate_udp_rtt(&data, server, port))
}

pub struct UdpRttSampler {
    stop: mpsc::Sender<()>,
    pub updates: mpsc::Receiver<Result<UdpRttEstimate, String>>,
}

impl UdpRttSampler {
    const INTERVAL: Duration = Duration::from_secs(30);
    const SAMPLE_SECONDS: u64 = 5;

    pub fn start(server: Ipv4Addr, port: u16) -> Self {
        let (stop, stop_rx) = mpsc::channel::<()>();
        let (tx, updates) = mpsc::channel();
        let stop_flag = Arc::new(AtomicBool::new(false));
        let worker_stop = Arc::clone(&stop_flag);
        thread::spawn(move || {
            while !worker_stop.load(Ordering::Acquire) {
                if stop_rx.recv_timeout(Self::INTERVAL).is_ok() {
                    break;
                }
                if !elevated() {
                    let _ = tx.send(Err(
                        "Administrator rights are required for UDP flow RTT.".into()
                    ));
                    continue;
                }
                let folder = std::env::temp_dir().join(format!(
                    "PacketBoss-PktMon-{}",
                    monitor::now().timestamp_nanos_opt().unwrap_or_default()
                ));
                let result = (|| -> Result<UdpRttEstimate, String> {
                    create_capture_dir(&folder).map_err(|error| error.to_string())?;
                    capture_elevated(&folder, Self::SAMPLE_SECONDS)
                        .map_err(|error| error.to_string())?;
                    let data =
                        fs::read(folder.join("match.pcapng")).map_err(|error| error.to_string())?;
                    estimate_udp_rtt(&data, server, port)
                        .ok_or_else(|| "No paired replies in the UDP capture.".into())
                })();
                let _ = tx.send(result);
                let _ = fs::remove_dir_all(folder);
            }
        });
        Self { stop, updates }
    }
}

impl Drop for UdpRttSampler {
    fn drop(&mut self) {
        let _ = self.stop.send(());
    }
}

fn strongest_flow(data: &[u8]) -> Option<Flow> {
    strongest_flow_from_events(&collect_packet_events(data)?)
}

fn strongest_flow_from_events(events: &[PacketEvent]) -> Option<Flow> {
    let mut flows = BTreeMap::<_, (usize, usize)>::new();
    let mut arrival_times = BTreeMap::<_, Vec<f64>>::new();
    for event in events {
        let counts = flows.entry((event.address, event.port)).or_default();
        if event.incoming {
            counts.0 += 1;
            arrival_times
                .entry((event.address, event.port))
                .or_default()
                .push(event.time_ms);
        } else {
            counts.1 += 1;
        }
    }
    let mut flow = dominant(flows)?;
    if let Some(mut times) = arrival_times.remove(&(flow.address, flow.port)) {
        times.sort_by(f64::total_cmp);
        flow.longest_inbound_gap_ms = times
            .windows(2)
            .map(|pair| pair[1] - pair[0])
            .max_by(f64::total_cmp);
    }
    Some(flow)
}

#[test]
fn match_confirmation_rejects_lobby_keepalives_and_one_second_bursts() {
    let flow = Flow {
        address: Ipv4Addr::new(203, 0, 113, 10),
        port: 44998,
        incoming: 48,
        outgoing: 48,
        longest_inbound_gap_ms: None,
    };
    let frame = |second: u32, i: u32, incoming| PacketEvent {
        time_ms: f64::from(second * 1_000 + i * 10),
        address: flow.address,
        port: flow.port,
        incoming,
    };
    let lobby: Vec<_> = (0..6)
        .flat_map(|second| [frame(second, 0, true), frame(second, 0, false)])
        .collect();
    let traffic = |seconds| {
        (0..48)
            .flat_map(|i| [frame(i % seconds, i, true), frame(i % seconds, i, false)])
            .collect::<Vec<_>>()
    };
    assert!(!sustained_match_traffic(&lobby, &flow));
    assert!(!sustained_match_traffic(&traffic(1), &flow));
    assert!(!sustained_match_traffic(&traffic(3), &flow));
    assert!(sustained_match_traffic(&traffic(4), &flow));
}

fn dominant(flows: BTreeMap<(Ipv4Addr, u16), (usize, usize)>) -> Option<Flow> {
    let mut flows: Vec<_> = flows.into_iter().collect();
    flows.sort_by_key(|(_, (incoming, outgoing))| std::cmp::Reverse((*incoming).min(*outgoing)));
    let ((address, port), (incoming, outgoing)) = *flows.first()?;
    let score = incoming.min(outgoing);
    if score < 8
        || flows
            .get(1)
            .is_some_and(|(_, (rx, tx))| score < 2 * (*rx).min(*tx))
    {
        return None;
    }
    Some(Flow {
        address,
        port,
        incoming,
        outgoing,
        longest_inbound_gap_ms: None,
    })
}

#[test]
fn pairs_outbound_and_inbound_udp_for_rtt() {
    let server = Ipv4Addr::new(203, 0, 113, 10);
    let port = 40_001;
    let events = [
        PacketEvent {
            time_ms: 10.0,
            address: server,
            port,
            incoming: false,
        },
        PacketEvent {
            time_ms: 52.0,
            address: server,
            port,
            incoming: true,
        },
        PacketEvent {
            time_ms: 110.0,
            address: server,
            port,
            incoming: false,
        },
        PacketEvent {
            time_ms: 148.0,
            address: server,
            port,
            incoming: true,
        },
    ];
    let estimate = median_reply_rtt(&events, server, port).unwrap();
    assert_eq!(estimate.samples, 2);
    assert!((estimate.median_ms - 42.0).abs() < 0.01);
}

#[test]
fn requires_dominant_two_way_traffic() {
    let first = (Ipv4Addr::new(203, 0, 113, 1), 40000);
    let second = (Ipv4Addr::new(203, 0, 113, 2), 40001);
    assert_eq!(
        dominant(BTreeMap::from([(first, (1, 500)), (second, (50, 50))]))
            .unwrap()
            .address,
        second.0
    );
    assert!(dominant(BTreeMap::from([(first, (50, 50)), (second, (40, 40))])).is_none());
}

#[test]
fn recovers_only_the_lone_packetboss_filter() {
    let filter = "Packet Filters:
 # Name Protocol Port
 1 PacketBoss-CoD UDP 3074";
    assert!(owns_packet_filter(filter));
    assert!(!owns_packet_filter(&format!(
        "{filter}
 2 Other UDP 5000"
    )));
    assert!(!owns_packet_filter(&filter.replace("3074", "5000")));
    assert!(!owns_packet_filter(
        "Packet Filters:
 None"
    ));
}
