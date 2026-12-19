//! Embedded PacketBoss desktop views and their in-process commands.

mod live_api;
mod pages;
mod shell;

pub use shell::LiveWebHost;

mod commands {
    use crate::{alerts, archive, map, monitor, monitor::GameProfile, server, Dashboard, View};
    use eframe::egui::{Context, ViewportCommand, WindowLevel};
    use serde::Deserialize;
    use std::path::{Component, Path};

    #[derive(Clone, Debug, Deserialize)]
    #[serde(tag = "action", rename_all = "kebab-case")]
    pub(crate) enum WebAction {
        DragWindow,
        Minimize,
        Close,
        FinishSession,
        NotInGame,
        ConfirmMatch,
        StartRecording,
        ToggleDetails,
        Navigate {
            page: String,
        },
        FilterSessions {
            query: String,
            endpoint: Option<String>,
            #[serde(default)]
            with_replays: Option<bool>,
        },
        SelectSession {
            index: usize,
        },
        SelectCapture {
            stamp: String,
        },
        ExportReport {
            copy: bool,
            #[serde(default)]
            redact: bool,
        },
        ExportCasePackage {
            #[serde(default)]
            copy: bool,
            #[serde(default)]
            redact: bool,
        },
        ExportShareableClip {
            clip_id: String,
            #[serde(default)]
            burn_in: bool,
        },
        OpenServer {
            endpoint: String,
        },
        ServerCommand {
            command: String,
        },
        MapRange {
            range: String,
        },
        PathHealthWindow {
            window: String,
        },
        PathHealthDays {
            days: u32,
        },
        ExportPathHealth {
            copy: bool,
            #[serde(default)]
            redact: bool,
        },
        LocateServers,
        SetPreference {
            key: String,
            value: bool,
        },
        SetProfile {
            profile: String,
            port: u16,
        },
        SetHotkey {
            hotkey: String,
        },
        PathTargets {
            router: String,
            first: String,
            upstream: String,
            test: bool,
        },
        SuggestHops,
        TestSound,
        Onboarding {
            command: String,
        },
        CheckUpdates,
        SetupDependency {
            tool: String,
        },
        OpenToolsFolder,
        RecheckReadiness,
        OpenRouter,
        RouterCommand {
            command: String,
            router: String,
            client: String,
            username: String,
            port: String,
            key: String,
            hosts: String,
        },
        CopySpike,
        MarkLoss {
            percent: f32,
        },
        MarkClear {
            clear: bool,
        },
        RetryOcr,
        ConfirmServer,
        CopyDebugDump,
        SaveReplay,
        StopCapture,
        ResumeCapture,
        TestCapture,
        DismissMessage,
        RunSpeedtest,
        BadServerCommand {
            command: String,
        },
    }

    pub(crate) fn dispatch_web_action(ctx: &Context, app: &mut Dashboard, action: WebAction) {
        crate::debug_log::write(&format!("web action · {action:?}"));
        if let Err(error) = dispatch(ctx, app, action) {
            crate::debug_log::write(&format!("web action failed · {error}"));
            app.message = error;
        }
    }

