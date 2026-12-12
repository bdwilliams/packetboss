use crate::{archive::Entry, server};
use chrono::{Duration, Local, NaiveDate};
use std::{
    collections::{BTreeMap, BTreeSet},
    net::Ipv4Addr,
};

#[derive(Default, PartialEq, Eq, Clone, Copy)]
pub enum Period {
    #[default]
    All,
    Week,
    Month,
}

#[derive(Clone)]
pub struct Point {
    pub label: String,
    pub latitude: f32,
    pub longitude: f32,
    pub sessions: usize,
    pub spikes: usize,
    pub endpoints: BTreeSet<String>,
    pub current: bool,
}

pub struct Data {
    pub points: Vec<Point>,
    pub missing: BTreeSet<Ipv4Addr>,
    pub mapped_sessions: usize,
    pub unmapped_sessions: usize,
}

fn entry_date(entry: &Entry) -> Option<NaiveDate> {
    [&entry.stamp, &entry.capture]
        .into_iter()
        .filter_map(Option::as_deref)
        .chain(std::iter::once(entry.title.as_str()))
        .find_map(|text| {
            text.as_bytes().windows(10).find_map(|part| {
                NaiveDate::parse_from_str(std::str::from_utf8(part).ok()?, "%Y-%m-%d").ok()
            })
        })
}

pub fn aggregate(
    entries: &[Entry],
    locations: &BTreeMap<Ipv4Addr, server::Location>,
    period: Period,
) -> Data {
    let today = Local::now().date_naive();
    let cutoff = match period {
        Period::All => None,
        Period::Week => Some(today - Duration::days(6)),
        Period::Month => Some(today - Duration::days(29)),
    };
    let mut grouped: BTreeMap<(String, i32, i32), Point> = BTreeMap::new();
    let mut missing = BTreeSet::new();
    let mut unmapped_sessions = 0;
    let mut mapped_sessions = 0;
    for entry in entries {
        if cutoff.is_some_and(|from| {
            !entry_date(entry).is_some_and(|date| date >= from && date <= today)
        }) {
            continue;
        }
        let Some(key) = &entry.endpoint else {
            continue;
        };
        let Some(address) = server::endpoint_address(key) else {
            continue;
        };
        let Some(location) = locations.get(&address) else {
            missing.insert(address);
            unmapped_sessions += 1;
            continue;
        };
        let label = location.label();
        let group_key = (
            label.clone(),
            (location.lat * 10.0).round() as i32,
            (location.lon * 10.0).round() as i32,
        );
        let point = grouped.entry(group_key).or_insert_with(|| Point {
            label,
            latitude: location.lat as f32,
            longitude: location.lon as f32,
            sessions: 0,
            spikes: 0,
            endpoints: BTreeSet::new(),
            current: false,
        });
        point.sessions += 1;
        if entry.outcome.as_deref() == Some("spike") {
            point.spikes += 1;
        }
        point.endpoints.insert(key.clone());
        mapped_sessions += 1;
    }
    let mut points: Vec<_> = grouped.into_values().collect();
    points.sort_by_key(|point| std::cmp::Reverse(point.sessions));
    Data {
        points,
        missing,
        mapped_sessions,
        unmapped_sessions,
    }
}

fn point(location: &server::Location) -> Point {
    Point {
        label: location.label(),
        latitude: location.lat as f32,
        longitude: location.lon as f32,
        sessions: 0,
        spikes: 0,
        endpoints: BTreeSet::new(),
        current: true,
    }
}

pub fn include_current(points: &mut Vec<Point>, location: &server::Location, endpoint: String) {
    let current = point(location);
    if let Some(existing) = points.iter_mut().find(|point| {
        point.label == current.label
            && (point.latitude - current.latitude).abs() <= 0.05
            && (point.longitude - current.longitude).abs() <= 0.05
    }) {
        existing.current = true;
        existing.endpoints.insert(endpoint);
    } else {
        points.push(Point {
            endpoints: BTreeSet::from([endpoint]),
            ..current
        });
    }
}

#[cfg_attr(not(test), allow(dead_code))]
#[derive(Clone, Copy)]
struct Bounds {
    longitude: f32,
    latitude: f32,
    width: f32,
    height: f32,
}

