# Changelog

## [Unreleased]

- Collect the expensive per-process GPU Engine performance counters at most every 2 seconds instead of every 500 ms during matches, and read the GPU's dedicated VRAM size from the registry once instead of on every sample.

- Skip web UI DOM and chart re-renders when `/api/live` returns an unchanged snapshot or the window is hidden, polling immediately when it becomes visible again.

- Check only the newest few capture folders for an in-progress recording each second while idle, instead of statting every past session's files.

- Rebuild the web UI's live snapshot at most twice a second (immediately after a button press) instead of on every window frame, trimming CPU during window drags, resizes, and save-on-close.

- Stop re-probing hardware encoder DLLs, the FFmpeg location, elevation, and session-detail CSVs on every UI frame; results are now briefly cached, cutting background disk and driver work while PacketBoss sits on a second monitor.

- Make the replay bookmark hotkey remappable in Settings → Replays & video (`F6`–`F12`, `Pause`, `ScrollLock`, or `Disabled`) with conflict notes for keys commonly used by Steam, overlays, or fullscreen toggles.

- Prefer GPU-accelerated DXGI Desktop Duplication (`ddagrab`) over `gdigrab` for Windows gameplay video capture when supported by the installed FFmpeg build, reducing capture CPU overhead and fullscreen flicker while keeping `gdigrab` as a fallback.

- Gate the Windows HUD OCR worker on OCR-capable detection profiles and slow its polling from 1s to 3s when the game window is unfocused, cutting idle OCR CPU usage without affecting in-match readings.

- Split Settings into grouped sections with a sidebar: Game detection, Network path, Router SSH, Alerts, Replays & video, Setup checks, App & startup, and Diagnostics. Each toggle sits with its related controls, Setup checks shows a count of readiness items that need attention, and opening router SSH setup jumps to its section. On narrow windows the sidebar becomes a row of tabs.

- Harden administrator mode on Windows. PacketBoss now remembers the no-prompt administrator launch only when installed in Program Files (the installer now defaults to an all-users install); other installs ask at each launch. The Call of Duty OCR script is passed to PowerShell directly instead of through a writable file, and Packet Monitor and task files go in administrator-only folders. Router SSH tools come from Windows' built-in OpenSSH. In a Program Files install, PresentMon and FFmpeg load only from its `tools` folder.

- Add provisional game adapters for Fortnite, Destiny 2, ARC Raiders, and Counter-Strike 2, expand Minecraft Bedrock detection to UDP 19132–19133, and disambiguate shared ports (such as UDP 3074 and 27015) using the owning process name.

- Detect local game processes and sockets on Windows through native process and socket tables instead of launching PowerShell and netstat on every discovery poll, which reduces CPU spikes and stops background console processes from appearing while you play.

- Open download and update links directly in the browser instead of through the Windows command shell, and only for PacketBoss's known download sites. Update `serde_json` for two security advisories and check dependencies against RustSec advisories in CI.

## [3.1.1] - 2026-12-18

- Stop frame-pacing incidents while the game window is not focused (the game drops to a background FPS cap), and only open them after the in-match HUD (ping and loss) has been sustained for 10 seconds, so lobby and menu frame dips stop appearing on the timeline.

## [3.1.0] - 2026-12-18

- Move PC bandwidth off the bottom of Live into Session details with a compact footer chip, so Network Path and Experience Summary stay fully visible on a secondary monitor. Tighten the Performance card back to one detail line and shorten the footer chips to Path and Router.

- Finish replay bookmarks after their post-event window (telemetry and video), sync the replay HUD to the video's wall-clock start, and add "Export shareable clip" with an optional telemetry HUD burned in.

- Add explicit IP/hostname redaction and a live report preview before copying or exporting ISP reports and case packages.

- Measure loaded latency during the link speedtest: idle, download, and upload TCP connect RTT with increase over idle and probe loss, shown in Settings. The speedtest no longer starts during an active match.

- Explain each diagnosed incident with separated synchronized observations, healthy/disagreeing checks, missing evidence, confidence, and a concrete next check on Live and Details.

- Replace placeholder Windows bandwidth with native adapter rates and per-process TCP/UDP attribution, show app/PID rates on Live, retain them in replay evidence, and compare upload/download pressure with separate speedtest references.

- Run macOS CI tests and packages on Apple Silicon; stop using Intel macOS runners.

