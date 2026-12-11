use super::{
    dashboard_ui, format_duration, format_ms, glance, median, monitor, Dashboard, View, AMBER,
    BACKGROUND, INK, MINT, RED,
};
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, FontId, Grid, Layout, Pos2, Rect, RichText, Sense,
    Stroke, StrokeKind, Ui,
};
use monitor::{Method, Severity, Timestamp};
use crate::server::LatencyTarget;

const PAGE_BG: Color32 = Color32::from_rgb(11, 14, 18);
const SIDEBAR_BG: Color32 = Color32::from_rgb(13, 16, 21);
const SIDEBAR_BORDER: Color32 = Color32::from_rgb(32, 38, 48);
const CARD: Color32 = Color32::from_rgb(17, 21, 27);
const CARD_BORDER: Color32 = Color32::from_rgb(38, 45, 56);
const LABEL: Color32 = Color32::from_rgb(124, 136, 152);
const WAITING_DOT: Color32 = Color32::from_rgb(120, 128, 140);
const CONTENT_MAX_WIDTH: f32 = 1040.0;
const CARD_MIN_HEIGHT: f32 = 148.0;
const SECTION_GAP: f32 = 22.0;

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

fn section_heading(ui: &mut Ui, text: &str) {
    ui.label(
        RichText::new(text)
            .size(11.0)
            .strong()
            .color(LABEL),
    );
}

fn card_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0_f32, CARD_BORDER))
        .inner_margin(egui::Margin::symmetric(22, 20))
        .corner_radius(12)
}

fn metric_value(ui: &mut Ui, value: &str) {
    let size = if value.len() > 10 { 28.0 } else { 40.0 };
    ui.add(
        egui::Label::new(
            dashboard_ui::counter(value, size).color(INK),
        )
        .truncate(),
    );
}

fn ghost_button(ui: &mut Ui, label: &str) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(label).size(13.0).color(INK))
            .fill(Color32::TRANSPARENT)
            .stroke(Stroke::new(1.0_f32, CARD_BORDER))
            .corner_radius(8)
            .min_size(vec2(148.0, 34.0)),
    )
}

pub fn sidebar_nav(app: &mut Dashboard, ctx: &egui::Context) {
    egui::SidePanel::left("packetboss_nav")
        .resizable(false)
        .exact_width(216.0)
        .frame(
            egui::Frame::new()
                .fill(SIDEBAR_BG)
                .stroke(Stroke::new(1.0_f32, SIDEBAR_BORDER))
                .inner_margin(egui::Margin::symmetric(14, 20)),
        )
        .show(ctx, |ui| {
            ui.set_width(ui.available_width());
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    if let Some(icon) = &app.icon {
                        ui.image((icon.id(), vec2(32.0, 32.0)));
                    }
                    ui.add_space(10.0);
                    ui.label(RichText::new("PacketBoss").size(18.0).strong().color(INK));
                });
                ui.add_space(28.0);
                for (view, label, icon) in [
                    (View::Live, "Live", draw_live_icon as fn(&mut Ui, Color32)),
                    (View::History, "Sessions", draw_sessions_icon),
                    (View::Settings, "Settings", draw_settings_icon),
                ] {
                    let selected = app.view == view && app.selected_server.is_none();
                    if nav_item(ui, selected, label, |ui| icon(ui, nav_color(selected))).clicked()
                    {
                        app.selected_server = None;
                        app.view = view;
                    }
                    ui.add_space(6.0);
                }
            });
        });
}

fn nav_color(selected: bool) -> Color32 {
    if selected {
        BACKGROUND
    } else {
        Color32::from_rgb(200, 208, 218)
    }
}

fn nav_item(
    ui: &mut Ui,
    selected: bool,
    label: &str,
    icon: impl FnOnce(&mut Ui),
) -> egui::Response {
    egui::Frame::new()
        .fill(if selected { MINT } else { Color32::TRANSPARENT })
        .corner_radius(10)
        .inner_margin(egui::Margin::symmetric(14, 11))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                icon(ui);
                ui.add_space(10.0);
                ui.label(
                    RichText::new(label)
                        .size(14.0)
                        .strong()
                        .color(nav_color(selected)),
                );
            });
        })
        .response
        .interact(Sense::click())
}

fn draw_live_icon(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
    let stroke = Stroke::new(1.6_f32, color);
    let c = rect.center();
    let points = [
        pos2(c.x - 7.0, c.y + 1.0),
        pos2(c.x - 2.0, c.y - 5.0),
        pos2(c.x + 1.0, c.y + 0.0),
        pos2(c.x + 5.0, c.y - 3.0),
        pos2(c.x + 8.0, c.y + 2.0),
    ];
    ui.painter().add(egui::Shape::line(points.to_vec(), stroke));
}

