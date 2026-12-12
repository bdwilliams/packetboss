# PacketBoss

PacketBoss is a native Rust desktop companion for investigating lag spikes and packet loss in online games. It runs on Windows, macOS, and Linux. Keep it on a second monitor to watch network probes, the likely game endpoint, and session events, then compare captures or export a report for your ISP.

## Why PacketBoss exists

The project started with intermittent Warzone packet-loss spikes above 20% on a wired 2.5 Gbps symmetrical fiber connection. The useful question was what happened in the few seconds when the game felt bad. In one capture, Warzone reported 24% loss while the parallel probes were all responding. Keeping both observations shows how far the evidence goes and gives an ISP specific timestamps to investigate.

## Run a session

1. Download the package for your platform from [GitHub Releases](https://github.com/bdwilliams/packetboss/releases) when a release is published. **Glance layout**, **Always on top**, **Auto-detect games**, and (on Windows) **Call of Duty telemetry OCR**, **audible/desktop loss alerts**, and **full-match Packet Monitor capture** default to on; disable them in **Settings** if you prefer. Choose **Minimize to taskbar** to keep monitoring with the window out of the way.
2. Choose the game profile in **Settings**. PacketBoss includes Call of Duty (including Multiplayer, DMZ, and Warzone), Minecraft Java (TCP 25565), Minecraft Bedrock (UDP 19132), and custom TCP or UDP profiles. Use the actual server port when it differs from the default.
3. With **Auto-detect games** enabled, PacketBoss watches **game sockets on this PC** (about every four seconds) and can start a capture when it sees repeated activity. **Router enrichment** (optional, under **Settings**) adds SSH conntrack on supported routers for stronger NAT-side server identification and WAN-side ICMP. Network path probes run from your PC as soon as PacketBoss opens. Captures archive after 60 seconds without game socket or router activity. You can also finish early. Use **Path health** to review how often router, ISP, and public probe incidents occur while idle, set how many days to keep (1–90), and copy or export an ISP-ready Markdown log.
4. Record the percentage shown in your game with **Mark in-game loss**. Expand a session event to see its severity, time, and measurement details. On Windows, **Audible loss alerts** plays a short three-note chime for new probe loss or game-reported loss during a capture, with at most one sound per 30 seconds. Use **Test sound** to check your audio.
5. Use **Sessions** to browse the server map, search reviewed captures, and export Markdown reports. Choose **Same server** to compare sessions on the exact IP and port. Router readiness checks are available in **Settings**. The Sessions map fits known pins for the selected date range (all time / 7 / 30 days). Capture times include the local UTC offset.

Only one PacketBoss window per OS user can run, even across capture workspaces.

### Embedded Web UI

Desktop builds use the platform WebView to display Live, session details, Sessions, Path health, Settings, and the server map:

- **Windows** — Microsoft Edge WebView2 (install the [WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/) if needed).
- **macOS** — WKWebView (included with the OS).
- **Linux** — WebKitGTK 4.1 and GTK 3 dev libraries (for example `libwebkit2gtk-4.1-dev` and `libgtk-3-dev` on Debian/Ubuntu).

The sidebar starts expanded like the Live mockup; use the toggle at the bottom of the sidebar to collapse it to the icon rail.

Assets and collector data are served inside the WebView through an in-process `packetboss://` protocol. PacketBoss does not open a TCP listener for the interface.

## Understand the measurements

- **Router, ISP, and public probes** help show where symptoms coincided. An intermediate router can ignore or delay its own ICMP replies while forwarding traffic normally.
- **Current server** combines the likely endpoint, estimated location, and time observed by the router. Enable **Auto-locate servers** to send detected public endpoint IPs to IPinfo, or use the one-time lookup. The large map at the top of Live zooms to the current server region. Use Find map location when the server is not cached. PacketBoss uses system reverse DNS for the server hostname, caches successful lookups locally, and includes the name in the session record when available. Coastlines and available regional boundaries come from [Natural Earth](https://www.naturalearthdata.com/).
- **Direct latency** is TCP connection time for TCP games and ICMP echo RTT for UDP games. Once an endpoint is identified, the independent server collector runs about once per second regardless of the selected screen and retains both replies and failures. Server-probe loss is calculated only from attempts to that endpoint; router, ISP, public-internet, and game-reported loss are kept separate. The grade uses the median after at least three replies in the last three minutes. A is up to 30 ms, B up to 60 ms, C up to 100 ms, and D above 100 ms. Server jitter is the average absolute change between successive successful measurements. It requires two replies to the same endpoint within 60 seconds. When server jitter is unavailable, the card switches to labeled internet jitter, measured using public ICMP probes. Game-reported latency is never substituted for an unavailable PacketBoss measurement.
- **Previous sessions** are associated by endpoint IP and port. The map and history show what the router and probes observed, including gaps where an endpoint could not be confidently identified or located.
- **Block endpoint** and **Unblock endpoint** in Windows Server details manage a Windows Firewall rule scoped to the selected IP, port, and protocol. Windows asks for administrator approval. An assignment to a blocked endpoint can fail to connect.

### Call of Duty overlay on Windows

In Call of Duty, enable **Ping** (shown as **Server Latency** in some versions) and **Packet Loss** so both are visible at the top of the game window. In PacketBoss, turn on **Settings → Read Call of Duty telemetry (OCR)**. The toggle defaults to off. While the Call of Duty process is running, the independent Windows OCR collector locates its visible top-level window and reads the top strip roughly once per second, in memory; router session detection is not a prerequisite. PacketBoss saves numeric readings to the session's Call of Duty Telemetry CSV when a recording is active and exposes sample freshness in **Settings → Data source inspector**.

ICMP and TCP remain the independent server latency measurements. OCR values are shown only as game-reported measurements and are never used as a fallback for PacketBoss latency. Game-reported packet loss can trigger a session event independently of the probes. Use the event timestamp and server endpoint to compare both sources. Desktop screen capture can still be blocked by exclusive fullscreen, minimization, occlusion, protected content, or anti-cheat behavior; try borderless fullscreen when no readable values appear. The OCR reader expects the English metric labels.

## Collector diagnostics and discovery

**Settings → Data source inspector** reports the intended cadence, latest sample age, retained sample count, and last error/status for network probes, router conntrack, direct server probes, local process/socket discovery, and Windows OCR. Local discovery runs in a background worker and uses platform facilities available on the host (PowerShell network cmdlets on Windows, `ss` on Linux, and `lsof` on macOS). Missing commands or restricted process ownership are reported as source limitations rather than stopping other collectors.

When a compatible Linux conntrack table exposes `packets=` and `bytes=` fields, PacketBoss records those counters and treats increases as stronger activity evidence than TTL renewal alone. Counter availability and semantics vary by router firmware, acceleration/offload mode, and permissions; TTL-based evidence remains a fallback.

## Workspace

Set PACKETBOSS_WORKSPACE or place a workspace.local.txt beside the executable or at the repository root to keep using an existing capture workspace. Otherwise, PacketBoss uses its local app data folder. The workspace keeps raw CSV captures under outputs/ and reviewed sessions and preferences under work/. An existing installation can still refresh its local HTML dashboard when the dashboard builder and Node.js are present.

**PC-first:** server detection uses local game processes and sockets, direct probes, and (on Windows) Packet Monitor when needed. **Router enrichment** is optional and requires OpenSSH plus Linux-style connection tracking on the router. Path probes and direct server checks work without router SSH. See [Router SSH setup](#router-ssh-setup) to enable enrichment on another network.

## Router SSH setup

PacketBoss uses the router and gaming PC addresses in the local workspace settings. It can only read game endpoint metadata when the configured router account has permission to read its connection table. PacketBoss makes a read-only SSH query for the configured game client's connection entries. Keep SSH on your local network.

1. Generate a separate SSH keypair for this installation. Add its public key to the router account's authorized keys. Keep the private key on the computer running PacketBoss.
2. Verify the router's SSH host-key fingerprint through a trusted source such as the router console or its administrator. Store the verified host-key entry in your workspace's known-hosts file.
3. Create work/packetboss-settings.json with the router LAN IP, the game PC's LAN IP, the router SSH username, and the filenames below. For consistent detection, reserve the game PC's LAN address on the router. Use the actual SSH port if it differs from 22.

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

Relative file paths resolve under the workspace's work directory. With no file overrides, PacketBoss uses the existing routeradmin_ed25519 private key and router_known_hosts file there. Network probes still run without router SSH. Game detection and automatic session archival need a supported router connection. The workspace and SSH files stay local.

## Build and release

From `desktop/` (there is no `Cargo.toml` in the repository root), run the following with a current stable Rust toolchain:

    cargo test --locked
    cargo run
    cargo build --release --locked

For local Windows testing, run `desktop/build-windows.ps1` from the repository. It updates `dist/PacketBoss.exe` and its SHA-256 checksum in place. To rebuild and relaunch without closing first (handy mid-match), run `desktop/build-and-restart.ps1` — it bumps the alpha version, commits and pushes, then refreshes `dist/PacketBoss.exe`. Launch the fixed-path copy before enabling **Settings → Start with Windows** to run it automatically when you sign in. The title bar identifies the installed build.

The [build workflow](.github/workflows/desktop-preview.yml) tests and packages Windows x64, macOS Apple Silicon (arm64), and Linux x64. For a release draft, commit the desktop/Cargo.toml version and matching [changelog](CHANGELOG.md) section, then push a tag such as desktop-v3.0.0-alpha.16. The draft contains the three unsigned packages, a SHA-256 checksum for each, and the changelog. Review the draft and its assets before publishing.