- Reserve official release tags and GitHub release drafts for stable versions; alpha/development builds remain local builds or CI artifacts.

- Capture frame intervals for the detected game process, prefer its connection owner, and keep CoD OCR/lobby state separate from other games. Add Settings setup/readiness with guided PresentMon/FFmpeg downloads, executable checks, and a shared tools folder.

- Add optional Windows PresentMon frame capture for active CoD matches, measured frame intervals, p95/1% lows, source/status labels, and frame-peak telemetry; update limitations and record the product roadmap.

- Validate release packaging, checksums, notes, and GitHub CLI arguments in PR checks before a release tag is pushed.

## [3.0.0] - 2026-12-18

First stable release.

- Ignore CoD OCR FPS readings below 20 and the "number before FPS" fallback when it is really the ping value, which caused false Frame pacing incidents in pre- and post-game lobbies.
- Link speedtest runs a 25 MB warm-up and then parallel streams on fast links, so multi-gig connections are no longer capped near 400 Mbps by a single short download.
- Run speedtest always starts when clicked and shows live progress (stage, percent, and a progress bar) in Settings and on the Live Link chip.
- Fix the macOS and Linux CI builds, which failed because auto-join helpers used Windows-only state outside a Windows-only block.
- Require a clean `cargo fmt` and `cargo clippy -D warnings` before commits, with a repo pre-commit hook (`git config core.hooksPath .githooks`), and remove unused legacy egui code.
- Experience Timeline marks diagnosis incidents with a shaded band, a dashed start line, and a label across all five lanes.
- Frame pacing must last 4 seconds before an incident opens, so dropping into the 30 FPS lobby no longer flashes a warning.
- Experience Timeline drops its subtitle and uses tighter padding and single-line lane labels so the five lanes have more room.
- Live KPI row is now three matching cards (Performance with FPS and frame time, Game Latency, Packet Loss), each with a title, value, source line, and full-width sparkline.
- Do not raise Frame pacing during CoD's steady 30 FPS menu/lobby cap when GPU and CPU are idle.
- Click the Link chip on Live to run the link speedtest directly.
- Remember an approved administrator launch in a Windows task, so later opens start elevated without another prompt.
- Compact Live layout for short windows: tighter cards and path rows, drop the path-table heading, and hide Server history until it has enough matches.
- Redesign Live around `design/live-experience.jpg`: session status bar, 2-column hero diagnosis card, 4-up KPI cards with inline sparklines, 5-lane synchronized Experience Timeline, 5-up subsystem health cards, Network Path + Experience Summary row, and a slim footer status bar.
- Live puts the path table and the 3-minute chart side by side (stacked on narrow windows), moves the status chips into the session header, and keeps the diagnosis banner to one line on short windows (hover for full text).
- Bring back a Live “last 3 minutes” chart under the path table: real-time game-reported ping alongside server, router, and public probe RTT, with an auto-scaling axis.
- PacketBoss Checks no longer copies the game’s OCR ping when the server ignores direct probes; it shows “—” and says no independent RTT is available.
- Do not raise Frame pacing diagnoses from CoD lobby / menu FPS hitches; diagnosis only runs while Live is MATCH ACTIVE.
- Keep Game Reports and PacketBoss Checks from collapsing under the path table after the top-bar Live layout.
- Move navigation to a top bar, including Save Replay and session details, and stack the path table under the metric cards so a portrait second monitor can use the full width.
- Color Game Reports ping only when it is more than 5% above (gold) or below (green) the match average.
- Pull Game Reports ping up under the title and let the number fill the card instead of leaving empty space above it and below the cards.
- Show the “watching this PC” detection line inside the standby bar instead of a second status row.
- Start Call of Duty OCR from a script file. The encoded PowerShell command had grown past Windows’ command-line limit, so the collector never launched and matches were never seen.
- Show Admin vs Not admin in the native title bar, add an OCR chip on Live (failed / no telemetry / reading HUD), auto-retry OCR after it dies, and put OCR problems on the detection line.
- Fix mid-match join-in when lobby OCR blocks HUD: live ping/loss or game traffic can start recording, and cheap FPS OCR no longer waits on ping/loss.
- Split and restart the capture when the game server changes after leaving a match (including Packet Monitor–locked sessions).

