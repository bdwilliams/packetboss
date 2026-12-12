# Known limitations — Gaming Intelligence and Replays

## Implemented now

- Deterministic real-time lag diagnosis with grouping, sticky recovered banners, and expandable evidence
- Personal baselines and server reputation stores (local JSON)
- Telemetry replay bookmarks (Save Replay + Windows F8 hotkey)
- Replays gallery page (telemetry clips)
- Live reputation / recording / bandwidth panels
- Settings toggles for video capture (opt-in) and auto-incident bookmarks
- Windows hardware encoder detection (NVENC / AMF / QSV)

## Not finished / partial

| Area | Status |
|------|--------|
| Native rolling gameplay video (WGC + MF) | Scaffold only; does not write MP4 yet |
| Synchronized video player + overlays | Not shipped; telemetry JSON exists for sync |
| Burned-in overlay export | Not shipped |
| Per-application Windows bandwidth | Totals/process rows scaffolding; live rates not fully sampled yet |
| Router device bandwidth | Not wired through SSH enrichment yet |
| macOS/Linux global hotkey | Windows-first (`GetAsyncKeyState`) |
| FPS impact benchmarks | Requires capture pipeline + hardware validation pass |
| Sample gameplay replay artifact | Blocked on capture pipeline |

## Honest measurement rules (preserved)

- Game OCR is never substituted for independent latency
- Missing/stale measurements stay labeled unavailable
- Nonresponsive game servers are not treated as probe loss
- High bandwidth alone does not classify congestion without supporting signals
- Video capture remains local and opt-in; microphone defaults off
