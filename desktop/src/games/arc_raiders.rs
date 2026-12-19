use super::{GameAdapter, ARC_RAIDERS};

pub struct ArcRaiders;

impl GameAdapter for ArcRaiders {
    fn id(&self) -> &'static str {
        ARC_RAIDERS
    }

    fn name(&self) -> &'static str {
        "ARC Raiders"
    }

    fn process_names(&self) -> &'static [&'static str] {
        &[
            "PioneerGame",
            "PioneerGame-Win64-Shipping",
            "ArcRaiders-Win64-Shipping",
            "ArcRaiders",
        ]
    }

    fn transport(&self) -> &'static str {
        "udp"
    }

    fn local_port(&self) -> Option<u16> {
        None
    }

    fn remote_port(&self) -> Option<u16> {
        Some(7777)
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
        (7777..=7877).contains(&remote_port)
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
