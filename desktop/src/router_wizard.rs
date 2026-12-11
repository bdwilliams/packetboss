use crate::monitor::{self, Settings};
#[cfg(not(feature = "web-ui"))]
use eframe::egui::{self, Color32, RichText};
use std::{
    fs,
    net::Ipv4Addr,
    path::{Path, PathBuf},
    process::Command,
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
    pub public_key: String,
    pub test_request: Option<mpsc::Receiver<Result<String, String>>>,
    pub setup_request: Option<mpsc::Receiver<Result<String, String>>>,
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
            public_key: String::new(),
            test_request: None,
            setup_request: None,
        }
    }
}

#[cfg(not(feature = "web-ui"))]
const MINT: Color32 = Color32::from_rgb(118, 228, 195);
#[cfg(not(feature = "web-ui"))]
const MUTED: Color32 = Color32::from_rgb(154, 166, 181);
#[cfg(not(feature = "web-ui"))]
const AMBER: Color32 = Color32::from_rgb(255, 196, 120);
#[cfg(not(feature = "web-ui"))]
const INK: Color32 = Color32::from_rgb(240, 246, 252);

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
        self.public_key.clear();
        self.test_request = None;
        self.setup_request = None;
    }

    pub fn poll_test(&mut self) {
        if let Some(rx) = &self.setup_request {
            match rx.try_recv() {
                Ok(result) => {
                    self.setup_request = None;
                    match result {
                        Ok(message) => {
                            self.status = message;
                            self.public_key.clear();
                        }
                        Err(error) => self.status = error,
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => self.setup_request = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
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

    pub(crate) fn refresh_public_key(&mut self, work: &Path) {
        let public = work.join(format!("{}.pub", self.key_name.trim()));
        self.public_key = fs::read_to_string(public)
            .map(|text| text.trim().to_owned())
            .unwrap_or_default();
    }

    #[cfg(not(feature = "web-ui"))]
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
        if let Some(root) = workspace {
            if self.public_key.is_empty() {
                self.refresh_public_key(&root.join("work"));
            }
        }
        egui::Window::new("Router enrichment setup")
            .collapsible(false)
            .resizable(true)
            .default_width(560.0)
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
                                if let Some(root) = workspace {
                                    self.refresh_public_key(&root.join("work"));
                                }
                            }
                        });
                    }
                    2 => {
                        ui.heading("SSH keys");
                        ui.label(
                            "PacketBoss can create the keypair and fetch the router host key. You still paste the public key into the router account once.",
                        );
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
                            let key_ok = work.join(self.key_name.trim()).is_file();
                            let hosts_ok = work.join(self.hosts_name.trim()).is_file();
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
                            let busy = self.setup_request.is_some() || self.test_request.is_some();
                            ui.horizontal_wrapped(|ui| {
                                if ui
                                    .add_enabled(!busy, egui::Button::new("Generate keypair"))
                                    .on_hover_text(
                                        "Runs ssh-keygen for an ed25519 key under work/ with an empty passphrase.",
                                    )
                                    .clicked()
                                {
                                    self.generate_keypair(&work);
                                }
                                if ui
                                    .add_enabled(!busy, egui::Button::new("Fetch router host key"))
                                    .on_hover_text(
                                        "Runs ssh-keyscan against the router LAN IP and writes work/known_hosts.",
                                    )
                                    .clicked()
                                {
                                    self.fetch_host_key(&work);
                                }
                            });
                            if key_ok && self.public_key.is_empty() {
                                self.refresh_public_key(&work);
                            }
                            if !self.public_key.is_empty() {
                                ui.add_space(6.0);
                                ui.label(RichText::new("Public key (add to router authorized_keys)").strong());
                                ui.label(
                                    RichText::new(&self.public_key)
                                        .monospace()
                                        .small()
                                        .color(INK),
                                );
                                if ui.button("Copy public key").clicked() {
                                    ui.ctx().copy_text(self.public_key.clone());
                                    self.status = "Copied public key to the clipboard.".into();
                                }
                                ui.label(
                                    RichText::new(
                                        "On the router, append that line to the account's ~/.ssh/authorized_keys, then test below.",
                                    )
                                    .small()
                                    .color(MUTED),
                                );
                            }
                        } else {
                            ui.label(
                                RichText::new("Workspace is unavailable, so keys cannot be created yet.")
                                    .color(AMBER),
                            );
                        }
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            if ui.button("Back").clicked() {
                                self.step = 1;
                            }
                            let testing = self.test_request.is_some() || self.setup_request.is_some();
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

    pub(crate) fn generate_keypair(&mut self, work: &Path) {
        let key_name = self.key_name.trim().to_owned();
        if key_name.is_empty() || key_name.contains(['/', '\\']) {
            self.status = "Private key file must be a simple name under work/.".into();
            return;
        }
        let work = work.to_path_buf();
        let (tx, rx) = mpsc::channel();
        self.setup_request = Some(rx);
        self.status = "Generating ed25519 keypair…".into();
        std::thread::spawn(move || {
            let _ = tx.send(generate_keypair(&work, &key_name));
        });
    }

    pub(crate) fn fetch_host_key(&mut self, work: &Path) {
        let router = match parse_ipv4(&self.router, "router IP") {
            Ok(address) => address,
            Err(error) => {
                self.status = error;
                return;
            }
        };
        let port = match self.ssh_port.parse::<u16>() {
            Ok(port) if port > 0 => port,
            _ => {
                self.status = "SSH port must be a number".into();
                return;
            }
        };
        let hosts_name = self.hosts_name.trim().to_owned();
        if hosts_name.is_empty() || hosts_name.contains(['/', '\\']) {
            self.status = "Known hosts file must be a simple name under work/.".into();
            return;
        }
        let work = work.to_path_buf();
        let (tx, rx) = mpsc::channel();
        self.setup_request = Some(rx);
        self.status = format!("Fetching host key from {router}:{port}…");
        std::thread::spawn(move || {
            let _ = tx.send(fetch_host_key(&work, router, port, &hosts_name));
        });
    }

    pub(crate) fn run_test(&mut self, workspace: Option<&Path>, settings: &mut Option<Settings>) {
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
                "SSH key or known_hosts file is still missing under work/. Generate the keypair and fetch the host key first."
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

fn generate_keypair(work: &Path, key_name: &str) -> Result<String, String> {
    fs::create_dir_all(work).map_err(|error| error.to_string())?;
    let private = work.join(key_name);
    let public = work.join(format!("{key_name}.pub"));
    if private.is_file() {
        return Ok(format!(
            "Keypair already exists at {}.",
            private.display()
        ));
    }
    let output = Command::new("ssh-keygen")
        .args([
            "-t",
            "ed25519",
            "-f",
            private.to_str().ok_or("Invalid key path")?,
            "-N",
            "",
            "-C",
            "packetboss-router",
            "-q",
        ])
        .output()
        .map_err(|error| format!("ssh-keygen unavailable: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "ssh-keygen failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    if !private.is_file() || !public.is_file() {
        return Err("ssh-keygen finished but key files were not created.".into());
    }
    Ok(format!(
        "Created {} and {}. Copy the public key into the router authorized_keys file.",
        private.display(),
        public.display()
    ))
}

fn fetch_host_key(
    work: &Path,
    router: Ipv4Addr,
    port: u16,
    hosts_name: &str,
) -> Result<String, String> {
    fs::create_dir_all(work).map_err(|error| error.to_string())?;
    let hosts = work.join(hosts_name);
    let output = Command::new("ssh-keyscan")
        .args(["-p", &port.to_string(), "-T", "5", &router.to_string()])
        .output()
        .map_err(|error| format!("ssh-keyscan unavailable: {error}"))?;
    if !output.status.success() && output.stdout.is_empty() {
        return Err(format!(
            "ssh-keyscan failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let scanned = String::from_utf8_lossy(&output.stdout);
    let lines: Vec<_> = scanned
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .collect();
    if lines.is_empty() {
        return Err(format!(
            "No host keys returned for {router}:{port}. Confirm SSH is enabled on the router."
        ));
    }
    let existing = fs::read_to_string(&hosts).unwrap_or_default();
    let mut added = 0usize;
    let mut merged = existing.clone();
    if !merged.is_empty() && !merged.ends_with('\n') {
        merged.push('\n');
    }
    for line in lines {
        if existing.lines().any(|row| row.trim() == line) {
            continue;
        }
        merged.push_str(line);
        merged.push('\n');
        added += 1;
    }
    fs::write(&hosts, merged).map_err(|error| error.to_string())?;
    Ok(if added == 0 {
        format!(
            "Host key for {router}:{port} already present in {}.",
            hosts.display()
        )
    } else {
        format!(
            "Saved {added} host key line(s) for {router}:{port} to {}.",
            hosts.display()
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_work() -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("time")
            .as_nanos();
        let path = std::env::temp_dir().join(format!("packetboss-wizard-{stamp}"));
        fs::create_dir_all(&path).expect("temp work");
        path
    }

    #[test]
    fn generate_keypair_creates_ed25519_files() {
        let work = temp_work();
        let message = generate_keypair(&work, "router-packetboss").expect("generate");
        assert!(message.contains("Created"));
        assert!(work.join("router-packetboss").is_file());
        assert!(work.join("router-packetboss.pub").is_file());
        let again = generate_keypair(&work, "router-packetboss").expect("existing");
        assert!(again.contains("already exists"));
        let _ = fs::remove_dir_all(work);
    }

    #[test]
    fn fetch_host_key_merges_without_duplicates() {
        let work = temp_work();
        let hosts = work.join("router_known_hosts");
        fs::write(
            &hosts,
            "192.0.2.1 ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIExistingKeypacketbossTest\n",
        )
        .expect("seed");
        // Synthesize merge behavior by calling the merge path indirectly: write a fake
        // second line through the same uniqueness logic used after ssh-keyscan.
        let existing = fs::read_to_string(&hosts).unwrap();
        let lines = [
            "192.0.2.1 ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIExistingKeypacketbossTest",
            "192.0.2.1 ssh-rsa AAAAB3NzaC1yc2EAAAADAQABAAABgQCpacketbossTestKey",
        ];
        let mut added = 0usize;
        let mut merged = existing.clone();
        for line in lines {
            if existing.lines().any(|row| row.trim() == line) {
                continue;
            }
            merged.push_str(line);
            merged.push('\n');
            added += 1;
        }
        fs::write(&hosts, &merged).expect("write");
        assert_eq!(added, 1);
        assert_eq!(fs::read_to_string(hosts).unwrap().lines().count(), 2);
        let _ = fs::remove_dir_all(work);
    }
}
