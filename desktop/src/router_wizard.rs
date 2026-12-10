use crate::monitor::{self, Settings};
use eframe::egui::{self, Color32, RichText};
use std::{
    fs,
    net::Ipv4Addr,
    path::{Path, PathBuf},
    sync::mpsc,
};

pub struct RouterWizard {
    pub open: bool,
    pub step: usize,
    pub router: String,
    pub client: String,
    pub ssh_user: String,
    pub ssh_port: String,
    pub key_name: String,
    pub hosts_name: String,
    pub status: String,
    pub test_request: Option<mpsc::Receiver<Result<String, String>>>,
}

impl Default for RouterWizard {
    fn default() -> Self {
        Self {
            open: false,
            step: 0,
            router: String::new(),
            client: String::new(),
            ssh_user: "routeradmin".into(),
            ssh_port: "22".into(),
            key_name: "router-packetboss".into(),
            hosts_name: "router_known_hosts".into(),
            status: String::new(),
            test_request: None,
        }
    }
}

const MINT: Color32 = Color32::from_rgb(118, 228, 195);
const MUTED: Color32 = Color32::from_rgb(154, 166, 181);
const AMBER: Color32 = Color32::from_rgb(255, 196, 120);

impl RouterWizard {
    pub fn open_with_settings(&mut self, settings: &Settings) {
        self.open = true;
        self.step = 0;
        self.router = settings.router.to_string();
        self.client = settings.client.to_string();
        self.ssh_user = settings.ssh_user.clone();
        self.ssh_port = settings.ssh_port.to_string();
        self.key_name = settings
            .ssh_private_key
            .as_ref()
            .and_then(|path| path.file_name())
            .and_then(|name| name.to_str())
            .unwrap_or("router-packetboss")
            .into();
        self.hosts_name = settings
            .ssh_known_hosts
            .as_ref()
            .and_then(|path| path.file_name())
            .and_then(|name| name.to_str())
            .unwrap_or("router_known_hosts")
            .into();
        self.status.clear();
        self.test_request = None;
    }

