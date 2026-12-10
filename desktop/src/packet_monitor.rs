use crate::{firewall, monitor};
use std::{
    collections::BTreeMap,
    fs, io,
    net::Ipv4Addr,
    path::{Path, PathBuf},
    sync::mpsc,
    thread,
    time::Duration,
};

const PORT: u16 = 3074;
const CAPTURE_SECONDS: u64 = 20;

pub struct Flow {
    pub address: Ipv4Addr,
    pub port: u16,
    pub incoming: usize,
    pub outgoing: usize,
    pub longest_inbound_gap_ms: Option<f64>,
}

pub fn capture(folder: &Path) -> io::Result<Flow> {
    fs::create_dir(folder)?;
    let command = format!("--packet-monitor \"{}\"", folder.display());
    let result = firewall::run_elevated(&command);
    if let Ok(error) = fs::read_to_string(folder.join("capture-error.txt")) {
        return Err(io::Error::other(error));
    }
    result?;
    strongest_flow(&fs::read(folder.join("match.pcapng"))?).ok_or_else(|| {
        io::Error::other("No single two-way Call of Duty flow dominated the capture.")
    })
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
    if !allowed || folder.parent() != Some(std::env::temp_dir().as_path()) || !folder.is_dir() {
        return Some(2);
    }
    match capture_elevated(folder) {
        Ok(()) => Some(0),
        Err(error) => {
            let _ = fs::write(folder.join("capture-error.txt"), error.to_string());
            Some(1)
        }
    }
}

fn pktmon(args: &[&str]) -> io::Result<String> {
    let system_root = std::env::var_os("SystemRoot")
        .ok_or_else(|| io::Error::other("Windows system directory is unavailable"))?;
    let program = Path::new(&system_root).join(r"System32\pktmon.exe");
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

fn start_trace(folder: &Path, capacity_mb: &str) -> io::Result<()> {
    let status = pktmon(&["status"])?.to_ascii_lowercase();
    if !status.contains("not running")
        && !status.contains("stopped")
        && !status.contains("not active")
        && !status.contains("none")
    {
        return Err(io::Error::other(format!(
            "Packet Monitor must be idle. {}",
            status.trim()
        )));
    }
    let filters = pktmon(&["filter", "list"])?;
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

fn capture_elevated(folder: &Path) -> io::Result<()> {
    start_trace(folder, "16")?;
    thread::sleep(Duration::from_secs(CAPTURE_SECONDS));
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
                let attempt = fs::create_dir(&folder).and_then(|()| start_trace(&folder, "128"));
                let _ = ready_tx.send(
                    attempt
                        .as_ref()
                        .map(|_| ())
                        .map_err(|error| error.to_string()),
                );
                attempt?;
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

fn strongest_flow(data: &[u8]) -> Option<Flow> {
    let mut flows = BTreeMap::<_, (usize, usize)>::new();
    let mut interfaces = Vec::new();
    let mut arrival_times = BTreeMap::<_, Vec<f64>>::new();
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
                            let timestamp = (u64::from(read_u32(block, 12)?) << 32)
                                | u64::from(read_u32(block, 16)?);
                            arrival_times
                                .entry((address, port))
                                .or_default()
                                .push(timestamp as f64 * 1_000.0 / scale);
                        } else {
                            counts.1 += 1
                        }
                    }
                }
            }
            _ => {}
        }
        remaining = &remaining[len..];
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