fn draw_sessions_icon(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
    let c = rect.center();
    let stroke = Stroke::new(1.5_f32, color);
    ui.painter().circle_stroke(c, 6.0, stroke);
    for angle in [-0.9_f32, 0.6, 2.4] {
        let p = pos2(c.x + angle.cos() * 6.0, c.y + angle.sin() * 6.0);
        ui.painter().circle_filled(p, 1.3, color);
    }
}

fn draw_settings_icon(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
    let c = rect.center();
    let stroke = Stroke::new(1.5_f32, color);
    ui.painter().circle_stroke(c, 5.0, stroke);
    for i in 0..8 {
        let angle = i as f32 * std::f32::consts::FRAC_PI_4;
        let inner = pos2(c.x + angle.cos() * 3.5, c.y + angle.sin() * 3.5);
        let outer = pos2(c.x + angle.cos() * 6.5, c.y + angle.sin() * 6.5);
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
    card_frame().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.set_min_height(CARD_MIN_HEIGHT);
        ui.spacing_mut().item_spacing.y = 6.0;
        section_heading(ui, title);
        ui.label(RichText::new(subtitle).size(12.5).color(LABEL));
        ui.add_space(14.0);
        ui.columns(2, |cols| {
            let metrics = [left, right];
            for (col, (value, caption)) in cols.iter_mut().zip(metrics) {
                col.set_width(col.available_width());
                col.spacing_mut().item_spacing.y = 4.0;
                metric_value(col, &value);
                col.label(RichText::new(caption).size(12.0).color(LABEL));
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

fn probe_latency_display(app: &Dashboard, now: Timestamp) -> String {
    let target = app
        .candidate
        .as_ref()
        .and_then(|e| LatencyTarget::from_key(&e.key(), &e.transport));
    let sample = target.and_then(|target| {
        app.server_probe_history
            .iter()
            .rev()
            .find(|s| s.target == target && (0..=20).contains(&(now - s.time).num_seconds()))
    });
    match sample.and_then(|s| s.ms) {
        Some(ms) => format!("{ms:.0} ms"),
        None => {
            let (text, _) = app.server_latency_primary(now);
            if text.contains("ms") && text.len() <= 12 {
                text
            } else {
                "—".into()
            }
        }
    }
}

fn path_rows(app: &Dashboard, now: Timestamp, phase: Phase) -> Vec<PathRow> {
    let path = glance::path_snapshot(&app.probes, now, 15);
    let pings = dashboard_ui::recent_path_pings(&app.probes, now);
    let counts = crate::network_check_counts(&app.probes, now);
    let labels = ["PC → Router", "ISP", "Public internet"];
    let lights = [path.router, path.isp, path.public];
    let group_index = [0, 1, 2];
    let mut rows = Vec::with_capacity(4);
    for ((label, light), gi) in labels.into_iter().zip(lights).zip(group_index) {
        let (status, color) = path_status(light);
        let result = match pings[gi.min(2)] {
            Some(ms) if matches!(light, glance::PathLight::Degraded | glance::PathLight::Down) => {
                let (missed, _) = counts[gi];
                format!("{missed} missed probes · {ms:.0} ms")
            }
            Some(ms) => format!("{ms:.0} ms"),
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
        (
            "OK",
            MINT,
            format!(
                "{} · endpoint confirmed",
                probe_latency_display(app, now)
            ),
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
    section_heading(ui, "WHERE THE SIGNAL CHANGES");
    ui.add_space(10.0);
    card_frame().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        Grid::new("signal_path_grid")
            .num_columns(3)
            .min_col_width(80.0)
            .spacing(vec2(20.0, 14.0))
            .striped(false)
            .show(ui, |ui| {
                for heading in ["PATH", "STATUS", "RESULT"] {
                    ui.label(RichText::new(heading).size(11.0).strong().color(LABEL));
                }
                ui.end_row();
                for row in rows {
                    ui.label(RichText::new(row.label).size(13.5).color(INK));
                    ui.horizontal(|ui| {
                        let (dot, _) = ui.allocate_exact_size(vec2(8.0, 14.0), Sense::hover());
                        ui.painter()
                            .circle_filled(dot.center(), 4.0, row.status_color);
                        ui.label(
                            RichText::new(row.status)
                                .size(12.0)
                                .strong()
                                .color(row.status_color),
                        );
                    });
                    ui.label(RichText::new(&row.result).size(13.0).color(LABEL));
                    ui.end_row();
                }
            });
    });
}

fn recent_event_summary(event: &monitor::Event) -> String {
    let time = event.time.format("%I:%M:%S %p").to_string();
    let time = time.trim_start_matches('0').trim_start_matches(' ');
    if let Some(rest) = event.detail.strip_prefix("Call of Duty reported ") {
        let headline = rest.split('.').next().unwrap_or(rest);
        let probe_note = if event.detail.contains("0/") && event.detail.contains("missed") {
            ""
        } else {
            " | Probe checks stayed clear at that time."
        };
        return format!("{time} · Game reported {headline}{probe_note}");
    }
    format!("{time} · {}", event.summary)
}

fn recent_event_banner(ui: &mut Ui, app: &Dashboard) {
    let event = app.notes.iter().find(|event| {
        glance::event_is_spike_worthy(&event.summary, event.severity)
            || event.summary.contains("Game-reported")
    });
    let Some(event) = event else {
        return;
    };
    section_heading(ui, "RECENT EVENT");
    ui.add_space(10.0);
    egui::Frame::new()
        .fill(Color32::from_rgb(36, 20, 26))
        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(88, 42, 52)))
        .inner_margin(egui::Margin::symmetric(18, 16))
        .corner_radius(12)
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                egui::Frame::new()
                    .fill(RED)
                    .inner_margin(egui::Margin::symmetric(10, 5))
                    .corner_radius(6)
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new("GAME IMPACT")
                                .size(10.0)
                                .strong()
                                .color(INK),
                        );
                    });
                ui.label(
                    RichText::new(recent_event_summary(event))
                        .size(13.5)
                        .color(INK),
                );
            });
        });
}

