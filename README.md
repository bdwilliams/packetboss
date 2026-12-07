# PacketBoss

PacketBoss is a native Windows companion for troubleshooting Warzone lag. Keep it on a second monitor to watch latency, missed probes, and likely game-server connections as you play. It saves captures and notes so you can compare matches later or share a report with your ISP.

## Why it exists

PacketBoss started with intermittent Warzone packet-loss spikes above 20% on a wired 2.5 Gbps symmetrical fiber connection. A speed test could establish throughput, but the question was what happened in the few seconds when a match felt bad. The useful comparison was between the game's loss indicator, simultaneous probes to the router and upstream targets, and the remote UDP endpoints the router saw at the time.

In one capture, Warzone reported 24% loss while every parallel probe in the surrounding window succeeded. That showed the monitored paths were responding during the spike. The game path and the server itself remained possible sources of trouble. Keeping both kinds of evidence makes it easier to spot repeat endpoint associations, identify wider disruptions, and give an ISP specific timestamps to investigate.

## Use it during a match

1. Open `dist/2.0.0/PacketBoss.exe` from a local build. Move it to your second display and enable **Always on top** if you want it to stay visible.
2. Select **Start monitoring** before queueing. **Live dashboard** shows latency and missed-probe graphs for ICMP or TCP. PacketBoss can also display a compatible capture started outside the app as **RECORDING · READ ONLY**.
3. Open **Active game connections** to see recently observed bidirectional UDP endpoints and prior reviewed sessions with or without reported loss. The strongest candidate also appears in the main status banner when there's enough evidence to pick one.
4. If Warzone reports loss, enter the percentage and click **Mark in-game loss %**. PacketBoss also flags clusters of public probe failures and sustained increases in public-target latency. These notices describe the probes themselves.
5. Select **Finish session** to archive the capture. In **History and reports**, search session findings, open raw captures, or export matching entries as Markdown. Use the capture picker on **Live dashboard** to graph a previous capture. Capture timestamps include the local UTC offset.

## Interpret the results

| Signal | What to look for |
| --- | --- |
| Router ICMP | Misses or latency at the first local hop during a reported incident. |
| ISP-hop ICMP | Whether misses also appear farther downstream. An intermediate router may rate-limit or deprioritize its own replies while forwarding traffic normally. |
| Public ICMP and TCP | Coincident failures across destinations can help establish the scope and timing of a disruption. The Dallas TCP references measure their own routes and connection times. |
| Router-observed UDP | Repeated bidirectional traffic helps identify a likely gameplay endpoint. Router state may outlast a match and can include other game services. Exact IP-and-port history shows associations across reviewed sessions. |
| In-game loss | Record Warzone's displayed percentage separately. PacketBoss has no access to the game's internal packet-loss counter, match ID, or server RTT. |

**Block endpoint** and **Unblock endpoint** manage a Windows Firewall rule for the selected remote IP and UDP port. Windows prompts for administrator approval. Warzone can still assign a blocked endpoint, in which case the connection may fail.

## Workspace and requirements

- The executable uses Windows and .NET Framework. Core monitoring, charts, history, and Markdown export run without PowerShell or Node.js.
- Set `PACKETBOSS_WORKSPACE` or put the existing workspace path in `workspace.local.txt` next to the executable or at the repository root when running from `dist/<version>/`. With neither configured, PacketBoss uses `%LOCALAPPDATA%\PacketBoss`.
- The workspace's `outputs/` folder holds probe, endpoint, and event CSVs. Reviewed session records are stored in `work/`. Finishing a session also attempts to refresh the original HTML dashboard using Node.js. The native archive is saved independently.
- Endpoint tracking uses Windows OpenSSH and the existing router key and known-hosts file in the workspace's `work/` folder. Router, gaming PC, local UDP port, and ISP probe targets are specific to the original installation. For another network, review the settings in [Capture.cs](src/Capture.cs) before building.

## Build and verify

From the repository root, run the following in PowerShell. The build uses the installed .NET Framework C# compiler. The version comes from [AssemblyInfo.cs](src/AssemblyInfo.cs), and the executable is unsigned.

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\Build.ps1
Start-Process .\dist\2.0.0\PacketBoss.exe -ArgumentList '--self-test' -Wait -PassThru
```

A zero exit code means the initialization, chart, router parser, and burst detection checks passed. Run with `--capture-test` to check live probe capture and archive reporting in a temporary workspace. That check also tries router SSH and the HTML rebuild when the existing configuration provides them.

Keep local workspace paths, capture files, and router credentials out of Git. The repository ignores `workspace.local.txt` and `dist/`, and the capture workspace is intended to live outside the source tree.
