# Known limitations — Gaming Intelligence and Replays

## Implemented now

- Deterministic real-time lag diagnosis with grouping, sticky recovered banners, and expandable evidence
- Personal baselines and server reputation stores (local JSON)
- Telemetry replay bookmarks (Save Replay + Windows F8 hotkey)
- Replays gallery page (telemetry clips)
- Live reputation / recording / bandwidth panels
- Live System Health strip + system bottleneck classifications in diagnosis
- Windows CPU total + PacketBoss self CPU sampling; adaptive idle vs match cadence
- Settings toggles for video capture (opt-in) and auto-incident bookmarks
- Windows hardware encoder detection (NVENC / AMF / QSV)

## Not finished / partial

| Area | Status |
|------|--------|
| PresentMon frame-time / FPS / 1% lows | Not connected; strip shows unavailable |
| AMD ADLX / NVIDIA NVML / Intel GPU telemetry | Future backends; not linked yet |
| Per-process game CPU/GPU/disk attribution | Scaffold only |
| Disk active time / latency collectors | Unavailable until counter backend lands |
| Native rolling gameplay video (WGC + MF) | Scaffold only; does not write MP4 yet |
| Synchronized video player + overlays (network/system/full presets) | Not shipped; telemetry JSON includes system fields for sync |
| Burned-in overlay export | Not shipped |
| Per-application Windows bandwidth | Totals/process rows scaffolding; live rates not fully sampled yet |
| Router device bandwidth | Not wired through SSH enrichment yet |
| macOS/Linux global hotkey | Windows-first (`GetAsyncKeyState`) |
| FPS impact benchmarks (incl. RX 9070 XT / 9800X3D) | Requires PresentMon + capture pipeline + hardware validation |
| Sample gameplay replay artifact | Blocked on capture pipeline |

## Honest measurement rules (preserved)

- Game OCR is never substituted for independent latency
- Missing/stale measurements stay labeled unavailable
- Nonresponsive game servers are not treated as probe loss
- High bandwidth alone does not classify congestion without supporting signals
- High CPU/GPU utilization alone does not classify a bottleneck without frame-time impact
- Thermal/shader/power causes require supporting evidence
- Video capture remains local and opt-in; microphone defaults off
- PacketBoss never injects into games or inspects game memory