- Health strip: keep OCR FPS/frame time visible whenever sampled, and drop the Game/System GPU detail line under the bar unless something is stressed.
- Keep Live glanceable during full-match Packet Monitor: drop the steady “recording this match” detection line, shorten server-unconfirmed copy, compact Regional history into one slim row, and give the secondary-monitor window more height so cards stay on-screen.
- Stop false match starts: auto-join only with HUD ping/loss (not CoD-running alone), end empty Confirm/auto-joins with no telemetry, and enlarge Game Reports / PacketBoss Checks metrics to fill the cards.
- Speed mid-match join-in without admin: auto-start from a few seconds of OCR ping/loss (shorter HUD sustain on launch), not only the Confirm button.
- Fix mid-match / join-in-progress detection: keep accumulating CoD HUD sustain through brief lobby OCR, and let sustained ping+loss win over lobby phase for auto-start.
- Warn loudly on Live when a match hits a remembered bad/lossy server or poor reputation, with Block / Don’t auto-record / Dismiss actions (Windows Firewall block when available).
- Add a post-match timeline scrubber on Sessions detail: scrub start→end, event/game-loss markers, an “At this moment” panel with nearest event and path/game samples, and best-effort replay video seek.
- Add Sessions “Export case package” to bundle the ISP investigation report, overlapping path-health log, and any session replays into `work/case-packages/` with a CASE.md index (folder path copied on success).
- Tighten CoD lobby vs MATCH ACTIVE phase gating: debounce lobby OCR so recordings do not end on flicker, budget OCR FPS/PDH off lobby frames, and expose `cod_session_phase` on the Live API.
- Introduce a game-adapter registry so Call of Duty and Minecraft are plugged in the same way; adding another supported game only requires a new adapter entry.
- Drive process gating, detection labels, and capability checks from adapters so Live/Settings no longer hard-code Call of Duty.
- Restore CoD match detection reliability: keep OCR ping/loss path first, shrink the HUD crop again, and stop per-tick process/PDH GPU scans from starving auto-detect.
- Tighten CoD OCR FPS matching to the FPS label (avoid neighboring CPU/GPU/ping digits); frame time stays derived in ms.
- Read CoD HUD FPS and VRAM USAGE via OCR; fix Windows PDH GPU/VRAM sampling; show game vs system GPU in the health detail; pin the Live alert rail under the header.
- Restore second-monitor window height (~half screen) instead of filling the display; sample GPU/VRAM/SSD via Windows PDH and FPS via RTSS when Afterburner is running.
- Add a one-shot Cloudflare link-capacity speedtest (Settings) that stores WAN down/up baselines for congestion context; show Link on the Live health strip and block the test during a match.
- Fix Test capture falsely saying video was disabled when FFmpeg was missing; require FFmpeg for encoder readiness, show install status on Live/Settings, and let top status messages be dismissed.
- Add Live “Test capture” to exercise FFmpeg rolling capture and Save Replay without a match; pill shows Stop while running.
- Show an FFmpeg capture pill on Live with Stop/Resume when gameplay video capture is running.
- Give Live more breathing room between cards, and keep a permanent alert rail that only changes color/copy when a diagnosis or standby state appears.
- Hide the Live network-readiness chart, capture-ready card, and bandwidth expander to keep the match view glanceable.
- Fold Replays into Sessions: badge on sessions with clips, “With replays only” filter, and in-session replay player; fix Save Replay hang and always write telemetry bookmarks first.
- Auto-save gameplay video clips with synchronized telemetry overlays on impact/warning incidents when opt-in video capture is enabled (FFmpeg + hardware encoder, rolling buffer during matches).
- Add System Health strip (FPS, frame time, CPU, GPU, VRAM, RAM, SSD) and extend lag diagnosis with hardware bottleneck classifications; unavailable sensors stay labeled without disabling other collectors.
- Professionalize the public repo face: MIT license, CONTRIBUTING, SECURITY, screenshot-led README, and docs images.
- Add a first-run setup wizard on Live (path probes, Windows options, optional router SSH) with a durable setup-complete flag.
- Ship a Windows Inno Setup installer from CI/GitHub Releases and an in-app Check for updates action against published releases.
- Add real-time lag diagnosis that correlates game reports with router, ISP, public, and server probes, with sticky Live banners and expandable evidence.
- Track personal performance baselines and server reputation for Live KPI comparisons and match-start history cards.
- Add telemetry replay bookmarks (Save Replay / hotkey), a Replays gallery page, and a modular gameplay-capture backend interface (hardware video still opt-in).
- Surface expandable bandwidth status on Live when utilization samples are available.
- Add Path health: always-on router/ISP/public probe incident journal with cadence, hop breakdown, and density for analysis outside matches.
- Let Path health retention be configured (1–90 days) and copy or export an ISP-ready Markdown log for the selected window.
- Remove the standalone Events page; Live sticky alerts and Session detail timelines cover the same ground.
- Sessions opens as a match grid; opening a match shows a zoomed decorative map hero (location / hostname / IP:port), full analysis, and other visits to that server.
- Keep match-average ping beside the Ping label and tint current ping amber when it rises above that average.
- Redesign Sessions as a post-game review: session cards on the left, analysis (headline, timeline, path summary, map) on the right.
- Combine Sessions and Server map into one page (map on top, recorded sessions below); remove the separate map nav item.
- Keep the Live recent-event banner sticky for 60 seconds (a newer spike resets the window), bump Live typography for second-monitor glanceability, and stop showing the “Session archived.” banner between matches.
- Keep one capture for a whole Call of Duty match while the same game server stays visible; still end on lobby/post-match OCR or a server change.
- Pin the sidebar collapse control to the bottom, and switch pages immediately with a loading state so navigation doesn’t wait on the next poll.
- Skip the legacy HTML dashboard refresh quietly when Node is missing so archive success is not drowned out by “program not found”.
- Shorten Game server path results, show match-average ping under Game Reports, and fill the Live window on the secondary monitor without scrolling.
- Embedded WebView UI on Windows, macOS, and Linux. Served over in-process `packetboss://` with JSON polling (no HTTP port). Build with `cargo build` in `desktop/`. Linux needs WebKitGTK 4.1 dev packages; Windows needs WebView2 Runtime.