fn standby_banner(ui: &mut Ui) {
    card_frame().show(ui, |ui| {
        ui.set_min_height(52.0);
        ui.horizontal(|ui| {
            let stripe_h = 40.0;
            let (stripe, _) = ui.allocate_exact_size(vec2(4.0, stripe_h), Sense::hover());
            ui.painter().rect_filled(
                egui::Rect::from_min_size(stripe.min, vec2(4.0, stripe_h)),
                2.0,
                MINT,
            );
            ui.add_space(14.0);
            ui.label(
                RichText::new("STANDBY  |  Waiting for game traffic · network checks are running")
                    .size(13.0)
                    .color(LABEL),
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
        ui.with_layout(Layout::top_down(Align::Min), |ui| {
            ui.label(RichText::new("LIVE SESSION").size(22.0).strong().color(INK));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 14.0;
                let (dot_color, status) = match phase {
                    Phase::MatchActive => (MINT, "MATCH ACTIVE"),
                    Phase::Waiting => (WAITING_DOT, "WAITING FOR MATCH"),
                };
                let (dot, _) = ui.allocate_exact_size(vec2(8.0, 14.0), Sense::hover());
                ui.painter().circle_filled(dot.center(), 4.0, dot_color);
                ui.label(RichText::new(status).size(13.0).strong().color(INK));
                if phase == Phase::Waiting {
                    ui.label(
                        RichText::new("NETWORK MONITORING ACTIVE")
                            .size(13.0)
                            .color(LABEL),
                    );
                } else if let Some(duration) = recording_duration {
                    ui.label(RichText::new(duration).size(13.0).color(LABEL));
                }
            });
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ghost_button(ui, "Full session details")
                .on_hover_text("Connection comparison, charts, map, and diagnostics")
                .clicked()
            {
                *details_open = !*details_open;
            }
        });
    });
}

fn metric_pair<F>(ui: &mut Ui, mut build: F)
where
    F: FnMut(&mut Ui, usize),
{
    let gap = 16.0;
    let width = ui.available_width();
    let half = ((width - gap) * 0.5).max(200.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for index in 0..2 {
            let id = egui::Id::new(("metric_card", index));
            ui.push_id(id, |ui| {
                ui.set_width(half);
                build(ui, index);
            });
        }
    });
}

