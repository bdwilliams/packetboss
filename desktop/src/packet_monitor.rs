use crate::{firewall, monitor};
use std::{collections::BTreeMap, fs, io, net::Ipv4Addr, path::Path, thread, time::Duration};

const PORT: u16 = 3074;
const CAPTURE_SECONDS: u64 = 20;

pub struct Flow {
    pub address: Ipv4Addr,
    pub port: u16,
    pub incoming: usize,
    pub outgoing: usize,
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

fn capture_elevated(folder: &Path) -> io::Result<()> {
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
    let capture = folder.join("match.pcapng");
    let trace = trace
        .to_str()
        .ok_or_else(|| io::Error::other("Invalid capture path"))?;
    let capture = capture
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
    let outcome = (|| {
        pktmon(&[
            "start",
            "--capture",
            "--comp",
            "nics",
            "--type",
            "flow",
            "--pkt-size",
            "64",
            "--file-size",
            "16",
            "--file-name",
            trace,
        ])?;
        thread::sleep(Duration::from_secs(CAPTURE_SECONDS));
        pktmon(&["stop"])?;
        pktmon(&["etl2pcap", trace, "--out", capture])?;
        Ok(())
    })();
    let cleanup = pktmon(&["filter", "remove"]);
    outcome.and(cleanup.map(|_| ()))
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
            1 => interfaces.push(block.get(8..10)? == [1, 0]),
            6 if interfaces.get(read_u32(block, 8)? as usize) == Some(&true) => {
                let size = read_u32(block, 20)? as usize;
                if let Some((address, port, incoming)) = block.get(28..28 + size).and_then(endpoint)
                {
                    let counts = flows.entry((address, port)).or_default();
                    if incoming {
                        counts.0 += 1
                    } else {
                        counts.1 += 1
                    }
                }
            }
            _ => {}
        }
        remaining = &remaining[len..];
    }
    dominant(flows)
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
