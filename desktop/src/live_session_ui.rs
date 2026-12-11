use super::{
    dashboard_ui, format_duration, format_ms, glance, median, monitor, panel, Dashboard, View, AMBER,
    BACKGROUND, BORDER, INK, MINT, MUTED, RED,
};
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, FontId, Layout, Pos2, Rect, RichText, Sense, Stroke,
    StrokeKind, Ui,
};
use monitor::{Method, Severity, Timestamp};
use crate::server::LatencyTarget;

const CARD: Color32 = Color32::from_rgb(18, 24, 32);
const CARD_BORDER: Color32 = Color32::from_rgb(42, 50, 61);
const WAITING_DOT: Color32 = Color32::from_rgb(140, 150, 163);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Waiting,
    MatchActive,
}

struct PathRow {
    label: &'static str,
    status: &'static str,
    status_color: Color32,
    result: String,
}

pub fn sidebar_nav(app: &mut Dashboard, ctx: &egui::Context) {
    egui::SidePanel::left("packetboss_nav")
        .resizable(false)
        .exact_width(200.0)
        .frame(
            egui::Frame::new()
                .fill(Color32::from_rgb(14, 17, 22))
                .inner_margin(egui::Margin::symmetric(12, 16)),
        )
        .show(ctx, |ui| {
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    if let Some(icon) = &app.icon {
                        ui.image((icon.id(), vec2(28.0, 28.0)));
                    }
                    ui.add_space(4.0);
                    ui.label(RichText::new("PacketBoss").size(19.0).strong().color(INK));
                });
                ui.add_space(20.0);
                for (view, label, icon) in [
                    (View::Live, "Live", draw_live_icon as fn(&mut Ui)),
                    (View::History, "Sessions", draw_sessions_icon),
                    (View::Settings, "Settings", draw_settings_icon),
                ] {
                    let selected = app.view == view && app.selected_server.is_none();
                    if nav_item(ui, selected, label, icon).clicked() {
                        app.selected_server = None;
                        app.view = view;
                    }
                    ui.add_space(4.0);
                }
                ui.add_space(12.0);
                ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                    #[cfg(windows)]
                    {
                        let (label, color) = if app.packet_monitor_elevated {
                            ("Administrator", MINT)
                        } else {
                            ("Standard user", MUTED)
                        };
                        ui.label(RichText::new(label).small().color(color));
                    }
                    let monitoring = app.probe_engine.is_some();
                    ui.horizontal(|ui| {
                        let (dot, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
                        ui.painter().circle_filled(
                            dot.center(),
                            4.0,
                            if monitoring { MINT } else { AMBER },
                        );
                        ui.label(
                            RichText::new(if monitoring {
                                "Monitoring active"
                            } else {
                                "Setup required"
                            })
                            .small()
                            .color(MUTED),
                        );
                    });
                });
            });
        });
}

fn nav_item(
    ui: &mut Ui,
    selected: bool,
    label: &str,
    icon: impl FnOnce(&mut Ui),
) -> egui::Response {
    let response = panel()
        .fill(if selected { MINT } else { Color32::TRANSPARENT })
        .stroke(Stroke::new(
            1.0,
            if selected {
                MINT
            } else {
                Color32::TRANSPARENT
            },
        ))
        .inner_margin(egui::Margin::symmetric(12, 10))
        .corner_radius(10)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let color = if selected { BACKGROUND } else { INK };
                icon(ui);
                ui.label(RichText::new(label).size(15.0).strong().color(color));
            });
        })
        .response
        .interact(Sense::click());
    response
}

fn draw_live_icon(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
    let stroke = Stroke::new(1.8, ui.style().visuals.text_color());
    let c = rect.center();
    let points: [Pos2; 5] = [
        pos2(c.x - 7.0, c.y + 2.0),
        pos2(c.x - 3.0, c.y - 4.0),
        pos2(c.x, c.y + 1.0),
        pos2(c.x + 4.0, c.y - 2.0),
        pos2(c.x + 7.0, c.y + 3.0),
    ];
    ui.painter().add(egui::Shape::line(points.to_vec(), stroke));
}

fn draw_sessions_icon(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
    let c = rect.center();
    let stroke = Stroke::new(1.6, ui.style().visuals.text_color());
    ui.painter().circle_stroke(c, 6.0, stroke);
    ui.painter().line_segment([pos2(c.x, c.y - 6.0), pos2(c.x, c.y - 2.0)], stroke);
}