## [3.0.0-alpha.71] - 2026-12-11

- Confirm the match server while MATCH ACTIVE from router conntrack or Packet Monitor, and show which source locked the Game server row.
- Wake the UI immediately on button clicks, with busy spinners until the action settles.
- Add optional debug logging (Settings) tagged with build version and git hash, plus Copy debug dump for case analysis.
- Add `desktop/build-and-restart.ps1` to rebuild `dist/PacketBoss.exe` and relaunch it without a manual close.
- Remove the legacy egui dashboard; Live, Sessions, Settings, Events, and the map are web-only (eframe still provides the native window).
- Match the embedded Live UI to `design/live-state.png`: Barlow Semi Condensed, mockup colors, typography, chart axes, and phase-specific legends.
- Redesign the Live page to match the new waiting and match-active mockups: sidebar navigation, paired metric cards, signal-path table, standby or game-impact banners, and three-minute trend charts.
- Tighten Live layout polish: centered max-width content, matched card heights, grid path table, ghost details button, and calmer typography/spacing.
- Align Live shell with mockups: full-width dashboard, mock accent palette, bar-chart brand, no bottom control bar on Live, header actions, path table separators, and in-chart legends.
- Export and copy an ISP-facing investigation report from Sessions, with a game-vs-path timeline for each capture.
- Configure router and ISP path-probe hops in Settings, with a one-shot ICMP test before they join continuous monitoring.
- Restore Glance's large game loss/latency row and up to three recent loss signals.
- Compare same-server visits in Sessions with outcome rates, loss/probe event counts, and a visit strip.
- Generate the router SSH keypair and fetch the host key from the enrichment wizard, with copyable public key text.
- Remember lossy or blocked game servers and warn when the same IP:port returns.
- Copy the latest spike summary from Live or the Glance spike banner.
- Suggest ISP first-hop and upstream targets from a short traceroute in Settings.
- Play audible loss alerts on macOS and Linux as well as Windows.
- Broaden PC-first discovery beyond Windows CoD process names to Minecraft and known game ports on every OS.
- Detect an already-active match faster after launch from local sockets or Packet Monitor.
- Archive and reopen a capture when the game server changes so consecutive matches stay separate sessions.
- PC-first auto-detect: identify game servers from local sockets and probes by default; optional router SSH enrichment wizard in Settings.
- Add glance layout for live sessions: OK/WATCH/SPIKE health, path traffic lights, sticky spike banner, and collapsed full-session details.
- Default on: glance layout, always on top, CoD OCR, full-match Packet Monitor capture, auto-locate, desktop and audible loss alerts (opt out via Settings or `work/packetboss-*.txt`).
- Keep match recordings open while the router still reports the tracked endpoint, even when conntrack counters are quiet.
- Require Call of Duty to be running before auto-recording on Windows.
- Treat inbound router packet and byte growth as match activity and parse bidirectional byte counters.
- Report UDP game-server probes without ICMP as unmeasurable instead of counting them as probe loss.
- Prefer game overlay, UDP flow RTT, and router ICMP when direct server probes are unavailable. Surface path probes separately with router median latency.
- Sample passive UDP flow RTT during elevated Call of Duty captures and ping the game server from the router over SSH.

