#![allow(dead_code)] // Glance-era helpers kept while web Live shell is in development.

use super::{
    format_ms, glance, median, monitor, panel, Dashboard, View, AMBER, BACKGROUND, BORDER, INK,
    MINT, MUTED, PANEL, RED, TEAL,
};
#[cfg(windows)]
use super::session;
use monitor::Severity;
use eframe::egui::{self, vec2, Align, Color32, Layout, RichText, Stroke};

const COUNTER_FONT: &str = "Barlow Semi Condensed";
const PATH_LABELS: [&str; 3] = ["Router", "ISP", "Public"];

pub(super) fn install_counter_font(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        COUNTER_FONT.into(),
        egui::FontData::from_static(include_bytes!("../assets/BarlowSemiCondensed-Medium.ttf"))
            .into(),
    );
    let mut counter_fonts = vec![COUNTER_FONT.into()];
    counter_fonts.extend(fonts.families[&egui::FontFamily::Proportional].iter().cloned());
    fonts
        .families
        .insert(egui::FontFamily::Name(COUNTER_FONT.into()), counter_fonts);
    ctx.set_fonts(fonts);
}

pub(super) fn counter(text: &str, size: f32) -> RichText {
    RichText::new(text).font(egui::FontId::new(
        size,
        egui::FontFamily::Name(COUNTER_FONT.into()),
    ))
}

fn recent_path_samples(
    probes: &[monitor::Probe],
    now: monitor::Timestamp,
) -> [Vec<&monitor::Probe>; 3] {
    let cutoff = now - chrono::Duration::seconds(15);
    let mut groups = [Vec::new(), Vec::new(), Vec::new()];
    for sample in probes.iter().filter(|sample| {
        sample.method == monitor::Method::Icmp && (cutoff..=now).contains(&sample.time)
    }) {
        let index = match sample.target.as_str() {
            "Router" => 0,
            "ISPFirstHop" | "ISPUpstream" => 1,
            _ if monitor::public(sample) => 2,
            _ => continue,
        };
        groups[index].push(sample);
    }
    groups
}

pub(super) fn recent_path_pings(
    probes: &[monitor::Probe],
    now: monitor::Timestamp,
) -> [Option<f64>; 3] {
    recent_path_samples(probes, now).map(|samples| median(samples.iter().filter_map(|p| p.ms)))
}

fn format_probe_ping(latency: Option<f64>) -> String {
    match latency {
        Some(ms) if ms < 1.0 => "<1 ms".into(),
        _ => format_ms(latency),
    }
}

struct PingKpi {
    label: &'static str,
    value: String,
    detail: String,
    alert: bool,
}

fn ping_kpi_grid(
    ui: &mut egui::Ui,
    cards: &[PingKpi; 4],
    selected: &mut Option<usize>,
) {
    standby_panel()
        .inner_margin(egui::Margin::symmetric(18, 14))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let count = if ui.available_width() >= 530.0 { 4 } else { 2 };
            for (row, cards) in cards.chunks(count).enumerate() {
                if row > 0 {
                    ui.separator();
                }
                ui.columns(count, |columns| {
                    for (offset, (column, card)) in columns.iter_mut().zip(cards).enumerate() {
                        let index = row * count + offset;
                        if offset > 0 {
                            let rect = column.max_rect();
                            let x = rect.left() - column.spacing().item_spacing.x * 0.5;
                            column.painter().vline(
                                x,
                                rect.top()..=rect.top() + 100.0,
                                Stroke::new(1.0_f32, BORDER),
                            );
                        }
                        let response = column.scope(|ui| {
                            ui.set_min_width(ui.available_width());
                            ui.set_min_height(100.0);
                            ui.spacing_mut().item_spacing.y = 4.0;
                            let heading = if *selected == Some(index) { MINT } else { MUTED };
                            ui.add(egui::Label::new(
                                RichText::new(card.label).size(17.0).strong().color(heading),
                            ).truncate());
                            let size = (ui.available_width() / 3.3).clamp(22.0, 45.0);
                            ui.add(egui::Label::new(counter(&card.value, size)).truncate());
                            let color = if card.alert { AMBER } else { MUTED };
                            ui.add(egui::Label::new(
                                RichText::new(&card.detail).size(14.0).color(color),
                            ).truncate()).on_hover_text(&card.detail);
                        }).response.interact(egui::Sense::click())
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text(if index == 3 {
                                "Game-reported ping from the overlay. Click for connection details."
                            } else {
                                "Median ICMP round-trip time. Click for probe targets and loss."
                            });
                        response.widget_info(|| egui::WidgetInfo::selected(
                            egui::WidgetType::SelectableLabel,
                            true,
                            *selected == Some(index),
                            card.label,
                        ));
                        if response.clicked() {
                            *selected = (*selected != Some(index)).then_some(index);
                        }
                    }
                });
            }
        });
}