fn draw_settings_icon(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
    let c = rect.center();
    let stroke = Stroke::new(1.6, ui.style().visuals.text_color());
    ui.painter().circle_stroke(c, 5.5, stroke);
    for angle in [0.0_f32, 45.0, 90.0, 135.0] {
        let rad = angle.to_radians();
        let inner = pos2(c.x + rad.cos() * 3.0, c.y + rad.sin() * 3.0);
        let outer = pos2(c.x + rad.cos() * 7.0, c.y + rad.sin() * 7.0);
        ui.painter().line_segment([inner, outer], stroke);
    }
}

fn metric_card(
    ui: &mut Ui,
    title: &str,
    subtitle: &str,
    left: (String, &'static str),
    right: (String, &'static str),
) {
    egui::Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0, CARD_BORDER))
        .inner_margin(egui::Margin::symmetric(20, 18))
        .corner_radius(10)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new(title).size(13.0).strong().color(MUTED));
            ui.label(RichText::new(subtitle).size(12.0).color(MUTED));
            ui.add_space(12.0);
            ui.columns(2, |cols| {
                for (col, (value, caption)) in cols.iter_mut().zip([left, right]) {
                    col.label(
                        RichText::new(&value)
                            .size(34.0)
                            .strong()
                            .font(egui::FontId::new(
                                34.0,
                                egui::FontFamily::Name("Barlow Semi Condensed".into()),
                            )),
                    );
                    col.label(RichText::new(caption).size(12.0).color(MUTED));
                }
            });
        });
}

fn path_status(light: glance::PathLight) -> (&'static str, Color32) {
    match light {
        glance::PathLight::Ok => ("OK", MINT),
        glance::PathLight::Degraded => ("WATCH", AMBER),
        glance::PathLight::Down => ("WATCH", AMBER),
        glance::PathLight::Unknown => ("WAITING", WAITING_DOT),
    }
}

fn seconds_ago(now: Timestamp, sample: Timestamp) -> String {
    let seconds = (now - sample).num_seconds().max(0);
    if seconds <= 1 {
        "1s ago".into()
    } else {
        format!("{seconds}s ago")
    }
}

fn path_rows(app: &Dashboard, now: Timestamp, phase: Phase) -> Vec<PathRow> {
    let path = glance::path_snapshot(&app.probes, now, 15);
    let pings = dashboard_ui::recent_path_pings(&app.probes, now);
    let labels = ["PC → Router", "ISP", "Public internet", "Game server"];
    let lights = [path.router, path.isp, path.public];
    let counts = crate::network_check_counts(&app.probes, now);
    let mut rows = Vec::with_capacity(4);
    for (index, label) in labels.iter().take(3).enumerate() {
        let (status, color) = path_status(lights[index]);
        let result = match pings[index] {
            Some(ms) if lights[index] == glance::PathLight::Degraded => {
                let (missed, total) = counts[index];
                format!(
                    "{} missed probes · {:.0} ms",
                    missed,
                    ms
                )
            }
            Some(ms) => format!("{:.0} ms", ms),
            None => "—".into(),
        };
        rows.push(PathRow {
            label,
            status,
            status_color: color,
            result,
        });
    }
    let (status, color, result) = if phase == Phase::MatchActive && app.candidate.is_some() {
        let end = now;
        let (latency, _) = app.server_latency_primary(end);
        (
            "OK",
            MINT,
            format!("{latency} · endpoint confirmed"),
        )
    } else {
        (
            "WAITING",
            WAITING_DOT,
            "No match endpoint detected".to_owned(),
        )
    };
    rows.push(PathRow {
        label: "Game server",
        status,
        status_color: color,
        result,
    });
    rows
}

