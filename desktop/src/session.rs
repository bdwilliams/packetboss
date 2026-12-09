use crate::monitor::{Endpoint, Timestamp};
use std::collections::{BTreeMap, VecDeque};

pub const QUIET_SECONDS: i64 = 60;
pub const COD_ALERT_QUIET_SECONDS: i64 = 25;

#[derive(Default)]
pub struct EndpointHold {
    selected: Option<Endpoint>,
    challenger: Option<(String, Timestamp)>,
}

impl EndpointHold {
    pub fn update(
        &mut self,
        time: Timestamp,
        rows: &[Endpoint],
        proposed: Option<Endpoint>,
    ) -> Option<Endpoint> {
        if let Some(current) = &mut self.selected {
            if let Some(latest) = rows
                .iter()
                .filter(|row| row.key() == current.key())
                .max_by_key(|row| row.time)
            {
                if latest.time > current.time {
                    *current = latest.clone();
                }
            }
            if (time - current.time).num_seconds() < 35 {
                self.challenger = None;
                return Some(current.clone());
            }
        }
        if let Some(next) = proposed {
            let key = next.key();
            if self.selected.is_none()
                || self
                    .challenger
                    .as_ref()
                    .is_some_and(|(candidate, first_seen)| {
                        *candidate == key && (next.time - *first_seen).num_seconds() >= 4
                    })
            {
                self.selected = Some(next);
                self.challenger = None;
            } else if self
                .challenger
                .as_ref()
                .is_none_or(|(candidate, _)| *candidate != key)
            {
                self.challenger = Some((key, next.time));
            }
        } else {
            self.challenger = None;
        }
        self.selected
            .as_ref()
            .filter(|endpoint| (time - endpoint.time).num_seconds() <= QUIET_SECONDS)
            .cloned()
    }
}

#[derive(Default)]
pub struct GameWatch {
    previous: BTreeMap<String, (Timestamp, Timestamp)>,
    last_poll: Option<Timestamp>,
    renewals: BTreeMap<String, VecDeque<Timestamp>>,
    new_flows: BTreeMap<String, Timestamp>,
}

impl GameWatch {
    pub fn observe(&mut self, time: Timestamp, rows: &[Endpoint]) -> Vec<Endpoint> {
        if self.last_poll.is_some_and(|last| last >= time) {
            return Vec::new();
        }
        let has_baseline = self
            .last_poll
            .is_some_and(|last| (time - last).num_seconds() <= 25);
        if !has_baseline {
            self.previous.clear();
            self.new_flows.clear();
        }
        self.last_poll = Some(time);
        self.previous
            .retain(|_, (seen, _)| (time - *seen).num_seconds() <= 25);
        let mut current = BTreeMap::new();
        for endpoint in rows.iter().filter(|row| {
            row.time == time && !(row.address.octets() == [185, 34, 107, 128] && row.port == 3074)
        }) {
            let expires = time + chrono::Duration::seconds(endpoint.ttl.clamp(0, 86_400));
            current
                .entry(endpoint.key())
                .and_modify(|entry: &mut (Timestamp, Endpoint)| {
                    if expires > entry.0 {
                        *entry = (expires, endpoint.clone());
                    }
                })
                .or_insert_with(|| (expires, endpoint.clone()));
        }
        self.renewals.retain(|_, times| {
            times.retain(|seen| (time - *seen).num_seconds() <= 45);
            !times.is_empty()
        });
        self.new_flows
            .retain(|_, seen| (time - *seen).num_seconds() <= 12);
        let active: Vec<_> = current
            .iter()
            .filter_map(|(key, (expires, endpoint))| {
                let Some((_, last_expiry)) = self.previous.get(key) else {
                    if has_baseline {
                        self.new_flows.insert(key.clone(), time);
                    }
                    return None;
                };
                let confirmed_new = self.new_flows.remove(key).is_some()
                    && endpoint.game != Some(crate::monitor::GameProfile::CallOfDuty);
                // A UDP entry that only counts down can survive well beyond the match.
                (confirmed_new
                    || endpoint.transport == "tcp"
                    || (*expires - *last_expiry).num_seconds() >= 2)
                    .then(|| endpoint.clone())
            })
            .collect();
        for endpoint in &active {
            self.renewals
                .entry(endpoint.key())
                .or_default()
                .push_back(time);
        }
        self.previous.extend(
            current
                .into_iter()
                .map(|(key, (expiry, _))| (key, (time, expiry))),
        );
        active
    }

    pub fn preferred<'a>(&self, activity: &'a [Endpoint]) -> Option<&'a Endpoint> {
        if let [endpoint] = activity {
            return (endpoint.game != Some(crate::monitor::GameProfile::CallOfDuty)
                || self
                    .renewals
                    .get(&endpoint.key())
                    .is_some_and(|times| times.len() >= 2))
            .then_some(endpoint);
        }
        let mut ranked = activity
            .iter()
            .map(|endpoint| {
                (
                    self.renewals.get(&endpoint.key()).map_or(0, VecDeque::len),
                    endpoint,
                )
            })
            .collect::<Vec<_>>();
        ranked.sort_by_key(|(count, _)| std::cmp::Reverse(*count));
        match ranked.as_slice() {
            [(first, endpoint), (next, _), ..] if *first >= 2 && first > next => Some(endpoint),
            _ => None,
        }
    }
}

pub struct AutomaticSession {
    pub endpoint: Endpoint,
    pub last_active: Timestamp,
}

