//! Explicit IP address and hostname redaction for shared reports and case packages.

use std::net::{Ipv4Addr, Ipv6Addr};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RedactionSummary {
    pub local_ips: usize,
    pub public_ips: usize,
    pub ipv6_addrs: usize,
    pub hostnames: usize,
}

impl RedactionSummary {
    pub fn total(&self) -> usize {
        self.local_ips + self.public_ips + self.ipv6_addrs + self.hostnames
    }

    pub fn label(&self) -> String {
        if self.total() == 0 {
            return "No IP addresses or hostnames detected".into();
        }
        let mut parts = Vec::new();
        if self.public_ips > 0 {
            parts.push(format!("{} public IP(s)", self.public_ips));
        }
        if self.local_ips > 0 {
            parts.push(format!("{} local IP(s)", self.local_ips));
        }
        if self.ipv6_addrs > 0 {
            parts.push(format!("{} IPv6 address(es)", self.ipv6_addrs));
        }
        if self.hostnames > 0 {
            parts.push(format!("{} hostname(s)", self.hostnames));
        }
        format!("Redacted {}", parts.join(", "))
    }
}

/// Redact IPv4, IPv6, and hostname tokens in text while preserving surrounding punctuation and ports.
pub fn redact_text(input: &str) -> String {
    redact_with_summary(input).0
}

pub fn redact_with_summary(input: &str) -> (String, RedactionSummary) {
    let mut summary = RedactionSummary::default();
    let mut out = String::with_capacity(input.len());

    let mut pos = 0;
    let bytes = input.as_bytes();
    while pos < bytes.len() {
        if bytes[pos].is_ascii_whitespace() {
            let start = pos;
            while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
                pos += 1;
            }
            out.push_str(&input[start..pos]);
        } else {
            let start = pos;
            while pos < bytes.len() && !bytes[pos].is_ascii_whitespace() {
                pos += 1;
            }
            let token = &input[start..pos];
            out.push_str(&redact_token(token, &mut summary));
        }
    }

    (out, summary)
}

fn redact_token(token: &str, summary: &mut RedactionSummary) -> String {
    // Strip common leading/trailing markdown and punctuation wrappers.
    let lead_len = token
        .bytes()
        .take_while(|b| matches!(b, b'`' | b'(' | b'[' | b'<' | b'"' | b'\'' | b'*'))
        .count();
    let rest = &token[lead_len..];
    let trail_len = rest
        .bytes()
        .rev()
        .take_while(|b| {
            matches!(
                b,
                b'`' | b')' | b']' | b'>' | b'"' | b'\'' | b',' | b';' | b'.' | b'*' | b'/'
            )
        })
        .count();
    let core_end = rest.len().saturating_sub(trail_len);
    let core = &rest[..core_end];
    let lead = &token[..lead_len];
    let trail = &rest[core_end..];

    if core.is_empty() {
        return token.to_string();
    }

    // Handle bracketed IPv6 with optional port: [2001:db8::1]:443
    if let Some(stripped) = core.strip_prefix('[') {
        if let Some((ip_part, after)) = stripped.split_once(']') {
            if is_ipv6_candidate(ip_part) {
                summary.ipv6_addrs += 1;
                return format!("{lead}[[REDACTED-IPV6]]{after}{trail}");
            }
        }
    }

    // Handle IPv4 with optional :port
    if let Some((host, port)) = split_host_port(core) {
        if let Ok(ip) = host.parse::<Ipv4Addr>() {
            let tag = classify_ipv4(ip, summary);
            return format!("{lead}{tag}:{port}{trail}");
        }
        if is_hostname(host) {
            summary.hostnames += 1;
            return format!("{lead}[REDACTED-HOST]:{port}{trail}");
        }
    }

    if let Ok(ip) = core.parse::<Ipv4Addr>() {
        let tag = classify_ipv4(ip, summary);
        return format!("{lead}{tag}{trail}");
    }

    if is_ipv6_candidate(core) {
        summary.ipv6_addrs += 1;
        return format!("{lead}[REDACTED-IPV6]{trail}");
    }

    if is_hostname(core) {
        summary.hostnames += 1;
        return format!("{lead}[REDACTED-HOST]{trail}");
    }

    token.to_string()
}

fn split_host_port(s: &str) -> Option<(&str, &str)> {
    let (host, port) = s.rsplit_once(':')?;
    if !host.is_empty()
        && !host.contains(':')
        && !port.is_empty()
        && port.bytes().all(|b| b.is_ascii_digit())
        && port.parse::<u16>().is_ok()
    {
        Some((host, port))
    } else {
        None
    }
}

fn classify_ipv4(ip: Ipv4Addr, summary: &mut RedactionSummary) -> &'static str {
    if ip.is_private() || ip.is_loopback() || ip.is_link_local() || ip.is_unspecified() {
        summary.local_ips += 1;
        "[REDACTED-LOCAL-IP]"
    } else {
        summary.public_ips += 1;
        "[REDACTED-IP]"
    }
}

fn is_ipv6_candidate(s: &str) -> bool {
    // Require at least two colons and either `::` or >= 4 groups so HH:MM:SS timestamps are excluded.
    let colon_count = s.bytes().filter(|&b| b == b':').count();
    if colon_count < 2 {
        return false;
    }
    if !s.contains("::") && colon_count < 3 {
        return false;
    }
    s.parse::<Ipv6Addr>().is_ok()
}

fn is_hostname(s: &str) -> bool {
    // Must contain a dot, no slashes, and only valid hostname characters.
    if !s.contains('.') || s.contains('/') || s.contains('\\') || s.contains('@') {
        return false;
    }
    let labels: Vec<&str> = s.split('.').collect();
    if labels.len() < 2 {
        return false;
    }
    let tld = labels.last().copied().unwrap_or("");
    if tld.len() < 2 || !tld.bytes().all(|b| b.is_ascii_alphabetic()) {
        return false;
    }
    // Preserve common file extensions in report text (e.g. path-health.md, telemetry.json).
    let lower_tld = tld.to_ascii_lowercase();
    if matches!(
        lower_tld.as_str(),
        "md" | "json" | "csv" | "txt" | "mp4" | "exe" | "ps1" | "png" | "jpg" | "log" | "zip"
    ) {
        return false;
    }
    labels.iter().all(|label| {
        !label.is_empty()
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_public_and_local_ipv4_preserving_ports_and_timestamps() {
        let input = "Router 192.168.50.1 healthy at 21:00:00 while `203.0.113.10:3074` had 12.5% loss on v3.0.1.";
        let (out, summary) = redact_with_summary(input);
        assert_eq!(
            out,
            "Router [REDACTED-LOCAL-IP] healthy at 21:00:00 while `[REDACTED-IP]:3074` had 12.5% loss on v3.0.1."
        );
        assert_eq!(summary.local_ips, 1);
        assert_eq!(summary.public_ips, 1);
        assert_eq!(summary.ipv6_addrs, 0);
        assert_eq!(summary.hostnames, 0);
    }

    #[test]
    fn redacts_ipv6_and_hostnames_but_keeps_filenames() {
        let input = "See path-health.md and telemetry.json for cpe-1-2.res.rr.com and 2001:db8::1.";
        let (out, summary) = redact_with_summary(input);
        assert_eq!(
            out,
            "See path-health.md and telemetry.json for [REDACTED-HOST] and [REDACTED-IPV6]."
        );
        assert_eq!(summary.hostnames, 1);
        assert_eq!(summary.ipv6_addrs, 1);
    }
}
