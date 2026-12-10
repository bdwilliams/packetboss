use super::{
    format_ms, median, monitor, panel, Dashboard, Severity, View, AMBER, BACKGROUND, BORDER, MINT,
    MUTED, PANEL,
};
use eframe::egui::{self, vec2, Color32, RichText, Stroke};

#[derive(Clone, Copy)]
enum Icon {
    Home,
    Pulse,
    History,
    Bell,
    Map,
    Settings,
    Router,
    Game,
}

fn paint_icon(painter: &egui::Painter, center: egui::Pos2, icon: Icon, color: Color32) {
    let stroke = Stroke::new(1.65_f32, color);
    let point = |(x, y)| center + vec2(x, y);
    let line = |points: &[(f32, f32)]| {
        painter.add(egui::Shape::line(
            points.iter().copied().map(point).collect(),
            stroke,
        ));
    };
    let ring = |x, y, radius| {
        painter.circle_stroke(point((x, y)), radius, stroke);
    };
    match icon {
        Icon::Home => {
            line(&[(-8.0, -1.0), (0.0, -8.0), (8.0, -1.0)]);
            line(&[
                (-6.0, -2.0),
                (-6.0, 7.0),
                (-2.0, 7.0),
                (-2.0, 2.0),
                (2.0, 2.0),
                (2.0, 7.0),
                (6.0, 7.0),
                (6.0, -2.0),
            ]);
        }
        Icon::Pulse => line(&[
            (-9.0, 0.0),
            (-5.0, 0.0),
            (-2.0, -7.0),
            (2.0, 7.0),
            (5.0, 0.0),
            (9.0, 0.0),
        ]),
        Icon::History => {
            ring(0.0, 0.0, 7.0);
            line(&[(0.0, -4.0), (0.0, 0.0), (3.0, 2.0)]);
        }
        Icon::Bell => {
            line(&[
                (-7.0, 4.0),
                (-5.0, 1.0),
                (-5.0, -3.0),
                (-3.0, -6.0),
                (0.0, -7.0),
                (3.0, -6.0),
                (5.0, -3.0),
                (5.0, 1.0),
                (7.0, 4.0),
                (-7.0, 4.0),
            ]);
            line(&[(-2.0, 7.0), (2.0, 7.0)]);
        }
        Icon::Map => {
            line(&[
                (-8.0, -5.0),
                (-3.0, -7.0),
                (3.0, -4.0),
                (8.0, -6.0),
                (8.0, 6.0),
                (3.0, 8.0),
                (-3.0, 5.0),
                (-8.0, 7.0),
                (-8.0, -5.0),
            ]);
            line(&[(-3.0, -7.0), (-3.0, 5.0)]);
            line(&[(3.0, -4.0), (3.0, 8.0)]);
        }
        Icon::Settings => {
            for (y, x) in [(-5.0, -2.0), (0.0, 3.0), (5.0, 0.0)] {
                line(&[(-8.0, y), (8.0, y)]);
                painter.circle_filled(point((x, y)), 2.5, color);
            }
        }
        Icon::Router => {
            line(&[
                (-8.0, 1.0),
                (8.0, 1.0),
                (8.0, 6.0),
                (-8.0, 6.0),
                (-8.0, 1.0),
            ]);
            line(&[(-5.0, -4.0), (0.0, -7.0), (5.0, -4.0)]);
            painter.circle_filled(point((-5.0, 3.5)), 1.0, color);
        }
        Icon::Game => {
            line(&[
                (-3.0, -5.0),
                (3.0, -5.0),
                (6.0, -3.0),
                (8.0, 5.0),
                (5.0, 6.0),
                (2.0, 3.0),
                (-2.0, 3.0),
                (-5.0, 6.0),
                (-8.0, 5.0),
                (-6.0, -3.0),
                (-3.0, -5.0),
            ]);
            line(&[(-6.0, -1.0), (-2.0, -1.0)]);
            line(&[(-4.0, -3.0), (-4.0, 1.0)]);
            painter.circle_filled(point((4.0, -1.0)), 1.15, color);
        }
    }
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

fn radar(ui: &mut egui::Ui, size: f32, scanning: bool) {
    let (rect, _) = ui.allocate_exact_size(vec2(size, size), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    let center = rect.center();
    let radius = size * 0.44;
    let angle = ui.input(|input| input.time as f32) * 0.85;
    let direction = |offset: f32| vec2((angle - offset).cos(), (angle - offset).sin());
    painter.circle_filled(center, radius, Color32::from_rgb(7, 39, 44));
    for step in 0..24 {
        if scanning {
            let offset = step as f32 * 0.03;
            painter.add(egui::Shape::convex_polygon(
                vec![
                    center,
                    center + direction(offset) * radius,
                    center + direction(offset + 0.03) * radius,
                ],
                MINT.gamma_multiply(0.26 * (1.0 - step as f32 / 24.0)),
                Stroke::NONE,
            ));
        }
    }
    let grid = Stroke::new(1.0_f32, MINT.gamma_multiply(0.4));
    for ring in [0.33, 0.66, 1.0] {
        painter.circle_stroke(center, radius * ring, grid);
    }
    painter.line_segment(
        [center - vec2(radius, 0.0), center + vec2(radius, 0.0)],
        grid,
    );
    painter.line_segment(
        [center - vec2(0.0, radius), center + vec2(0.0, radius)],
        grid,
    );
    painter.circle_filled(center, 4.0, MINT);
    if scanning {
        painter.line_segment(
            [center, center + direction(0.0) * radius],
            Stroke::new(2.0_f32, MINT),
        );
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(32));
    }
}

impl Dashboard {
    pub(super) fn sidebar(&mut self, ctx: &egui::Context) {
        let wide = ctx.screen_rect().width() >= 930.0;
        let width = if wide { 176.0 } else { 122.0 };
        let live = self.capture.is_some() || self.external.is_some();
        egui::SidePanel::left("navigation")
            .exact_width(width)
            .resizable(false)
            .frame(egui::Frame::new().fill(PANEL).inner_margin(10))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if wide {
                        if let Some(icon) = &self.icon {
                            ui.image((icon.id(), vec2(24.0, 24.0)));
                        }
                    }
                    ui.label(
                        RichText::new("PacketBoss")
                            .size(if wide { 21.0 } else { 17.0 })
                            .strong(),
                    );
                });
                if wide {
                    ui.label(RichText::new("Game network monitor").color(MUTED));
                }
                ui.add_space(24.0);
                let issues = self
                    .notes
                    .iter()
                    .filter(|event| event.severity != Severity::Info)
                    .count();
                let events = if issues == 0 {
                    "Events".into()
                } else {
                    format!("Events  ({issues})")
                };
                for (view, label, icon) in [
                    (
                        View::Live,
                        if live { "Live Session" } else { "Dashboard" },
                        if live { Icon::Pulse } else { Icon::Home },
                    ),
                    (View::History, "Sessions", Icon::History),
                    (View::Events, &events, Icon::Bell),
                    (View::Map, "Archive Map", Icon::Map),
                    (View::Settings, "Settings", Icon::Settings),
                ] {
                    let selected = self.view == view;
                    ui.push_id(label, |ui| {
                        let (rect, response) = ui.allocate_exact_size(
                            vec2(ui.available_width(), 42.0),
                            egui::Sense::click(),
                        );
                        let painter = ui.painter_at(rect);
                        let color = if selected { MINT } else { MUTED };
                        if selected || response.hovered() || response.has_focus() {
                            painter.rect_filled(
                                rect,
                                8,
                                if selected {
                                    Color32::from_rgb(19, 66, 67)
                                } else {
                                    BORDER.gamma_multiply(0.45)
                                },
                            );
                        }
                        let inset = if wide { 10.0 } else { 6.0 };
                        paint_icon(
                            &painter,
                            egui::pos2(rect.left() + inset + 9.0, rect.center().y),
                            icon,
                            color,
                        );
                        painter.text(
                            egui::pos2(rect.left() + inset + 27.0, rect.center().y),
                            egui::Align2::LEFT_CENTER,
                            label,
                            egui::FontId::proportional(if wide { 15.0 } else { 12.0 }),
                            color,
                        );
                        response.widget_info(|| {
                            egui::WidgetInfo::selected(
                                egui::WidgetType::SelectableLabel,
                                true,
                                selected,
                                label,
                            )
                        });
                        if response.clicked() {
                            self.selected_server = None;
                            self.view = view;
                        }
                    });
                }
                let bottom = ui.max_rect().bottom() - 22.0;
                if ui.cursor().top() < bottom {
                    ui.add_space(bottom - ui.cursor().top());
                }
                let monitoring = self.probe_engine.is_some();
                let (dot, response) =
                    ui.allocate_exact_size(vec2(20.0, 16.0), egui::Sense::hover());
                ui.painter().circle_filled(
                    dot.center(),
                    5.0,
                    if monitoring { MINT } else { AMBER },
                );
                let text = if monitoring {
                    "Network monitoring active"
                } else {
                    "Monitoring setup required"
                };
                response
                    .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, text));
                response.on_hover_text(text);
            });
    }

    pub(super) fn readiness(&self, ui: &mut egui::Ui) {
        let now = monitor::now();
        let probes_ready = self
            .probes
            .iter()
            .any(|probe| (0..=10).contains(&(now - probe.time).num_seconds()));
        let router_ready = self.router_online == Some(true)
            && self
                .router_last_verified
                .is_some_and(|time| (0..=15).contains(&(now - time).num_seconds()));
        let ready = |enabled| {
            if enabled {
                ("Ready", MINT)
            } else {
                ("Waiting", MUTED)
            }
        };
        let detection = if !self.auto_detect {
            ("Manual", MUTED)
        } else if router_ready {
            ("Ready", MINT)
        } else {
            ("Waiting for router", AMBER)
        };
        let router = match (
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
        };
        let router_detail = if self.settings.is_none() {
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
        panel().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let rows = [
                ("Network monitoring", Icon::Pulse, ready(probes_ready)),
                ("Router connection", Icon::Router, router),
                ("Game detection", Icon::Game, detection),
                (
                    "Event monitoring",
                    Icon::Bell,
                    ready(self.probe_engine.is_some()),
                ),
            ];
            for (index, (label, icon, (value, color))) in rows.into_iter().enumerate() {
                if index > 0 {
                    ui.separator();
                }
                ui.add_space(4.0);
                let response = ui
                    .horizontal(|ui| {
                        let (rect, _) =
                            ui.allocate_exact_size(vec2(24.0, 24.0), egui::Sense::hover());
                        paint_icon(ui.painter(), rect.center(), icon, MINT);
                        ui.label(RichText::new(label).strong().size(16.0));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            status(ui, value, color)
                        });
                    })
                    .response;
                ui.add_space(4.0);
                if index == 1 && !router_detail.is_empty() {
                    response.on_hover_text(&router_detail);
                }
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
        let (state, title, detail) = if self.saving.is_some() {
            (
                "ARCHIVING",
                "Saving session",
                "Recording resumes when another game is detected.",
            )
        } else if self.settings.is_none() {
            (
                "SETUP",
                "Set up monitoring",
                "Check the workspace and monitor settings.",
            )
        } else if self.auto_detect {
            (
                "STANDBY",
                "Waiting for a game",
                "Automatically monitoring for game sessions.",
            )
        } else {
            (
                "STANDBY",
                "Network monitoring",
                "Start a manual capture or enable automatic detection.",
            )
        };
        let scanning = self.auto_detect && self.settings.is_some() && self.saving.is_none();
        let width = ui.available_width();
        let standby_copy = |ui: &mut egui::Ui| hero(ui, state, title, detail);
        standby_copy(ui);
        ui.add_space(12.0);
        let scanner = |ui: &mut egui::Ui| {
            panel().show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.vertical_centered(|ui| {
                    radar(ui, ui.available_width().min(190.0), scanning);
                    ui.label(if scanning {
                        "Automatic detection on"
                    } else {
                        "Automatic detection idle"
                    });
                });
            });
        };
        let collectors = |ui: &mut egui::Ui| {
            ui.heading("Collector readiness");
            self.readiness(ui);
            #[cfg(windows)]
            ui.label(format!("Game OCR · {}", self.cod_ocr_status));
            ui.label("Server probes · Waiting for endpoint");
            ui.collapsing("Collector details", |ui| self.diagnostics_inspector(ui));
        };
        if width >= 660.0 {
            ui.columns(2, |columns| {
                scanner(&mut columns[0]);
                collectors(&mut columns[1]);
            });
        } else {
            scanner(ui);
            collectors(ui);
        }

        if !self.router_status.is_empty() && !self.router_status.starts_with("Watching router") {
            ui.label(RichText::new(&self.router_status).color(MUTED));
        }
        ui.add_space(20.0);
        let cutoff = monitor::now() - chrono::Duration::seconds(60);
        ui.columns(2, |columns| {
            for (column, (label, target)) in columns.iter_mut().zip([
                (
                    "Internet latency",
                    monitor::public as fn(&monitor::Probe) -> bool,
                ),
                ("Router latency", |probe: &monitor::Probe| {
                    probe.target == "Router"
                }),
            ]) {
                let values: Vec<_> = self
                    .probes
                    .iter()
                    .filter(|probe| {
                        probe.time >= cutoff
                            && probe.method == monitor::Method::Icmp
                            && target(probe)
                    })
                    .filter_map(|probe| probe.ms)
                    .collect();
                panel().show(column, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.label(RichText::new(label).color(MUTED));
                    ui.label(
                        RichText::new(format_ms(median(values.iter().copied())))
                            .strong()
                            .size(34.0)
                            .color(MINT),
                    );
                    let (rect, _) = ui.allocate_exact_size(
                        vec2(ui.available_width(), 26.0),
                        egui::Sense::hover(),
                    );
                    if values.len() > 1 {
                        let range = values
                            .iter()
                            .copied()
                            .fold((f64::INFINITY, 0.0_f64), |(lo, hi), value| {
                                (lo.min(value), hi.max(value))
                            });
                        let points: Vec<_> = values
                            .iter()
                            .enumerate()
                            .map(|(index, value)| {
                                egui::pos2(
                                    rect.left()
                                        + rect.width() * index as f32 / (values.len() - 1) as f32,
                                    rect.bottom()
                                        - 4.0
                                        - (rect.height() - 8.0)
                                            * ((value - range.0) / (range.1 - range.0).max(1.0))
                                                as f32,
                                )
                            })
                            .collect();
                        ui.painter().hline(
                            rect.x_range(),
                            rect.bottom(),
                            Stroke::new(1.0_f32, BORDER),
                        );
                        ui.painter()
                            .add(egui::Shape::line(points, Stroke::new(2.0_f32, MINT)));
                    }
                });
            }
        });
        ui.collapsing("Internet probe targets", |ui| {
            internet_probe_readings(ui, &self.probes, cutoff)
        });
        ui.add_space(12.0);
        ui.horizontal_wrapped(|ui| {
            self.manual_recording(ui);
            if ui.button("Setup and overrides").clicked() {
                self.view = View::Settings;
            }
        });
    }
}