#[cfg(test)]
#[test]
fn ping_kpis_use_only_recent_icmp_and_align_at_both_widths() {
    let now = monitor::now();
    let probe = |target: &str, seconds, method, ms| monitor::Probe {
        time: now - chrono::Duration::seconds(seconds),
        target: target.into(),
        method,
        address: std::net::Ipv4Addr::LOCALHOST,
        ms,
    };
    use monitor::Method::{Icmp, Tcp};
    let probes = [
        probe("Router", 0, Icmp, Some(0.5)),
        probe("Router", 16, Icmp, Some(500.0)),
        probe("Router", 0, Tcp, Some(500.0)),
        probe("ISPFirstHop", 15, Icmp, Some(8.0)),
        probe("ISPUpstream", 0, Icmp, None),
        probe("Cloudflare", 5, Icmp, Some(22.0)),
        probe("Cloudflare", -1, Icmp, Some(500.0)),
    ];
    let pings = recent_path_pings(&probes, now);
    assert_eq!(pings, [Some(0.5), Some(8.0), Some(22.0)]);

    let cards = ["Router", "ISP", "Public", "Game Ping"].map(|label| PingKpi {
        label,
        value: "9999 ms".into(),
        detail: "A very long probe or game overlay status".into(),
        alert: false,
    });
    for (width, columns) in [(500.0, 2), (960.0, 4)] {
        let ctx = egui::Context::default();
        install_counter_font(&ctx);
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 500.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let right = ui.max_rect().right();
                    ping_kpi_grid(ui, &cards, &mut None);
                    assert!(ui.min_rect().right() <= right + 0.5);
                });
            },
        );
        let headings: Vec<_> = output.shapes.iter().filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if cards.iter().any(|card| card.label == text.galley.job.text) => {
                Some(text.pos)
            }
            _ => None,
        }).collect();
        assert_eq!(headings.len(), 4);
        for row in headings.chunks(columns) {
            assert!(row.iter().all(|heading| (heading.y - row[0].y).abs() <= 0.5));
        }
        if columns == 2 {
            assert!((headings[0].x - headings[2].x).abs() <= 0.5);
            assert!((headings[1].x - headings[3].x).abs() <= 0.5);
            assert!(headings[2].y > headings[0].y);
        }
    }
}

pub(super) fn page_heading(ui: &mut egui::Ui, title: &str) {
    ui.horizontal_wrapped(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(25.0, 28.0), egui::Sense::hover());
        let point = |x, y| rect.center() + vec2(x, y);
        let stroke = Stroke::new(1.8_f32, MINT);
        ui.painter().add(egui::Shape::closed_line(
            [
                (-4.0, -7.0),
                (4.0, -7.0),
                (8.0, -4.0),
                (10.0, 5.0),
                (7.0, 7.0),
                (3.0, 3.0),
                (-3.0, 3.0),
                (-7.0, 7.0),
                (-10.0, 5.0),
                (-8.0, -4.0),
            ]
            .into_iter()
            .map(|(x, y)| point(x, y))
            .collect(),
            stroke,
        ));
        ui.painter()
            .line_segment([point(-7.0, -1.0), point(-3.0, -1.0)], stroke);
        ui.painter()
            .line_segment([point(-5.0, -3.0), point(-5.0, 1.0)], stroke);
        ui.painter().circle_filled(point(5.0, -1.0), 1.5, MINT);
        ui.label(RichText::new(title).size(30.0).strong());
    });
}

pub fn hero(ui: &mut egui::Ui, state: &str, title: &str, detail: &str) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(
                RichText::new(format!("PACKETBOSS  ·  {state}"))
                    .strong()
                    .color(MINT),
            );
            ui.label(RichText::new(title).size(38.0).strong());
            if !detail.is_empty() {
                ui.label(RichText::new(detail).size(16.0).color(MUTED));
            }
        });
        if state == "LIVE SESSION" {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                status(ui, "●  LIVE", MINT);
            });
        }
    });
    ui.add_space(20.0);
}

fn status(ui: &mut egui::Ui, label: &str, color: Color32) {
    egui::Frame::new()
        .fill(color.gamma_multiply(0.16))
        .stroke(Stroke::new(1.0_f32, color.gamma_multiply(0.55)))
        .inner_margin(egui::Margin::symmetric(10, 5))
        .corner_radius(9)
        .show(ui, |ui| {
            ui.label(RichText::new(label).strong().color(color));
        });
}

pub fn reading(
    ui: &mut egui::Ui,
    label: &str,
    value: &str,
    color: Color32,
    detail: &str,
    tooltip: &str,
) {
    panel()
        .inner_margin(16)
        .fill(Color32::from_rgb(24, 35, 43))
        .stroke(Stroke::new(1.0_f32, color.gamma_multiply(0.35)))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.set_min_height(90.0);
            ui.add(egui::Label::new(RichText::new(label).color(MUTED)).truncate());
            ui.add_space(5.0);
            let size = if value.len() > 8 { 23.0 } else { 34.0 };
            ui.add_sized(
                [ui.available_width(), 40.0],
                egui::Label::new(RichText::new(value).size(size).strong().color(color)).truncate(),
            );
            ui.add(egui::Label::new(RichText::new(detail).small().color(MUTED)).truncate());
        })
        .response
        .on_hover_text(tooltip);
}