fn signal_path_table(ui: &mut Ui, rows: &[PathRow]) {
    ui.label(
        RichText::new("WHERE THE SIGNAL CHANGES")
            .size(12.0)
            .strong()
            .color(MUTED),
    );
    ui.add_space(8.0);
    egui::Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0, CARD_BORDER))
        .inner_margin(egui::Margin::symmetric(16, 12))
        .corner_radius(10)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.add_sized([150.0, 20.0], egui::Label::new(RichText::new("PATH").small().color(MUTED)));
                ui.add_sized([90.0, 20.0], egui::Label::new(RichText::new("STATUS").small().color(MUTED)));
                ui.label(RichText::new("RESULT").small().color(MUTED));
            });
            ui.add_space(6.0);
            for row in rows {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.add_sized(
                        [150.0, 22.0],
                        egui::Label::new(RichText::new(row.label).color(INK)),
                    );
                    ui.horizontal(|ui| {
                        ui.set_min_width(90.0);
                        let (dot, _) = ui.allocate_exact_size(vec2(10.0, 16.0), Sense::hover());
                        ui.painter()
                            .circle_filled(dot.center(), 4.0, row.status_color);
                        ui.label(
                            RichText::new(row.status)
                                .size(12.0)
                                .strong()
                                .color(row.status_color),
                        );
                    });
                    ui.label(RichText::new(&row.result).color(MUTED));
                });
            }
        });
}

fn recent_event_banner(ui: &mut Ui, app: &Dashboard) {
    let event = app.notes.iter().find(|event| {
        glance::event_is_spike_worthy(&event.summary, event.severity)
            || event.summary.contains("Game-reported")
    });
    let Some(event) = event else {
        return;
    };
    ui.label(
        RichText::new("RECENT EVENT")
            .size(12.0)
            .strong()
            .color(MUTED),
    );
    ui.add_space(6.0);
    egui::Frame::new()
        .fill(Color32::from_rgb(42, 22, 28))
        .stroke(Stroke::new(1.0, RED.gamma_multiply(0.5)))
        .inner_margin(egui::Margin::symmetric(16, 14))
        .corner_radius(10)
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                egui::Frame::new()
                    .fill(RED)
                    .inner_margin(egui::Margin::symmetric(8, 4))
                    .corner_radius(6)
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new("GAME IMPACT")
                                .size(11.0)
                                .strong()
                                .color(BACKGROUND),
                        );
                    });
                let summary = if let Some(detail) = event.detail.strip_prefix("Call of Duty reported ") {
                    format!(
                        "{} · {}",
                        event.time.format("%I:%M:%S %p"),
                        detail.split('.').next().unwrap_or(detail)
                    )
                } else {
                    format!(
                        "{} · {}",
                        event.time.format("%I:%M:%S %p"),
                        event.summary
                    )
                };
                ui.label(RichText::new(summary).color(INK));
            });
        });
}

fn standby_banner(ui: &mut Ui) {
    ui.label(
        RichText::new("STANDBY")
            .size(12.0)
            .strong()
            .color(MUTED),
    );
    ui.add_space(6.0);
    egui::Frame::new()
        .fill(Color32::from_rgb(22, 26, 32))
        .stroke(Stroke::new(1.0, CARD_BORDER))
        .inner_margin(egui::Margin::symmetric(0, 14))
        .corner_radius(10)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let (stripe, _) = ui.allocate_exact_size(vec2(4.0, 36.0), Sense::hover());
                ui.painter().rect_filled(stripe, 2.0, MINT);
                ui.add_space(8.0);
                ui.label(
                    RichText::new("Waiting for game traffic · network checks are running")
                        .color(MUTED),
                );
            });
        });
}

fn probe_loss_percent(app: &Dashboard, end: Timestamp) -> String {
    let start = end - chrono::Duration::seconds(15);
    let window: Vec<_> = app
        .probes
        .iter()
        .filter(|p| (start..=end).contains(&p.time) && p.method == Method::Icmp)
        .collect();
    if window.is_empty() {
        return "—".into();
    }
    let missed = window.iter().filter(|p| p.ms.is_none()).count();
    format!("{:.0}%", 100.0 * missed as f64 / window.len() as f64)
}

fn session_header(
    ui: &mut Ui,
    phase: Phase,
    recording_duration: Option<&str>,
    details_open: &mut bool,
) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(RichText::new("LIVE SESSION").size(26.0).strong());
            ui.horizontal(|ui| {
                let (dot_color, status, detail) = match phase {
                    Phase::MatchActive => (MINT, "MATCH ACTIVE", recording_duration.unwrap_or("")),
                    Phase::Waiting => (
                        WAITING_DOT,
                        "WAITING FOR MATCH",
                        "NETWORK MONITORING ACTIVE",
                    ),
                };
                let (dot, _) = ui.allocate_exact_size(vec2(10.0, 14.0), Sense::hover());
                ui.painter().circle_filled(dot.center(), 4.0, dot_color);
                ui.label(RichText::new(status).strong().color(INK));
                if !detail.is_empty() {
                    ui.label(RichText::new(detail).color(MUTED));
                }
            });
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let label = if *details_open {
                "Hide session details"
            } else {
                "Full session details"
            };
            if ui
                .button(label)
                .on_hover_text("Connection comparison, charts, map, and diagnostics")
                .clicked()
            {
                *details_open = !*details_open;
            }
        });
    });
    ui.add_space(16.0);
}

