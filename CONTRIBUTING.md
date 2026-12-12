# Contributing to PacketBoss

Thanks for helping improve PacketBoss. This guide covers the practical path for code and docs contributions.

## What PacketBoss is

PacketBoss is a native Rust desktop companion for investigating lag spikes and packet loss in online games. The embedded web UI in `desktop/ui/` is the product surface; eframe hosts the native window and embeds a WebView. Measurement honesty matters: keep game-reported OCR, direct server probes, and router/ISP/public path probes clearly separated in UI copy and logic.

## Prerequisites

- Stable Rust toolchain (see `rust-version` in [`desktop/Cargo.toml`](desktop/Cargo.toml))
- On Windows: WebView2 Runtime, and Administrator for Packet Monitor / full-match capture
- On Linux: WebKitGTK 4.1 and GTK 3 development packages
- On macOS: Xcode command-line tools (WKWebView)

There is **no** root `Cargo.toml`. Always run Cargo from `desktop/`.

## Development workflow

```bash
cd desktop
cargo test --locked
cargo run
cargo build --release --locked
```

Windows local install for Live testing:

```powershell
# Build → dist/PacketBoss.exe
powershell -File desktop/build-windows.ps1
```

Prefer small, focused changes that match existing Rust/JS/CSS conventions. Avoid drive-by refactors.

### UI work

- Match [`design/waiting-state.png`](design/waiting-state.png) and [`design/live-state.png`](design/live-state.png)
- Live data is JSON poll ~1 Hz from `api/live` plus IPC (`window.ipc.postMessage`) for buttons
- Keep dashboards glanceable; do not invent a second chrome over the native title bar

### Docs and product copy

- User-facing fixes: add a line under `[Unreleased]` in [`CHANGELOG.md`](CHANGELOG.md)
- Prefer clear measurement language over marketing blur

## Pull requests

1. Branch from `main` (or the agreed feature branch).
2. Keep the diff scoped to the bug or feature.
3. Run `cargo test --locked` from `desktop/` before opening a PR.
4. Describe **what** changed and **why**, especially for detection or measurement logic.
5. Screenshots help for Live/Settings UI changes.

## Code of conduct expectations

Be respectful in issues and PRs. Harassment, spam, or abuse is not welcome. Maintainers may close or refuse contributions that violate that baseline.

## Security

Do not open public issues for sensitive vulnerabilities. See [`SECURITY.md`](SECURITY.md).

## Architecture pointers

| Area | Path |
|------|------|
| Desktop crate | `desktop/` |
| Live API JSON | `desktop/src/web_ui/live_api.rs` |
| IPC / `WebAction` | `desktop/src/web_ui/mod.rs` |
| Web Live shell | `desktop/ui/` |
| Router SSH wizard | `desktop/src/router_wizard.rs` |
| First-run onboarding | Live `onboarding` payload + `desktop/ui/app.js` |
| Windows installer | `desktop/installer/packetboss.iss` |

Agent-oriented notes for Cursor/coding agents live in [`AGENTS.md`](AGENTS.md); this file is the human contributor guide.