pub fn glance_header(
    ui: &mut egui::Ui,
    health: glance::GlanceHealth,
    detail: &str,
    match_label: &str,
    duration: &str,
    game: &str,
) {
    glance_status_card(ui, health, detail, match_label, duration, game, false);
}

pub fn glance_status_card(
    ui: &mut egui::Ui,
    health: glance::GlanceHealth,
    detail: &str,
    match_label: &str,
    duration: &str,
    game: &str,
    hero: bool,
) {
    let accent = health.color();
    let health_size = if hero { 76.0 } else { 56.0 };
    let duration_size: f32 = if hero { 38.0 } else { 30.0 };
    panel()
        .inner_margin(egui::Margin::symmetric(if hero { 22 } else { 18 }, if hero { 18 } else { 14 }))
        .fill(Color32::from_rgb(16, 28, 38))
        .stroke(Stroke::new(1.5_f32, accent.gamma_multiply(0.45)))
        .corner_radius(12)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.columns(2, |columns| {
                columns[0].vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    let size = (ui.available_width() * 0.28).clamp(22.0, health_size);
                    ui.add(
                        egui::Label::new(
                            RichText::new(health.label()).size(size).strong().color(accent),
                        )
                        .truncate(),
                    );
                    ui.label(
                        RichText::new(detail)
                            .size(if hero { 17.0 } else { 15.0 })
                            .color(MUTED),
                    );
                });
                columns[1].with_layout(Layout::top_down(Align::Max), |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    if !duration.is_empty() {
                        ui.add(
                            egui::Label::new(
                                counter(
                                    duration,
                                    duration_size.min((ui.available_width() / 5.0).max(16.0)),
                                )
                                .color(TEAL),
                            )
                            .truncate(),
                        );
                    }
                    ui.label(
                        RichText::new(match_label)
                            .size(if hero { 20.0 } else { 17.0 })
                            .strong()
                            .color(INK),
                    );
                    ui.label(RichText::new(game).small().color(MUTED));
                });
            });
        });
}

pub fn glance_spike_banner(
    ui: &mut egui::Ui,
    time: monitor::Timestamp,
    message: &str,
    severity: Severity,
    dismiss: &mut bool,
    copy: &mut bool,
) {
    let color = match severity {
        Severity::High => RED,
        Severity::Warning => AMBER,
        Severity::Info => TEAL,
    };
    panel()
        .inner_margin(16)
        .fill(color.gamma_multiply(0.12))
        .stroke(Stroke::new(2.0_f32, color))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new("SPIKE")
                        .size(26.0)
                        .strong()
                        .color(color),
                );
                ui.label(
                    RichText::new(time.format("%H:%M:%S").to_string())
                        .size(20.0)
                        .monospace()
                        .color(INK),
                );
                if ui
                    .button("Copy")
                    .on_hover_text("Copy this spike summary to the clipboard.")
                    .clicked()
                {
                    *copy = true;
                }
                if ui.button("Dismiss").clicked() {
                    *dismiss = true;
                }
            });
            ui.add_space(4.0);
            ui.label(RichText::new(message).size(17.0).color(INK));
        });
}

fn probe_target_counts<'a>(probes: impl Iterator<Item = &'a monitor::Probe>, only_missed: bool) -> String {
    let mut targets = std::collections::BTreeMap::new();
    for probe in probes {
        let label = match probe.target.as_str() {
            "ISPFirstHop" => "First hop",
            "ISPUpstream" => "Upstream",
            label => label,
        };
        let counts = targets.entry((label, probe.address, probe.method.label())).or_insert((0, 0));
        counts.0 += usize::from(probe.ms.is_none());
        counts.1 += 1;
    }
    targets.into_iter().filter(|(_, (missed, _))| !only_missed || *missed > 0)
        .map(|((target, address, method), (missed, total))| format!("{target} ({address}, {method}) {missed}/{total} missed"))
        .collect::<Vec<_>>().join(" · ")
}

pub fn glance_game_row(
    ui: &mut egui::Ui,
    loss: Option<f64>,
    latency: Option<f64>,
    source: &str,
) {
    panel().inner_margin(12).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.label(RichText::new("Game").strong().color(MUTED));
        ui.columns(2, |columns| {
            let loss_color = if loss.is_some_and(|value| value > 0.0) {
                AMBER
            } else {
                INK
            };
            columns[0].label(
                RichText::new(loss.map_or_else(|| "—".into(), |value| format!("{value:.1}%")))
                    .size(36.0)
                    .strong()
                    .color(loss_color),
            );
            columns[0].label(RichText::new("Packet loss").color(MUTED));
            columns[1].label(
                RichText::new(format_ms(latency))
                    .size(36.0)
                    .strong()
                    .color(INK),
            );
            columns[1].label(RichText::new("Latency").color(MUTED));
        });
        if !source.is_empty() {
            ui.label(RichText::new(source).small().color(MUTED));
        }
    });
}