    fn dispatch(ctx: &Context, app: &mut Dashboard, action: WebAction) -> Result<(), String> {
        match action {
            WebAction::DragWindow => {
                ctx.send_viewport_cmd(ViewportCommand::Focus);
                ctx.send_viewport_cmd(ViewportCommand::StartDrag);
            }
            WebAction::Minimize => ctx.send_viewport_cmd(ViewportCommand::Minimized(true)),
            WebAction::Close => ctx.send_viewport_cmd(ViewportCommand::Close),
            WebAction::FinishSession if app.capture.is_some() || app.external.is_some() => {
                if app.capture.is_some() {
                    app.suppress_current_endpoint();
                }
                app.finish();
            }
            WebAction::NotInGame if app.capture.is_some() => app.report_not_in_game(),
            WebAction::ConfirmMatch => {
                #[cfg(windows)]
                app.confirm_cod_match();
            }
            WebAction::StartRecording if can_reconfigure(app) => app.start(),
            WebAction::ToggleDetails => app.live_session_details = !app.live_session_details,
            WebAction::Navigate { page } => {
                app.view = match page.as_str() {
                    "live" => View::Live,
                    "sessions" | "map" => View::History,
                    // Replays live on Sessions now (badge + With replays filter).
                    "replays" => {
                        app.history_replays_only = true;
                        View::History
                    }
                    "path-health" => View::PathHealth,
                    "settings" => View::Settings,
                    _ => return Err("Unknown PacketBoss page.".into()),
                };
                if page == "settings" {
                    app.readiness.recheck();
                }
                app.selected_server = None;
                app.live_session_details = false;
                if page == "sessions" || page == "map" || page == "replays" {
                    app.selected_entry = None;
                    app.selected_capture = None;
                }
                if page == "sessions" || page == "map" {
                    app.history_replays_only = false;
                }
            }
            WebAction::PathHealthWindow { window } => {
                app.view = View::PathHealth;
                app.selected_server = None;
                app.live_session_details = false;
                app.path_health_window = crate::path_health::normalize_window(&window).into();
            }
            WebAction::PathHealthDays { days } => {
                app.view = View::PathHealth;
                app.selected_server = None;
                app.live_session_details = false;
                let days = crate::path_health::clamp_retention_days(days as i64);
                if let Some(root) = &app.workspace {
                    crate::path_health::save_retention_days(root, days)?;
                    let _ = crate::path_health::prune(root, monitor::now(), days);
                }
                app.path_health_days = days;
                app.message = format!("Path health keeps {days} days of incidents.");
            }
            WebAction::ExportPathHealth { copy, redact } => {
                let now = monitor::now();
                let markdown = crate::path_health::isp_report_markdown(
                    app.workspace.as_deref(),
                    &app.path_health_window,
                    app.path_health_days,
                    now,
                );
                let markdown = if redact {
                    crate::redact::redact_text(&markdown)
                } else {
                    markdown
                };
                if copy {
                    ctx.copy_text(markdown);
                    app.message = if redact {
                        "Copied redacted path health report.".into()
                    } else {
                        "Copied path health report.".into()
                    };
                } else if let Some(root) = &app.workspace {
                    let path = crate::path_health::save_report(
                        root,
                        &app.path_health_window,
                        app.path_health_days,
                        now,
                    )?;
                    if redact {
                        std::fs::write(&path, &markdown).map_err(|e| e.to_string())?;
                    }
                    app.message = format!("Saved {}", path.display());
                } else {
                    return Err("Workspace is not available for export.".into());
                }
            }
            WebAction::FilterSessions {
                query,
                endpoint,
                with_replays,
            } => {
                app.view = View::History;
                app.selected_server = None;
                app.query = query.chars().take(200).collect();
                app.history_endpoint = endpoint.filter(|key| known_endpoint(app, key));
                if let Some(only) = with_replays {
                    app.history_replays_only = only;
                }
                app.selected_entry = None;
                app.selected_capture = None;
            }
            WebAction::SelectSession { index } if app.entries.get(index).is_some() => {
                app.selected_entry = Some(index);
                app.selected_capture = None;
            }
            WebAction::SelectCapture { stamp } if app.stamps.contains(&stamp) => {
                if let Some(root) = &app.workspace {
                    app.history_probe = archive::capture_probes(root, &stamp, false);
                    app.selected_capture = Some(stamp);
                    app.selected_entry = None;
                }
            }
            WebAction::ExportReport { copy, redact } => {
                let selected: Vec<_> = if let Some(index) = app.selected_entry {
                    app.entries.get(index).cloned().into_iter().collect()
                } else {
                    app.entries
                        .iter()
                        .filter(|entry| {
                            crate::matches_session(
                                entry,
                                &app.query,
                                app.history_endpoint.as_deref(),
                            ) && (!app.history_replays_only
                                || crate::session_has_replay(app, entry))
                        })
                        .cloned()
                        .collect()
                };
                if selected.is_empty() {
                    return Err("No matching sessions to report.".into());
                }
                if copy {
                    let markdown = archive::isp_report_markdown(&selected);
                    let markdown = if redact {
                        crate::redact::redact_text(&markdown)
                    } else {
                        markdown
                    };
                    ctx.copy_text(markdown);
                    let tag = if redact { "redacted " } else { "" };
                    app.message =
                        format!("Copied {tag}ISP report for {} session(s).", selected.len());
                } else if let Some(root) = &app.workspace {
                    let report = archive::report_with_redaction(root, &selected, redact)
                        .map_err(|e| e.to_string())?;
                    app.message = format!("Saved {}", report.display());
                }
            }
            WebAction::ExportCasePackage { copy, redact } => {
                let Some(index) = app.selected_entry else {
                    return Err("Open a session first to export a case package.".into());
                };
                let Some(entry) = app.entries.get(index).cloned() else {
                    return Err("Selected session is no longer available.".into());
                };
                let Some(root) = app.workspace.clone() else {
                    return Err("Workspace is not available for export.".into());
                };
                let clips = entry
                    .stamp
                    .as_deref()
                    .map(|stamp| app.replays.clips_for_session(stamp))
                    .unwrap_or_default();
                let package = crate::case_package::export(
                    &root,
                    &entry,
                    &clips,
                    app.path_health_days,
                    monitor::now(),
                    redact,
                )?;
                let tag = if redact {
                    "Redacted case package"
                } else {
                    "Case package"
                };
                if copy {
                    ctx.copy_text(package.path.display().to_string());
                    app.message = format!("{tag} ready (path copied): {}", package.path.display());
                } else {
                    app.message = format!("{tag} saved to {}", package.path.display());
                }
            }
            WebAction::ExportShareableClip { clip_id, burn_in } => {
                if app.clip_export_request.is_some() {
                    app.message = "A shareable clip is already exporting…".into();
                    return Ok(());
                }
                let clip = app
                    .replays
                    .clips
                    .iter()
                    .find(|clip| clip.id == clip_id)
                    .cloned()
                    .ok_or("Replay clip not found.")?;
                let telemetry_path = std::path::Path::new(&clip.path).join("telemetry.json");
                let telemetry: Vec<crate::intelligence::replay::TelemetrySample> =
                    std::fs::read(&telemetry_path)
                        .ok()
                        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
                        .unwrap_or_default();
                let ffmpeg = crate::intelligence::ffmpeg_capture::find_ffmpeg()
                    .ok_or("FFmpeg not found. Install FFmpeg to export clips.")?;
                let job = crate::intelligence::clip_export::plan(
                    &clip,
                    ffmpeg,
                    telemetry,
                    app.replays.config.pre_event,
                    app.replays.config.post_event,
                    burn_in,
                )?;
                let (tx, rx) = std::sync::mpsc::channel();
                app.clip_export_request = Some(rx);
                app.message = if burn_in {
                    "Exporting shareable clip with telemetry burned in…".into()
                } else {
                    "Exporting shareable clip…".into()
                };
                std::thread::spawn(move || {
                    let _ = tx.send(crate::intelligence::clip_export::run(job));
                });
            }
            WebAction::OpenServer { endpoint } if known_endpoint(app, &endpoint) => {
                app.selected_server = Some(endpoint);
                app.server_message.clear();
            }
            WebAction::ServerCommand { command } => server_command(app, &command)?,
            WebAction::MapRange { range } => {
                app.view = View::History;
                app.map_period = match range.as_str() {
                    "7" => map::Period::Week,
                    "30" => map::Period::Month,
                    _ => map::Period::All,
                };
            }
            WebAction::LocateServers if app.map_lookup.is_none() => app.lookup_web_map_locations(),
            WebAction::SetPreference { key, value } => set_preference(ctx, app, &key, value)?,
            WebAction::SetHotkey { hotkey } => {
                let normalized = crate::intelligence::replay::normalize_hotkey(&hotkey)
                    .ok_or("Unsupported bookmark hotkey.")?;
                app.replays.config.hotkey = normalized.to_owned();
                if let Some(root) = &app.workspace {
                    std::fs::write(
                        root.join("work").join("packetboss-replay-hotkey.txt"),
                        normalized,
                    )
                    .map_err(|error| error.to_string())?;
                }
                app.message = if normalized == "Disabled" {
                    "Replay bookmark hotkey disabled.".into()
                } else {
                    format!("Replay bookmark hotkey set to {normalized}.")
                };
            }
            WebAction::SetProfile { profile, port } if can_reconfigure(app) => {
                let selected = GameProfile::options()
                    .into_iter()
                    .find(|item| item.name() == profile)
                    .ok_or_else(|| "Unknown detection profile.".to_owned())?;
                app.game_profile = selected;
                app.game_port = port.max(1);
                app.watch.reset();
                app.auto_suppressed = None;
            }
            WebAction::PathTargets {
                router,
                first,
                upstream,
                test,
            } => {
                if !test && !can_reconfigure(app) {
                    return Err("Finish the current recording before changing path targets.".into());
                }
                app.path_router = router;
                app.path_isp_first = first;
                app.path_isp_upstream = upstream;
                if test {
                    if app.path_test_request.is_none() {
                        app.start_path_target_test();
                    }
                } else {
                    app.apply_path_targets()?;
                    app.path_test_status = "Path targets saved.".into();
                }
            }
            WebAction::SuggestHops if app.path_test_request.is_none() => {
                app.start_isp_hop_suggest()
            }
            WebAction::TestSound => alerts::play_loss_alert(),
            WebAction::Onboarding { command } => onboarding_command(ctx, app, &command)?,
            WebAction::SetupDependency { tool } => {
                crate::updater::open_url(crate::readiness::download_url(&tool)?)?;
                app.message =
                    "Download opened. Follow the Settings setup steps, then choose Recheck.".into();
            }
            WebAction::OpenToolsFolder => crate::readiness::open_tools_dir()?,
            WebAction::RecheckReadiness => app.readiness.recheck(),
            WebAction::CheckUpdates => {
                if app.update_request.is_some() {
                    app.message = "Update check already running…".into();
                    return Ok(());
                }
                app.update_status = "Checking GitHub Releases…".into();
                app.message = app.update_status.clone();
                let (tx, rx) = std::sync::mpsc::channel();
                app.update_request = Some(rx);
                std::thread::spawn(move || {
                    let result = (|| {
                        let check = crate::updater::check_latest()?;
                        if check.newer {
                            crate::updater::open_update(&check)?;
                        }
                        Ok(check.summary)
                    })();
                    let _ = tx.send(result);
                });
            }
            WebAction::OpenRouter if can_reconfigure(app) => {
                let settings = app
                    .settings
                    .as_ref()
                    .ok_or_else(|| "Workspace settings are unavailable.".to_owned())?;
                app.router_wizard.open_with_settings(settings);
                if let Some(root) = &app.workspace {
                    let work = root.join("work");
                    if settings.ssh_private_key.is_none()
                        && work.join("routeradmin_ed25519").is_file()
                    {
                        app.router_wizard.key_name = "routeradmin_ed25519".into();
                    }
                    app.router_wizard.refresh_public_key(&work);
                }
            }
            WebAction::RouterCommand {
                command,
                router,
                client,
                username,
                port,
                key,
                hosts,
            } => {
                if command == "close" {
                    app.router_wizard.open = false;
                    return Ok(());
                }
                if !can_reconfigure(app) {
                    return Err("Finish the current recording before changing router setup.".into());
                }
                let work = app
                    .workspace
                    .as_ref()
                    .ok_or_else(|| "Workspace is unavailable.".to_owned())?
                    .join("work");
                let name = |value: &str| {
                    matches!(
                        Path::new(value).components().collect::<Vec<_>>().as_slice(),
                        [Component::Normal(_)]
                    ) && !value.contains(['/', '\\', ':'])
                        && value.len() <= 120
                };
                if !name(&key) || !name(&hosts) {
                    return Err("Use a file name within the workspace for each SSH file.".into());
                }
                let wizard = &mut app.router_wizard;
                if !wizard.open || wizard.setup_request.is_some() || wizard.test_request.is_some() {
                    return Ok(());
                }
                if (
                    &wizard.router,
                    &wizard.client,
                    &wizard.ssh_user,
                    &wizard.ssh_port,
                    &wizard.key_name,
                    &wizard.hosts_name,
                ) != (&router, &client, &username, &port, &key, &hosts)
                {
                    wizard.step = 2;
                }
                wizard.router = router;
                wizard.client = client;
                wizard.ssh_user = username;
                wizard.ssh_port = port;
                wizard.key_name = key;
                wizard.hosts_name = hosts;
                match command.as_str() {
                    "generate" => wizard.generate_keypair(&work),
                    "host-key" => wizard.fetch_host_key(&work),
                    "test" => wizard.run_test(app.workspace.as_deref(), &mut app.settings),
                    "copy-key" => {
                        wizard.refresh_public_key(&work);
                        if !wizard.public_key.is_empty() {
                            ctx.copy_text(wizard.public_key.clone());
                        }
                    }
                    "enable" if wizard.step == 3 => {
                        set_preference(ctx, app, "router-enrichment", true)?;
                        app.router_wizard.open = false;
                    }
                    _ => {
                        return Err("Test the router connection before enabling enrichment.".into())
                    }
                }
            }
            WebAction::CopySpike => ctx.copy_text(app.spike_summary_text()),
            WebAction::MarkLoss { percent }
                if app.capture.is_some()
                    && percent.is_finite()
                    && (0.0..=100.0).contains(&percent) =>
            {
                app.add_event(
                    format!("Reported in-game loss {percent:.1}%"),
                    if percent >= 10.0 {
                        crate::Severity::High
                    } else {
                        crate::Severity::Warning
                    },
                    "Manually recorded from the game's telemetry.".into(),
                );
            }
            WebAction::MarkClear { clear } if app.capture.is_some() => app.clear = clear,
            WebAction::RetryOcr => {
                #[cfg(windows)]
                {
                    app.cod_ocr_failed = false;
                    app.cod_ocr_worker = None;
                    app.cod_ocr_retry_after = None;
                    app.cod_ocr_backoff_secs = 8;
                    app.cod_ocr_status = "Retrying Windows OCR…".into();
                }
            }
            WebAction::ConfirmServer => {
                #[cfg(windows)]
                app.check_match_server();
            }
            WebAction::CopyDebugDump => {
                let dump = app.debug_dump();
                ctx.copy_text(dump);
                app.message = format!("Copied debug dump · {}", crate::debug_log::build_id());
            }
            WebAction::SaveReplay => app.save_replay_bookmark(None),
            WebAction::StopCapture => {
                let testing = app.replays.test_capture;
                app.replays.stop_capture_user();
                if testing && !app.match_is_active_for_api(crate::monitor::now()) {
                    app.replays.end_test_capture();
                    app.message = "Test capture ended".into();
                } else {
                    app.message = "FFmpeg capture stopped".into();
                }
            }
            WebAction::ResumeCapture => {
                if let Some(root) = app.workspace.clone() {
                    let match_active = app.match_is_active_for_api(crate::monitor::now());
                    app.replays.resume_capture_user(match_active, &root);
                    app.message = if app.replays.capture_rolling() {
                        if app.replays.test_capture && !match_active {
                            "Test capture running — use Save Replay, then Stop".into()
                        } else {
                            "FFmpeg capture resumed".into()
                        }
                    } else if !app.replays.config.video_enabled {
                        "Enable gameplay video capture in Settings first".into()
                    } else {
                        app.replays
                            .capture_health()
                            .last_error
                            .unwrap_or_else(|| "Could not start FFmpeg capture".into())
                    };
                }
            }
            WebAction::TestCapture => {
                if let Some(root) = app.workspace.clone() {
                    match app.replays.start_test_capture(&root) {
                        Ok(()) => {
                            app.message =
                                "Test capture running — wait a few seconds, Save Replay, then Stop"
                                    .into();
                        }
                        Err(error) => app.message = error,
                    }
                } else {
                    return Err("Workspace is not available for capture.".into());
                }
            }
            WebAction::DismissMessage => {
                app.message.clear();
            }
            WebAction::BadServerCommand { command } => app.bad_server_command(&command)?,
            WebAction::RunSpeedtest => {
                if app.speedtest_request.is_some() {
                    app.message = "Speedtest already running…".into();
                    return Ok(());
                }
                if app.match_is_active_for_api(monitor::now()) {
                    app.message =
                        "Run the speedtest outside a match so its test traffic does not distort game measurements."
                            .into();
                    return Ok(());
                }
                app.speedtest_progress_pct = Some(5);
                app.speedtest_status = "Starting Cloudflare speedtest…".into();
                app.message = app.speedtest_status.clone();
                let (tx, rx) = std::sync::mpsc::channel();
                app.speedtest_request = Some(rx);
                std::thread::spawn(move || {
                    crate::intelligence::link_capacity::run_speedtest_with_progress(&tx);
                });
            }
            _ => {}
        }
        Ok(())
    }

