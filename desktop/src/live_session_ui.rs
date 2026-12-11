use super::{
    dashboard_ui, format_duration, format_ms, glance, median, monitor, Dashboard, View, AMBER,
};
use crate::server::LatencyTarget;
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, FontId, Layout, Pos2, Rect, RichText, Sense, Stroke,
    StrokeKind, Ui,
};
use monitor::{Method, Timestamp};

/// Mockup accent (#2ee6a8 family)
const ACCENT: Color32 = Color32::from_rgb(46, 230, 168);
const PAGE_BG: Color32 = Color32::from_rgb(9, 11, 15);
const SIDEBAR_BG: Color32 = Color32::from_rgb(11, 13, 18);
const SIDEBAR_LINE: Color32 = Color32::from_rgb(28, 33, 42);
const CARD: Color32 = Color32::from_rgb(15, 18, 24);
const CARD_BORDER: Color32 = Color32::from_rgb(34, 40, 50);
const LABEL: Color32 = Color32::from_rgb(118, 128, 142);
const BODY: Color32 = Color32::from_rgb(226, 232, 240);
const WAITING_DOT: Color32 = Color32::from_rgb(110, 118, 130);
const CARD_MIN_HEIGHT: f32 = 156.0;
const SECTION_GAP: f32 = 24.0;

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

pub fn prepare(ctx: &egui::Context) {
    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = vec2(6.0, 0.0);
    style.spacing.button_padding = vec2(14.0, 8.0);
    style.visuals.widgets.inactive.weak_bg_fill = CARD;
    style.visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, CARD_BORDER);
    style.visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT.gamma_multiply(0.55));
    style.visuals.panel_fill = PAGE_BG;
    style.visuals.window_fill = PAGE_BG;
    ctx.set_style(style);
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
        .inner_margin(egui::Margin::symmetric(24, 22))
        .corner_radius(14)
}

fn metric_value(ui: &mut Ui, value: &str) {
    let size = (ui.available_width() / 3.0).clamp(20.0, 46.0);
    ui.add(
        egui::Label::new(dashboard_ui::counter(value, size).color(BODY))
            .truncate()
            .selectable(false),
    )
    .on_hover_text(value);
}

fn outline_button(ui: &mut Ui, label: &str, min_w: f32) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(label).size(13.0).color(BODY))
            .fill(Color32::TRANSPARENT)
            .stroke(Stroke::new(1.0_f32, CARD_BORDER))
            .corner_radius(10)
            .min_size(vec2(min_w, 36.0)),
    )
}

fn draw_brand_logo(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
    let base = rect.left_bottom() + vec2(0.0, -2.0);
    let bars = [(0.0, 11.0), (9.0, 17.0), (18.0, 24.0)];
    for (x, h) in bars {
        let block = egui::Rect::from_min_size(
            pos2(base.x + x, base.y - h),
            vec2(7.0, h),
        );
        ui.painter().rect_filled(block, 2.0, ACCENT);
    }
}

pub fn sidebar_nav(app: &mut Dashboard, ctx: &egui::Context) {
    let sidebar_id = egui::Id::new("packetboss_sidebar_expanded");
    let expanded = ctx.data(|data| data.get_temp::<bool>(sidebar_id).unwrap_or(false));
    egui::SidePanel::left("packetboss_nav")
        .resizable(false)
        .exact_width(if expanded { 208.0 } else { 60.0 })
        .frame(
            egui::Frame::new()
                .fill(SIDEBAR_BG)
                .stroke(Stroke::new(1.0_f32, SIDEBAR_LINE))
                .inner_margin(egui::Margin::symmetric(if expanded { 12 } else { 7 }, 16)),
        )
        .show(ctx, |ui| {
            ui.set_width(ui.available_width());
            ui.vertical(|ui| {
                if expanded {
                    ui.horizontal(|ui| {
                        draw_brand_logo(ui);
                        ui.add_space(8.0);
                        ui.label(RichText::new("PacketBoss").size(17.0).strong().color(BODY));
                    });
                    ui.add_space(10.0);
                }
                let toggle_label = if expanded { "Collapse sidebar" } else { "Expand sidebar" };
                let button_text = if expanded { "‹  Collapse sidebar" } else { "☰" };
                if ui.add_sized(
                    [ui.available_width(), 36.0],
                    egui::Button::new(RichText::new(button_text).size(if expanded { 14.0 } else { 18.0 })),
                ).on_hover_text(toggle_label).clicked() {
                    ctx.data_mut(|data| data.insert_temp(sidebar_id, !expanded));
                }
                ui.add_space(16.0);
                for (view, label, icon) in [
                    (View::Live, "Live", draw_live_icon as fn(&mut Ui, Color32)),
                    (View::History, "Sessions", draw_sessions_icon),
                    (View::Settings, "Settings", draw_settings_icon),
                ] {
                    let selected = app.view == view && app.selected_server.is_none();
                    if nav_item(ui, selected, expanded, label, |ui| icon(ui, nav_color(selected))).clicked()
                    {
                        app.selected_server = None;
                        app.view = view;
                    }
                    ui.add_space(4.0);
                }
            });
        });
}

