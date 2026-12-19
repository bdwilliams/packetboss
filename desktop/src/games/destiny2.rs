use super::{GameAdapter, DESTINY_2};

pub struct Destiny2;

impl GameAdapter for Destiny2 {
    fn id(&self) -> &'static str {
        DESTINY_2
    }

    fn name(&self) -> &'static str {
        "Destiny 2"
    }

    fn process_names(&self) -> &'static [&'static str] {
        &["destiny2", "destiny2.exe"]
    }

    fn transport(&self) -> &'static str {
        "udp"
    }

    fn local_port(&self) -> Option<u16> {
        Some(3097)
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
        remote_port: u16,
        _custom_port: u16,
    ) -> bool {
        if proto != "udp" {
            return false;
        }
        local_port == 3097
            || local_port == 3074
            || remote_port == 3097
            || (27000..=27200).contains(&remote_port)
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
