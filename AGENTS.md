# Agent guide (PacketBoss)

Instructions for coding agents working in this repository with Brian Williams.

## What Brian is building

PacketBoss is a native Rust desktop app for spotting lag spikes and packet loss during online games (especially Call of Duty on Windows). Brian uses it on a **second monitor** while gaming: at-a-glance path health, match/session state, and evidence he can give an ISP.

Product direction:

- **Embedded web UI** (`desktop/ui/`) is the only dashboard; **eframe** still hosts the native window and embeds **wry** WebView (egui is not used for app screens).
- Visual target: **`design/live-experience.jpg`** (folder is `design/`, not `designs/`). The older `waiting-state.png` and `live-state.png` predate the current Live layout.
- **PC-first** detection and path probes; **router enrichment (SSH)** is optional but Brian often has it on.
- Measurement honesty matters: separate game-reported OCR, direct server probes, and router/ISP/public path probes—do not blur them in UI copy or logic.

Brian usually **tests on Windows only**. macOS/Linux builds matter for CI, but Windows WebView2 + admin + OCR + Packet Monitor behavior is the bar for Live UI work.

## Repository layout

| Area | Path |
|------|------|
| Desktop crate (all `cargo` commands) | `desktop/` |
| Rust app + engines | `desktop/src/` |
| Web Live shell | `desktop/ui/` (`index.html`, `styles.css`, `app.js`, `pages.js`) |
| WebView host + `/api/live` JSON | `desktop/src/web_ui/` |
| Design mockups | `design/` |
| User-facing changelog | `CHANGELOG.md` |

There is **no `Cargo.toml` at the repo root**. Always run `cargo` from **`desktop/`**.

## Commands (use RTK)

Brian uses **RTK** wrappers to keep tool output small. Prefix git and cargo commands with `rtk`:

```bash
cd desktop
rtk cargo check
rtk cargo test
rtk cargo run
```

### Clean lint before every commit

Every commit must pass both checks (run from `desktop/`):

```bash
rtk cargo fmt -- --check
rtk cargo clippy --locked --all-targets -- -D warnings
```

- Fix findings rather than adding `#[allow]`. Only the structural lints in `[lints.clippy]` in `desktop/Cargo.toml` are allowed crate-wide.
- Clippy on Windows does not compile macOS/Linux-only code. Before deleting code it reports as unused, check whether a `#[cfg(...)]` path on another platform uses it.
- The repo hook `.githooks/pre-commit` runs both checks. Enable it once per clone with `git config core.hooksPath .githooks`. Do not bypass it with `--no-verify` unless Brian asks.

### Bump and commit on every build

Every local build gets a version bump and its own commit: increment the alpha number in `desktop/Cargo.toml` (and `desktop/Cargo.lock`), then commit the build's changes with that version in the subject. This applies whether or not Brian asks for a restart. Brian asked for this rule explicitly, so committing after a build does not need separate confirmation. Still do not push unless he asks.

Windows local test binary (fixed path for Start with Windows):

```powershell
# Build only → dist/PacketBoss.exe
powershell -File desktop/build-windows.ps1

# Bump alpha version, commit+push, build, stop running app, reinstall, relaunch
powershell -File desktop/build-and-restart.ps1
```

When Brian says **“build and restart”**, **“rebuild”**, or **“restart PacketBoss”**: run `desktop/build-and-restart.ps1` from the repo root (do not ask him to close the app first). That script **always bumps** `desktop/Cargo.toml` (e.g. `3.0.0-alpha.N` → `N+1`), updates `Cargo.lock`, **commits and pushes** to `origin/main`, then rebuilds and relaunches `dist/PacketBoss.exe` so the title bar shows the new version. Prefer that over `cargo run` for Windows Live testing. Use `-NoBump` / `-SkipGit` only if Brian explicitly asks to skip those steps.

From repo root:

```bash
rtk git status
rtk git diff
rtk git pull --rebase   # when main moved on the remote
rtk git push
```

## How Brian likes to work with agents

### Scope and code style

- **Minimal diffs**—fix the actual bug or polish pass; do not refactor unrelated code.
- Match existing Rust/JS/CSS conventions in the file you touch.
- Comments only for non-obvious logic.
- Do not add tests unless they meaningfully cover behavior Brian cares about, or he asked for tests.

### UI work

- Prefer layout/typography/states that match the **`design/live-experience.jpg`** mockup.
- Live data is **JSON poll ~1 Hz** from `api/live` plus **IPC** (`window.ipc.postMessage`) for buttons; Rust owns truth.
- **Windows WebView2** loads `https://packetboss.localhost/` with `with_https_scheme(true)`; assets are **same-origin relative** (`styles.css`, `app.js`), not hardcoded `packetboss://` URLs in HTML.
- Keep dashboards **glanceable**: readable metrics, stable layout when values update, no duplicate window chrome (use native title bar; drag from page header).

### Match / session UX (Windows)

Distinguish:

- **Network monitoring active** (path probes running, waiting for match)
- **Recording** (capture session)
- **Match active** (telemetry, server candidate, or explicit player confirm)

Surface **admin vs standard user**, **path probe setup/live**, and **router SSH** status on Live when relevant—Brian should not dig through Settings to verify elevation or probe config.

Workspace toggles default **on** unless `work/packetboss-{name}.txt` is exactly `false` (see README for names). CoD OCR and launch-admin default on.

## Git workflow

- Default branch: **`main`** on `github.com:bdwilliams/packetboss`.
- Brian often ships **directly to `main`** without a PR unless he asks for one.
- When he says **“push”**, **“fix and push”**, or **“commit and push”**: stage relevant files, commit, and **`git push`** to `origin/main`—no extra confirmation loop.
- After a successful commit he expects a **push** in the same turn when he requested it.
- Do **not** amend commits that are already pushed; do **not** force-push `main`.
- Do **not** commit secrets (`.env`, keys, workspace capture data).
- Commit messages: short **imperative subject** (often “Improve…” / “Fix…”), optional body with **why** in complete sentences. Match recent history on `main`.

Before pushing, if `main` diverged:

```bash
rtk git pull --rebase
# resolve conflicts if any, then push
```

User-facing fixes: add a line under **`[Unreleased]`** in `CHANGELOG.md` when appropriate.

## Architecture cheat sheet

- **Dashboard** (`desktop/src/main.rs`): capture lifecycle, CoD OCR, auto-detect, `match_is_active`, `finish()`.
- **Live API** (`desktop/src/web_ui/live_api.rs`): builds JSON snapshot for the web UI (`phase`, `health`, metrics, chart).
- **IPC** (`desktop/src/web_ui/mod.rs`): `WebAction` enum—finish session, confirm match, path targets, navigate pages, router wizard.
- **Shell** (`desktop/src/web_ui/shell.rs`): wry child WebView, custom protocol, serves embedded UI bytes.
## When stuck

- Read `design/` mockups and compare to `desktop/ui/`.
- Compare web payload fields in `live_api.rs` with `applyPayload` in `app.js`.
- For detection logic, trace Windows paths: `refresh_cod_overlay`, `refresh_cod_hud_session`, `check_packet_monitor`, `match_is_active_for_api`.
- After push, Brian may ask to check **GitHub CI**—use `gh` / `rtk gh` if failures are reported.

## Do not

- Run `cargo` from the repo root (no workspace crate there).
- Proactively commit or push **unless** Brian asked, or the task explicitly included push (e.g. “push it”).
- Replace the web UI with large egui changes when he asked for web/design parity.
- Use browser automation to test the embedded app unless he explicitly wants that.