pub fn render(app: &mut Dashboard, ui: &mut Ui, phase: Phase, details_open: &mut bool) {
    let now = monitor::now();
    let recording = app.capture.is_some() || app.external.is_some();
    let duration = app.capture.as_ref().map(|capture| {
        format!(
            "RECORDING {}",
            format_duration((now - capture.started).num_seconds())
        )
    });
    session_header(ui, phase, duration.as_deref(), details_open);

    ui.columns(2, |cols| {
        match phase {
            Phase::MatchActive => {
                #[cfg(windows)]
                let telemetry_ago = app
                    .cod_ocr_latest
                    .newest_time()
                    .map(|t| seconds_ago(now, t));
                #[cfg(not(windows))]
                let telemetry_ago: Option<String> = None;
                let game = app.session_game();
                let subtitle = telemetry_ago
                    .map(|ago| format!("{game} telemetry · {ago}"))
                    .unwrap_or_else(|| format!("{game} telemetry"));
                let loss = {
                    #[cfg(windows)]
                    {
                        (app.cod_ocr_enabled && game == "Call of Duty")
                            .then(|| app.cod_ocr_latest.loss(now))
                            .flatten()
                    }
                    #[cfg(not(windows))]
                    {
                        None::<f64>
                    }
                };
                metric_card(
                    &mut cols[0],
                    "GAME REPORTS",
                    &subtitle,
                    (format_ms(app.overlay_latency()), "Game latency (RTT)"),
                    (
                        loss.map(|v| format!("{v:.0}%"))
                            .unwrap_or_else(|| "—".into()),
                        "Packet loss",
                    ),
                );
                let (probe_latency, _) = app.server_latency_primary(now);
                let probe_ago = app
                    .server_probe_history
                    .iter()
                    .rev()
                    .find(|s| (0..=20).contains(&(now - s.time).num_seconds()))
                    .map(|s| seconds_ago(now, s.time))
                    .unwrap_or_else(|| "—".into());
                let target = app
                    .candidate
                    .as_ref()
                    .and_then(|e| LatencyTarget::from_key(&e.key(), &e.transport));
                let probe_loss = if let Some(target) = target {
                    let start = now - chrono::Duration::seconds(15);
                    let attempts: Vec<_> = app
                        .server_probe_history
                        .iter()
                        .filter(|s| {
                            s.target == target
                                && (start..=now).contains(&s.time)
                                && s.method.counts_as_probe_miss()
                        })
                        .collect();
                    if attempts.is_empty() {
                        "—".into()
                    } else {
                        let missed = attempts.iter().filter(|s| s.ms.is_none()).count();
                        format!("{:.0}%", 100.0 * missed as f64 / attempts.len() as f64)
                    }
                } else {
                    probe_loss_percent(app, now)
                };
                metric_card(
                    &mut cols[1],
                    "PACKETBOSS CHECKS",
                    &format!("Direct server probe · {probe_ago}"),
                    (probe_latency, "Probe latency (RTT)"),
                    (probe_loss, "Probe loss"),
                );
            }
            Phase::Waiting => {
                metric_card(
                    &mut cols[0],
                    "GAME REPORTS",
                    "Waiting for in-game telemetry",
                    ("—".into(), "Ping"),
                    ("—".into(), "Packet loss"),
                );
                let public = format_ms(dashboard_ui::recent_path_pings(&app.probes, now)[2]);
                let ago = app
                    .probes
                    .iter()
                    .rev()
                    .find(|p| p.method == Method::Icmp && (0..=5).contains(&(now - p.time).num_seconds()))
                    .map(|p| seconds_ago(now, p.time))
                    .unwrap_or_else(|| "—".into());
                metric_card(
                    &mut cols[1],
                    "PACKETBOSS CHECKS",
                    &format!("Network path probes · updated {ago}"),
                    (public, "Public latency"),
                    (probe_loss_percent(app, now), "Probe loss"),
                );
            }
        }
    });
    ui.add_space(16.0);
    let rows = path_rows(app, now, phase);
    signal_path_table(ui, &rows);
    ui.add_space(14.0);
    match phase {
        Phase::MatchActive => recent_event_banner(ui, app),
        Phase::Waiting => standby_banner(ui),
    }
    ui.add_space(14.0);
    let title = if phase == Phase::MatchActive {
        "LAST 3 MINUTES"
    } else {
        "NETWORK READINESS · LAST 3 MINUTES"
    };
    ui.label(RichText::new(title).size(12.0).strong().color(MUTED));
    ui.add_space(8.0);
    egui::Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0, CARD_BORDER))
        .inner_margin(16)
        .corner_radius(10)
        .show(ui, |ui| {
            let legends = trend_chart(ui, app, now, phase, 220.0);
            ui.horizontal(|ui| {
                for (color, label) in legends {
                    legend_dot(ui, color, label);
                }
            });
        });

    if recording && phase == Phase::Waiting {
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            let can_start = app.settings.is_some() && app.probe_engine.is_some() && app.saving.is_none();
            if ui
                .add_enabled(
                    can_start,
                    egui::Button::new(RichText::new("I'm in a match").strong().color(BACKGROUND))
                        .fill(MINT),
                )
                .clicked()
            {
                app.start();
                app.manual_cod_match = true;
                app.add_event(
                    "Match manually confirmed".into(),
                    Severity::Info,
                    "Recording began at the player's request.".into(),
                );
            }
        });
    }

    if *details_open {
        ui.add_space(16.0);
        app.render_session_details(ui);
    }

    let _ = recording;
}