    fn can_reconfigure(app: &Dashboard) -> bool {
        app.capture.is_none()
            && app.external.is_none()
            && app.saving.is_none()
            && !app.close_after_save
    }

    fn onboarding_command(ctx: &Context, app: &mut Dashboard, command: &str) -> Result<(), String> {
        if app.setup_complete && command != "restart" {
            return Err("Setup is already complete. Use Settings to change options.".into());
        }
        let windows_options = cfg!(windows);
        let next_after_path = if windows_options { "options" } else { "router" };
        match command {
            "restart" => {
                app.setup_complete = false;
                app.onboarding_step = "welcome".into();
                if let Some(root) = &app.workspace {
                    let _ =
                        std::fs::write(root.join("work/packetboss-setup-complete.txt"), "false");
                }
            }
            "next" => {
                let step = if app.onboarding_step.is_empty() {
                    "welcome"
                } else {
                    app.onboarding_step.as_str()
                };
                app.onboarding_step = match step {
                    "welcome" => "path".into(),
                    "path" => {
                        if app.path_router.parse::<std::net::Ipv4Addr>().is_err() {
                            return Err("Enter a valid router LAN IP before continuing.".into());
                        }
                        if can_reconfigure(app) {
                            app.apply_path_targets()?;
                            app.path_test_status = "Path targets saved.".into();
                        }
                        if !path_router_looks_set(app) {
                            return Err("Save a valid router LAN IP before continuing.".into());
                        }
                        next_after_path.into()
                    }
                    "options" => "router".into(),
                    "router" => "done".into(),
                    "done" => {
                        crate::mark_setup_complete(app)?;
                        app.message = "Setup complete. Watching for a match.".into();
                        return Ok(());
                    }
                    _ => "welcome".into(),
                };
            }
            "back" => {
                let step = app.onboarding_step.as_str();
                app.onboarding_step = match step {
                    "path" => "welcome".into(),
                    "options" => "path".into(),
                    "router" => {
                        if windows_options {
                            "options".into()
                        } else {
                            "path".into()
                        }
                    }
                    "done" => "router".into(),
                    _ => "welcome".into(),
                };
            }
            "skip-router" => {
                app.onboarding_step = "done".into();
            }
            "finish" => {
                crate::mark_setup_complete(app)?;
                app.message = "Setup complete. Watching for a match.".into();
            }
            "open-router" => {
                dispatch(ctx, app, WebAction::OpenRouter)?;
                app.view = View::Settings;
            }
            other => return Err(format!("Unknown onboarding command: {other}")),
        }
        Ok(())
    }

