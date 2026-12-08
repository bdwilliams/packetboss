use crate::monitor::{Endpoint, Timestamp};
use std::collections::BTreeMap;

#[derive(Default)]
pub struct GameWatch {
    previous: BTreeMap<String, (Timestamp, Timestamp)>,
    last_poll: Option<Timestamp>,
}

impl GameWatch {
    pub fn observe(&mut self, time: Timestamp, rows: &[Endpoint]) -> Vec<Endpoint> {
        if self.last_poll.is_some_and(|last| last >= time) {
            return Vec::new();
        }
        if self
            .last_poll
            .is_some_and(|last| (time - last).num_seconds() > 25)
        {
            self.previous.clear();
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
        let active = current
            .iter()
            .filter_map(|(key, (expires, endpoint))| {
                let (_, last_expiry) = self.previous.get(key)?;
                // A UDP entry that only counts down can survive well beyond the match.
                (endpoint.transport == "tcp" || (*expires - *last_expiry).num_seconds() >= 2)
                    .then(|| endpoint.clone())
            })
            .collect();
        self.previous.extend(
            current
                .into_iter()
                .map(|(key, (expiry, _))| (key, (time, expiry))),
        );
        active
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
        (time - self.last_active).num_seconds() >= 45
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn udp_countdown_does_not_start_a_capture_and_quiet_ends_it() {
        let now = crate::monitor::now();
        let mut row = Endpoint {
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
        assert!(!capture.quiet(row.time + chrono::Duration::seconds(44), &[]));
        assert!(capture.quiet(row.time + chrono::Duration::seconds(45), &[]));
    }
}
