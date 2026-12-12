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
| Bandwidth | `desktop/src/intelligence/bandwidth.rs` | Optional; never auto-kills processes |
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

## Video capture status

- Interface: `CaptureBackend` (start/stop rolling, save clip, health, encoder probe)
- Native Windows backend detects NVENC / AMD AMF / Intel QSV
- Hardware encoding preferred; software encoding is not silently enabled
- Rolling WGC/MF encode pipeline is scaffolded but not fully wired; telemetry bookmarks work today
- OBS WebSocket remains optional future integration; not required

## Privacy

- Gameplay capture must be explicitly enabled
- Microphone defaults off
- Exports should redact IPs/hostnames when sharing (export pipeline Phase 6)
- Incomplete or unavailable measurements are labeled; never fabricated

## Tests

```powershell
cd desktop
cargo test intelligence
```

Fixtures are synthetic and labeled as simulated in unit tests only.