fn nav_color(selected: bool) -> Color32 {
    if selected {
        Color32::from_rgb(4, 20, 14)
    } else {
        BODY
    }
}

fn nav_item(
    ui: &mut Ui,
    selected: bool,
    expanded: bool,
    label: &str,
    icon: impl FnOnce(&mut Ui),
) -> egui::Response {
    egui::Frame::new()
        .fill(if selected { ACCENT } else { Color32::TRANSPARENT })
        .corner_radius(11)
        .inner_margin(egui::Margin::symmetric(if expanded { 12 } else { 0 }, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if expanded {
                ui.horizontal(|ui| {
                    icon(ui);
                    ui.add_space(8.0);
                    ui.label(RichText::new(label).size(15.0).strong().color(nav_color(selected)));
                });
            } else {
                ui.vertical_centered(icon);
            }
        })
        .response
        .interact(Sense::click())
        .on_hover_text(label)
}

fn draw_live_icon(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
    let stroke = Stroke::new(1.7_f32, color);
    let c = rect.center();
    let points = [
        pos2(c.x - 7.0, c.y + 2.0),
        pos2(c.x - 2.0, c.y - 5.0),
        pos2(c.x + 1.0, c.y + 1.0),
        pos2(c.x + 5.0, c.y - 2.0),
        pos2(c.x + 8.0, c.y + 3.0),
    ];
    ui.painter().add(egui::Shape::line(points.to_vec(), stroke));
}

fn draw_sessions_icon(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
    let c = rect.center();
    let stroke = Stroke::new(1.4_f32, color);
    ui.painter().circle_stroke(c, 6.5, stroke);
    ui.painter().line_segment([pos2(c.x, c.y - 6.5), pos2(c.x, c.y + 1.5)], stroke);
}

fn draw_settings_icon(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
    let c = rect.center();
    let stroke = Stroke::new(1.4_f32, color);
    ui.painter().circle_stroke(c, 5.2, stroke);
    for i in 0..8 {
        let a = i as f32 * std::f32::consts::FRAC_PI_4;
        let inner = pos2(c.x + a.cos() * 3.2, c.y + a.sin() * 3.2);
        let outer = pos2(c.x + a.cos() * 7.0, c.y + a.sin() * 7.0);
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
        ui.spacing_mut().item_spacing.y = 8.0;
        section_heading(ui, title);
        ui.add(egui::Label::new(RichText::new(subtitle).size(12.5).color(LABEL)).truncate())
            .on_hover_text(subtitle);
        ui.add_space(18.0);
        ui.columns(2, |cols| {
            let metrics = [left, right];
            for (col, (value, caption)) in cols.iter_mut().zip(metrics) {
                col.set_width(col.available_width());
                col.spacing_mut().item_spacing.y = 6.0;
                metric_value(col, &value);
                col.add(egui::Label::new(RichText::new(caption).size(12.0).color(LABEL)).truncate())
                    .on_hover_text(caption);
            }
        });
    });
}

fn path_status(light: glance::PathLight) -> (&'static str, Color32) {
    match light {
        glance::PathLight::Ok => ("OK", ACCENT),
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
            if text.ends_with(" ms") && text.len() <= 12 {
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
        let result = match pings[gi] {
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
            ACCENT,
            format!("{} · endpoint confirmed", probe_latency_display(app, now)),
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
    ui.add_space(12.0);
    card_frame().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        let width = (ui.available_width() - 2.0 * ui.spacing().item_spacing.x).max(0.0);
        let path_w = width * 0.32;
        let status_w = width * 0.24;
        let result_w = width - path_w - status_w;
        ui.horizontal(|ui| {
            ui.add_sized(
                [path_w, 18.0],
                egui::Label::new(RichText::new("PATH").size(11.0).strong().color(LABEL)).truncate(),
            );
            ui.add_sized(
                [status_w, 18.0],
                egui::Label::new(RichText::new("STATUS").size(11.0).strong().color(LABEL)).truncate(),
            );
            ui.add_sized(
                [result_w, 18.0],
                egui::Label::new(RichText::new("RESULT").size(11.0).strong().color(LABEL)).truncate(),
            );
        });
        ui.add_space(14.0);
        for (index, row) in rows.iter().enumerate() {
            if index > 0 {
                ui.add_space(12.0);
                ui.separator();
                ui.add_space(12.0);
            }
            ui.horizontal(|ui| {
                ui.add_sized(
                    [path_w, 22.0],
                    egui::Label::new(RichText::new(row.label).size(13.5).color(BODY)).truncate(),
                ).on_hover_text(row.label);
                ui.allocate_ui_with_layout(
                    vec2(status_w, 22.0),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        let (dot, _) = ui.allocate_exact_size(vec2(8.0, 16.0), Sense::hover());
                        ui.painter()
                            .circle_filled(dot.center(), 4.5, row.status_color);
                        ui.add(egui::Label::new(
                            RichText::new(row.status)
                                .size(12.0)
                                .strong()
                                .color(row.status_color),
                        ).truncate()).on_hover_text(row.status);
                    },
                );
                ui.add_sized(
                    [result_w, 22.0],
                    egui::Label::new(RichText::new(&row.result).size(13.0).color(LABEL)).truncate(),
                ).on_hover_text(&row.result);
            });
        }
    });
}

