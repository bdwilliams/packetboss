# PacketBoss

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![CI](https://github.com/bdwilliams/packetboss/actions/workflows/desktop-preview.yml/badge.svg)](https://github.com/bdwilliams/packetboss/actions/workflows/desktop-preview.yml)

**PacketBoss** is a native Rust desktop companion for investigating lag spikes and packet loss in online games. Keep it on a second monitor while you play: watch path health, match state, and evidence you can hand to an ISP.

<p align="center">
  <img src="docs/images/live-match.png" alt="PacketBoss Live during an active match" width="860" />
</p>

> Alpha software for Windows-first Live use. macOS and Linux builds ship for CI and contributors; Windows WebView2 + admin + OCR + Packet Monitor is the primary bar.

## Features

- **Path probes from your PC** — router, ISP hops, and public internet, kept separate from game-reported stats
- **Match-aware Live dashboard** — waiting vs match-active layouts built for a glance on a second monitor
- **Call of Duty telemetry OCR (Windows)** — reads in-game ping and packet loss without mixing them into PacketBoss latency grades
- **Optional router SSH enrichment** — read-only conntrack for stronger NAT-side server identification
- **Sessions & Path health** — review captures, compare the same server, export ISP-ready Markdown
- **First-run setup wizard** — path targets, Windows options, and optional router SSH in one flow
- **Windows installer + update check** — Inno Setup package on GitHub Releases, with in-app “Check for updates”

<p align="center">
  <img src="docs/images/live-waiting.png" alt="PacketBoss Live waiting for a match" width="860" />
</p>

## Download

1. Grab the latest package from [GitHub Releases](https://github.com/bdwilliams/packetboss/releases).
2. On Windows, prefer the **`PacketBoss-*-windows-x64-setup.exe`** installer when available (Start Menu shortcut, uninstall entry, Program Files layout). A portable `.exe` remains available.
3. Verify the SHA-256 checksum published beside each asset.
4. On first launch, complete the setup wizard (router LAN IP for path probes; router SSH is optional/advanced).

**Windows note:** install the [WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/) if the app cannot start the embedded UI. For Packet Monitor and full-match capture, run elevated (the wizard and Settings explain this).

## Why PacketBoss exists

The project started with intermittent Warzone packet-loss spikes above 20% on a wired 2.5 Gbps symmetrical fiber connection. The useful question was what happened in the few seconds when the game felt bad. In one capture, Warzone reported 24% loss while the parallel probes were all responding. Keeping both observations shows how far the evidence goes and gives an ISP specific timestamps to investigate.

## Run a session

1. Finish first-run setup (or open **Settings**) so path probes have a router LAN IP. **Glance layout**, **Always on top**, **Auto-detect games**, and (on Windows) **Call of Duty telemetry OCR**, alerts, and **full-match Packet Monitor capture** default on; turn them off in Settings if you prefer.
2. Choose the game profile in **Settings**. PacketBoss includes Call of Duty (Multiplayer, DMZ, Warzone), Minecraft Java/Bedrock, and custom TCP or UDP profiles.
3. With auto-detect enabled, PacketBoss watches game sockets on this PC and can start a capture when it sees repeated activity. Captures archive after idle; you can finish early. Use **Path health** for idle incident history and ISP-ready export.

Supported titles are registered as game adapters under `desktop/src/games/`. Call of Duty and Minecraft ship today; adding another game means implementing `GameAdapter` and appending it to `games::ALL` (process names, ports, OCR/Packet Monitor flags, and quiet timing).
4. Record the percentage shown in your game with **Mark in-game loss**. Expand a session event for severity, time, and measurement details.
5. Use **Sessions** to browse the server map, search reviewed captures, and export Markdown reports.

Only one PacketBoss window per OS user can run.

### Embedded Web UI

Desktop builds use the platform WebView for Live, Sessions, Path health, Settings, and Replays:

- **Windows** — Microsoft Edge WebView2
- **macOS** — WKWebView
- **Linux** — WebKitGTK 4.1 (+ GTK 3)

Assets load same-origin inside the WebView (Windows uses `https://packetboss.localhost/`). PacketBoss does not open a TCP listener for the interface.

## Understand the measurements

- **Router, ISP, and public probes** show where symptoms coincided. An intermediate router can ignore or delay ICMP while still forwarding traffic.
- **Direct latency** is TCP connect time for TCP games and ICMP echo RTT for UDP games. Server-probe loss is calculated only from attempts to that endpoint; other loss sources stay separate.
- **Game-reported OCR values** (Windows CoD) are never used as a fallback for PacketBoss latency grades.
- **Current server** combines the likely endpoint, estimated location, and observation source (local sockets, Packet Monitor, or optional router conntrack).

See [docs/known-limitations.md](docs/known-limitations.md) for capture and OCR caveats.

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

From `desktop/`:

```bash
cargo test --locked
cargo run
cargo build --release --locked
```

Windows local package:

```powershell
powershell -File desktop/build-windows.ps1
# optional Inno installer (requires Inno Setup 6 on PATH as ISCC)
powershell -File desktop/installer/build-installer.ps1
```

Tag a release with `desktop-v` + the Cargo version (for example `desktop-v3.0.0-alpha.85`) after updating [`CHANGELOG.md`](CHANGELOG.md). CI drafts a prerelease with platform packages, Windows installer when built, SHA-256 sidecars, and notes.

## Contributing

See [`CONTRIBUTING.md`](CONTRIBUTING.md). Security reports: [`SECURITY.md`](SECURITY.md).

## License

MIT — see [`LICENSE`](LICENSE).
