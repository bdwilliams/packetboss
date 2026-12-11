use crate::{archive::Entry, server};
use chrono::{Duration, Local, NaiveDate};
use eframe::egui::{self, pos2, vec2, Color32, Sense, Stroke};
use std::{
    collections::{BTreeMap, BTreeSet},
    net::Ipv4Addr,
    sync::OnceLock,
};

static LAND: OnceLock<Vec<Vec<(f32, f32)>>> = OnceLock::new();
static REGIONS: OnceLock<Vec<Vec<(f32, f32)>>> = OnceLock::new();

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

pub struct Camera {
    zoom: f32,
    focus: Option<(f32, f32)>,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            focus: None,
        }
    }
}

impl Camera {
    #[cfg(not(feature = "web-ui"))]
    pub fn zoom_by(&mut self, factor: f32) {
        self.zoom = (self.zoom * factor).clamp(0.5, 12.0);
    }
    #[cfg(not(feature = "web-ui"))]
    pub fn focus(&mut self, point: &Point) {
        self.focus = Some((point.longitude, point.latitude));
        self.zoom = 3.0;
    }
}

#[derive(Clone, Copy)]
struct Bounds {
    longitude: f32,
    latitude: f32,
    width: f32,
    height: f32,
}

fn delta(longitude: f32, center: f32) -> f32 {
    (longitude - center + 180.0).rem_euclid(360.0) - 180.0
}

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

#[cfg(not(feature = "web-ui"))]
pub fn draw(ui: &mut egui::Ui, points: &[Point], heat: bool, camera: &Camera) -> Option<usize> {
    draw_map(ui, points, heat, false, false, camera).1
}

pub fn draw_live(
    ui: &mut egui::Ui,
    archived: &[Point],
    current: Option<(&server::Location, String)>,
    show_all: bool,
) -> egui::Rect {
    let mut points = archived.to_vec();
    if let Some((location, endpoint)) = current {
        include_current(&mut points, location, endpoint);
    }
    let focus_current = !show_all && points.iter().any(|point| point.current);
    let camera = Camera {
        zoom: if focus_current { 1.35 } else { 1.0 },
        focus: None,
    };
    draw_map(ui, &points, false, true, focus_current, &camera).0
}

fn read_lines(data: &str) -> Vec<Vec<(f32, f32)>> {
    data.lines()
        .map(|line| {
            line.split_whitespace()
                .filter_map(|part| {
                    let (lon, lat) = part.split_once(',')?;
                    Some((lon.parse().ok()?, lat.parse().ok()?))
                })
                .collect()
        })
        .collect()
}