## [3.0.0-alpha.70] - 2026-12-11

- Start with a compact sidebar and keep its expand or collapse control at the top of Live navigation.
- Keep live telemetry cards, path results, and event text within the available dashboard width.
- Use the WebView for every Windows app screen, including Sessions, Settings, the session inspector, Events, and the server map.
- Copy the matching WebView2 loader beside the executable in local Windows builds.

## [3.0.0-alpha.69] - 2026-12-11

- End Call of Duty recordings after a recognized post-match screen or sustained loss of the HUD in foreground game frames without recent match traffic.
- Show the detected game state, Windows process check age, and HUD absence timer on Live.

## [3.0.0-alpha.68] - 2026-12-11

- Start a provisional Call of Duty recording after sustained in-game HUD readings when network capture cannot yet confirm a server.
- Keep the server unconfirmed until traffic evidence identifies it and surface Packet Monitor errors while waiting.

## [3.0.0-alpha.67] - 2026-12-11

- End automatic and manually confirmed Call of Duty recordings when Windows confirms the game has closed.
- Keep the confirmed server attached when archiving a recording with one detected endpoint.

## [3.0.0-alpha.66] - 2026-12-11

- Require sustained two-way Call of Duty traffic before auto-recording. Router entry renewals and open sockets can also occur in the lobby.
- Use readable overlay telemetry to check for a match sooner, and show recognized sign-in, matchmaking, and pregame phases while waiting.

## [3.0.0-alpha.65] - 2026-12-11

- Show Router, ISP, Public, and Game Ping together in Glance, with server latency sources in the details.
- Use Barlow Semi Condensed for live ping, loss, and session timer numbers.
- Left-align the Call of Duty session label.

## [3.0.0-alpha.64] - 2026-12-11

- Move the Call of Duty **Not in a game** button to the right edge of the session banner.
- Align the Glance network KPI cards in a responsive grid and keep long server details inside the Server path card.

## [3.0.0-alpha.63] - 2026-12-11

- Serialize Packet Monitor collectors and recover a leftover PacketBoss capture so reopen can check an in-progress match.

## [3.0.0-alpha.62] - 2026-12-11

- Color collector readiness using fresh OCR readings and direct probe replies, and distinguish waiting, partial OCR, stale probes, and unanswered checks.

## [3.0.0-alpha.61] - 2026-12-10

- Increase KPI and Glance status typography and open measurement details by selecting a KPI card.

## [3.0.0-alpha.60] - 2026-12-10

- Explain degraded ISP and Public checks with the target name, address, protocol, and missed count in Glance and in KPI tooltips.

## [3.0.0-alpha.59] - 2026-12-10

- Check for an existing Call of Duty match on elevated launch even when full-match capture is off.
- Increase the four KPI values and spacing, and remove the Recent signals list from Glance.

## [3.0.0-alpha.58] - 2026-12-10

- Bring standby closer to the design mockup with a four-column strip at normal window widths, aligned status rows, and secondary controls tucked into Collector details.

## [3.0.0-alpha.57] - 2026-12-10

- Keep the same Router, ISP, Public, and Game KPI strip in standby and live matches. Show game-reported ping and loss in the Game card and fold the detailed comparison below it.

## [3.0.0-alpha.56] - 2026-12-10

- Build the flat standby design with a compact Router, ISP, Public, and Game KPI strip, collector readiness, and right-aligned manual match control.
- Retry elevated game traffic discovery periodically in standby when full-match capture is enabled, and recheck after an automatic stop.

## [3.0.0-alpha.55] - 2026-12-10

- Keep the Call of Duty standby banner compact while leaving the manual match button on the right.

## [3.0.0-alpha.54] - 2026-12-10

