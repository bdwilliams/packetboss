# Known limitations — Gaming Intelligence and Replays

This describes the implementation, not hardware validation. Windows is the primary platform. See [the roadmap](roadmap.md) for planned work and [frame capture setup](frame-capture.md) for PresentMon requirements.

## Implemented

- Deterministic lag diagnosis with grouped incidents, confidence, recoveries, and expandable evidence.
- Local personal baselines and server reputation; session review, telemetry bookmarks, and ISP case-package export.
- Windows F8 and Save Replay bookmarks, plus automatic incident bookmarks.
- Windows CPU totals and PacketBoss CPU sampling, system memory/commit metrics, and adaptive idle/match sampling.
- Windows PDH GPU-engine counters (game PID when available, otherwise system), adapter VRAM counters, and physical-disk activity/latency. These are counter-based measurements, not vendor temperature or power telemetry; physical-disk counters are system aggregates, not attribution to the game drive.
- CoD OCR FPS and VRAM, with best-effort RTSS fallback for FPS/frame time. OCR reciprocal-FPS frame time is explicitly an estimate, not individual frame capture.
- Optional PresentMon 2.x console capture for the detected game PID during active matches: measured application present intervals, one-second mean FPS/frame time and peak frame interval, five-second p95 and 1%/0.1% lows. Fresh PresentMon data takes precedence over OCR/RTSS; missing or stale capture falls back honestly. Lows require at least 100/1,000 frames respectively. Setup and metric definitions: [frame-capture.md](frame-capture.md).
- Opt-in Windows FFmpeg rolling desktop capture and MP4 clip export, with hardware encoder discovery (NVENC/AMF/QSV). FFmpeg must be installed separately. Capture uses GDI desktop grab, has no audio, and currently caps capture at 30 FPS / 8 Mbps.
- Replay video player with telemetry HUD presets and time-based overlay lookup. Telemetry-only bookmarks also render a HUD; exact video/event alignment remains a limitation below.
- Windows PC-adapter receive/send rates from IP Helper counters and per-process TCP/UDP rates from a private kernel-network ETW session. Live shows PID/name/rates and saves the leading rows in replay telemetry. Administrator permissions are needed for ETW; missing/incomplete/stale attribution stays unavailable.
- Cloudflare download/upload capacity baseline. Congestion comparisons use separate directional references. The speedtest also records loaded latency: TCP connect RTT to 1.1.1.1:443 sampled while idle, during download, and during upload. This is TCP connect time, not ICMP or game traffic, and it is not validated on a Windows gaming PC under real congestion.

## Partial or unavailable

| Area | Current limitation |
|------|--------------------|
| PresentMon deployment and validation | External console executable is not bundled or downloaded automatically. Targets the detected connection owner or one unambiguous adapter process; cannot attribute remote-only detections or ambiguous game instances. Settings now has guided downloads, a tools folder, and executable checks. Requires suitable ETW permissions. Live game behavior, overhead, and anti-cheat coexistence need Windows validation; Linux cross-checks cannot establish them. |
| Frame measurement scope | App present intervals are not display latency, GPU execution time, displayed FPS, or frame-generation counts. Dominant swap-chain selection is a heuristic. Per-frame history is bounded in memory; bookmarks save sampled aggregates/source, not the full raw PresentMon trace. ETW and stdout buffering can delay observations. |
| FPS/frame-time fallbacks | OCR FPS cannot resolve individual stutters. RTSS support is best effort and does not provide the PresentMon rolling percentile history. |
| Vendor hardware sensors | AMD ADLX, NVIDIA NVML, Intel telemetry, temperatures, effective clocks, power, and throttle flags are not connected. |
| Process attribution | Game CPU, game memory, per-process disk activity, and background-process interference collectors are incomplete. GPU-engine attribution is already implemented when a game PID is known. |
| Storage | Disk activity and latency exist; queue depth, throughput, free space, and game-drive attribution are not fully collected. |
| Passive bandwidth | Implemented on Windows, pending live traffic/overhead validation. Adapter totals follow the route to a public probe; per-app TCP/UDP spans adapters, with loopback addresses excluded. LAN/VPN traffic and offload/buffering can make these scopes differ. These are not router/WAN measurements. ETW loss or access errors withhold app rates; kernel event versions outside the supported v1/v2 layouts are ignored. Router-device rates remain unfinished. |
| Native gameplay capture | The WGC/Media Foundation backend remains a scaffold. Working MP4 capture uses FFmpeg instead. Exclusive-fullscreen capture reliability and FPS impact need hardware testing. |
| Replay alignment and post-event capture | Bookmarks save the pre-event buffer immediately and finish the post-event window after it elapses (telemetry and video). The clip's video start is estimated from segment file timestamps (about ±2 s), so overlays are synced by wall clock within that error. If capture stops before the window completes, the clip stays pre-event only and says so. Not validated on a Windows gaming PC yet. |
| Shareable clips | Export cuts the bookmark window with FFmpeg stream copy (starts on the keyframe at or before the window, up to about 1 s early) or, with "Burn in telemetry", re-encodes with libx264 and the HUD preset. Burn-in uses CPU encoding for export only. Audio is not included. Export is verified with FFmpeg on Linux only; the Windows gdigrab capture path is not validated. |
| Sharing privacy | ISP case packages copy reports and replay folders. Automatic IP/hostname redaction is not implemented; review exports before sharing. |
| Hotkeys | F8 works on Windows. Settings remapping and macOS/Linux global hotkeys are not implemented. |
| Updates | Check for updates opens the installer download or release page; it does not install an update in the app. |
| macOS/Linux parity | Path monitoring and packaged builds exist; Windows OCR, PresentMon, system collectors, and gameplay capture do not imply equivalent support on other platforms. |
| Performance validation | Representative gaming-system overhead measurements and a validated sample gameplay replay are still needed. |

## Measurement rules

- Game OCR is never substituted for independent network latency.
- Missing/stale measurements remain unavailable; placeholders are not observations.
- A server ignoring ICMP is not evidence of gameplay packet loss.
- Intermediate-hop ICMP loss alone does not establish forwarding loss.
- Bandwidth usage alone does not prove congestion; high utilization alone does not establish a CPU/GPU bottleneck.
- Thermal, shader, and power explanations require supporting evidence.
- Video capture remains local and opt-in. The current FFmpeg path captures no microphone or system audio.
- PacketBoss does not inject into games or inspect game memory; PresentMon uses external ETW collection.
