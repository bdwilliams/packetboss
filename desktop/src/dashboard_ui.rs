use super::{format_ms, median, metric, monitor, panel, Dashboard, View, MINT, MUTED};
use eframe::egui::{self, RichText};

pub fn hero(ui: &mut egui::Ui, state: &str, title: &str, detail: &str) {
    panel().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.label(RichText::new(state).strong().color(MINT));
        ui.label(RichText::new(title).size(34.0).strong());
        ui.label(RichText::new(detail).color(MUTED));
    });
    ui.add_space(12.0);
}

impl Dashboard {
    pub(super) fn standby_dashboard(&mut self, ui: &mut egui::Ui) {
        let (state, title, detail) = if self.saving.is_some() {
            (
                "ARCHIVING",
                "Saving session",
                "Recording will resume automatically when another game is detected.",
            )
        } else if self.settings.is_none() {
            (
                "SETUP",
                "Set up monitoring",
                "Check the workspace and monitor settings to begin collecting probes.",
            )
        } else if self.auto_detect {
            ("STANDBY", "Waiting for a game", "PacketBoss watches router activity and records when a likely game connection is detected.")
        } else {
            (
                "STANDBY",
                "Network monitoring",
                "Start a manual recording or enable automatic detection in setup.",
            )
        };
        hero(ui, state, title, detail);

        let cutoff = monitor::now() - chrono::Duration::seconds(60);
        let rtt = |target: fn(&monitor::Probe) -> bool| {
            format_ms(median(
                self.probes
                    .iter()
                    .filter(|probe| {
                        probe.time >= cutoff
                            && probe.method == monitor::Method::Icmp
                            && target(probe)
                    })
                    .filter_map(|probe| probe.ms),
            ))
        };
        ui.columns(2, |columns| {
            metric(&mut columns[0], "Internet latency", &rtt(monitor::public));
            metric(
                &mut columns[1],
                "Router latency",
                &rtt(|probe| probe.target == "Router"),
            );
        });
        ui.add_space(12.0);
        panel().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new("Connection readiness").size(20.0).strong());
            ui.label(if self.router_status.is_empty() {
                "Waiting for router status"
            } else {
                self.router_status.as_str()
            });
            if let Some(root) = &self.workspace {
                ui.label(RichText::new(format!("Workspace · {}", root.display())).color(MUTED));
            }
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        self.probe_engine.is_some() && self.saving.is_none(),
                        egui::Button::new("Start manual recording").fill(MINT),
                    )
                    .clicked()
                {
                    self.start();
                }
            });
            egui::CollapsingHeader::new("Setup and overrides")
                .show(ui, |ui| self.setup_controls(ui));
        });
        if let Some(entry) = self.entries.first() {
            ui.add_space(12.0);
            panel().show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(RichText::new("Last archived session").strong());
                ui.label(&entry.title);
                if ui.button("View history").clicked() {
                    self.view = View::History;
                }
            });
        }
        ui.add_space(12.0);
        self.timeline(ui, 168.0);
    }
}