pub fn render(app: &mut Dashboard, ui: &mut Ui, phase: Phase, details_open: &mut bool) {
    let _ = PAGE_BG;
    let now = monitor::now();
    let recording = app.capture.is_some() || app.external.is_some();
    let duration = app.capture.as_ref().map(|capture| {
        format!(
            "RECORDING {}",
            format_duration((now - capture.started).num_seconds())
        )
    });

    ui.spacing_mut().item_spacing.y = SECTION_GAP;
    ui.vertical_centered(|ui| {
        let width = ui.available_width().min(CONTENT_MAX_WIDTH);
        ui.set_max_width(width);
        ui.set_width(width);

        session_header(ui, phase, duration.as_deref(), details_open);

        metric_pair(ui, |ui, index| match (phase, index) {
            (Phase::MatchActive, 0) => {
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
                    ui,
                    "GAME REPORTS",
                    &subtitle,
                    (format_ms(app.overlay_latency()), "Game latency (RTT)"),
                    (
                        loss.map(|v| format!("{v:.0}%"))
                            .unwrap_or_else(|| "—".into()),
                        "Packet loss",
                    ),
                );
            }
            (Phase::MatchActive, 1) => {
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
                        "0%".into()
                    } else {
                        let missed = attempts.iter().filter(|s| s.ms.is_none()).count();
                        format!("{:.0}%", 100.0 * missed as f64 / attempts.len() as f64)
                    }
                } else {
                    probe_loss_percent(app, now)
                };
                metric_card(
                    ui,
                    "PACKETBOSS CHECKS",
                    &format!("Direct server probe · {probe_ago}"),
                    (probe_latency_display(app, now), "Probe latency (RTT)"),
                    (probe_loss, "Probe loss"),
                );
            }
            (Phase::Waiting, 0) => {
                metric_card(
                    ui,
                    "GAME REPORTS",
                    "Waiting for in-game telemetry",
                    ("—".into(), "Ping"),
                    ("—".into(), "Packet loss"),
                );
            }
            (Phase::Waiting, 1) => {
                let public = format_ms(dashboard_ui::recent_path_pings(&app.probes, now)[2]);
                let ago = app
                    .probes
                    .iter()
                    .rev()
                    .find(|p| {
                        p.method == Method::Icmp && (0..=5).contains(&(now - p.time).num_seconds())
                    })
                    .map(|p| seconds_ago(now, p.time))
                    .unwrap_or_else(|| "—".into());
                metric_card(
                    ui,
                    "PACKETBOSS CHECKS",
                    &format!("Network path probes · updated {ago}"),
                    (public, "Public latency"),
                    (probe_loss_percent(app, now), "Probe loss"),
                );
            }
            _ => {}
        });

        let rows = path_rows(app, now, phase);
        signal_path_table(ui, &rows);

        match phase {
            Phase::MatchActive => recent_event_banner(ui, app),
            Phase::Waiting => standby_banner(ui),
        }

        let title = if phase == Phase::MatchActive {
            "LAST 3 MINUTES"
        } else {
            "NETWORK READINESS · LAST 3 MINUTES"
        };
        section_heading(ui, title);
        ui.add_space(10.0);
        card_frame().show(ui, |ui| {
            let legends = trend_chart(ui, app, now, phase, 240.0);
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 18.0;
                for (color, label) in legends {
                    legend_dot(ui, color, label);
                }
            });
        });

        if recording && phase == Phase::Waiting {
            ui.horizontal(|ui| {
                let can_start =
                    app.settings.is_some() && app.probe_engine.is_some() && app.saving.is_none();
                if ui
                    .add_enabled(
                        can_start,
                        egui::Button::new(
                            RichText::new("I'm in a match")
                                .size(13.0)
                                .strong()
                                .color(BACKGROUND),
                        )
                        .fill(MINT)
                        .corner_radius(8)
                        .min_size(vec2(0.0, 32.0)),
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
            ui.add_space(8.0);
            ui.separator();
            ui.add_space(8.0);
            app.render_session_details(ui);
        }
    });

    let _ = recording;
}