    pub fn poll_test(&mut self) {
        let Some(rx) = &self.test_request else {
            return;
        };
        match rx.try_recv() {
            Ok(result) => {
                self.test_request = None;
                self.status = match &result {
                    Ok(message) => message.clone(),
                    Err(error) => error.clone(),
                };
                if result.is_ok() {
                    self.step = 3;
                }
            }
            Err(mpsc::TryRecvError::Disconnected) => self.test_request = None,
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }

    pub fn ui(
        &mut self,
        ctx: &egui::Context,
        workspace: Option<&Path>,
        settings: &mut Option<Settings>,
        router_enrichment: &mut bool,
        message: &mut String,
    ) {
        if !self.open {
            return;
        }
        self.poll_test();
        egui::Window::new("Router enrichment setup")
            .collapsible(false)
            .resizable(true)
            .default_width(520.0)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(
                        "Optional: read game flows from your router and ICMP from the WAN side.",
                    )
                    .color(MUTED),
                );
                ui.add_space(8.0);
                match self.step {
                    0 => {
                        ui.heading("What you get");
                        ui.label("PacketBoss already runs path and server checks from this PC.");
                        ui.label(
                            "Enabling the router adds automatic server identification from NAT connection tracking, stronger in-match detection, and optional router-to-server ICMP when the game blocks probes from your PC.",
                        );
                        ui.label(
                            RichText::new("Requires OpenSSH on a Linux-style router with conntrack.")
                                .small()
                                .color(MUTED),
                        );
                        ui.add_space(8.0);
                        if ui.button("Continue").clicked() {
                            self.step = 1;
                        }
                    }
                    1 => {
                        ui.heading("Network");
                        ui.label("Reserve a fixed LAN address for this gaming PC on the router.");
                        egui::Grid::new("router_wizard_net").show(ui, |ui| {
                            ui.label("Router LAN IP");
                            ui.text_edit_singleline(&mut self.router);
                            ui.end_row();
                            ui.label("This PC LAN IP");
                            ui.text_edit_singleline(&mut self.client);
                            ui.end_row();
                            ui.label("SSH username");
                            ui.text_edit_singleline(&mut self.ssh_user);
                            ui.end_row();
                            ui.label("SSH port");
                            ui.text_edit_singleline(&mut self.ssh_port);
                            ui.end_row();
                        });
                        ui.horizontal(|ui| {
                            if ui.button("Back").clicked() {
                                self.step = 0;
                            }
                            if ui.button("Continue").clicked() {
                                self.step = 2;
                            }
                        });
                    }
                    2 => {
                        ui.heading("SSH keys");
                        ui.label("1. Generate a keypair on this PC (example):");
                        ui.monospace("ssh-keygen -t ed25519 -f work/router-packetboss -N \"\"");
                        ui.label("2. Add the public key to the router account authorized_keys.");
                        ui.label("3. Verify the router host key from the admin console, then append one line to work/router_known_hosts.");
                        ui.add_space(6.0);
                        egui::Grid::new("router_wizard_files").show(ui, |ui| {
                            ui.label("Private key file");
                            ui.text_edit_singleline(&mut self.key_name);
                            ui.end_row();
                            ui.label("Known hosts file");
                            ui.text_edit_singleline(&mut self.hosts_name);
                            ui.end_row();
                        });
                        if let Some(root) = workspace {
                            let work = root.join("work");
                            let key_ok = work.join(&self.key_name).is_file();
                            let hosts_ok = work.join(&self.hosts_name).is_file();
                            ui.horizontal(|ui| {
                                ui.label(if key_ok {
                                    RichText::new("Private key found").color(MINT)
                                } else {
                                    RichText::new("Private key missing").color(AMBER)
                                });
                                ui.label(if hosts_ok {
                                    RichText::new("Known hosts found").color(MINT)
                                } else {
                                    RichText::new("Known hosts missing").color(AMBER)
                                });
                            });
                        }
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            if ui.button("Back").clicked() {
                                self.step = 1;
                            }
                            let testing = self.test_request.is_some();
                            if ui
                                .add_enabled(!testing, egui::Button::new("Test router connection"))
                                .clicked()
                            {
                                self.run_test(workspace, settings);
                            }
                        });
                        if !self.status.is_empty() {
                            ui.label(RichText::new(&self.status).small());
                        }
                    }
                    3 => {
                        ui.heading("Enable router enrichment");
                        ui.label(&self.status);
                        ui.label("PacketBoss will poll the router about every four seconds during captures and auto-detect when enabled.");
                        ui.horizontal(|ui| {
                            if ui.button("Back").clicked() {
                                self.step = 2;
                            }
                            if ui.button("Turn on router enrichment").clicked() {
                                if let Some(root) = workspace {
                                    if let Err(error) =
                                        fs::write(root.join("work/packetboss-router-enrichment.txt"), "true")
                                    {
                                        *message = format!("Could not save preference: {error}");
                                        return;
                                    }
                                }
                                *router_enrichment = true;
                                self.open = false;
                                *message =
                                    "Router enrichment enabled. Router checks run when auto-detect or a live capture is active.".into();
                            }
                        });
                    }
                    _ => {}
                }
                ui.separator();
                if ui.button("Close").clicked() {
                    self.open = false;
                }
            });
    }

    fn run_test(&mut self, workspace: Option<&Path>, settings: &mut Option<Settings>) {
        let (Some(root), Some(settings)) = (workspace, settings.as_mut()) else {
            self.status = "Workspace settings are not available.".into();
            return;
        };
        let router = parse_ipv4(&self.router, "router IP");
        let client = parse_ipv4(&self.client, "PC IP");
        let port = self
            .ssh_port
            .parse::<u16>()
            .map_err(|_| "SSH port must be a number".to_string());
        let (router, client, port) = match (router, client, port) {
            (Ok(router), Ok(client), Ok(port)) => (router, client, port),
            (Err(error), _, _) | (_, Err(error), _) | (_, _, Err(error)) => {
                self.status = error;
                return;
            }
        };
        settings.router = router;
        settings.client = client;
        settings.ssh_user = self.ssh_user.trim().into();
        settings.ssh_port = port;
        settings.ssh_private_key = Some(PathBuf::from(self.key_name.trim()));
        settings.ssh_known_hosts = Some(PathBuf::from(self.hosts_name.trim()));
        let work = root.join("work");
        if let Err(error) = Settings::write(root, settings) {
            self.status = error;
            return;
        }
        if !monitor::router_ssh_configured(&work, settings) {
            self.status =
                "SSH key or known_hosts file is still missing under work/. Complete step 2 first."
                    .into();
            return;
        }
        let settings = settings.clone();
        let work_path = work.clone();
        let (tx, rx) = mpsc::channel();
        self.test_request = Some(rx);
        self.status = "Testing router SSH and conntrack…".into();
        std::thread::spawn(move || {
            let result = monitor::test_router_connection(&work_path, &settings);
            let _ = tx.send(result);
        });
    }
}

fn parse_ipv4(value: &str, label: &str) -> Result<Ipv4Addr, String> {
    value
        .trim()
        .parse()
        .map_err(|_| format!("Invalid {label}"))
}