    fn path_router_looks_set(app: &Dashboard) -> bool {
        app.probe_engine.is_some() && app.path_router.parse::<std::net::Ipv4Addr>().is_ok()
    }

    fn known_endpoint(app: &Dashboard, key: &str) -> bool {
        server::endpoint_address(key).is_some()
            && (app
                .candidate
                .as_ref()
                .is_some_and(|endpoint| endpoint.key() == key)
                || app
                    .entries
                    .iter()
                    .any(|entry| entry.endpoint.as_deref() == Some(key))
                || app.server_memory.get(key).is_some())
    }

    fn server_command(app: &mut Dashboard, command: &str) -> Result<(), String> {
        let key = app
            .selected_server
            .clone()
            .ok_or_else(|| "Open a server first.".to_owned())?;
        match command {
            "mark-bad" => {
                app.server_memory.mark_bad(&key, "Marked as a bad server.");
                app.persist_server_memory();
                app.server_message = format!("Remembered {key} as a bad server.");
            }
            "forget" => {
                if app
                    .server_memory
                    .get(&key)
                    .is_some_and(|entry| entry.blocked)
                {
                    return Err("Unblock this endpoint before forgetting it.".into());
                }
                app.server_memory.forget(&key);
                app.memory_warned.remove(&key);
                app.persist_server_memory();
                app.server_message = format!("Forgot {key}.");
            }
            "locate" => {
                if let Some(ip) = server::endpoint_address(&key) {
                    if app.location_request.is_none() {
                        app.request_location(ip);
                    }
                    app.request_hostname(ip);
                }
            }
            #[cfg(windows)]
            "block" | "unblock" => {
                let transport = app
                    .candidate
                    .as_ref()
                    .filter(|endpoint| endpoint.key() == key)
                    .map(|endpoint| endpoint.transport.as_str())
                    .or_else(|| {
                        app.entries
                            .iter()
                            .find(|entry| entry.endpoint.as_deref() == Some(key.as_str()))
                            .and_then(|entry| entry.server_transport.as_deref())
                    });
                let target = server::LatencyTarget::from_key(&key, transport.unwrap_or("udp"))
                    .ok_or_else(|| "Invalid game server endpoint.".to_owned())?;
                let action = if command == "block" {
                    crate::firewall::Action::Block
                } else {
                    crate::firewall::Action::Unblock
                };
                app.request_firewall_change(action, target);
            }
            _ => return Err("Unknown server action.".into()),
        }
        Ok(())
    }

