# Tasks

## 1. Workspace and CI

- [x] 1.1 Create the Rust workspace (core, cli, bench, desktop, voice), license, README stub; verify `cargo build` succeeds
- [x] 1.2 CI: Ubuntu fmt + clippy -D warnings + tests (required), Windows build; actions pinned by SHA; verify both checks run on a PR
- [x] 1.3 CI smoke job running the release binary under `qemu-x86_64 -cpu SandyBridge`; verify it passes, and fails for a `target-cpu=haswell` build
- [x] 1.4 Cache minimal Linux build packages and Cargo output per job. Verify formatting, Clippy, tests and replay budgets on [PR #14](https://github.com/marwanvx/highdive/pull/14).

## 2. Runtime

- [x] 2.1 Single-instance daemon with clean shutdown; verify an integration test that a second start exits with "already running"
- [x] 2.2 TOML config with defaults and validation; verify unit tests for missing file, defaults written, invalid spend cap message
- [x] 2.3 Unix-socket control interface with peer-credential check; verify same-user client accepted, other uid refused
- [x] 2.4 `highdive doctor` with a check registry; verify snapshot tests of passing and failing output
- [x] 2.5 No content on disk unless diagnostics are on; verify a test asserting no image/audio/transcript files after a request

## 3. Thin end-to-end slice

- [x] 3.1 Portal RemoteDesktop session with persistent token and scroll input. Owner confirmed initial consent and silent restores. Verified three downward wheel events and page movement on GNOME Shell 50.1 Wayland with `python3 crates/desktop/tests/manual/scroll.py` after `cargo build`.
- [x] 3.1.1 Preserve all three wheel notches on the first scroll in Chrome. Verified 0 → 360 → 0 with `node crates/desktop/tests/manual/chrome.mjs` on native Wayland and XWayland. Checked Electron on both backends, Firefox, GTK4, Qt, VTE and LibreOffice Writer on GNOME 50.1.
- [x] 3.2 Mic + VAD gate + Moonshine English streaming, final transcript in the pause; verify the 6 English clips transcribe exactly
- [x] 3.2.1 Move Moonshine to a bounded decoder thread, test stalled decode and overflow, and measure paced English finals against the synchronous baseline
- [x] 3.3 Route spoken scroll commands to the focused window with `highdive debug voice-commands`. Verified the GNOME Wayland matrix with the pointer over a separate test window. Tiny delivered en0 to GTK4 in approximately 345 ms (PR timeline).
- [x] 3.4 Minimal status bar showing listening, heard text and outcome. Verified en0 and en1 on GNOME 50.1 Wayland. GTK4 kept focus and scrolled 254.7 px. See docs/status-bar.png.

## 4. Measurement

- [x] 4.1 Request timeline with per-stage timing and `highdive timing`; verify a test that all stages are present for a replayed request
- [x] 4.2 `highdive bench` with replay mode (recorded clips + fake desktop), real mode deferred; verify it prints median/p90 per stage and accuracy
- [x] 4.3 Latency budget file + CI guard (median of 20 replay runs, fail if >20% over); verify by adding an artificial 150 ms delay and seeing the check fail with the stage name

## 5. Release evidence

- [ ] 5.1 Run paced real-model release CI through the live voice action path. Fail on missing models, fixture fallback or unexpected no-action
- [ ] 5.2 Verify focused navigation with a background decoy under a headless compositor where possible. Record hardware coverage for remaining cases
- [ ] 5.3 Exercise packaged native dependencies and inference on SandyBridge. Verify an incompatible native build fails
- [ ] 5.4 Add doctor probes as backends land. Test broken mic, portal, accessibility, models, GPU and engine independently, including intentionally disabled planner
