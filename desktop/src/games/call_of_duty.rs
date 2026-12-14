use super::{GameAdapter, CALL_OF_DUTY};
use std::net::Ipv4Addr;

pub struct CallOfDuty;

impl GameAdapter for CallOfDuty {
    fn id(&self) -> &'static str {
        CALL_OF_DUTY
    }

    fn name(&self) -> &'static str {
        "Call of Duty"
    }

    fn process_names(&self) -> &'static [&'static str] {
        &["cod", "cod.exe"]
    }

    fn transport(&self) -> &'static str {
        "udp"
    }

    fn local_port(&self) -> Option<u16> {
        Some(3074)
    }

    fn remote_port(&self) -> Option<u16> {
        None
    }

    fn accepts_custom_port(&self) -> bool {
        false
    }

    fn matches_socket(
        &self,
        proto: &str,
        local_port: u16,
        _remote_port: u16,
        _custom_port: u16,
    ) -> bool {
        proto == "udp" && local_port == 3074
    }

    fn requires_running_process(&self) -> bool {
        true
    }

    fn supports_overlay_ocr(&self) -> bool {
        true
    }

    fn uses_packet_monitor(&self) -> bool {
        true
    }

    fn match_quiet_seconds(&self) -> i64 {
        40
    }

    fn confirmation_renewals(&self) -> usize {
        2
    }

    fn split_session_on_endpoint_change(&self) -> bool {
        true
    }

    fn ignore_endpoint(&self, address: Ipv4Addr, port: u16) -> bool {
        address == Ipv4Addr::new(185, 34, 107, 128) && port == 3074
    }
}