- Put the manual match button on the right of the Call of Duty banner. Show optional pregame OCR hints and label the destination and protocol of direct server probes.

## [3.0.0-alpha.53] - 2026-12-10

- Keep a Call of Duty session open when repeated traffic supports a replacement endpoint. Allow 40 seconds before marking the match uncertain to avoid flicker during short router gaps.

## [3.0.0-alpha.52] - 2026-12-10

- Present sessions in a full-width table with relative times, server endpoints, outcomes, event counts, and same-server filtering.

## [3.0.0-alpha.51] - 2026-12-10

- Show when Call of Duty is open and use an elevated startup traffic check to find matches already underway when full-match capture is enabled.

## [3.0.0-alpha.50] - 2026-12-10

- Add an option to request administrator permissions at Windows launch and show actual elevation in the navigation bar.

## [3.0.0-alpha.49] - 2026-12-10

- Explain degraded ISP status with separate first-hop and upstream missed-check counts and indicate when public targets still replied.

## [3.0.0-alpha.48] - 2026-12-10

- End automatic Call of Duty recordings after the quiet interval even if the old router connection remains listed. Label automatic endpoint evidence as server detected during pregame or gameplay.

## [3.0.0-alpha.47] - 2026-12-10

- Keep Call of Duty in standby when the only evidence is an open local UDP port. Show No match detected until there is endpoint activity or the player confirms a match.

## [3.0.0-alpha.46] - 2026-12-10

- Show game overlay freshness, per-metric capture coverage, and an OCR retry control. Clear game readings when a recording starts.
- Make Glance mode more compact and put independent network checks next to game capture status.

## [3.0.0-alpha.45] - 2026-12-10

- Open the Windows dashboard on a secondary monitor when available and fit it inside that monitor's work area.

## [3.0.0-alpha.44] - 2026-12-10

- Use the latest live router poll for collector freshness while keeping the on-disk setup cache throttled.

## [3.0.0-alpha.43] - 2026-12-10

- Hide the Windows console when polling local game sockets so discovery can run without interrupting gameplay.

## [3.0.0-alpha.42] - 2026-12-09

- Optionally capture each recorded Call of Duty match with Packet Monitor from one elevated app launch, and archive the observed endpoint, packet counts, and longest inbound arrival gap.

## [3.0.0-alpha.41] - 2026-12-09

- Add an on-demand Windows Packet Monitor capture to verify the dominant two-way Call of Duty UDP endpoint during a recording.

## [3.0.0-alpha.40] - 2026-12-09

- Match the live and standby design board with top navigation, streamlined collector readiness, and prominent comparison and event panels.

## [3.0.0-alpha.39] - 2026-12-09

- Compare game readings with router, ISP, and public probes. Keep direct server response separate from the packet-loss comparison.
- Show and archive passive router packet counters when available. Include path-specific probe counts and passive observations in game-reported loss events.

## [3.0.0-alpha.38] - 2026-12-09

- Retry small Call of Duty packet-loss values with a high-contrast OCR crop and record unreadable samples as gaps.
- Keep game and network readings and the latest alert visible at the top in short or narrow windows. Collapse charts and the server map into expandable sections in compact layouts.

## [3.0.0-alpha.37] - 2026-12-09

- Lead the Call of Duty Live screen with a comparison of game readings and independent network checks. Show separate router, ISP, and public probe counts aligned to the game loss sample.

## [3.0.0-alpha.36] - 2026-12-09

- Compare Call of Duty overlay readings with independent PacketBoss measurements in Live. Align the probe-loss window to the game loss reading when available.

## [3.0.0-alpha.35] - 2026-12-09

- Calculate the Live probe-loss card over a rolling 15-second window.

## [3.0.0-alpha.34] - 2026-12-09

- Label probe loss as a rolling 60-second measurement and show the missed-check count.
- Require two Call of Duty connection timer refreshes before automatically starting a match. Label automatic inference as likely in match.

## [3.0.0-alpha.33] - 2026-12-09

- Open server details inside the main window and automatically exit after saving when the player closes the window during a recording.

## [3.0.0-alpha.32] - 2026-12-09

- Add a Not in a game button to end a false Call of Duty recording, log the correction, and suppress immediate detection of the same connection.

## [3.0.0-alpha.31] - 2026-12-08

- Show uncertain Call of Duty match status when router traffic goes quiet, and let the player keep the current recording running until they finish it manually.

