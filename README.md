# PacketBoss

PacketBoss is a native Rust desktop companion for investigating lag spikes and packet loss in online games. It runs on Windows, macOS, and Linux. Keep it on a second monitor to watch network probes, the likely game endpoint, and session events, then compare captures or export a report for your ISP.

## Why PacketBoss exists

The project started with intermittent Warzone packet-loss spikes above 20% on a wired 2.5 Gbps symmetrical fiber connection. The useful question was what happened in the few seconds when the game felt bad. In one capture, Warzone reported 24% loss while the parallel probes were all responding. Keeping both observations shows how far the evidence goes and gives an ISP specific timestamps to investigate.

## Run a session

1. Download the package for your platform from [GitHub Releases](https://github.com/bdwilliams/packetboss/releases) when a release is published. Open PacketBoss and optionally enable **Always on top**.
2. Choose the game profile in **Live**. PacketBoss includes Warzone, Minecraft Java (TCP 25565), Minecraft Bedrock (UDP 19132), and custom TCP or UDP profiles. Use the actual server port when it differs from the default.
3. With **Auto-detect games** enabled, PacketBoss switches to **IN GAME** when the router observes repeated activity for one likely endpoint. It archives the capture after 45 seconds without evidence of continued activity, checked on successful router polls. Manual start and finish are also available.
4. Record the percentage shown in your game with **Mark in-game loss**. Expand a session event to see its severity, time, and measurement details.
5. Use **History** to search reviewed sessions and export Markdown reports. **Archive Map** shows pins or session density for past locations. Capture times include the local UTC offset.

Only one PacketBoss window per OS user can run, even across capture workspaces.

## Understand the measurements

- **Router, ISP, and public probes** help show where symptoms coincided. An intermediate router can ignore or delay its own ICMP replies while forwarding traffic normally.
- **Current server** combines the likely endpoint, estimated location, and time observed by the router. Enable **Auto-locate servers** to send detected public endpoint IPs to IPinfo, or use the one-time lookup. The offline basemap comes from [Natural Earth](https://www.naturalearthdata.com/downloads/110m-physical-vectors/110m-land/).
- **Direct latency** is TCP connection time for TCP games and ICMP echo RTT for UDP games. The grade uses the median after at least three replies in the last three minutes. A is up to 30 ms, B up to 60 ms, C up to 100 ms, and D above 100 ms. This is a latency grade. Match IDs, game latency, and in-game loss come from the game.
- **Previous sessions** are associated by endpoint IP and port. The map and history show what the router and probes observed, including gaps where an endpoint could not be confidently identified or located.
- **Block endpoint** and **Unblock endpoint** in Windows Server details manage a Windows Firewall rule scoped to the selected IP, port, and protocol. Windows asks for administrator approval. An assignment to a blocked endpoint can fail to connect.

## Workspace

Set PACKETBOSS_WORKSPACE or place a workspace.local.txt beside the executable or at the repository root to keep using an existing capture workspace. Otherwise, PacketBoss uses its local app data folder. The workspace keeps raw CSV captures under outputs/ and reviewed sessions and preferences under work/. An existing installation can still refresh its local HTML dashboard when the dashboard builder and Node.js are present.

Automatic server identification requires OpenSSH and a router that exposes Linux connection tracking. Core ICMP and TCP monitoring works independently. On macOS and Linux, ICMP uses the system ping utility. To configure a different network, put router and client IPv4 addresses and the router SSH username in work/packetboss-settings.json. Keep that workspace and its SSH keys out of Git.

## Build and release

From desktop/, run the following with a current stable Rust toolchain.

    cargo test --locked
    cargo build --release --locked

The [build workflow](.github/workflows/desktop-preview.yml) tests and packages Windows x64, macOS Apple Silicon and Intel, and Linux x64. For a release draft, commit the desktop/Cargo.toml version and matching [changelog](CHANGELOG.md) section, then push a tag such as desktop-v3.0.0-alpha.7. The draft contains the four unsigned packages, a SHA-256 checksum for each, and the changelog. Review the draft and its assets before publishing.