fn recent_event_summary(event: &monitor::Event) -> String {
    let time = event.time.format("%I:%M:%S %p").to_string();
    let time = time.trim_start_matches('0').trim_start_matches(' ');
    if event.detail.starts_with("Call of Duty reported ") {
        let headline = event
            .detail
            .strip_prefix("Call of Duty reported ")
            .and_then(|s| s.split('.').next())
            .unwrap_or(&event.detail);
        return format!("{time} · Game reported {headline} | Probe checks stayed clear at that time.");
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
    ui.add_space(12.0);
    egui::Frame::new()
        .fill(Color32::from_rgb(40, 18, 24))
        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(90, 38, 48)))
        .inner_margin(egui::Margin::symmetric(18, 16))
        .corner_radius(14)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                egui::Frame::new()
                    .fill(Color32::from_rgb(230, 72, 88))
                    .inner_margin(egui::Margin::symmetric(10, 5))
                    .corner_radius(6)
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new("GAME IMPACT")
                                .size(10.0)
                                .strong()
                                .color(BODY),
                        );
                    });
                ui.add(egui::Label::new(
                    RichText::new(recent_event_summary(event)).size(13.5).color(BODY),
                ).wrap());
            });
        });
}

fn standby_banner(ui: &mut Ui) {
    card_frame().show(ui, |ui| {
        ui.set_min_height(56.0);
        ui.horizontal(|ui| {
            let stripe_h = 42.0;
            let (stripe, _) = ui.allocate_exact_size(vec2(4.0, stripe_h), Sense::hover());
            ui.painter().rect_filled(
                egui::Rect::from_min_size(stripe.min, vec2(4.0, stripe_h)),
                2.0,
                ACCENT,
            );
            ui.add_space(16.0);
            ui.add(egui::Label::new(
                RichText::new("STANDBY  |  Waiting for game traffic · network checks are running")
                    .size(13.0)
                    .color(LABEL),
            ).wrap());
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
    recording: bool,
    app: &mut Dashboard,
    details_open: &mut bool,
) {
    let title = RichText::new("LIVE SESSION").size(20.0).strong().color(BODY);
    let mut actions = |ui: &mut Ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            if outline_button(ui, "Full session details", 156.0)
                .on_hover_text("Connection comparison, charts, map, and diagnostics")
                .clicked()
            {
                *details_open = !*details_open;
            }
            if recording
                && outline_button(ui, "Finish session", 120.0)
                    .on_hover_text("End recording and save this session")
                    .clicked()
            {
                app.suppress_current_endpoint();
                app.finish();
            }
    };
    if ui.available_width() >= 480.0 {
        ui.horizontal(|ui| {
            ui.label(title);
            ui.with_layout(Layout::right_to_left(Align::Center), actions);
        });
    } else {
        ui.label(title);
        ui.horizontal_wrapped(&mut actions);
    }
    ui.add_space(10.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 16.0;
        let (dot_color, status) = match phase {
            Phase::MatchActive => (ACCENT, "MATCH ACTIVE"),
            Phase::Waiting => (WAITING_DOT, "WAITING FOR MATCH"),
        };
        let (dot, _) = ui.allocate_exact_size(vec2(8.0, 16.0), Sense::hover());
        ui.painter().circle_filled(dot.center(), 5.0, dot_color);
        ui.label(RichText::new(status).size(13.0).strong().color(BODY));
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
    ui.add_space(6.0);
}

fn metric_pair<F>(ui: &mut Ui, mut build: F)
where
    F: FnMut(&mut Ui, usize),
{
    if ui.available_width() >= 560.0 {
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.x = 18.0;
            ui.columns(2, |columns| {
                for (index, column) in columns.iter_mut().enumerate() {
                    build(column, index);
                }
            });
        });
    } else {
        for index in 0..2 {
            ui.push_id(("metric_card", index), |ui| {
                build(ui, index);
            });
        }
    }
}

#[cfg(test)]
#[test]
fn live_cards_and_path_stay_inside_narrow_and_wide_windows() {
    let rows = [PathRow {
        label: "Public internet",
        status: "WAITING",
        status_color: WAITING_DOT,
        result: "12 missed probes · 9999 ms · endpoint confirmation pending".into(),
    }];
    for width in [340.0, 490.0, 620.0, 900.0] {
        let ctx = egui::Context::default();
        dashboard_ui::install_counter_font(&ctx);
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 700.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let right = ui.max_rect().right();
                    metric_pair(ui, |ui, _| {
                        metric_card(
                            ui,
                            "PACKETBOSS CHECKS",
                            "Direct server probe · updated a moment ago",
                            ("9999 ms".into(), "Probe latency (RTT)"),
                            ("100%".into(), "Probe loss"),
                        );
                    });
                    signal_path_table(ui, &rows);
                    assert!(ui.min_rect().right() <= right + 0.5, "width {width}");
                });
            },
        );
    }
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

    ui.set_width(ui.available_width());
    ui.spacing_mut().item_spacing.y = SECTION_GAP;

    session_header(
        ui,
        phase,
        duration.as_deref(),
        recording,
        app,
        details_open,
    );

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

    signal_path_table(ui, &path_rows(app, now, phase));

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
    ui.add_space(12.0);
    card_frame().show(ui, |ui| {
        trend_chart(ui, app, now, phase, 260.0);
    });

    if *details_open {
        ui.add_space(4.0);
        ui.separator();
        ui.add_space(8.0);
        app.render_session_details(ui);
    }
}