    fn set_preference(
        ctx: &Context,
        app: &mut Dashboard,
        key: &str,
        value: bool,
    ) -> Result<(), String> {
        if key == "auto-detect" {
            app.auto_detect = value;
            app.watch.reset();
            return Ok(());
        }
        #[cfg(windows)]
        if key == "start-with-windows" {
            crate::startup::set_enabled(value).map_err(|error| error.to_string())?;
            app.start_with_windows = Ok(value);
            return Ok(());
        }
        if key == "video-capture" {
            app.replays.config.video_enabled = value;
            if let Some(root) = app.workspace.clone() {
                std::fs::write(
                    root.join("work").join("packetboss-video-capture.txt"),
                    value.to_string(),
                )
                .map_err(|error| error.to_string())?;
                let match_active = app.match_is_active_for_api(crate::monitor::now());
                app.replays.sync_capture(match_active, &root);
            }
            return Ok(());
        }
        if key == "auto-record-incidents" {
            app.replays.config.auto_record_incidents = value;
            if let Some(root) = &app.workspace {
                std::fs::write(
                    root.join("work")
                        .join("packetboss-auto-record-incidents.txt"),
                    value.to_string(),
                )
                .map_err(|error| error.to_string())?;
            }
            return Ok(());
        }
        let field = match key {
            "router-enrichment" => &mut app.router_enrichment,
            "auto-locate" => &mut app.auto_locate,
            "desktop-alerts" => &mut app.desktop_alerts,
            "audio-alerts" => &mut app.audio_alerts,
            "always-on-top" => &mut app.pin,
            "debug-logging" => &mut app.debug_logging,
            #[cfg(windows)]
            "launch-admin" => &mut app.launch_admin,
            #[cfg(windows)]
            "cod-ocr" => &mut app.cod_ocr_enabled,
            #[cfg(windows)]
            "full-packet-capture" => &mut app.full_packet_capture_enabled,
            _ => return Err("Unknown PacketBoss setting.".into()),
        };
        if let Some(root) = &app.workspace {
            std::fs::write(
                root.join("work").join(format!("packetboss-{key}.txt")),
                value.to_string(),
            )
            .map_err(|error| error.to_string())?;
        }
        *field = value;
        if key == "debug-logging" {
            crate::debug_log::set_enabled(value);
        }
        #[cfg(windows)]
        if key == "launch-admin" {
            if value && crate::packet_monitor::elevated() {
                crate::startup::install_admin_task().map_err(|error| error.to_string())?;
            } else if !value {
                let _ = crate::startup::remove_admin_task();
            }
        }
        if key == "always-on-top" {
            ctx.send_viewport_cmd(ViewportCommand::WindowLevel(if value {
                WindowLevel::AlwaysOnTop
            } else {
                WindowLevel::Normal
            }));
        }
        Ok(())
    }
}

pub(crate) use commands::{dispatch_web_action, WebAction};

pub fn startup_error(ctx: &eframe::egui::Context, error: &str) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
        let message: Vec<u16> = format!("PacketBoss could not start WebView2.\n\n{error}")
            .encode_utf16()
            .chain([0])
            .collect();
        let title: Vec<u16> = "PacketBoss".encode_utf16().chain([0]).collect();
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                message.as_ptr(),
                title.as_ptr(),
                MB_OK | MB_ICONERROR,
            )
        };
    }
    #[cfg(not(windows))]
    eprintln!("PacketBoss could not start the WebView: {error}");
    ctx.send_viewport_cmd(eframe::egui::ViewportCommand::Close);
}