fn trend_chart(
    ui: &mut Ui,
    app: &Dashboard,
    now: Timestamp,
    phase: Phase,
    height: f32,
) -> Vec<(Color32, &'static str)> {
    let width = ui.available_width().max(200.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let painter = ui.painter_at(rect);
    let plot = Rect::from_min_max(
        pos2(rect.left() + 44.0, rect.top() + 22.0),
        pos2(rect.right() - 44.0, rect.bottom() - 26.0),
    );
    let start = now - chrono::Duration::seconds(180);
    let span = 180.0_f32;

    let bucket_seconds = 15;
    let mut buckets: std::collections::BTreeMap<i64, Vec<&monitor::Probe>> =
        std::collections::BTreeMap::new();
    for probe in app.probes.iter().filter(|p| {
        p.time >= start && p.method == Method::Icmp
    }) {
        let offset = (probe.time - start).num_seconds();
        let bucket = offset / bucket_seconds * bucket_seconds;
        buckets.entry(bucket).or_default().push(probe);
    }

    let router_series: Vec<(f32, f64)> = buckets
        .iter()
        .filter_map(|(sec, rows)| {
            median(
                rows.iter()
                    .filter(|p| p.target == "Router")
                    .filter_map(|p| p.ms),
            )
            .map(|ms| (*sec as f32, ms))
        })
        .collect();
    let public_series: Vec<(f32, f64)> = buckets
        .iter()
        .filter_map(|(sec, rows)| {
            median(
                rows.iter()
                    .filter(|p| monitor::public(p))
                    .filter_map(|p| p.ms),
            )
            .map(|ms| (*sec as f32, ms))
        })
        .collect();

    let target = app
        .candidate
        .as_ref()
        .and_then(|e| LatencyTarget::from_key(&e.key(), &e.transport));
    let server_series: Vec<(f32, f64)> = app
        .server_probe_history
        .iter()
        .filter(|s| {
            Some(s.target) == target && s.time >= start && s.ms.is_some()
        })
        .map(|s| ((s.time - start).num_seconds() as f32, s.ms.unwrap()))
        .collect();

  let loss_series: Vec<(f32, f64)> = app
        .notes
        .iter()
        .filter(|e| e.time >= start && e.summary.contains("Game-reported"))
        .filter_map(|e| {
            e.detail
                .split_whitespace()
                .find_map(|tok| tok.strip_suffix("%"))
                .and_then(|v| v.parse::<f64>().ok())
                .map(|loss| ((e.time - start).num_seconds() as f32, loss))
        })
        .collect();

    let top_rtt = 60.0_f64;
    let top_loss = 5.0_f64;
    let scale_x = |sec: f32| plot.left() + sec / span * plot.width();
    let scale_y_rtt = |v: f64| plot.bottom() - (v / top_rtt) as f32 * plot.height();
    let scale_y_loss = |v: f64| plot.bottom() - (v / top_loss) as f32 * plot.height();

    painter.text(
        rect.left_top() + vec2(0.0, 4.0),
        Align2::LEFT_TOP,
        "RTT (ms)",
        FontId::proportional(10.0),
        MUTED,
    );
    painter.text(
        pos2(rect.right(), rect.top()),
        Align2::RIGHT_TOP,
        "Loss (%)",
        FontId::proportional(10.0),
        MUTED,
    );

    for tick in 0..=4 {
        let value = top_rtt * tick as f64 / 4.0;
        let y = scale_y_rtt(value);
        painter.hline(plot.x_range(), y, Stroke::new(1.0, BORDER.gamma_multiply(0.6)));
        painter.text(
            pos2(plot.left() - 4.0, y),
            Align2::RIGHT_CENTER,
            format!("{value:.0}"),
            FontId::monospace(9.0),
            MUTED,
        );
    }
    for tick in 0..=4 {
        let value = top_loss * tick as f64 / 4.0;
        let y = scale_y_loss(value);
        painter.text(
            pos2(plot.right() + 4.0, y),
            Align2::LEFT_CENTER,
            format!("{value:.1}"),
            FontId::monospace(9.0),
            MUTED,
        );
    }
    for tick in 0..=4 {
        let offset = (span * tick as f32 / 4.0) as i64;
        let x = scale_x(offset as f32);
        painter.vline(x, plot.y_range(), Stroke::new(1.0, BORDER.gamma_multiply(0.6)));
        painter.text(
            pos2(x, plot.bottom() + 4.0),
            match tick {
                0 => Align2::LEFT_TOP,
                4 => Align2::RIGHT_TOP,
                _ => Align2::CENTER_TOP,
            },
            (start + chrono::Duration::seconds(offset))
                .format("%H:%M:%S")
                .to_string(),
            FontId::monospace(9.0),
            MUTED,
        );
    }

    let mut draw_line = |series: &[(f32, f64)], color: Color32, top: f64| {
        let mut previous: Option<Pos2> = None;
        for (x, y) in series {
            let point = pos2(
                scale_x(*x),
                plot.bottom() - (*y / top) as f32 * plot.height(),
            );
            if let Some(prev) = previous {
                painter.line_segment([prev, point], Stroke::new(2.0, color));
            }
            painter.circle_filled(point, 2.5, color);
            previous = Some(point);
        }
    };
    let mut draw_loss_line = |series: &[(f32, f64)], color: Color32| {
        let mut previous: Option<Pos2> = None;
        for (x, y) in series {
            let point = pos2(
                scale_x(*x),
                plot.bottom() - (*y / top_loss) as f32 * plot.height(),
            );
            if let Some(prev) = previous {
                painter.line_segment([prev, point], Stroke::new(2.0, color));
            }
            painter.circle_filled(point, 2.5, color);
            previous = Some(point);
        }
    };

    let legends = if phase == Phase::MatchActive {
        draw_line(&server_series, MINT, top_rtt);
        draw_loss_line(&loss_series, AMBER);
        vec![
            (MINT, "Server RTT (ms)"),
            (AMBER, "Game loss (%)"),
        ]
    } else {
        draw_line(&router_series, MINT, top_rtt);
        draw_line(&public_series, AMBER, top_rtt);
        vec![
            (MINT, "Router RTT (ms)"),
            (AMBER, "Public RTT (ms)"),
        ]
    };

    if router_series.is_empty() && public_series.is_empty() && server_series.is_empty() {
        painter.text(
            plot.center(),
            Align2::CENTER_CENTER,
            "Waiting for probe samples",
            FontId::proportional(12.0),
            MUTED,
        );
    }
    painter.rect_stroke(plot, 0.0, Stroke::new(1.0, BORDER), StrokeKind::Inside);
    legends
}

fn legend_dot(ui: &mut Ui, color: Color32, label: &str) {
    ui.horizontal(|ui| {
        let (dot, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
        ui.painter().circle_filled(dot.center(), 4.0, color);
        ui.label(RichText::new(label).small().color(MUTED));
    });
    ui.add_space(8.0);
}