pub fn glance_recent_signals(ui: &mut egui::Ui, events: &[(monitor::Timestamp, String, Severity)]) {
    if events.is_empty() {
        return;
    }
    ui.label(RichText::new("Recent signals").strong().color(MUTED));
    panel().inner_margin(10).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        for (time, summary, severity) in events {
            let color = match severity {
                Severity::High => RED,
                Severity::Warning => AMBER,
                Severity::Info => TEAL,
            };
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(time.format("%H:%M:%S").to_string())
                        .monospace()
                        .color(MUTED),
                );
                ui.label(RichText::new(severity.label()).strong().color(color));
                ui.label(RichText::new(summary).color(INK));
            });
        }
    });
}

pub fn glance_path_row(ui: &mut egui::Ui, path: &glance::PathSnapshot, probes: &[monitor::Probe], now: monitor::Timestamp) {
    let start = now - chrono::Duration::seconds(15);
    let window = probes.iter().filter(|row| (start..=now).contains(&row.time));
    panel().inner_margin(9).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            for (label, light) in [("Router", path.router), ("ISP", path.isp), ("Public", path.public)] {
                let (dot, _) = ui.allocate_exact_size(vec2(12.0, 16.0), egui::Sense::hover());
                ui.painter().circle_filled(dot.center(), 4.0, light.color());
                ui.label(RichText::new(format!("{label} · {}", light.label())).color(light.color()));
            }
        });
        if matches!(path.isp, glance::PathLight::Degraded | glance::PathLight::Down) {
            let detail = probe_target_counts(window.clone().filter(|probe| matches!(probe.target.as_str(), "ISPFirstHop" | "ISPUpstream")), true);
            ui.label(RichText::new(format!("ISP · {detail}")).small().color(AMBER));
            if path.public == glance::PathLight::Ok {
                ui.label(RichText::new("Public targets replied. The ISP hop may be limiting its own replies.").small().color(MUTED));
            }
        }
        if matches!(path.public, glance::PathLight::Degraded | glance::PathLight::Down) {
            let detail = probe_target_counts(window.filter(|probe| monitor::public(probe)), true);
            ui.label(RichText::new(format!("Public · {detail}")).small().color(AMBER));
        }
    });
}

fn glance_path_tile(ui: &mut egui::Ui, label: &str, light: glance::PathLight) {
    standby_panel()
        .inner_margin(egui::Margin::symmetric(8, 10))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.vertical_centered(|ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                let (dot, _) = ui.allocate_exact_size(vec2(22.0, 22.0), egui::Sense::hover());
                ui.painter().circle_filled(dot.center(), 7.0, light.color());
                ui.label(RichText::new(label).strong().color(MUTED));
                ui.label(RichText::new(light.label()).size(15.0).strong().color(light.color()));
            });
        });
}

pub fn glance_density_picker(ui: &mut egui::Ui, density: &mut glance::GlanceDensity) -> bool {
    let mut changed = false;
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Glance size").small().strong().color(MUTED));
        for option in [
            glance::GlanceDensity::Full,
            glance::GlanceDensity::Compact,
            glance::GlanceDensity::Minimized,
        ] {
            let selected = *density == option;
            if ui
                .selectable_label(selected, option.label())
                .on_hover_text(option.detail())
                .clicked()
                && !selected
            {
                *density = option;
                changed = true;
            }
        }
    });
    changed
}

pub struct GlanceOverlayActions {
    pub density: Option<glance::GlanceDensity>,
    pub finish_session: bool,
}

