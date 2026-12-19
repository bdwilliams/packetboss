# PacketBoss

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![CI](https://github.com/bdwilliams/packetboss/actions/workflows/desktop-preview.yml/badge.svg)](https://github.com/bdwilliams/packetboss/actions/workflows/desktop-preview.yml)

**PacketBoss** is a native Rust desktop companion for investigating lag spikes, packet loss, and frame-pacing problems in online games. Keep it on a second monitor while you play: one glance tells you whether the problem is your PC, your network, your ISP, or the game server, and every incident is saved as evidence you can hand to an ISP.

<p align="center">
  <img src="docs/images/live-dashboard.png" alt="PacketBoss Live Experience Dashboard" width="860" />
</p>

> Windows is the primary platform (WebView2, administrator mode, Call of Duty OCR, and Packet Monitor). macOS Apple Silicon (ARM64) and Linux builds ship from CI for contributors and path-probe use.

## Features

- **Live Experience Dashboard** — built for a portrait second monitor (layout mockup: [`design/live-experience.jpg`](design/live-experience.jpg)):
  - **Diagnosis banner** — current state (Standby, Match active, incident) with the most likely cause and confidence.
  - **KPI cards** — Performance (FPS and frame time), Game Latency, and Packet Loss, each with a sparkline.
  - **Experience Timeline** — the last 3 minutes of frame time, GPU, CPU, game latency (with a public-internet RTT reference), and packet loss on one shared time axis, with diagnosed incidents marked as shaded bands.
  - **Subsystem health** — GPU, CPU, Memory, Storage, and Network cards with live utilization.
  - **Network Path + Experience Summary** — router, ISP, public internet, and game server probe status next to a plain-language session summary.
  - **Status footer** — monitoring state, admin vs standard user, path probes, router SSH, link capacity, and OCR status. Click the **Link** chip to run a speedtest.
- **Measurement honesty** — game-reported OCR values, direct server probes, and router/ISP/public path probes stay separate and are never blended into one number.
- **Incident diagnosis** — classifies network, server, and frame-pacing problems from combined evidence. Frame-pacing checks ignore CoD's 30 FPS menu cap and brief FPS transitions.
- **Call of Duty telemetry OCR (Windows)** — reads in-game ping, packet loss, FPS, and VRAM from the HUD, and detects lobby and post-match screens.
- **Replays and bookmarks** — high-impact incidents are bookmarked automatically with telemetry. Press **F8** or **Save Replay** to bookmark by hand. Gameplay video capture (FFmpeg) is opt-in.
- **PC bandwidth attribution (Windows)** — live adapter download/upload rates and per-process TCP/UDP traffic, with PID/game labels and replay evidence. Per-app collection needs administrator permissions. [Scopes and limitations](docs/bandwidth.md).
- **Link capacity speedtest** — Cloudflare-based download/upload baseline. Fast links get parallel streams so multi-gig connections measure correctly.
- **Optional router SSH enrichment** — read-only conntrack for stronger NAT-side game server identification.
- **Sessions and Path health** — review captures, compare the same server, and export ISP-ready Markdown and case packages.
- **First-run setup wizard** — path targets, Windows options, and optional router SSH in one flow.
- **Setup & readiness in Settings** — guided PresentMon/FFmpeg downloads, a per-user tools folder, executable checks, WebView2 download, and monitoring/administrator readiness. Frame capture follows the detected game process; CoD HUD OCR stays game-specific.
- **Windows installer and update check** — Inno Setup package on GitHub Releases, with in-app “Check for updates”.

## Download

1. Grab the latest package from [GitHub Releases](https://github.com/bdwilliams/packetboss/releases).
2. On Windows, prefer the **`PacketBoss-*-windows-x64-setup.exe`** installer (Start Menu shortcut, uninstall entry, Program Files layout). A portable `.exe` is also available.
3. Verify the SHA-256 checksum published beside each asset.
4. On first launch, complete the setup wizard (router LAN IP for path probes; router SSH is optional).

**Windows note:** install the [WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/) if the app cannot start the embedded UI. Packet Monitor capture needs administrator rights; enable **Launch as administrator** in Settings and approve the prompt once.

## Why PacketBoss exists

The project started with intermittent Warzone packet-loss spikes above 20% on a wired 2.5 Gbps symmetrical fiber connection. The useful question was what happened in the few seconds when the game felt bad. In one capture, Warzone reported 24% loss while the parallel probes were all responding. Keeping both observations shows how far the evidence goes and gives an ISP specific timestamps to investigate.

## Run a session

1. Finish first-run setup (or open **Settings**) so path probes have a router LAN IP.
2. Choose the game profile in **Settings**. PacketBoss includes Call of Duty (Multiplayer, DMZ, Warzone), Minecraft Java/Bedrock, and custom TCP or UDP profiles.
3. With **Auto-detect games** on, PacketBoss watches game traffic on this PC (and CoD HUD telemetry on Windows) and starts recording when a match begins. Live shows **Standby** while it waits and **Match active** during play. Use **Not in a game** in the top bar if a lobby is mistaken for a match. Captures archive after idle, or click **Finish** to end one early.
4. Open **Session details** to record the loss percentage your game showed, mark a session as clear, or confirm the server with Packet Monitor.
5. Use **Sessions** to browse the server map, search reviewed captures, and export Markdown reports. Use **Path health** for idle incident history and ISP-ready export.

Only one PacketBoss window per OS user can run.

### Settings defaults

These default **on** unless `work/packetboss-{name}.txt` in the workspace is exactly `false`:

| Setting | File name |
|---------|-----------|
| Always on top | `always-on-top` |
| Auto-locate servers | `auto-locate` |
| Desktop attention alerts | `desktop-alerts` |
| Audible loss alerts | `audio-alerts` |
| Auto-bookmark high-impact incidents | `auto-record-incidents` |
| Launch as administrator (Windows) | `launch-admin` |
| Read in-game overlay telemetry (OCR, Windows) | `cod-ocr` |
| Capture matches with Packet Monitor (Windows) | `full-packet-capture` |

**Router enrichment (SSH)** and **gameplay video capture** default off and only turn on when their file is exactly `true` (`router-enrichment`, `video-capture`).

### Supported games

Supported titles are registered as game adapters under `desktop/src/games/`. Call of Duty and Minecraft ship today. To add another game, implement `GameAdapter` and append it to `games::ALL` (process names, ports, OCR/Packet Monitor flags, and quiet timing).

### Embedded web UI

The dashboard is an embedded web UI (`desktop/ui/`) hosted in the platform WebView:

- **Windows** — Microsoft Edge WebView2
- **macOS** — WKWebView
- **Linux** — WebKitGTK 4.1 (+ GTK 3)

Assets load same-origin inside the WebView (Windows uses `https://packetboss.localhost/`). Live polls a JSON snapshot about once per second, and buttons talk to Rust over WebView IPC. PacketBoss does not open a TCP listener for the interface.

## Understand the measurements

- **Router, ISP, and public probes** show where symptoms coincided. An intermediate router can ignore or delay ICMP while still forwarding traffic.
- **Direct latency** is TCP connect time for TCP games and ICMP echo RTT for UDP games. Many game servers ignore probes, so missed server probes are not treated as gameplay loss.
- **Game-reported OCR values** (Windows CoD) are labeled "Game reported" and never used as a fallback for PacketBoss probe latency.
- **Link capacity** is TCP throughput to Cloudflare, not game UDP path health. Run it outside a match: it briefly saturates your connection and can use up to about 625 MB on fast links.
- **Current server** combines the likely endpoint, estimated location, and observation source (local sockets, Packet Monitor, or optional router conntrack).

See [known limitations](docs/known-limitations.md), [PresentMon frame capture setup](docs/frame-capture.md), [diagnosis details](docs/gaming-intelligence.md), and the [roadmap](docs/roadmap.md).

## Router SSH setup (optional)

Router enrichment is **optional**. Path probes and direct server checks work without it. Prefer the in-app wizard (**Settings → Set up router SSH**, or the first-run advanced step). Manual file setup:

1. Generate a dedicated SSH keypair for PacketBoss; install the public key on the router account.
2. Verify the router host-key fingerprint from a trusted source; store it in the workspace known-hosts file.
3. Write `work/packetboss-settings.json` with router/client LAN IPs, SSH user/port, and key filenames:

```json
{
  "router": "192.168.1.1",
  "client": "192.168.1.30",
  "ssh_user": "routeradmin",
  "ssh_port": 22,
  "ssh_private_key": "router-packetboss",
  "ssh_known_hosts": "router_known_hosts"
}
```

Keep SSH on your LAN. Workspace and SSH files stay local—never commit them.

## Build and release

All `cargo` commands run from `desktop/` (there is no workspace `Cargo.toml` at the repo root):

```bash
cargo test --locked
cargo run
cargo build --release --locked
```

Every commit must pass formatting and clippy with warnings denied. Enable the repo pre-commit hook once per clone:

```bash
git config core.hooksPath .githooks
cargo fmt -- --check
cargo clippy --locked --all-targets -- -D warnings
```

Windows local package:

```powershell
powershell -File desktop/build-windows.ps1
# optional Inno installer (requires Inno Setup 6 on PATH as ISCC)
powershell -File desktop/installer/build-installer.ps1
```

Alpha versions are development builds: version bumps and commits do not create tags or GitHub Releases. Use local builds or the Windows/macOS/Linux artifacts attached to successful Actions runs. CI ignores prerelease tags for the release-build trigger.

For an official **stable** release, move the `[Unreleased]` notes in [`CHANGELOG.md`](CHANGELOG.md) under a heading for the Cargo version, then push a tag of `desktop-v` plus that version (for example `desktop-v3.0.0`). CI builds Windows, macOS, and Linux packages, the Windows installer, and SHA-256 sidecars, then drafts a GitHub release with that changelog section as notes and `CHANGELOG.md` attached. Only stable `desktop-vX.Y.Z` tags can create release drafts; alpha, beta, RC, and build-metadata tags are excluded. Request a stable release explicitly before creating its tag.

## Contributing

See [`CONTRIBUTING.md`](CONTRIBUTING.md). Security reports: [`SECURITY.md`](SECURITY.md).

## License

MIT — see [`LICENSE`](LICENSE).
