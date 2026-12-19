# Gaming Intelligence and Replays

PacketBoss extends network monitoring with local gaming intelligence: explainable lag diagnosis, personal baselines, server reputation, telemetry bookmarks, bandwidth context, and a modular gameplay-capture interface.

## Product promise

> Know why you lagged, whether you can fix it, and whether it's happened before. Replay the moment and see the evidence.

## Architecture

| Concern | Module | Notes |
|---------|--------|-------|
| Shared models | `desktop/src/intelligence/types.rs` | Incidents, confidence, classification, path windows |
| Real-time diagnosis | `desktop/src/intelligence/diagnosis.rs` | Deterministic rules; no external AI |
| Baselines | `desktop/src/intelligence/baselines.rs` | Game vs independent metrics kept separate |
| Server reputation | `desktop/src/intelligence/reputation.rs` | Endpoint / IP / region scopes |
| Bandwidth | `desktop/src/intelligence/bandwidth.rs`, `bandwidth_windows.rs` | Native Windows adapter counters + per-process TCP/UDP ETW; [measurement scopes](bandwidth.md) |
| Frame capture | `desktop/src/intelligence/frame_capture.rs` | Optional Windows PresentMon console collector; [setup and definitions](frame-capture.md) |
| System performance | `desktop/src/intelligence/system_perf.rs` | CPU/RAM now; FPS/GPU/vendor backends optional |
| Telemetry replay | `desktop/src/intelligence/replay.rs` | Rolling buffer + clip metadata |
| Windows capture | `desktop/src/intelligence/capture_windows.rs` | WGC/MF scaffold; hardware encoder detection |

Live still polls `api/live` ~1 Hz. Diagnosis runs in `Dashboard::tick_intelligence` after probe refresh.

## Diagnosis classifications

Network:

- Local network issue
- Possible ISP or upstream issue
- Possible game server or routing issue
- Game-reported issue only
- Possible bandwidth congestion

System (Feature 7):

- CPU / GPU / VRAM / memory / storage bottlenecks
- Thermal or power throttling
- Background process interference
- Frame pacing problems
- Possible shader compilation stutter (low confidence only)
- Recording-related degradation
- Combined hardware and network degradation

Shared:

- Multiple contributing factors
- Insufficient evidence

Rules refuse to treat a single intermediate ICMP miss as gameplay loss, refuse to treat normally nonresponsive game servers as probe-loss proof, and refuse to call high utilization alone a bottleneck without frame-time impact.

## Storage (local by default)

Under the workspace:

- `work/packetboss-baselines.json`
- `work/packetboss-server-reputation.json`
- `work/packetboss-replays.json`
- `replays/{session-id}/{replay-id}/telemetry.json` (+ `metadata.json`, `incident.json`)

Recordings and telemetry are not uploaded.

## Hotkey

Default **F8** (Windows `GetAsyncKeyState`) bookmarks the rolling telemetry window while a game is focused. Configurable via `ReplayConfig.hotkey` (UI wiring for remapping is Settings follow-up).

## Capture status

- Telemetry bookmarks and the in-app video/HUD player are implemented.
- Windows FFmpeg desktop capture writes rolling MP4 segments and clips when explicitly enabled and FFmpeg/hardware encoding are available; audio is disabled.
- Bookmarks complete their post-event window (telemetry and video) when it elapses; the video start is estimated from segment timestamps (about ±2 s). "Export shareable clip" cuts the bookmark window and can burn in the telemetry HUD.
- Native WGC/Media Foundation capture remains a scaffold.
- Optional PresentMon captures application frame intervals independently of CoD OCR. Fresh measured data wins; estimates stay labeled. See [setup](frame-capture.md).
- See [known limitations](known-limitations.md) for current collector and capture gaps and [the roadmap](roadmap.md) for planned work.

## Privacy

- Gameplay capture must be explicitly enabled
- Microphone defaults off
- Explicit IP/hostname redaction and a live preview are available when copying/exporting ISP reports and case packages; video clips are not automatically redacted — review video frames before sharing
- Incomplete or unavailable measurements are labeled; never fabricated

## Tests

```powershell
cd desktop
cargo test intelligence
```

Fixtures are synthetic and labeled as simulated in unit tests only.