pub fn glance_overlay_bar(
    ui: &mut egui::Ui,
    minimized: bool,
    health: glance::GlanceHealth,
    ping: &str,
    loss: &str,
    loss_color: Color32,
    path: &glance::PathSnapshot,
    path_pings: Option<[Option<f64>; 3]>,
    duration: &str,
    density: &mut glance::GlanceDensity,
) -> GlanceOverlayActions {
    let accent = health.color();
    let mut actions = GlanceOverlayActions {
        density: None,
        finish_session: false,
    };
    let margin = if minimized {
        egui::Margin::symmetric(10, 6)
    } else {
        egui::Margin::symmetric(12, 10)
    };
    panel()
        .inner_margin(margin)
        .fill(Color32::from_rgb(14, 24, 34))
        .stroke(Stroke::new(1.5_f32, accent.gamma_multiply(0.5)))
        .corner_radius(10)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                let health_size = if minimized { 28.0 } else { 40.0 };
                ui.label(
                    RichText::new(health.label())
                        .size(health_size)
                        .strong()
                        .color(accent),
                );
                ui.separator();
                if let Some(pings) = path_pings {
                    for ((label, ping), light) in PATH_LABELS.into_iter().zip(pings).zip([
                        path.router, path.isp, path.public,
                    ]) {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            ui.label(RichText::new(label).small().color(MUTED));
                            ui.label(counter(&format_probe_ping(ping), 22.0).color(light.color()))
                                .on_hover_text(format!(
                                    "{} · Median ICMP latency over the last 15 seconds",
                                    light.label()
                                ));
                        });
                    }
                }
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.label(RichText::new("Game Ping").small().color(MUTED));
                    ui.label(
                        counter(ping, if minimized { 20.0 } else { 26.0 }).color(MINT),
                    );
                });
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.label(RichText::new("Loss").small().color(MUTED));
                    ui.label(
                        counter(loss, if minimized { 20.0 } else { 26.0 }).color(loss_color),
                    );
                });
                if minimized {
                    ui.horizontal(|ui| {
                        for light in [path.router, path.isp, path.public] {
                            let (rect, _) =
                                ui.allocate_exact_size(vec2(12.0, 12.0), egui::Sense::hover());
                            ui.painter()
                                .circle_filled(rect.center(), 4.0, light.color());
                        }
                    });
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Finish").strong().color(BACKGROUND),
                            )
                            .fill(RED.gamma_multiply(0.85)),
                        )
                        .clicked()
                    {
                        actions.finish_session = true;
                    }
                    if ui.button(if minimized { "Expand" } else { "Full" }).clicked() {
                        actions.density = Some(glance::GlanceDensity::Full);
                        *density = glance::GlanceDensity::Full;
                    } else if ui.button(if minimized { "Bar" } else { "Minimize" }).clicked() {
                        let next = if minimized {
                            glance::GlanceDensity::Compact
                        } else {
                            glance::GlanceDensity::Minimized
                        };
                        actions.density = Some(next);
                        *density = next;
                    }
                    if !duration.is_empty() && !minimized {
                        ui.label(counter(duration, 18.0).color(MUTED));
                    }
                });
            });
        });
    actions
}

pub(super) fn internet_probe_readings(
    ui: &mut egui::Ui,
    probes: &[monitor::Probe],
    cutoff: monitor::Timestamp,
) {
    for (name, address) in monitor::INTERNET_PROBE_TARGETS {
        let value = format_ms(median(
            probes
                .iter()
                .filter(|probe| {
                    probe.time >= cutoff
                        && probe.method == monitor::Method::Icmp
                        && probe.address == address
                })
                .filter_map(|probe| probe.ms),
        ));
        ui.label(
            RichText::new(format!("{name}  {address}  ·  {value}"))
                .small()
                .color(MUTED),
        );
    }
}

fn standby_panel() -> egui::Frame {
    panel().fill(Color32::from_rgb(22, 27, 34))
        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(42, 50, 61)))
        .corner_radius(6)
}

