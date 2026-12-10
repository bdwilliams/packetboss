use super::{
    format_ms, glance, median, monitor, panel, Dashboard, View, AMBER, BACKGROUND, BORDER, INK,
    MINT, MUTED, PANEL, RED, TEAL,
};
use monitor::Severity;
use eframe::egui::{self, vec2, Color32, RichText, Stroke};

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
) {
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(health.label()).size(27.0).strong().color(health.color()));
        ui.label(RichText::new(match_label).strong().color(MUTED));
        if !duration.is_empty() {
            ui.label(RichText::new(duration).monospace().color(TEAL));
        }
    });
    ui.label(RichText::new(detail).color(MUTED));
}

pub fn glance_spike_banner(
    ui: &mut egui::Ui,
    time: monitor::Timestamp,
    message: &str,
    severity: Severity,
    dismiss: &mut bool,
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
                if ui.button("Dismiss").clicked() {
                    *dismiss = true;
                }
            });
            ui.add_space(4.0);
            ui.label(RichText::new(message).size(17.0).color(INK));
        });
}

pub fn glance_path_row(ui: &mut egui::Ui, path: &glance::PathSnapshot) {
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
            let describe = |(misses, total)| {
                if total == 0 { "no samples".into() } else { format!("{misses}/{total} missed") }
            };
            ui.label(RichText::new(format!(
                "ISP checks · First hop {} · Upstream {}",
                describe(path.isp_hops[0]),
                describe(path.isp_hops[1]),
            )).small().color(AMBER));
            if path.public == glance::PathLight::Ok {
                ui.label(RichText::new("Public targets replied. The ISP hop may be limiting its own replies.").small().color(MUTED));
            }
        }
    });
}

pub fn glance_metric(ui: &mut egui::Ui, value: &str, label: &str, color: Color32) {
    panel()
        .inner_margin(16)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.vertical_centered(|ui| {
                ui.label(RichText::new(value).size(36.0).strong().color(color));
                ui.label(RichText::new(label).size(15.0).color(MUTED));
            });
        });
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
    pub(super) fn navigation(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("navigation")
            .frame(
                egui::Frame::new()
                    .fill(PANEL)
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
                    if self.cod_running == Some(true) {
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
        panel().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.heading("Collector readiness");
            #[cfg(windows)]
            let ocr = if !self.cod_ocr_enabled {
                "Off in Settings"
            } else if self.cod_ocr_failed {
                "Check setup"
            } else if self.cod_ocr_worker.is_some() {
                "Reading overlay"
            } else {
                "Waiting for game"
            };
            #[cfg(not(windows))]
            let ocr = "Unavailable on this platform";
            let server = if self.candidate.is_none() {
                ("Waiting for endpoint", MUTED)
            } else if self.server_ping.is_some_and(|(_, ms, time, _)| {
                ms.is_some() && (0..=20).contains(&(now - time).num_seconds())
            }) {
                ("Reply received", MINT)
            } else {
                ("Awaiting reply", MUTED)
            };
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
                ("Game OCR", (ocr, MUTED)),
                ("Server probes", server),
            ];
            for (label, (value, color)) in rows {
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    let (dot, _) = ui.allocate_exact_size(vec2(18.0, 22.0), egui::Sense::hover());
                    ui.painter().circle_filled(dot.center(), 5.0, color);
                    ui.strong(label);
                    ui.label(RichText::new(value).color(color));
                })
                .response
                .on_hover_text(if label == "Router enrichment" {
                    router_detail.as_str()
                } else if label == "PC game discovery" {
                    self.pc_detection_status.as_str()
                } else {
                    value
                });
            }
            if standby {
                ui.separator();
                ui.collapsing("Collector details", |ui| self.diagnostics_inspector(ui));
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
        let title = if self.saving.is_some() {
            "Saving session"
        } else if self.settings.is_none() {
            "Set up monitoring"
        } else if self.auto_detect {
            "Waiting for a game"
        } else {
            "Network monitoring"
        };
        let scanning = self.auto_detect && self.settings.is_some() && self.saving.is_none();
        let width = ui.available_width();
        page_heading(ui, title);
        ui.add_space(8.0);
        let scanner = |ui: &mut egui::Ui| {
            panel().show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.vertical_centered(|ui| {
                    radar(ui, ui.available_width().min(190.0), scanning);
                    ui.label(
                        RichText::new(if scanning {
                            "Automatic detection on"
                        } else {
                            "Automatic detection idle"
                        })
                        .strong()
                        .color(if scanning { MINT } else { MUTED }),
                    );
                });
            });
        };
        let collectors = |ui: &mut egui::Ui| self.readiness(ui, true);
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