fn trend_chart(ui: &mut Ui, app: &Dashboard, now: Timestamp, phase: Phase, height: f32) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let painter = ui.painter_at(rect);
    let right_pad = if phase == Phase::MatchActive { 48.0 } else { 14.0 };
    let plot = Rect::from_min_max(
        pos2(rect.left() + 46.0, rect.top() + 34.0),
        pos2(rect.right() - right_pad, rect.bottom() - 30.0),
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
                .find_map(|tok| tok.strip_suffix('%'))
                .and_then(|v| v.parse::<f64>().ok())
                .map(|loss| ((e.time - start).num_seconds() as f32, loss))
        })
        .collect();

    let top_rtt = 60.0_f64;
    let top_loss = 5.0_f64;
    let scale_x = |sec: f32| plot.left() + sec / span * plot.width();

    painter.text(
        pos2(plot.left(), rect.top() + 8.0),
        Align2::LEFT_TOP,
        "RTT (ms)",
        FontId::proportional(10.0),
        LABEL,
    );
    if phase == Phase::MatchActive {
        painter.text(
            pos2(rect.right(), rect.top() + 8.0),
            Align2::RIGHT_TOP,
            "Loss (%)",
            FontId::proportional(10.0),
            LABEL,
        );
    }

    let legends: [(&str, Color32); 2] = if phase == Phase::MatchActive {
        [("Server RTT (ms)", ACCENT), ("Game loss (%)", AMBER)]
    } else {
        [("Router RTT (ms)", ACCENT), ("Public RTT (ms)", AMBER)]
    };
    let mut legend_x = plot.right() - 8.0;
    for (label, color) in legends.into_iter().rev() {
        let text = painter.layout_no_wrap(
            label.to_string(),
            FontId::proportional(10.0),
            LABEL,
        );
        legend_x -= text.size().x + 18.0;
        let y = rect.top() + 10.0;
        painter.circle_filled(pos2(legend_x, y + 5.0), 3.0, color);
        painter.line_segment(
            [
                pos2(legend_x + 6.0, y + 5.0),
                pos2(legend_x + 16.0, y + 5.0),
            ],
            Stroke::new(2.0_f32, color),
        );
        painter.galley(
            pos2(legend_x + 20.0, y),
            text,
            BODY,
        );
    }

    for tick in 0..=4 {
        let value = top_rtt * tick as f64 / 4.0;
        let y = plot.bottom() - (value / top_rtt) as f32 * plot.height();
        painter.hline(plot.x_range(), y, Stroke::new(1.0_f32, CARD_BORDER));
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
            pos2(x, plot.bottom() + 10.0),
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
                painter.line_segment([prev, point], Stroke::new(2.5_f32, color));
            }
            previous = Some(point);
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
                painter.line_segment([prev, point], Stroke::new(2.5_f32, color));
            }
            previous = Some(point);
        }
    };

    if phase == Phase::MatchActive {
        draw_rtt(&server_series, ACCENT);
        draw_loss(&loss_series, AMBER);
    } else {
        draw_rtt(&router_series, ACCENT);
        draw_rtt(&public_series, AMBER);
    }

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
}