impl Dashboard {
    pub(super) fn navigation(&mut self, ctx: &egui::Context) {
        let standby = self.is_standby_page();
        egui::TopBottomPanel::top("navigation")
            .frame(
                egui::Frame::new()
                    .fill(if standby { Color32::from_rgb(16, 19, 24) } else { PANEL })
                    .stroke(Stroke::new(1.0_f32, BORDER))
                    .inner_margin(egui::Margin::symmetric(12, 7)),
            )
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if let Some(icon) = &self.icon {
                        ui.image((icon.id(), vec2(24.0, 24.0)));
                    }
                    ui.label(RichText::new("PacketBoss").size(20.0).strong());
                    ui.add_space(8.0);
                    for (view, text) in [
                        (View::Live, "Live"),
                        (View::History, "Sessions"),
                        (View::Events, "Events"),
                        (View::Map, "Map"),
                        (View::Settings, "Settings"),
                    ] {
                        if ui
                            .selectable_label(
                                self.view == view && self.selected_server.is_none(),
                                text,
                            )
                            .clicked()
                        {
                            self.selected_server = None;
                            self.view = view;
                        }
                    }
                    #[cfg(windows)]
                    {
                        let (label, color) = if self.packet_monitor_elevated {
                            ("Administrator", MINT)
                        } else {
                            ("Standard user", MUTED)
                        };
                        ui.label(RichText::new(label).small().strong().color(color))
                            .on_hover_text("Effective permissions of this PacketBoss process.");
                    }
                    #[cfg(windows)]
                    if !standby && self.cod_running == Some(true) {
                        ui.label(RichText::new("Call of Duty open").small().color(TEAL))
                            .on_hover_text("Windows detects the game process.");
                    }
                    let monitoring = self.probe_engine.is_some();
                    let (dot, response) =
                        ui.allocate_exact_size(vec2(16.0, 18.0), egui::Sense::hover());
                    ui.painter().circle_filled(
                        dot.center(),
                        4.0,
                        if monitoring { MINT } else { AMBER },
                    );
                    let status = if monitoring {
                        "Network monitoring active"
                    } else {
                        "Monitoring setup required"
                    };
                    response.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::WidgetType::Label, true, status)
                    });
                    response.on_hover_text(status);
                });
            });
    }

    pub(super) fn readiness(&self, ui: &mut egui::Ui, standby: bool) {
        let now = monitor::now();
        let probes_ready = self
            .probes
            .iter()
            .any(|probe| (0..=10).contains(&(now - probe.time).num_seconds()));
        let router_ready = self.router_online == Some(true)
            && self
                .router_live_verified
                .is_some_and(|time| (0..=15).contains(&(now - time).num_seconds()));
        let ready = |enabled| {
            if enabled {
                ("Ready", MINT)
            } else {
                ("Waiting", MUTED)
            }
        };
        let router = if !self.router_enrichment {
            ("Optional · off", MUTED)
        } else {
            match (
                self.settings.is_some(),
                self.router_online,
                self.router_last_verified,
            ) {
                (false, _, _) => ("Check setup", AMBER),
                (_, Some(true), _) if router_ready => ("Ready", MINT),
                (_, Some(true), _) => ("Sample stale", AMBER),
                (_, Some(false), _) => ("Connection failed", AMBER),
                (_, None, Some(_)) => ("Previously verified", MUTED),
                (_, None, None) => ("Waiting for router", MUTED),
            }
        };
        let router_detail = if !self.router_enrichment {
            format!(
                "PC-first mode. {}",
                self.pc_detection_status
            )
        } else if self.settings.is_none() {
            self.message.clone()
        } else if self.router_online.is_none() {
            self.router_last_verified.map_or_else(
                || "Waiting for the first live router check.".into(),
                |last| {
                    format!(
                        "Last verified {}. A live check confirms the current connection.",
                        last.format("%Y-%m-%d %H:%M:%S %:z")
                    )
                },
            )
        } else {
            self.router_status.clone()
        };
        let frame = if standby { standby_panel() } else { panel() };
        frame.show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.heading("Collector readiness");
            #[cfg(windows)]
            let ocr = if !self.cod_ocr_enabled {
                ("Off in Settings", MUTED)
            } else if self.cod_ocr_failed {
                ("Collector error", AMBER)
            } else if self.cod_ocr_worker.is_none() {
                ("Waiting for game", MUTED)
            } else {
                match (self.cod_ocr_latest.latency(now), self.cod_ocr_latest.loss(now)) {
                    (Some(_), Some(_)) => ("Ping and loss live", MINT),
                    (Some(_), None) => ("Ping only · loss unreadable", AMBER),
                    (None, Some(_)) => ("Loss only · ping unreadable", AMBER),
                    (None, None) => ("Waiting for readable values", MUTED),
                }
            };
            #[cfg(not(windows))]
            let ocr = ("Unavailable on this platform", MUTED);

            let target = self.candidate.as_ref().and_then(|endpoint| {
                super::LatencyTarget::from_key(&endpoint.key(), &endpoint.transport)
            });
            let probe = self.server_probe_history.iter().rev()
                .find(|sample| Some(sample.target) == target);
            let server = match (target, probe) {
                (None, _) => ("Waiting for endpoint", MUTED),
                (_, None) => ("Waiting for first check", MUTED),
                (_, Some(sample)) if !(0..=20).contains(&(now - sample.time).num_seconds()) => {
                    ("Last check stale", AMBER)
                }
                (_, Some(sample)) if sample.ms.is_some() => ("Fresh reply", MINT),
                (_, Some(sample)) if sample.method == super::ProbeMethod::Unmeasurable => {
                    ("No ICMP reply · UDP server", AMBER)
                }
                _ => ("No probe response", AMBER),
            };
            let probe_detail = target.map_or_else(
                || "Direct probes need an identified server endpoint.".to_owned(),
                |target| format!("{}:{} · {}. These checks measure direct probe responses.", target.address, target.port, server.0),
            );
            let rows = [
                ("Network probes", ready(probes_ready)),
                (
                    "PC game discovery",
                    if self.local_discovery.game_processes.is_empty() {
                        ("Waiting", MUTED)
                    } else {
                        ("Watching", MINT)
                    },
                ),
                ("Router enrichment", router),
                ("Game overlay OCR", ocr),
                ("Direct server probes", server),
            ];
            for (label, (value, color)) in rows {
                if standby && label == "PC game discovery" {
                    continue;
                }
                ui.separator();
                ui.horizontal(|ui| {
                    let (dot, _) = ui.allocate_exact_size(vec2(18.0, 22.0), egui::Sense::hover());
                    ui.painter().circle_filled(dot.center(), 5.0, color);
                    let width = ui.available_width();
                    let text_width = (width * 0.46 - ui.spacing().item_spacing.x).max(0.0);
                    ui.add_sized([text_width, 22.0], egui::Label::new(RichText::new(label).strong()).truncate());
                    ui.add_sized([ui.available_width(), 22.0],
                        egui::Label::new(RichText::new(value).color(color))
                            .halign(egui::Align::Max).truncate());
                })
                .response
                .on_hover_text(if label == "Router enrichment" {
                    router_detail.as_str()
                } else if label == "PC game discovery" {
                    self.pc_detection_status.as_str()
                } else if label == "Direct server probes" {
                    probe_detail.as_str()
                } else if label == "Game overlay OCR" {
                    #[cfg(windows)]
                    { self.cod_ocr_status.as_str() }
                    #[cfg(not(windows))]
                    { value }
                } else {
                    value
                });
            }

        });
    }

    pub(super) fn manual_recording(&mut self, ui: &mut egui::Ui) {
        if ui
            .add_enabled(
                self.probe_engine.is_some()
                    && self.capture.is_none()
                    && self.external.is_none()
                    && self.saving.is_none(),
                egui::Button::new(
                    RichText::new("Start manual recording")
                        .strong()
                        .color(BACKGROUND),
                )
                .fill(MINT),
            )
            .clicked()
        {
            self.start();
        }
    }

    #[cfg(windows)]
    pub(super) fn cod_detection_status(&self, ui: &mut egui::Ui, now: monitor::Timestamp) {
        let state = match self.cod_running {
            None => "Game process unknown",
            Some(false) => "Game closed",
            Some(true) if self.capture.is_some() && self.manual_cod_match => "Match confirmed manually",
            Some(true) if self.capture.is_some() && self.auto_session.is_some() => "Match confirmed by traffic",
            Some(true) if self.capture.is_some() && self.cod_hud_session => "Game HUD detected · server unconfirmed",
            Some(true) if self.capture.is_some() => "Recording · match unconfirmed",
            Some(true) => self.cod_pre_match_phase(now)
                .or(self.cod_ended_label)
                .unwrap_or("Game open · no match confirmed"),
        };
        let checked = self.last_cod_check.map_or_else(
            || "Windows check pending".into(),
            |time| format!("Windows checked {}s ago", time.elapsed().as_secs()),
        );
        let mut status = format!("{state} · {checked}");
        if self.cod_running == Some(true) {
            let hud = if !self.cod_ocr_enabled {
                "OCR off".to_owned()
            } else if let Some(seconds) = self.cod_match_end.absence_seconds(now)
                .filter(|_| self.capture.is_some())
            {
                let elapsed = seconds.min(session::COD_HUD_END_SECONDS);
                if seconds >= session::COD_HUD_END_SECONDS {
                    "HUD missing · waiting for match traffic to go quiet".into()
                } else {
                    format!("HUD missing {elapsed}/{}s", session::COD_HUD_END_SECONDS)
                }
            } else if self.cod_ocr_latest.latency(now).is_some() || self.cod_ocr_latest.loss(now).is_some() {
                "HUD visible".into()
            } else {
                "No recent HUD readings".into()
            };
            status.push_str(" · ");
            status.push_str(&hud);
        }
        ui.add(egui::Label::new(RichText::new(&status).small().color(MUTED)).truncate())
            .on_hover_text(status);
    }

    pub(super) fn standby_dashboard(&mut self, ui: &mut egui::Ui) {
        let now = monitor::now();
        let title = if self.saving.is_some() {
            "Saving session"
        } else if self.settings.is_none() {
            "Set up monitoring"
        } else if self.auto_detect {
            "Waiting for a game"
        } else {
            "Network monitoring"
        };
        #[cfg(windows)]
        let game_open = self.cod_running == Some(true)
            && matches!(self.game_profile, monitor::GameProfile::Automatic | monitor::GameProfile::CallOfDuty);
        #[cfg(not(windows))]
        let game_open = false;
        #[cfg(windows)]
        let phase = self.cod_pre_match_phase(now);
        #[cfg(not(windows))]
        let phase: Option<&str> = None;
        let subtitle = if game_open {
            phase.unwrap_or("Call of Duty is open · No match confirmed")
        } else if self.auto_detect {
            "Automatic detection is on"
        } else {
            "Automatic detection is off"
        };
        let can_start = self.settings.is_some() && self.probe_engine.is_some() && self.saving.is_none();
        let mut confirm = false;
        let probe_ok = self.probe_engine.is_some();
        let accent = if probe_ok { MINT } else { AMBER };
        standby_panel()
            .inner_margin(egui::Margin::symmetric(14, 12))
            .stroke(Stroke::new(1.0_f32, accent.gamma_multiply(0.35)))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 4.0;
                        ui.label(
                            RichText::new(if probe_ok { "READY" } else { "SETUP" })
                                .size(13.0)
                                .strong()
                                .color(accent),
                        );
                        ui.label(RichText::new(title).size(28.0).strong());
                        ui.label(RichText::new(subtitle).color(MUTED));
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if game_open {
                            confirm = ui
                                .add_enabled(
                                    can_start,
                                    egui::Button::new(
                                        RichText::new("I’m in a match")
                                            .strong()
                                            .color(BACKGROUND),
                                    )
                                    .min_size(vec2(140.0, 36.0))
                                    .fill(MINT),
                                )
                                .on_hover_text(
                                    "Start recording and keep it open until you finish the session.",
                                )
                                .clicked();
                        } else {
                            let (dot, _) =
                                ui.allocate_exact_size(vec2(12.0, 12.0), egui::Sense::hover());
                            ui.painter().circle_filled(dot.center(), 5.0, accent);
                        }
                    });
                });
            });
        #[cfg(windows)]
        if matches!(self.game_profile, monitor::GameProfile::Automatic | monitor::GameProfile::CallOfDuty) {
            self.cod_detection_status(ui, now);
        }
        #[cfg(windows)]
        if game_open {
            if (self.packet_monitor_request.is_some()
                || self.packet_monitor_status.starts_with("Packet Monitor:"))
                && !self.packet_monitor_status.is_empty()
            {
                ui.label(RichText::new(&self.packet_monitor_status).color(MUTED).small());
            }
        }
        if confirm {
            self.start();
            if self.capture.is_some() {
                self.manual_cod_match = true;
                self.add_event("Match manually confirmed".into(), Severity::Info,
                    "Recording began at the player's request. Waiting for evidence to identify the server.".into());
                return;
            }
        }
        ui.add_space(10.0);
        self.network_kpis(ui, now);
        ui.add_space(8.0);
        self.readiness(ui, true);
        ui.add_space(8.0);
        standby_panel().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.collapsing("Collector details", |ui| {
                self.diagnostics_inspector(ui);
                ui.horizontal_wrapped(|ui| self.window_controls(ui));
                self.manual_recording(ui);
                if !self.message.is_empty() { ui.label(&self.message); }
            });
        });
    }

    pub(super) fn network_kpis(&self, ui: &mut egui::Ui, now: monitor::Timestamp) {
        let in_session = self.capture.is_some() || self.external.is_some();
        let game_ping = if in_session { self.overlay_latency() } else { None };
        #[cfg(windows)]
        let game_loss = (in_session && self.cod_ocr_enabled && self.session_game() == "Call of Duty")
            .then(|| self.cod_ocr_latest.loss(now))
            .flatten();
        #[cfg(not(windows))]
        let game_loss: Option<f64> = None;
        let probes = recent_path_samples(&self.probes, now);
        let cards = std::array::from_fn(|index| {
            if let Some(samples) = probes.get(index) {
                let latency = median(samples.iter().filter_map(|sample| sample.ms));
                let missed = samples.iter().filter(|sample| sample.ms.is_none()).count();
                let detail = if samples.is_empty() {
                    "Waiting for probes".into()
                } else {
                    format!("{:.0}% probe loss", 100.0 * missed as f64 / samples.len() as f64)
                };
                PingKpi {
                    label: PATH_LABELS[index],
                    value: format_probe_ping(latency),
                    detail,
                    alert: missed > 0,
                }
            } else {
                let detail = if in_session {
                    game_loss.map_or_else(
                        || "Game loss unavailable".into(),
                        |loss| format!("{loss:.1}% game loss"),
                    )
                } else {
                    "Waiting for match".into()
                };
                PingKpi {
                    label: "Game Ping",
                    value: format_ms(game_ping),
                    detail,
                    alert: game_loss.is_some_and(|loss| loss > 0.0),
                }
            }
        });

        ui.label(RichText::new("Network probes · 15 s median").small().color(MUTED));
        let selection_id = egui::Id::new("packetboss-network-kpi-details");
        let mut selected = ui.data(|data| data.get_temp::<usize>(selection_id));
        ping_kpi_grid(ui, &cards, &mut selected);
        ui.data_mut(|data| {
            if let Some(index) = selected {
                data.insert_temp(selection_id, index);
            } else {
                data.remove::<usize>(selection_id);
            }
        });

        if let Some(index) = selected {
            ui.add_space(8.0);
            if index == 3 && in_session {
                self.connection_comparison(ui);
            } else {
                standby_panel().show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.strong(format!("{} details", cards[index].label));
                    if let Some(samples) = probes.get(index) {
                        let detail = probe_target_counts(samples.iter().copied(), false);
                        if detail.is_empty() {
                            ui.label("No probe samples in the last 15 seconds.");
                        } else {
                            ui.label(detail);
                            if index == 1
                                && samples.iter().any(|sample| sample.ms.is_none())
                                && !probes[2].is_empty()
                                && probes[2].iter().all(|sample| sample.ms.is_some())
                            {
                                ui.label("Public targets replied. The ISP hop may be rate-limiting ICMP replies.");
                            }
                        }
                    } else {
                        ui.label("Game readings will appear after a match starts.");
                    }
                });
            }
        }
    }
}
