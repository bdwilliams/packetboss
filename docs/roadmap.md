# PacketBoss roadmap

Prioritized from the December 18, 2026 product review. These are proposals, not delivery dates. [Known limitations](known-limitations.md) records what is implemented and what still needs validation.

## In progress

### 1. Capture real frame intervals

Use PresentMon on Windows to distinguish application frame-pacing spikes from network symptoms. Surface source, freshness, average/peak frame intervals, p95, and lows in Live and save source/statistics in telemetry bookmarks. Preserve explicit OCR/RTSS fallback labels.

Initial implementation: optional external PresentMon console executable, detected-game PID targeting, bounded rolling statistics, and Performance tile integration. Remaining acceptance: validate in real Windows game matches, process exit/restart, missing dependency, ETW permissions, capture overhead, and coexistence with other ETW consumers. Settings now provides guided dependency setup and executable checks; consider bundled dependency distribution after validation.

### 2. Explain each incident and the next useful action

Initial implementation is complete: `Incident` separates synchronized observations (`supporting`), healthy/disagreeing checks (`contradictory`), and `missing_evidence`, pairs every classification with a concrete next check (`recommended_action`), and surfaces the full explanation on both Live and Details. Game-reported loss with healthy independent probes explicitly describes the disagreement rather than blaming the ISP.

### 3. Attribute background bandwidth

Initial Windows implementation is complete: native adapter counter deltas, per-process TCP/UDP ETW sampling, PID-aware Live rows, replay evidence, and directional speedtest comparisons. Missing privileges, dropped ETW events, route/counter changes, and stale samples stay explicit. The game and PacketBoss are excluded from background candidates; usage alone does not establish congestion.

Remaining acceptance: validate sustained upload/download, UDP and IPv6, process restarts, NIC/VPN changes, standard-user fallback, and overhead on a Windows gaming PC. Router-device attribution remains future work. [Measurement scopes and checks](bandwidth.md).

### 4. Measure loaded latency / bufferbloat

Initial implementation: the existing speedtest samples TCP connect RTT to 1.1.1.1:443 during a 2-second idle baseline, the download stage, and the upload stage. Settings reports the idle median, per-stage median (with the increase over idle) and probe loss, separately from throughput. The speedtest now refuses to run during an active match.

Remaining acceptance: validate on a Windows gaming PC with a saturating download and upload, confirm the measured bufferbloat matches what a second device sees, and decide whether to surface the result on Live.

### 6. Finish shareable incident replays

Initial implementation: bookmarks finish their post-event window for telemetry and video, the video start is anchored to the wall clock (estimated from segment timestamps, about ±2 s), and the player syncs the HUD to that clock. "Export shareable clip" cuts the bookmark window with stream copy, or re-encodes with the telemetry HUD burned in. Export was verified with FFmpeg on Linux.

Remaining acceptance: validate Windows gdigrab capture overhead, fullscreen behavior, post-event completion during a real match, and the alignment error against a known event.

## Next candidates

### 5. Compare troubleshooting changes

Allow labels such as Ethernet/Wi-Fi, VPN on/off, and QoS enabled/disabled. Compare latency distributions, loss, frame pacing, and incident frequency across comparable game/server conditions. Show sample counts and confounders instead of implying a controlled experiment.

### 7. Multi-game adapters and per-game HUD OCR profiles

Provisional adapters are registered for Fortnite, Destiny 2, ARC Raiders, and Counter-Strike 2 (alongside Call of Duty and Minecraft Java/Bedrock), with process-aware disambiguation for shared UDP ports. Remaining work: validate process names and live gameplay port ranges in real matches, then refactor the Windows OCR worker into per-game HUD profiles calibrated from real screenshots (starting with Counter-Strike 2's telemetry HUD) without changing Call of Duty behavior.

Games to add after validation (no adapters yet; process names and ports are unconfirmed):

- Valorant
- Apex Legends
- Rainbow Six Siege
- Overwatch 2
- Rocket League
- Marvel Rivals
- Battlefield 6

## Supporting improvements

- Complete game-specific CPU/memory/disk attribution.
- Add hardware temperature, clock, power, and throttle sensors where supported.
- Make F8 remappable and explain hotkey conflicts.
- Explicit IP/hostname redaction and a live preview for shared ISP reports and case packages are implemented (video clips still require manual review).
- Add update download/install handling beyond opening the release asset.
- Add session/replay storage limits and cleanup controls; path-health retention already exists.
- Keep macOS/Linux capability descriptions explicit rather than promising Windows parity.

## Product constraints

Keep the second-monitor dashboard glanceable and stable. Keep game-reported, server-probe, and path-probe measurements separate. Prefer completing the collectors and evidence behind the existing interface over adding more dashboard panels.
