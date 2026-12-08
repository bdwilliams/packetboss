# PacketBoss

PacketBoss is a native Windows companion for detecting lag spikes and packet loss while playing online games, especially first-person shooters. Keep it on a second monitor to watch latency, missed probes, and likely game-server connections as you play. It saves captures and notes so you can compare matches later or share a report with your ISP.

## Why it exists

The project started with intermittent Warzone packet-loss spikes above 20% on a wired 2.5 Gbps symmetrical fiber connection. A speed test could establish throughput, but the question was what happened in the few seconds when a match felt bad. The useful comparison was between the game's loss indicator, simultaneous probes to the router and upstream targets, and the remote UDP endpoints the router saw at the time.

In one capture, Warzone reported 24% loss while every parallel probe in the surrounding window succeeded. That showed the monitored paths were responding during the spike. The game path and the server itself remained possible sources of trouble. Keeping both kinds of evidence makes it easier to spot repeat endpoint associations, identify wider disruptions, and give an ISP specific timestamps to investigate.

## Download and play

1. Download the versioned Windows executable from [GitHub Releases](https://github.com/bdwilliams/packetboss/releases) when a release is published, or open `dist/2.0.0/PacketBoss.exe` from a local build. Move it to your second display and enable **Always on top** if you want it to stay visible.
2. Select **Start monitoring** before queueing. **Live dashboard** shows latency and missed-probe graphs for ICMP or TCP. PacketBoss can also display a compatible capture started outside the app as **RECORDING · READ ONLY**.
3. Open **Active game connections** to see recently observed bidirectional UDP endpoints and prior reviewed sessions with or without reported loss. The strongest candidate also appears in the main status banner when there's enough evidence to pick one.
4. If your game reports loss, enter the percentage and click **Mark in-game loss %**. PacketBoss also flags clusters of public probe failures and sustained increases in public-target latency. These notices describe the probes themselves.
5. Select **Finish session** to archive the capture. In **History and reports**, search session findings, open raw captures, or export matching entries as Markdown. Use the capture picker on **Live dashboard** to graph a previous capture. Capture timestamps include the local UTC offset.

## Interpret the results

| Signal | What to look for |
| --- | --- |
| Router ICMP | Misses or latency at the first local hop during a reported incident. |
| ISP-hop ICMP | Whether misses also appear farther downstream. An intermediate router may rate-limit or deprioritize its own replies while forwarding traffic normally. |
| Public ICMP and TCP | Coincident failures across destinations can help establish the scope and timing of a disruption. The Dallas TCP references measure their own routes and connection times. |
| Router-observed UDP | Repeated bidirectional traffic helps identify a likely gameplay endpoint. Router state may outlast a match and can include other game services. Exact IP-and-port history shows associations across reviewed sessions. |
| In-game loss | Record Warzone's displayed percentage separately. PacketBoss has no access to an online game's internal packet-loss counter, match ID, or server RTT. |

**Block endpoint** and **Unblock endpoint** manage a Windows Firewall rule for the selected remote IP and UDP port. Windows prompts for administrator approval. Warzone can still assign a blocked endpoint, in which case the connection may fail.

## Workspace and requirements

- The executable uses Windows and .NET Framework. Core monitoring, charts, history, and Markdown export run without PowerShell or Node.js.
- Set `PACKETBOSS_WORKSPACE` or put the existing workspace path in `workspace.local.txt` next to the executable or at the repository root when running from `dist/<version>/`. With neither configured, PacketBoss uses `%LOCALAPPDATA%\PacketBoss`.
- The workspace's `outputs/` folder holds probe, endpoint, and event CSVs. Reviewed session records are stored in `work/`. Finishing a session also attempts to refresh the original HTML dashboard using Node.js. The native archive is saved independently.
- Endpoint tracking uses Windows OpenSSH and the existing router key and known-hosts file in the workspace's `work/` folder. The ICMP and TCP monitors work independently of the game. Automatic endpoint identification currently uses the original Warzone router and local UDP port settings. Router, gaming PC, and ISP probe targets are also specific to the original installation. For another network, review the settings in [Capture.cs](src/Capture.cs) before building.

## Build and verify

From the repository root, run the following in PowerShell. The build uses the installed .NET Framework C# compiler. The version comes from [AssemblyInfo.cs](src/AssemblyInfo.cs), and the executable is unsigned.

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\Build.ps1
Start-Process .\dist\2.0.0\PacketBoss.exe -ArgumentList '--self-test' -Wait -PassThru
```

A zero exit code means the initialization, chart, router parser, and burst detection checks passed. Run with `--capture-test` to check live probe capture and archive reporting in a temporary workspace. That check also tries router SSH and the HTML rebuild when the existing configuration provides them.

Keep local workspace paths, capture files, and router credentials out of Git. The repository ignores `workspace.local.txt` and `dist/`, and the capture workspace is intended to live outside the source tree.

## Release process

Set the version in src/AssemblyInfo.cs and commit it. Push the matching tag, such as v2.1.0, to trigger the Windows release workflow. The workflow builds from that tag, runs the native self-test, and creates a draft GitHub release containing the portable EXE and a SHA-256 checksum. Review the draft and its assets before publishing. Keep binaries out of Git history and use a new version for a replacement release.

For a local release candidate, run Package-Release.ps1 in Windows PowerShell. It produces the same versioned EXE and checksum under dist. The release is unsigned. Compare the download with the accompanying checksum to verify it matches the published file.

## Rust desktop preview

The next PacketBoss desktop app lives in desktop/. It uses Rust with egui and OpenGL for the same native interface across Windows, macOS, and Linux. It samples on background workers, retains a bounded live window, and writes full captures to the existing workspace format.

Starting with 3.0.0-alpha.4, PacketBoss allows one running preview per OS user. A second launch exits without opening a window, even when pointed at another capture workspace. Close older previews before switching to this version.

From desktop/, run cargo test --locked and cargo run --release --locked. The Rust desktop build workflow produces preview artifacts for Windows x64, macOS Apple silicon and Intel, and Linux x64. These preview builds are separate from the published Windows release channel.

On Linux and macOS, PacketBoss uses the system ping utility for ICMP. Automatic endpoint tracking requires SSH access to a router exposing Linux connection tracking. In work/packetboss-settings.json, set router and client to your IPv4 addresses. In Live, choose Minecraft Java (TCP 25565), Minecraft Bedrock (UDP 19132), Warzone, or a custom TCP or UDP game profile before starting a capture. Set the actual destination port for a non-default Minecraft server or custom profile. The workspace default uses the existing settings file. Core probes do not need router SSH.

For identified TCP endpoints, the live server card measures connection time to the actual game port. For UDP endpoints, it uses direct ICMP where the server responds. The live card shows estimated location and offers an IP lookup for unfamiliar servers. Finished captures archive direct measurements and prior sessions are grouped by the exact IP and port. These measurements can differ from the latency a game reports.

In the Rust preview, **Live** shows the current server card alongside the charts. It follows the likely gameplay endpoint and displays a map pin for known locations, direct ICMP, and elapsed router observation time. Open **Server details** to see earlier sessions for that exact IP and port. For previous locations, open **Archive Map** and switch between pins and density or filter by date. City data is approximate and unmapped sessions remain visible in the count. IPinfo lookup is initiated in the app and caches results locally. The offline coastline is derived from [Natural Earth 1:110m land data](https://www.naturalearthdata.com/downloads/110m-physical-vectors/110m-land/), public domain.

To draft a cross-platform preview release, push a tag matching Cargo.toml, such as desktop-v3.0.0-alpha.6. The draft uses the matching section from [CHANGELOG.md](CHANGELOG.md) and includes the full changelog as a download. Review all four packages and their checksums before publishing. Preview downloads are unsigned. Keep the Windows 2.x executable available if you use its built-in firewall controls.


With Auto-detect games enabled, PacketBoss watches the selected profile while open and starts a capture when one gameplay candidate shows repeated router activity. A detected capture is archived after 45 seconds without evidence of activity for that endpoint, assessed on successful router polls. The IN GAME banner and live server card follow the detection. Router state can span lobbies or matches, so the capture boundaries are estimates. The manual controls are available as a fallback.

Enable Auto-locate servers to send detected public server IPs to IPinfo for estimated map pins, or use the one-time lookup button. Session events expand to show the evidence behind their severity. The latency grade uses at least three direct replies in the last three minutes. Its thresholds are A up to 30 ms, B up to 60 ms, C up to 100 ms, and D above 100 ms. Endpoint timeouts do not lower this latency-only grade.