## [3.0.0-alpha.30] - 2026-12-08

- Enforce one PacketBoss dashboard per Windows login session using a shared Windows lock across executable copies. Keep the existing file lock for compatibility with earlier builds.

## [3.0.0-alpha.29] - 2026-12-08

- Show when lobby or match state is uncertain. Add a manual Call of Duty match confirmation that records probes and optional overlay readings while waiting for fresh router evidence of the server.

## [3.0.0-alpha.28] - 2026-12-08

- Show a prominent Call of Duty lobby or match banner, including a likely return to lobby while match traffic is quiet.

## [3.0.0-alpha.27] - 2026-12-08

- Replace the Windows packet-loss beeps with a short three-note PacketBoss chime, also available through Test sound.

## [3.0.0-alpha.26] - 2026-12-08

- Label the game metrics Ping and Packet Loss. Recognize Ping and Server Latency in the Call of Duty overlay while ignoring Input Latency.

## [3.0.0-alpha.25] - 2026-12-08

- Keep the live event panel within the dashboard, narrow the navigation sidebar, and replace its monitoring text with a status dot.

## [3.0.0-alpha.24] - 2026-12-08

- Require the Server Latency label for Call of Duty OCR and preserve recent readings across partial or blank frames until they expire.

## [3.0.0-alpha.23] - 2026-12-08

- Add an opt-in Start with Windows setting for the current user and a fixed executable path for local Windows builds.

## [3.0.0-alpha.22] - 2026-12-08

- Add optional Windows OCR for Call of Duty telemetry during detected matches. Use reported latency when direct probes do not have a fresh result, log reported packet loss as its own event, and save the sampled values in a session CSV.

## [3.0.0-alpha.21] - 2026-12-08

- Cache the last successful router check and distinguish waiting, verified, and failed checks from missing setup. Keep router readiness green while identifying game traffic.

## [3.0.0-alpha.20] - 2026-12-08

- Show Call of Duty lobby, detected match, and quiet traffic states on Windows. Require repeated endpoint activity before starting a Call of Duty match capture.

## [3.0.0-alpha.19] - 2026-12-08

- Show the installed build version in the native window title.

## [3.0.0-alpha.18] - 2026-12-08

- Try ICMP first, then time a TCP connection to the detected server IP and port. Label the measurement method in Live and the session log, and calculate server jitter from samples of the same method.

## [3.0.0-alpha.17] - 2026-12-08

### Changed

- Active sessions use a charcoal, navy, and teal layout with a full-width map. The overlay shows the hostname, endpoint, location, server latency, and elapsed time.
- The live map shows a green current pin and gray historical pins. Switch between nearby locations and all saved locations, or use the inline lookup to locate and pin an unknown server.

## [3.0.0-alpha.16] - 2026-12-08

### Added

- A **Minimize to taskbar** control. Minimized windows skip dashboard rendering while the app continues monitoring and processing session updates.

## [3.0.0-alpha.15] - 2026-12-08

### Changed

- The Live session opens with a large current-server map and an inline location lookup.
- Internet jitter is shown as a labeled fallback when the game endpoint has too few direct replies for server jitter.
- A newly appearing router flow can trigger recording when it is seen again on the next poll, without waiting for a UDP timeout refresh.

## [3.0.0-alpha.14] - 2026-12-08

### Changed

- Dashboard metric cards share one height, and the list of internet probe targets expands separately.
- Probe loss shows the missed and total checks. Game-reported loss is labeled as a manual observation.
- Server latency distinguishes missing endpoints, pending measurements, and failed replies. Server jitter shows the sample count needed for a reading.

## [3.0.0-alpha.13] - 2026-12-08

### Changed

- The game profile and automatically detected sessions are labeled Call of Duty across Multiplayer, DMZ, and Warzone.

## [3.0.0-alpha.12] - 2026-12-08

### Changed

- Sessions puts the game endpoint first and includes a one-click filter for other sessions on the same IP and port.
- Live and Server details link directly to Sessions filtered for the selected endpoint.
- Removed the duplicate Diagnostics page. Setup checks are available in Settings and live diagnostics remain on Live.

## [3.0.0-alpha.11] - 2026-12-07

### Added

- A two-tone Windows alert for packet-loss bursts seen by PacketBoss during a capture. Live has a sound toggle and a test button. The sound has a 30-second cooldown.