impl AutomaticSession {
    pub fn quiet(&mut self, time: Timestamp, activity: &[Endpoint]) -> bool {
        if let Some(endpoint) = activity
            .iter()
            .find(|entry| entry.key() == self.endpoint.key())
        {
            self.endpoint = endpoint.clone();
            self.last_active = time;
        }
        (time - self.last_active).num_seconds() >= QUIET_SECONDS
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn call_of_duty_requires_two_udp_refreshes_to_confirm_a_match() {
        let start = crate::monitor::now();
        let mut watch = GameWatch::default();
        watch.observe(start, &[]);
        let mut row = Endpoint {
            time: start + chrono::Duration::seconds(4),
            address: "203.0.113.42".parse().unwrap(),
            port: 3074,
            game: Some(crate::monitor::GameProfile::CallOfDuty),
            transport: "udp".into(),
            ttl: 30,
            assured: true,
        };
        watch.observe(row.time, std::slice::from_ref(&row));
        row.time += chrono::Duration::seconds(4);
        row.ttl = 26;
        let activity = watch.observe(row.time, std::slice::from_ref(&row));
        assert!(watch.preferred(&activity).is_none());
        row.time += chrono::Duration::seconds(4);
        row.ttl = 30;
        let activity = watch.observe(row.time, std::slice::from_ref(&row));
        assert!(watch.preferred(&activity).is_none());
        row.time += chrono::Duration::seconds(4);
        let activity = watch.observe(row.time, std::slice::from_ref(&row));
        assert!(watch.preferred(&activity).is_some());
    }

    #[test]
    fn newly_seen_udp_flow_can_be_confirmed_on_the_next_poll() {
        let start = crate::monitor::now();
        let mut detector = GameWatch::default();
        assert!(detector.observe(start, &[]).is_empty());
        let mut row = Endpoint {
            time: start + chrono::Duration::seconds(4),
            address: "203.0.113.42".parse().unwrap(),
            port: 33791,
            game: None,
            transport: "udp".into(),
            ttl: 30,
            assured: true,
        };
        assert!(detector
            .observe(row.time, std::slice::from_ref(&row))
            .is_empty());
        row.time += chrono::Duration::seconds(4);
        row.ttl = 26;
        assert_eq!(
            detector.observe(row.time, std::slice::from_ref(&row)).len(),
            1
        );
        row.time += chrono::Duration::seconds(4);
        row.ttl = 22;
        assert!(detector
            .observe(row.time, std::slice::from_ref(&row))
            .is_empty());
    }
    #[test]
    fn udp_countdown_does_not_start_a_capture_and_quiet_ends_it() {
        let now = crate::monitor::now();
        let mut row = Endpoint {
            game: None,
            time: now,
            address: "203.0.113.42".parse().unwrap(),
            port: 3075,
            transport: "udp".into(),
            ttl: 60,
            assured: false,
        };
        let mut watch = GameWatch::default();
        assert!(watch.observe(now, &[row.clone()]).is_empty());
        row.time += chrono::Duration::seconds(8);
        row.ttl = 52;
        assert!(watch.observe(row.time, &[row.clone()]).is_empty());
        row.time += chrono::Duration::seconds(8);
        assert!(watch.observe(row.time, &[]).is_empty());
        row.time += chrono::Duration::seconds(8);
        row.ttl = 60;
        assert_eq!(watch.observe(row.time, &[row.clone()]).len(), 1);
        let mut capture = AutomaticSession {
            endpoint: row.clone(),
            last_active: row.time,
        };
        assert!(!capture.quiet(row.time + chrono::Duration::seconds(59), &[]));
        assert!(capture.quiet(row.time + chrono::Duration::seconds(60), &[]));
    }

    #[test]
    fn endpoint_hold_ignores_a_short_gap_and_requires_a_challenger_on_a_later_poll() {
        let start = crate::monitor::now();
        let after = |seconds| start + chrono::Duration::seconds(seconds);
        let original = Endpoint {
            game: None,
            time: start,
            address: "203.0.113.10".parse().unwrap(),
            port: 32000,
            transport: "udp".into(),
            ttl: 30,
            assured: false,
        };
        let mut other = Endpoint {
            time: after(16),
            address: "203.0.113.20".parse().unwrap(),
            ..original.clone()
        };
        let mut hold = EndpointHold::default();
        assert_eq!(
            hold.update(start, &[], Some(original.clone()))
                .unwrap()
                .address,
            original.address
        );
        assert_eq!(
            hold.update(after(16), &[], Some(other.clone()))
                .unwrap()
                .address,
            original.address
        );
        other.time = after(36);
        assert_eq!(
            hold.update(after(36), &[], Some(other.clone()))
                .unwrap()
                .address,
            original.address
        );
        assert_eq!(
            hold.update(after(40), &[], Some(other.clone()))
                .unwrap()
                .address,
            original.address
        );
        other.time = after(44);
        assert_eq!(
            hold.update(after(44), &[], Some(other.clone()))
                .unwrap()
                .address,
            other.address
        );
    }
}

#[cfg(windows)]
pub fn call_of_duty_running() -> Option<bool> {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, INVALID_HANDLE_VALUE},
        System::Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
            TH32CS_SNAPPROCESS,
        },
    };

    // The process list is sufficient here. No game process handle is needed.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut found = None;
        if Process32FirstW(snapshot, &mut entry) != 0 {
            loop {
                let name = entry
                    .szExeFile
                    .split(|unit| *unit == 0)
                    .next()
                    .unwrap_or_default();
                if String::from_utf16_lossy(name).eq_ignore_ascii_case("cod.exe") {
                    found = Some(true);
                    break;
                }
                if Process32NextW(snapshot, &mut entry) == 0 {
                    found = Some(false);
                    break;
                }
            }
        }
        CloseHandle(snapshot);
        found
    }
}
