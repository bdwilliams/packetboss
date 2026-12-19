use super::{GameAdapter, COUNTER_STRIKE_2};

pub struct CounterStrike2;

impl GameAdapter for CounterStrike2 {
    fn id(&self) -> &'static str {
        COUNTER_STRIKE_2
    }

    fn name(&self) -> &'static str {
        "Counter-Strike 2"
    }

    fn process_names(&self) -> &'static [&'static str] {
        &["cs2", "cs2.exe"]
    }

    fn transport(&self) -> &'static str {
        "udp"
    }

    fn local_port(&self) -> Option<u16> {
        None
    }

    fn remote_port(&self) -> Option<u16> {
        Some(27015)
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
        (27015..=27050).contains(&remote_port)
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
