use crate::{archive::Entry, server};
use chrono::{Duration, Local, NaiveDate};
use eframe::egui::{self, pos2, vec2, Color32, Sense, Stroke};
use std::{
    collections::{BTreeMap, BTreeSet},
    net::Ipv4Addr,
    sync::OnceLock,
};

static LAND: OnceLock<Vec<Vec<(f32, f32)>>> = OnceLock::new();

#[derive(Default, PartialEq, Eq, Clone, Copy)]
pub enum Period {
    #[default]
    All,
    Week,
    Month,
}

pub struct Point {
    pub label: String,
    pub latitude: f32,
    pub longitude: f32,
    pub sessions: usize,
    pub spikes: usize,
    pub endpoints: BTreeSet<String>,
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

pub fn draw(ui: &mut egui::Ui, points: &[Point], heat: bool) -> Option<usize> {
    draw_map(ui, points, heat, false)
}

pub fn draw_live(ui: &mut egui::Ui, location: Option<&server::Location>) {
    let points: Vec<_> = location
        .into_iter()
        .map(|location| Point {
            label: location.label(),
            latitude: location.lat as f32,
            longitude: location.lon as f32,
            sessions: 0,
            spikes: 0,
            endpoints: BTreeSet::new(),
        })
        .collect();
    draw_map(ui, &points, false, true);
}

fn draw_map(ui: &mut egui::Ui, points: &[Point], heat: bool, live: bool) -> Option<usize> {
    let width = ui.available_width().clamp(200.0, 1220.0);
    let (rect, response) = ui.allocate_exact_size(
        vec2(
            width,
            if live {
                (width * 0.43).clamp(110.0, 150.0)
            } else {
                (width * 0.47).clamp(220.0, 495.0)
            },
        ),
        Sense::click(),
    );
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 7, Color32::from_rgb(9, 22, 36));
    let transform = |lon: f32, lat: f32| {
        pos2(
            rect.left() + (lon + 180.0) / 360.0 * rect.width(),
            rect.top() + (84.0 - lat) / 149.0 * rect.height(),
        )
    };
    let grid = Stroke::new(1.0_f32, Color32::from_rgb(23, 42, 62));
    for lon in (-150..=150).step_by(30) {
        painter.vline(transform(lon as f32, 0.0).x, rect.y_range(), grid);
    }
    for lat in (-60..=60).step_by(30) {
        painter.hline(rect.x_range(), transform(0.0, lat as f32).y, grid);
    }
    let land = LAND.get_or_init(|| {
        include_str!("world-land.txt")
            .lines()
            .map(|line| {
                line.split_whitespace()
                    .filter_map(|part| {
                        let (lon, lat) = part.split_once(',')?;
                        Some((lon.parse().ok()?, lat.parse().ok()?))
                    })
                    .collect()
            })
            .collect()
    });
    let coastline = Stroke::new(1.05_f32, Color32::from_rgb(59, 86, 112));
    for group in land {
        let mut segment = Vec::new();
        for (index, &(lon, lat)) in group.iter().enumerate() {
            if index > 0 && (lon - group[index - 1].0).abs() > 180.0 && segment.len() > 1 {
                painter.add(egui::Shape::line(std::mem::take(&mut segment), coastline));
            }
            segment.push(transform(lon, lat));
        }
        if segment.len() > 1 {
            painter.add(egui::Shape::line(segment, coastline));
        }
    }
    let pointer = response
        .hover_pos()
        .or_else(|| response.interact_pointer_pos());
    let mut hovered = None;
    let mut distance = f32::INFINITY;
    for (index, point) in points.iter().enumerate() {
        let position = transform(point.longitude, point.latitude);
        if !rect.contains(position) {
            continue;
        }
        let color = if point.spikes > 0 {
            Color32::from_rgb(255, 183, 76)
        } else {
            Color32::from_rgb(101, 243, 176)
        };
        let radius = if heat {
            10.0 + 9.0 * (point.sessions as f32).sqrt().min(5.0)
        } else {
            6.0
        };
        if heat {
            for (scale, alpha) in [(1.0, 25), (0.72, 42), (0.45, 72)] {
                painter.circle_filled(
                    position,
                    radius * scale,
                    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha),
                );
            }
        }
        painter.circle_filled(position, if heat { 3.5 } else { radius }, color);
        if let Some(pointer) = pointer {
            let next = pointer.distance(position);
            if next <= radius + 5.0 && next < distance {
                hovered = Some(index);
                distance = next;
            }
        }
    }
    let clicked = if response.clicked() { hovered } else { None };
    if let Some(index) = hovered {
        let point = &points[index];
        let description = if live {
            point.label.clone()
        } else {
            format!(
                "{} · {} sessions · {} with reported loss",
                point.label, point.sessions, point.spikes
            )
        };
        response.on_hover_text(description);
    }
    clicked
}

#[cfg(test)]
mod tests {
    use super::*;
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
        let data = aggregate(&entries, &locations, Period::All);
        assert_eq!(
            (
                data.points.len(),
                data.mapped_sessions,
                data.unmapped_sessions
            ),
            (1, 2, 1)
        );
        assert_eq!((data.points[0].sessions, data.points[0].spikes), (2, 1));
    }
}