#[cfg_attr(not(test), allow(dead_code))]
fn delta(longitude: f32, center: f32) -> f32 {
    (longitude - center + 180.0).rem_euclid(360.0) - 180.0
}

#[cfg_attr(not(test), allow(dead_code))]
fn fit(points: &[Point], aspect: f32) -> Bounds {
    if points.is_empty() {
        return Bounds {
            longitude: 0.0,
            latitude: 12.0,
            width: 360.0,
            height: 156.0,
        };
    }
    let mut longitudes: Vec<_> = points
        .iter()
        .map(|p| p.longitude.rem_euclid(360.0))
        .collect();
    longitudes.sort_by(f32::total_cmp);
    let mut largest_gap = 0.0;
    let mut arc_start = 0.0;
    for (index, &left) in longitudes.iter().enumerate() {
        let right = longitudes
            .get(index + 1)
            .copied()
            .unwrap_or(longitudes[0] + 360.0);
        if right - left > largest_gap {
            largest_gap = right - left;
            arc_start = right;
        }
    }
    let arc = 360.0 - largest_gap;
    let min_lat = points
        .iter()
        .map(|p| p.latitude)
        .fold(f32::INFINITY, f32::min);
    let max_lat = points
        .iter()
        .map(|p| p.latitude)
        .fold(f32::NEG_INFINITY, f32::max);
    let width = (arc * 1.2 + 7.0).max(20.0);
    let height = ((max_lat - min_lat) * 1.2 + 5.0).max(9.0);
    Bounds {
        longitude: delta(arc_start + arc / 2.0, 0.0),
        latitude: (min_lat + max_lat) / 2.0,
        width: width.max(height * aspect).min(360.0),
        height: height.max(width / aspect).min(180.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fit_frames_points_across_the_date_line_and_keeps_local_maps_tight() {
        let west = Point {
            label: "West".into(),
            latitude: 50.0,
            longitude: -176.0,
            sessions: 1,
            spikes: 0,
            endpoints: BTreeSet::new(),
            current: false,
        };
        assert!(fit(std::slice::from_ref(&west), 2.2).width < 30.0);
        let east = Point {
            label: "East".into(),
            latitude: 52.0,
            longitude: 178.0,
            sessions: 2,
            spikes: 0,
            endpoints: BTreeSet::new(),
            current: false,
        };
        let bounds = fit(&[east, west], 2.2);
        assert!(bounds.width < 60.0);
        assert!(delta(-176.0, bounds.longitude).abs() < bounds.width / 2.0);
        assert!(delta(178.0, bounds.longitude).abs() < bounds.width / 2.0);
    }
    #[test]
    fn counts_reviewed_sessions_once_per_city_and_tallies_missing() {
        let a: Ipv4Addr = "144.202.75.26".parse().unwrap();
        let b: Ipv4Addr = "155.138.254.143".parse().unwrap();
        let location = server::Location {
            city: "Dallas".into(),
            region: "Texas".into(),
            country: "US".into(),
            network: String::new(),
            lat: 32.78,
            lon: -96.80,
        };
        let locations = BTreeMap::from([(a, location.clone()), (b, location)]);
        let entries = [
            Entry {
                endpoint: Some(format!("{a}:1")),
                outcome: Some("spike".into()),
                ..Default::default()
            },
            Entry {
                endpoint: Some(format!("{b}:2")),
                ..Default::default()
            },
            Entry {
                endpoint: Some("1.1.1.1:443".into()),
                ..Default::default()
            },
        ];
        let mut data = aggregate(&entries, &locations, Period::All);
        assert_eq!(
            (
                data.points.len(),
                data.mapped_sessions,
                data.unmapped_sessions
            ),
            (1, 2, 1)
        );
        assert_eq!((data.points[0].sessions, data.points[0].spikes), (2, 1));
        include_current(&mut data.points, &locations[&a], format!("{a}:3"));
        assert_eq!(data.points.len(), 1);
        assert!(data.points[0].current);
        assert_eq!(data.points[0].sessions, 2);
        assert_eq!(data.points[0].endpoints.len(), 3);
    }
}