fn draw_map(
    ui: &mut egui::Ui,
    points: &[Point],
    heat: bool,
    live: bool,
    focus_current: bool,
    camera: &Camera,
) -> (egui::Rect, Option<usize>) {
    let width = if live {
        ui.available_width().max(1.0)
    } else {
        ui.available_width().clamp(200.0, 1220.0)
    };
    let (rect, response) = ui.allocate_exact_size(
        vec2(
            width,
            if live {
                (width * 0.36).clamp(300.0, 440.0)
            } else {
                (width * 0.47).clamp(220.0, 495.0)
            },
        ),
        Sense::click(),
    );
    let painter = ui.painter_at(rect);
    painter.rect_filled(
        rect,
        9,
        if live {
            Color32::from_rgb(12, 27, 36)
        } else {
            Color32::from_rgb(9, 22, 36)
        },
    );
    let centered = if focus_current {
        points
            .iter()
            .find(|point| point.current)
            .map(std::slice::from_ref)
    } else {
        None
    };
    let mut bounds = fit(centered.unwrap_or(points), rect.width() / rect.height());
    if let Some((longitude, latitude)) = camera.focus {
        bounds.longitude = longitude;
        bounds.latitude = latitude;
        bounds.width = bounds.width.min(60.0);
        bounds.height = bounds.height.min(35.0);
    }
    bounds.width = (bounds.width / camera.zoom).clamp(2.0, 360.0);
    bounds.height = (bounds.height / camera.zoom).clamp(1.0, 180.0);
    bounds.latitude = bounds
        .latitude
        .clamp(-90.0 + bounds.height / 2.0, 90.0 - bounds.height / 2.0);
    let transform = |lon: f32, lat: f32| {
        pos2(
            rect.center().x + delta(lon, bounds.longitude) / bounds.width * rect.width(),
            rect.center().y - (lat - bounds.latitude) / bounds.height * rect.height(),
        )
    };
    let step = if bounds.width <= 16.0 {
        2
    } else if bounds.width <= 60.0 {
        5
    } else {
        30
    };
    let grid = Stroke::new(
        1.0_f32,
        if live {
            Color32::from_rgb(39, 58, 69)
        } else {
            Color32::from_rgb(23, 42, 62)
        },
    );
    for lon in (-180..180).step_by(step) {
        let x = transform(lon as f32, 0.0).x;
        if rect.x_range().contains(x) {
            painter.vline(x, rect.y_range(), grid);
        }
    }
    for lat in (-90..=90).step_by(step) {
        let y = transform(0.0, lat as f32).y;
        if rect.y_range().contains(y) {
            painter.hline(rect.x_range(), y, grid);
        }
    }
    let lines = |groups: &[Vec<(f32, f32)>], stroke: Stroke| {
        for group in groups {
            let mut segment = Vec::new();
            for (index, &(lon, lat)) in group.iter().enumerate() {
                if index > 0
                    && (delta(lon, bounds.longitude) - delta(group[index - 1].0, bounds.longitude))
                        .abs()
                        > 180.0
                {
                    if segment.len() > 1 {
                        painter.add(egui::Shape::line(std::mem::take(&mut segment), stroke));
                    } else {
                        segment.clear();
                    }
                }
                segment.push(transform(lon, lat));
            }
            if segment.len() > 1 {
                painter.add(egui::Shape::line(segment, stroke));
            }
        }
    };
    lines(
        LAND.get_or_init(|| read_lines(include_str!("world-land.txt"))),
        Stroke::new(1.05_f32, Color32::from_rgb(59, 86, 112)),
    );
    if bounds.width < 120.0 {
        lines(
            REGIONS.get_or_init(|| read_lines(include_str!("world-regions.txt"))),
            Stroke::new(1.0_f32, Color32::from_rgb(47, 69, 87)),
        );
    }
    let pointer = response
        .hover_pos()
        .or_else(|| response.interact_pointer_pos());
    let mut hovered = None;
    let mut distance = f32::INFINITY;
    let ordered = points
        .iter()
        .enumerate()
        .filter(|(_, point)| !point.current)
        .chain(points.iter().enumerate().filter(|(_, point)| point.current));
    for (index, point) in ordered {
        let position = transform(point.longitude, point.latitude);
        if !rect.contains(position) {
            continue;
        }
        let color = if point.current {
            Color32::from_rgb(101, 243, 176)
        } else {
            Color32::from_rgb(139, 145, 159)
        };
        let radius = if point.current {
            8.0
        } else if heat {
            10.0 + 9.0 * (point.sessions as f32).sqrt().min(5.0)
        } else {
            6.0
        };
        if point.current {
            painter.circle_stroke(position, radius + 4.0, Stroke::new(1.5_f32, color));
        } else if heat {
            for (scale, alpha) in [(1.0, 25), (0.72, 42), (0.45, 72)] {
                painter.circle_filled(
                    position,
                    radius * scale,
                    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha),
                );
            }
        }
        painter.circle_filled(
            position,
            if heat && !point.current { 3.5 } else { radius },
            color,
        );
        if let Some(pointer) = pointer {
            let next = pointer.distance(position);
            if next <= radius + 5.0 && next <= distance {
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
                "{}{} · {} saved sessions · {} with reported loss",
                point.label,
                if point.current {
                    " · Current server"
                } else {
                    ""
                },
                point.sessions,
                point.spikes
            )
        };
        response.on_hover_text(description);
    }
    (rect, clicked)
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
