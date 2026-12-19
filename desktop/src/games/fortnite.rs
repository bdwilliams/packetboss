use super::{GameAdapter, FORTNITE};

pub struct Fortnite;

impl GameAdapter for Fortnite {
    fn id(&self) -> &'static str {
        FORTNITE
    }

    fn name(&self) -> &'static str {
        "Fortnite"
    }

    fn process_names(&self) -> &'static [&'static str] {
        &[
            "FortniteClient-Win64-Shipping",
            "FortniteClient-Win64-Shipping.exe",
        ]
    }

    fn transport(&self) -> &'static str {
        "udp"
    }

    fn local_port(&self) -> Option<u16> {
        None
    }

    fn remote_port(&self) -> Option<u16> {
        Some(9000)
    }

    fn matches_socket(
        &self,
        proto: &str,
        _local_port: u16,
        remote_port: u16,
        custom_port: u16,
    ) -> bool {
        if proto != "udp" {
            return false;
        }
        if custom_port != 0 {
            return remote_port == custom_port;
        }
        (9000..=9100).contains(&remote_port)
    }

    fn requires_running_process(&self) -> bool {
        true
    }

    fn match_quiet_seconds(&self) -> i64 {
        45
    }

    fn confirmation_renewals(&self) -> usize {
        2
    }

    fn split_session_on_endpoint_change(&self) -> bool {
        true
    }
}
