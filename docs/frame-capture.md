# Frame capture on Windows

PacketBoss can run the external PresentMon console collector for the detected game process during an active match. It uses ETW and does not inject into the game or inspect game memory.

## Setup

1. Download the **PresentMon 2.x x64 console executable**, for example `PresentMon-2.3.1-x64.exe`, from the [official PresentMon release](https://github.com/GameTechDev/PresentMon/releases/tag/v2.3.1). The Intel PresentMon GUI application is not the console executable.
2. Open **Settings → Setup & readiness**, choose **Download PresentMon console**, then **Open tools folder**. Copy the console executable there as `PresentMon.exe` (the original `PresentMon-2.*-x64.exe` name also works), then choose **Recheck**. Beside `PacketBoss.exe` and directories on `PATH` remain supported. Downloads open the official vendor site; PacketBoss does not automatically run an installer.
3. Run PacketBoss with ETW permissions (administrator mode is the simplest existing setup), start a detected game, and enter a match. No additional capture button is required. The Performance tile source becomes `PresentMon app presents` when fresh frames arrive.

Hover the source line for collector status and setup/errors; missing PresentMon directs you to Settings. Missing dependencies or permissions leave OCR/RTSS fallback active; they do not disable network monitoring. Failed starts/exits retry after 30 seconds. Ending the match, changing the target PID, or closing PacketBoss stops its collector and attempts to clean up its uniquely named ETW session.

The integration uses `--process_id`, `--output_stdout`, `--no_console_stats`, and `--v1_metrics`, with GPU-work and input tracking disabled. See the [official console documentation](https://github.com/GameTechDev/PresentMon/blob/v2.3.1/README-ConsoleApplication.md) and [v1 CSV definitions](https://github.com/GameTechDev/PresentMon/blob/v1.9.2/README.md#csv-columns).

## Game/process selection

The detected server connection's owning PID is preferred. If socket ownership is unavailable, PacketBoss uses a process matching the detected game's adapter only when that choice is unique. Multiple Java/game instances remain unavailable until the owner can be identified. Custom profiles can use known connection owners; remote/router-only detection without an identifiable local game process cannot provide frame capture. Local discovery expires after ten seconds without a successful scan.

Frame capture and GPU attribution use this same PID. CoD HUD OCR remains specific to its adapter and does not gate another game's capture or supply its telemetry. The RTSS fallback is also restricted to the selected PID.

## What the tile measures

| Value | Definition |
|-------|------------|
| FPS | 1000 divided by the mean application present interval in the latest one second of captured event time. |
| Frame avg (1 s) | Mean `msBetweenPresents` over that same interval. |
| p95 | Nearest-rank 95th percentile application present interval in the rolling five-second window. |
| 1% low | 1000 divided by the mean of the slowest 1% of intervals (rounded up); requires at least 100 frames. |
| 0.1% low | Same definition for the slowest 0.1%; requires at least 1,000 frames. Exposed in system details rather than the compact tile. |
| Timeline frame time | Maximum captured interval in the latest one-second event window, falling back to the existing frame estimate without capture. This preserves brief spikes in the 1 Hz chart. |
| Stutter count | Intervals in the latest one-second event window above both 33 ms and twice the rolling median. This is a heuristic, not proof of a hardware cause. |

Frames from other processes are rejected. Multiple swap chains are kept separate; the chain with the most samples in the rolling window is selected. This is a heuristic and can select the wrong surface in unusual multi-window games. History is capped at 20,000 intervals and five seconds. Data expires after two seconds without fresh arrivals; ETW/stdout buffering can still delay delivery.

These intervals describe application presents, not displayed-frame latency, GPU execution time, frame-generation output, or independently measured network latency. OCR reciprocal-FPS estimates are labeled separately and never contribute synthetic samples to PresentMon percentiles/lows. Replay telemetry stores the sampled mean, peak, p95, 1% low, and source; full per-frame CSV traces are not archived.

## Windows acceptance checks

- In an active detected-game match, confirm the tile source changes to PresentMon and p95/1% low populate after sufficient frames.
- Create or observe a frame hitch; confirm the frame-time timeline retains its peak and the bookmark records the source/statistics.
- Return to the lobby, quit/restart the game, and finish a session; confirm collection stops/restarts with the game/match and stale numbers do not persist.
- Test a missing executable, standard-user permissions, incompatible console version, and a terminated collector; verify actionable status and fresh OCR/RTSS fallback.
- Test with another PresentMon consumer running; PacketBoss must use its own session and leave the other consumer intact.
- Measure PacketBoss/collector CPU usage and FPS impact on a representative Windows gaming PC. Automated parsing tests and cross-compilation do not replace this validation.
