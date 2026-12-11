use crate::{archive::Entry, monitor};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, net::Ipv4Addr, path::Path};

fn ptr_name(value: &str) -> Option<String> {
    let name = value.trim().trim_end_matches('.');
    if name.is_empty()
        || name.len() > 253
        || name.parse::<std::net::IpAddr>().is_ok()
        || !name.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
        })
    {
        return None;
    }
    Some(name.to_ascii_lowercase())
}

pub fn reverse_dns(address: Ipv4Addr) -> Option<String> {
    dns_lookup::lookup_addr(&address.into())
        .ok()
        .and_then(|name| ptr_name(&name))
}

pub fn load_hostnames(workspace: &Path) -> BTreeMap<Ipv4Addr, String> {
    fs::read(workspace.join("work/packetboss-hostnames.json"))
        .ok()
        .and_then(|data| serde_json::from_slice(&data).ok())
        .unwrap_or_default()
}

pub fn save_hostnames(
    workspace: &Path,
    hostnames: &BTreeMap<Ipv4Addr, String>,
) -> Result<(), String> {
    let file = workspace.join("work/packetboss-hostnames.json");
    let pending = file.with_extension("tmp");
    let data = serde_json::to_vec_pretty(hostnames).map_err(|error| error.to_string())?;
    fs::write(&pending, data).map_err(|error| error.to_string())?;
    fs::rename(pending, file).map_err(|error| error.to_string())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LatencyTarget {
    pub address: Ipv4Addr,
    pub port: u16,
    pub tcp: bool,
}

impl LatencyTarget {
    pub fn from_key(key: &str, transport: &str) -> Option<Self> {
        let (address, port) = key.rsplit_once(':')?;
        Some(Self {
            address: address.parse().ok()?,
            port: port.parse::<u16>().ok().filter(|port| *port != 0)?,
            tcp: transport == "tcp",
        })
    }

    pub fn measure(self) -> (Option<f64>, ProbeMethod) {
        self.measure_with(monitor::ping, monitor::tcp_time)
    }

    fn measure_with(
        self,
        ping: impl FnOnce(Ipv4Addr) -> Option<f64>,
        connect: impl FnOnce(Ipv4Addr, u16) -> Option<f64>,
    ) -> (Option<f64>, ProbeMethod) {
        if let Some(ms) = ping(self.address) {
            return (Some(ms), ProbeMethod::Icmp);
        }
        if self.tcp {
            match connect(self.address, self.port) {
                Some(ms) => (Some(ms), ProbeMethod::Tcp),
                None => (None, ProbeMethod::NoReply),
            }
        } else {
            (None, ProbeMethod::Unmeasurable)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProbeMethod {
    Icmp,
    Tcp,
    NoReply,
    Unmeasurable,
}

impl ProbeMethod {
    pub fn label(self) -> &'static str {
        match self {
            Self::Icmp => "Direct ICMP",
            Self::Tcp => "TCP connect time",
            Self::NoReply => "ICMP + TCP",
            Self::Unmeasurable => "ICMP unavailable (UDP server)",
        }
    }

    pub fn counts_as_probe_miss(self) -> bool {
        !matches!(self, Self::Unmeasurable)
    }
}

pub fn latency_grade(mut replies: Vec<f64>) -> Option<(&'static str, f64, usize)> {
    if replies.len() < 3 {
        return None;
    }
    replies.sort_by(f64::total_cmp);
    let middle = replies.len() / 2;
    let median = if replies.len() % 2 == 0 {
        (replies[middle - 1] + replies[middle]) / 2.0
    } else {
        replies[middle]
    };
    let grade = if median <= 30.0 {
        "A"
    } else if median <= 60.0 {
        "B"
    } else if median <= 100.0 {
        "C"
    } else {
        "D"
    };
    Some((grade, median, replies.len()))
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Location {
    pub city: String,
    pub region: String,
    pub country: String,
    pub network: String,
    pub lat: f64,
    pub lon: f64,
}

impl Location {
    pub fn label(&self) -> String {
        [&self.city, &self.region, &self.country]
            .into_iter()
            .filter(|value| !value.is_empty())
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join(", ")
    }
}

pub fn endpoint_address(key: &str) -> Option<Ipv4Addr> {
    LatencyTarget::from_key(key, "udp").map(|target| target.address)
}

pub fn record_latency(
    capture: &monitor::Capture,
    target: LatencyTarget,
    ms: Option<f64>,
    method: ProbeMethod,
    time: monitor::Timestamp,
) -> Result<(), Box<dyn std::error::Error>> {
    let path = capture
        .output
        .join(format!("PacketBoss Server Latency - {}.csv", capture.stamp));
    let new_file = !path.exists();
    let file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    let mut writer = csv::Writer::from_writer(file);
    if new_file {
        writer.write_record(["Timestamp", "Endpoint", "Method", "Milliseconds"])?;
    }
    writer.write_record([
        monitor::csv_time(time),
        format!("{}:{}", target.address, target.port),
        method.label().into(),
        ms.map(|value| format!("{value:.2}")).unwrap_or_default(),
    ])?;
    writer.flush()?;
    Ok(())
}

#[cfg_attr(feature = "web-ui", allow(dead_code))]
pub fn associated<'a>(entries: &'a [Entry], key: &str) -> impl Iterator<Item = &'a Entry> {
    let key = key.to_owned();
    entries
        .iter()
        .filter(move |entry| entry.endpoint.as_deref() == Some(key.as_str()))
}

pub fn load_locations(workspace: &Path) -> BTreeMap<Ipv4Addr, Location> {
    let mut locations: BTreeMap<Ipv4Addr, Location> =
        fs::read(workspace.join("work/packetboss-locations.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
    for address in [
        Ipv4Addr::new(144, 202, 75, 26),
        Ipv4Addr::new(155, 138, 254, 143),
    ] {
        locations.entry(address).or_insert_with(|| Location {
            city: "Dallas".into(),
            region: "Texas".into(),
            country: "US".into(),
            network: "Vultr (AS20473)".into(),
            lat: 32.78,
            lon: -96.80,
        });
    }
    locations
}

pub fn save_locations(
    workspace: &Path,
    locations: &BTreeMap<Ipv4Addr, Location>,
) -> Result<(), String> {
    let directory = workspace.join("work");
    let file = directory.join("packetboss-locations.json");
    let temporary = directory.join("packetboss-locations.tmp");
    let data = serde_json::to_vec_pretty(locations).map_err(|error| error.to_string())?;
    fs::write(&temporary, data).map_err(|error| error.to_string())?;
    fs::rename(temporary, file).map_err(|error| error.to_string())
}

fn public_address(ip: Ipv4Addr) -> bool {
    !(ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_multicast()
        || ip.is_documentation()
        || ip.is_broadcast()
        || ip.is_unspecified()
        || ip.octets()[0] == 0
        || ip.octets()[0] >= 240
        || (ip.octets()[0] == 100 && (64..128).contains(&ip.octets()[1])))
}

pub fn lookup(ip: Ipv4Addr) -> Result<Location, String> {
    if !public_address(ip) {
        return Err("This endpoint has no public IP location.".into());
    }
    let output = monitor::quiet("curl")
        .args([
            "-q",
            "--fail",
            "--silent",
            "--show-error",
            "--max-time",
            "5",
            "--proto",
            "=https",
            "--max-filesize",
            "65536",
        ])
        .arg(format!("https://ipinfo.io/{ip}/json"))
        .output()
        .map_err(|error| format!("Location lookup requires curl: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "IPinfo lookup unavailable: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let value: serde_json::Value =
        serde_json::from_slice(&output.stdout).map_err(|error| error.to_string())?;
    let field = |key: &str| {
        value
            .get(key)
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
    };
    let (lat, lon) = field("loc")
        .split_once(',')
        .ok_or("IPinfo returned no coordinates")?;
    let lat: f64 = lat.parse().map_err(|_| "Invalid latitude")?;
    let lon: f64 = lon.parse().map_err(|_| "Invalid longitude")?;
    if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
        return Err("Invalid coordinates".into());
    }
    Ok(Location {
        city: field("city").into(),
        region: field("region").into(),
        country: field("country").into(),
        network: field("org").into(),
        lat,
        lon,
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn udp_servers_use_icmp_only_and_are_unmeasurable_when_ping_fails() {
        let target = LatencyTarget::from_key("203.0.113.42:3074", "udp").unwrap();
        assert_eq!(
            target.measure_with(|_| Some(12.0), |_, _| panic!("ICMP already replied")),
            (Some(12.0), ProbeMethod::Icmp)
        );
        assert_eq!(
            target.measure_with(|_| None, |_, _| panic!("UDP targets do not use TCP")),
            (None, ProbeMethod::Unmeasurable)
        );
    }

    #[test]
    fn tcp_servers_try_the_detected_port_when_icmp_misses() {
        let target = LatencyTarget::from_key("203.0.113.42:25565", "tcp").unwrap();
        assert_eq!(
            target.measure_with(
                |_| None,
                |address, port| {
                    assert_eq!((address, port), (target.address, target.port));
                    Some(14.0)
                }
            ),
            (Some(14.0), ProbeMethod::Tcp)
        );
        assert_eq!(
            target.measure_with(|_| None, |_, _| None),
            (None, ProbeMethod::NoReply)
        );
    }

    use super::*;
    #[test]
    fn ptr_result_requires_a_real_hostname() {
        assert_eq!(
            ptr_name("Dallas.Example.Net."),
            Some("dallas.example.net".into())
        );
        assert_eq!(ptr_name("192.0.2.1"), None);
        assert_eq!(ptr_name("broken..hostname"), None);
    }
    #[test]
    fn latency_grade_uses_the_median_and_requires_three_replies() {
        assert!(latency_grade(vec![12.0, 16.0]).is_none());
        assert_eq!(latency_grade(vec![150.0, 18.0, 22.0]), Some(("A", 22.0, 3)));
        assert_eq!(
            latency_grade(vec![45.0, 51.0, 49.0, 47.0]),
            Some(("B", 48.0, 4))
        );
    }
    #[test]
    fn matches_exact_endpoint() {
        let entries = [
            Entry {
                endpoint: Some("203.0.113.3:1234".into()),
                ..Default::default()
            },
            Entry {
                endpoint: Some("203.0.113.3:5678".into()),
                ..Default::default()
            },
        ];
        assert_eq!(associated(&entries, "203.0.113.3:1234").count(), 1);
        assert!(!public_address("192.168.50.1".parse().unwrap()));
        assert!(public_address("144.202.75.26".parse().unwrap()));
    }
}