fn trend_chart(
    ui: &mut Ui,
    app: &Dashboard,
    now: Timestamp,
    phase: Phase,
    height: f32,
) -> Vec<(Color32, &'static str)> {
    let width = ui.available_width().max(240.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let painter = ui.painter_at(rect);
    let right_pad = if phase == Phase::MatchActive { 40.0 } else { 12.0 };
    let plot = Rect::from_min_max(
        pos2(rect.left() + 42.0, rect.top() + 28.0),
        pos2(rect.right() - right_pad, rect.bottom() - 28.0),
    );
    let start = now - chrono::Duration::seconds(180);
    let span = 180.0_f32;
    let bucket_seconds = 15_i64;
    let mut buckets: std::collections::BTreeMap<i64, Vec<&monitor::Probe>> =
        std::collections::BTreeMap::new();
    for probe in app
        .probes
        .iter()
        .filter(|p| p.time >= start && p.method == Method::Icmp)
    {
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
        .filter(|s| Some(s.target) == target && s.time >= start && s.ms.is_some())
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

    painter.text(
        pos2(plot.left(), rect.top() + 6.0),
        Align2::LEFT_TOP,
        "RTT (ms)",
        FontId::proportional(10.0),
        LABEL,
    );
    if phase == Phase::MatchActive {
        painter.text(
            pos2(rect.right(), rect.top() + 6.0),
            Align2::RIGHT_TOP,
            "Loss (%)",
            FontId::proportional(10.0),
            LABEL,
        );
    }

    for tick in 0..=4 {
        let value = top_rtt * tick as f64 / 4.0;
        let y = plot.bottom() - (value / top_rtt) as f32 * plot.height();
        painter.hline(
            plot.x_range(),
            y,
            Stroke::new(1.0_f32, CARD_BORDER),
        );
        painter.text(
            pos2(plot.left() - 6.0, y),
            Align2::RIGHT_CENTER,
            format!("{value:.0}"),
            FontId::monospace(10.0),
            LABEL,
        );
    }
    if phase == Phase::MatchActive {
        for tick in 0..=4 {
            let value = top_loss * tick as f64 / 4.0;
            let y = plot.bottom() - (value / top_loss) as f32 * plot.height();
            painter.text(
                pos2(plot.right() + 6.0, y),
                Align2::LEFT_CENTER,
                format!("{value:.1}"),
                FontId::monospace(10.0),
                LABEL,
            );
        }
    }
    for tick in 0..=4 {
        let offset = (span * tick as f32 / 4.0) as i64;
        let x = scale_x(offset as f32);
        painter.vline(x, plot.y_range(), Stroke::new(1.0_f32, CARD_BORDER));
        painter.text(
            pos2(x, plot.bottom() + 8.0),
            match tick {
                0 => Align2::LEFT_TOP,
                4 => Align2::RIGHT_TOP,
                _ => Align2::CENTER_TOP,
            },
            (start + chrono::Duration::seconds(offset))
                .format("%H:%M:%S")
                .to_string(),
            FontId::monospace(10.0),
            LABEL,
        );
    }

    let draw_rtt = |series: &[(f32, f64)], color: Color32| {
        let mut previous: Option<Pos2> = None;
        for (x, y) in series {
            let point = pos2(
                scale_x(*x),
                plot.bottom() - (*y / top_rtt) as f32 * plot.height(),
            );
            if let Some(prev) = previous {
                painter.line_segment([prev, point], Stroke::new(2.0_f32, color));
            }
            previous = Some(point);
        }
        if series.len() >= 2 {
            if let Some((x, y)) = series.last() {
                let point = pos2(
                    scale_x(*x),
                    plot.bottom() - (*y / top_rtt) as f32 * plot.height(),
                );
                painter.circle_filled(point, 3.0, color);
            }
        }
    };
    let draw_loss = |series: &[(f32, f64)], color: Color32| {
        let mut previous: Option<Pos2> = None;
        for (x, y) in series {
            let point = pos2(
                scale_x(*x),
                plot.bottom() - (*y / top_loss) as f32 * plot.height(),
            );
            if let Some(prev) = previous {
                painter.line_segment([prev, point], Stroke::new(2.0_f32, color));
            }
            previous = Some(point);
        }
    };

    let legends = if phase == Phase::MatchActive {
        draw_rtt(&server_series, MINT);
        draw_loss(&loss_series, AMBER);
        vec![(MINT, "Server RTT (ms)"), (AMBER, "Game loss (%)")]
    } else {
        draw_rtt(&router_series, MINT);
        draw_rtt(&public_series, AMBER);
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
            LABEL,
        );
    }
    painter.rect_stroke(plot, 0.0, Stroke::new(1.0_f32, CARD_BORDER), StrokeKind::Inside);
    legends
}

fn legend_dot(ui: &mut Ui, color: Color32, label: &str) {
    ui.horizontal(|ui| {
        let (dot, _) = ui.allocate_exact_size(vec2(14.0, 10.0), Sense::hover());
        ui.painter().circle_filled(dot.center(), 4.0, color);
        let y = dot.center().y;
        ui.painter().line_segment(
            [pos2(dot.left() + 6.0, y), pos2(dot.right() + 18.0, y)],
            Stroke::new(2.0_f32, color),
        );
        ui.label(RichText::new(label).size(11.0).color(LABEL));
    });
}