## [3.0.0-alpha.10] - 2026-12-07

### Added

- PacketBoss resolves server hostnames through reverse DNS. Live, Server details, and known archive endpoints show the name alongside the IP. Finished sessions include the hostname when available.

## [3.0.0-alpha.9] - 2026-12-07

### Changed

- The Live map centers and zooms in around the detected server.
- Archive Map fits all geolocated servers in the selected date range. The active server is green and saved locations are gray.

### Added

- Archive Map zoom controls, **Fit all pins**, and a **Zoom here** action for individual locations.

## [3.0.0-alpha.8] - 2026-12-07

### Changed

- Network probes run as soon as PacketBoss opens. Automatic game detection switches the same probe stream into session capture, then resumes the live network view after archival.
- Router checks run every four seconds. The app holds the selected server through brief gaps, and automatic recording ends after a longer quiet period.

### Added

- Configurable SSH port, local private key path, and verified router host-key file for additional router installations.

## [3.0.0-alpha.7] - 2026-12-07

### Added

- Windows Firewall controls in the Rust app for a selected server's exact IP, port, and protocol. The app prompts for administrator approval.

### Fixed

- Game detection can read the IPv4-prefixed, hardware-accelerated connection records returned by some routers.
- Automatic detection tolerates short gaps in router observations while still requiring evidence of continued activity.

### Removed

- The retired WinForms and C# app, along with its separate build and release pipeline. New desktop builds use Rust.

## [3.0.0-alpha.6] - 2026-12-07

### Added

- Automatic recording and archiving based on repeated activity for a unique game endpoint seen by the router.
- A prominent in-game view and opt-in automatic IP geolocation for live map pins.
- Expandable session events with severity, observed time, affected targets, and probe counts.
- A server latency grade based on the median of recent direct replies.

## [3.0.0-alpha.5] - 2026-12-07

### Added

- Game profiles for Minecraft Java, Minecraft Bedrock, Warzone, and custom TCP or UDP ports.
- The live server card measures the actual destination port for TCP games and uses direct ICMP for UDP games. Completed captures retain per-endpoint latency samples and a summary.

### Fixed

- A capture with one consistently identified game endpoint retains that association after the player disconnects.

## [3.0.0-alpha.4] - 2026-12-07

### Fixed

- PacketBoss allows just one running preview per user, including launches from different shortcuts or capture workspaces.

## [3.0.0-alpha.3] - 2026-12-07

### Added

- A Current server card on the Live dashboard with an estimated location pin, direct ICMP, and time observed. The card follows the likely gameplay endpoint as it changes.
- A separate Archive Map for browsing historical pins and session density.

### Fixed

- Finished captures no longer briefly show as read-only recordings.
- Session events wrap on the live dashboard, and chart timestamps stay within their panels.

## [3.0.0-alpha.2] - 2026-12-06

### Added

- A PacketBoss icon for the desktop window, Windows executable, and macOS application bundle.
- Version-specific notes in GitHub release drafts, with this changelog available as a download.

## [3.0.0-alpha.1] - 2026-12-06

### Added

- Rust desktop preview for Windows x64, macOS on Apple Silicon and Intel, and Linux x64.
- A second-monitor live view with recording status, current endpoint, recent probe metrics, synchronized charts, and a session event timeline.
- Server details with on-demand direct ICMP, approximate IP location, observed connection duration, and the loss history for the exact endpoint.
- An archive map with pins and session density by region, date filters, and explicit lookup for unmapped locations.
- Configurable router connection tracking for other games, including Minecraft servers on a known TCP or UDP port.

### Changed

- Live monitoring uses a bounded sample window and leaves complete capture data on disk for history and export.
- Native previews use the existing capture workspace and can refresh the legacy HTML dashboard when its builder is available.

### Preview limitations

- Exact endpoint firewall rules remain available in the Windows 2.x app.
- Router observations identify connection candidates. They do not provide the game's internal match ID or loss counter.

## [2.0.0] - 2026-12-06

### Added

- Standalone Windows desktop utility with native charts, active game connections, burst notices, and manual incident marking.
- Searchable session history and Markdown reports, with an optional refresh of the legacy HTML dashboard.
- Windows Firewall controls for a selected remote UDP endpoint.
- A build-and-test workflow that creates a draft release with a portable executable and SHA-256 checksum.
