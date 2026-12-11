use super::{
    format_ms, glance, median, monitor, panel, Dashboard, View, AMBER, BACKGROUND, BORDER, INK,
    MINT, MUTED, PANEL, RED, TEAL,
};
use monitor::Severity;
use eframe::egui::{self, vec2, Align, Color32, Layout, RichText, Stroke};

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
                                RichText::new(duration)
                                    .size(duration_size.min((ui.available_width() / 5.0).max(16.0)))
                                    .monospace()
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

pub fn glance_metric_grid(ui: &mut egui::Ui, metrics: &[(&str, &str, Color32)]) {
    glance_metric_grid_sized(ui, metrics, 26.0);
}

pub fn glance_metric_grid_sized(ui: &mut egui::Ui, metrics: &[(&str, &str, Color32)], value_size: f32) {
    if metrics.is_empty() {
        return;
    }
    let cols = metrics.len().clamp(1, 4);
    ui.columns(cols, |columns| {
        for (column, (label, value, color)) in columns.iter_mut().zip(metrics.iter()) {
            standby_panel()
                .inner_margin(egui::Margin::symmetric(12, 10))
                .show(column, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.add(egui::Label::new(RichText::new(*label).small().color(MUTED)).truncate());
                    let size = (ui.available_width() / 4.0).clamp(16.0, value_size);
                    ui.add(
                        egui::Label::new(RichText::new(*value).size(size).strong().color(*color))
                            .truncate(),
                    )
                    .on_hover_text(*value);
                });
        }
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

pub fn glance_path_dots(ui: &mut egui::Ui, path: &glance::PathSnapshot, dot_radius: f32) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        for (label, light) in [
            ("Router", path.router),
            ("ISP", path.isp),
            ("Public", path.public),
        ] {
            ui.horizontal(|ui| {
                let (rect, resp) =
                    ui.allocate_exact_size(vec2(20.0, 20.0), egui::Sense::hover());
                ui.painter()
                    .circle_filled(rect.center(), dot_radius, light.color());
                ui.label(RichText::new(label).small().color(MUTED));
                resp.on_hover_text(format!("{} · {}", label, light.label()));
            });
        }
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

pub fn glance_path_grid(
    ui: &mut egui::Ui,
    path: &glance::PathSnapshot,
    endpoint: &str,
    rtt: &str,
    source: &str,
) {
    ui.label(
        RichText::new("Independent path checks · last 15 s")
            .small()
            .strong()
            .color(MUTED),
    );
    ui.add_space(6.0);
    let cards = [
        ("Router", path.router.label(), path.router.color(), "", ""),
        ("ISP", path.isp.label(), path.isp.color(), "", ""),
        ("Public", path.public.label(), path.public.color(), "", ""),
        ("Server path", rtt, MINT, source, endpoint),
    ];
    let count = if ui.available_width() >= 760.0 { 4 } else { 2 };
    for (index, row) in cards.chunks(count).enumerate() {
        if index > 0 {
            ui.add_space(6.0);
        }
        ui.columns(count, |columns| {
            for (column, &(label, value, color, detail, endpoint)) in columns.iter_mut().zip(row) {
                standby_panel()
                    .inner_margin(egui::Margin::symmetric(12, 10))
                    .show(column, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.set_min_height(96.0);
                        ui.spacing_mut().item_spacing.y = 3.0;
                        ui.add(egui::Label::new(RichText::new(label).strong().color(MUTED)).truncate());
                        let size = (ui.available_width() / 5.0).clamp(16.0, 32.0);
                        ui.add(
                            egui::Label::new(RichText::new(value).size(size).strong().color(color))
                                .truncate(),
                        )
                        .on_hover_text(value);
                        if !endpoint.is_empty() || !detail.is_empty() {
                            ui.add(egui::Label::new(RichText::new(detail).small().color(MUTED)).truncate())
                                .on_hover_text(detail);
                            ui.add(egui::Label::new(RichText::new(endpoint).monospace().color(INK)).truncate())
                                .on_hover_text(endpoint);
                        }
                    });
            }
        });
    }
    if matches!(path.isp, glance::PathLight::Degraded | glance::PathLight::Down) {
        ui.add_space(6.0);
        let describe = |(misses, total)| {
            if total == 0 {
                "no samples".into()
            } else {
                format!("{misses}/{total} missed")
            }
        };
        ui.label(
            RichText::new(format!(
                "ISP detail · First hop {} · Upstream {}",
                describe(path.isp_hops[0]),
                describe(path.isp_hops[1]),
            ))
            .small()
            .color(AMBER),
        );
        if path.public == glance::PathLight::Ok {
            ui.label(
                RichText::new(
                    "Public targets replied; the ISP hop may be rate-limiting ICMP to itself.",
                )
                .small()
                .color(MUTED),
            );
        }
    }
}

#[cfg(test)]
#[test]
fn glance_path_cards_align_and_fit_with_long_server_details() {
    let path = glance::PathSnapshot {
        router: glance::PathLight::Ok,
        isp: glance::PathLight::Degraded,
        public: glance::PathLight::Ok,
        isp_hops: [(2, 15), (0, 15)],
    };
    for (width, columns) in [(500.0, 2), (960.0, 4)] {
        let ctx = egui::Context::default();
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 500.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let right = ui.max_rect().right();
                    glance_path_grid(
                        ui,
                        &path,
                        "a-very-long-game-server-hostname.example.com:30123",
                        "No reply",
                        "Passive estimate from the latest paired game traffic",
                    );
                    assert!(ui.min_rect().right() <= right + 0.5);
                });
            },
        );
        let card_fill = standby_panel().fill;
        let cards: Vec<_> = output.shapes.iter().filter_map(|shape| match &shape.shape {
            egui::Shape::Rect(rect) if rect.fill == card_fill => Some(rect.rect),
            _ => None,
        }).collect();
        assert_eq!(cards.len(), 4);
        for (index, card) in cards.iter().enumerate() {
            assert!((card.size() - cards[0].size()).abs().max_elem() < 1.0);
            assert!((card.top() - cards[index / columns * columns].top()).abs() < 1.0);
        }
    }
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
    server_rtt: &str,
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
            ui.horizontal(|ui| {
                let health_size = if minimized { 28.0 } else { 40.0 };
                ui.label(
                    RichText::new(health.label())
                        .size(health_size)
                        .strong()
                        .color(accent),
                );
                ui.separator();
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.label(RichText::new("Ping").small().color(MUTED));
                    ui.label(
                        RichText::new(ping)
                            .size(if minimized { 20.0 } else { 26.0 })
                            .strong()
                            .color(MINT),
                    );
                });
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.label(RichText::new("Loss").small().color(MUTED));
                    ui.label(
                        RichText::new(loss)
                            .size(if minimized { 20.0 } else { 26.0 })
                            .strong()
                            .color(loss_color),
                    );
                });
                if !minimized {
                    ui.separator();
                    glance_path_dots(ui, path, 5.0);
                } else {
                    ui.horizontal(|ui| {
                        for light in [path.router, path.isp, path.public] {
                            let (rect, _) =
                                ui.allocate_exact_size(vec2(12.0, 12.0), egui::Sense::hover());
                            ui.painter()
                                .circle_filled(rect.center(), 4.0, light.color());
                        }
                    });
                }
                if !minimized {
                    ui.separator();
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.label(RichText::new("Server").small().color(MUTED));
                        ui.label(RichText::new(server_rtt).size(22.0).strong().color(TEAL));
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
                        ui.label(
                            RichText::new(duration)
                                .monospace()
                                .size(18.0)
                                .color(MUTED),
                        );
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
        let subtitle = if game_open {
            "Call of Duty is open · No match detected"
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
        if game_open {
            if let Some((_, phase)) = self.cod_ocr_phase.filter(|(time, _)| {
                self.cod_ocr_enabled && (0..=5).contains(&(now - *time).num_seconds())
            }) {
                ui.label(RichText::new(format!("Game screen · {phase}")).color(TEAL).small());
            }
            if self.packet_monitor_request.is_some() && !self.packet_monitor_status.is_empty() {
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
            .then(|| self.cod_ocr_latest.loss(now)).flatten();
        #[cfg(not(windows))]
        let game_loss: Option<f64> = None;
        let cutoff = now - chrono::Duration::seconds(15);
        let mut probes = [Vec::new(), Vec::new(), Vec::new()];
        for sample in self.probes.iter().filter(|sample| {
            sample.method == monitor::Method::Icmp && (cutoff..=now).contains(&sample.time)
        }) {
            let index = match sample.target.as_str() {
                "Router" => 0,
                "ISPFirstHop" | "ISPUpstream" => 1,
                _ if monitor::public(sample) => 2,
                _ => continue,
            };
            probes[index].push(sample);
        }
        let items = ["Router", "ISP", "Public", "Game"];
        let selection_id = egui::Id::new("packetboss-network-kpi-details");
        let mut selected = ui.data(|data| data.get_temp::<usize>(selection_id));
        standby_panel().inner_margin(egui::Margin::symmetric(18, 14)).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let count = if ui.available_width() >= 530.0 { 4 } else { 2 };
            let value_size = if ui.available_width() >= 680.0 { 49.0 } else { 40.0 };
            for start in (0..items.len()).step_by(count) {
                if start > 0 { ui.separator(); }
                ui.columns(count, |columns| {
                    for (offset, column) in columns.iter_mut().enumerate() {
                        let index = start + offset;
                        if offset > 0 {
                            let rect = column.max_rect();
                            let x = rect.left() - column.spacing().item_spacing.x * 0.5;
                            column.painter().vline(x, rect.top()..=rect.top() + value_size + 49.0, Stroke::new(1.0_f32, BORDER));
                        }
                        let response = column.scope(|column| {
                        column.set_min_width(column.available_width());
                        column.spacing_mut().item_spacing.y = 8.0;
                        column.label(RichText::new(items[index]).size(19.0).strong().color(if selected == Some(index) { MINT } else { MUTED }));
                        if let Some(samples) = probes.get(index) {
                            let latency = median(samples.iter().filter_map(|sample| sample.ms));
                            let formatted = match latency {
                                Some(ms) if ms < 1.0 => "<1 ms".into(),
                                _ => format_ms(latency),
                            };
                            column.label(RichText::new(&formatted).size(if formatted.len() >= 6 { value_size - 5.0 } else { value_size }).strong());
                            let detail = if samples.is_empty() {
                                "Waiting for probes".into()
                            } else {
                                let missed = samples.iter().filter(|sample| sample.ms.is_none()).count();
                                format!("{:.0}% probe loss", 100.0 * missed as f64 / samples.len() as f64)
                            };
                            column.label(RichText::new(detail).size(15.0).color(MUTED))
                                                                .on_hover_text({
                                    let detail = probe_target_counts(samples.iter().copied(), true);
                                    if detail.is_empty() { "Median latency and missed ICMP replies over the last 15 seconds.".into() }
                                    else { format!("Last 15 seconds · {detail}") }
                                });
                        } else {
                            column.label(RichText::new(format_ms(game_ping)).size(value_size)
                                .color(if game_ping.is_some() { INK } else { MUTED }).strong());
                            let detail = if !in_session {
                                "Waiting for match".into()
                            } else {
                                game_loss.map_or_else(|| "Game loss unavailable".into(), |loss| format!("{loss:.1}% game loss"))
                            };
                            column.label(RichText::new(detail).size(15.0).color(if game_loss.is_some_and(|loss| loss > 0.0) { AMBER } else { MUTED }))
                                .on_hover_text("Ping and packet loss reported by the game overlay.");
                        }
                        }).response.interact(egui::Sense::click())
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text(format!("Show {} details", items[index]));
                        response.widget_info(|| egui::WidgetInfo::selected(
                            egui::WidgetType::SelectableLabel, true, selected == Some(index), items[index],
                        ));
                        if response.clicked() {
                            selected = if selected == Some(index) { None } else { Some(index) };
                        }
                    }
                });
            }
        });
        ui.data_mut(|data| {
            if let Some(index) = selected { data.insert_temp(selection_id, index); }
            else { data.remove::<usize>(selection_id); }
        });
        if let Some(index) = selected {
            ui.add_space(8.0);
            if index == 3 && in_session {
                self.connection_comparison(ui);
            } else {
                standby_panel().show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.strong(format!("{} details", items[index]));
                    if let Some(samples) = probes.get(index) {
                        let detail = probe_target_counts(samples.iter().copied(), false);
                        if detail.is_empty() { ui.label("No probe samples in the last 15 seconds."); }
                        else { ui.label(detail); }
                    } else {
                        ui.label("Game readings will appear after a match starts.");
                    }
                });
            }
        }
    }
}
