# Tasks

## 1. Workspace and CI

- [x] 1.1 Establish a buildable Rust workspace with core, CLI, bench, desktop and voice, licenses and README. `Cargo.toml`, `LICENSE-APACHE`, `LICENSE-MIT` and the workspace build in [CI](../../../.github/workflows/ci.yml) are the evidence. UI and agent crates have since joined it.
- [x] 1.2 Configure the Ubuntu formatting, Clippy (warnings denied) and test check, and a Windows workspace compile check with actions pinned by commit. [PR #1](https://github.com/marwanvx/highdive/pull/1) introduced the PR checks. Docs-only changes skip native jobs; Windows compilation is not runtime support. Branch protection is a repository setting, not established by the YAML.
- [x] 1.3 Smoke-test the release-mode CLI on QEMU SandyBridge. [PR #1](https://github.com/marwanvx/highdive/pull/1) recorded the positive run and expected failure of an intentionally Haswell-targeted binary. The regular smoke job runs the compatible build; this is not the packaged native-library gate in 5.3.
- [x] 1.4 Cache Linux packages and Cargo downloads/build output per job. [PR #14](https://github.com/marwanvx/highdive/pull/14) records cold and warm runs including formatting, Clippy, tests and replay budgets; the current keys and path filters are in CI.

## 2. Runtime

- [x] 2.1 Start one daemon per runtime directory and release the lock on shutdown. `crates/cli/tests/daemon.rs::rejects_second_start_and_releases_lock_on_shutdown` checks the second daemon's “already running” error. The desktop launcher separately asks an existing bar to open rather than starting another daemon (`crates/cli/src/main.rs`).
- [x] 2.2 Load validated TOML defaults, write a missing config, and name the invalid spend cap and range. See `crates/core/src/config.rs::{missing_file_writes_all_defaults,negative_cap_names_field_and_range}`.
- [x] 2.3 Check Unix-socket peer credentials. `crates/core/src/control.rs::refuses_different_uid` tests the UID comparison; `crates/cli/tests/daemon.rs::same_user_can_query_status_after_stale_socket` exercises a same-user client. No second account is required by these fixtures.
- [x] 2.4 Report passing and failing runtime checks. `crates/core/src/doctor.rs` checks config, runtime directory and daemon; `crates/cli/tests/daemon.rs::{doctor_passes_with_live_daemon,doctor_reports_all_failures}` checks the output. Whole-product dependency coverage stays open in 5.4.
- [x] 2.5 Exercise default and explicitly enabled content diagnostics. `crates/core/tests/content.rs::request_content_requires_explicit_opt_in` checks the filesystem after a fixture request with screen, audio and transcript data. It is not a claim about arbitrary third-party retention.

## 3. Thin end-to-end slice

- [x] 3.1 Scroll through a remembered GNOME RemoteDesktop session. [PR #2](https://github.com/marwanvx/highdive/pull/2) records actual GTK/Firefox wheel effects, down/up CLI checks and silent restore on GNOME 50.1. The initial permission prompt was accepted by the owner; this was an input check, not combined monitor capture.
- [x] 3.1.1 Keep the first wheel notch in Chrome. [PR #6](https://github.com/marwanvx/highdive/pull/6) measured 0 → 360 → 0 on native Wayland and XWayland and checked Electron on both, Firefox, GTK4, Qt, VTE and Writer. Reproduce the wheel check with `crates/desktop/tests/manual/chrome.mjs`.
- [x] 3.2 Connect mic capture, voice activity detection and Moonshine English streaming; finalize in the speech pause. `crates/voice/src/replay.rs::english_commands` uses six English clips when real models are installed. [PR #3](https://github.com/marwanvx/highdive/pull/3) recorded 6/6 exact with Tiny and Medium; a no-model run is not an accuracy result.
- [x] 3.2.1 Move inference to a bounded decoder thread. `crates/voice/src/replay.rs::live_gate_runs_ahead_of_stalled_decoder` and queue-overflow tests cover slow inference and lost frames. [PR #3](https://github.com/marwanvx/highdive/pull/3) compared paced finals to the synchronous baseline; Medium did not meet the 400 ms latency target.
- [x] 3.3 Route spoken scroll requests to the focused window via `highdive debug voice-commands`. [PR #8](https://github.com/marwanvx/highdive/pull/8) records GNOME 50.1 app readbacks with the pointer over a separate window, including approximately 345 ms to GTK4 for en0 with Tiny. This is a measured fixture, not a general latency promise.
- [x] 3.4 Show listening, heard text and outcome without taking focus. [PR #13](https://github.com/marwanvx/highdive/pull/13) records Tiny en0/en1 on GNOME 50.1, including a 254.7 px GTK4 scroll without losing focus. [Historical status bar](../../../docs/status-bar.png).

## 4. Measurement

- [x] 4.1 Keep a content-free per-request timeline and show it in `highdive timing`. `crates/core/src/timeline.rs::replay_records_every_stage_in_order` tests the full stage sequence; `crates/bench/src/lib.rs::replay_records_only_applicable_stages` verifies that real replay output omits stages the request never entered. Agent tasks retain up to 1,024 fixed milestones. `control::tests::timing_alone_can_read_a_long_trace_and_never_returns_task_content` verifies the larger timing reply and redaction over a local socket. Agent fixtures distinguish lookup misses, blocked captures and explicit failure reports.
- [x] 4.2 Report replay median/p90 and scores in `highdive bench` with a fake desktop. [PR #7](https://github.com/marwanvx/highdive/pull/7) compared recorded-final and real-model replay. The default replay is **unpaced**; fixture-final checks are not measurements of model transcription accuracy or real app effects.
- [x] 4.3 Guard model-free replay budgets from `crates/bench/src/budgets.rs` with the median of 20 runs; fail only above budget +20%. [PR #9](https://github.com/marwanvx/highdive/pull/9) deliberately added 150 ms and recorded the named failing stage. `regression_names_stage_above_inclusive_limit` tests the threshold.

## 5. Release evidence

- [ ] 5.1 Run paced, real-model release CI from the microphone boundary through the live voice action path. Fail for missing models, recorded-final fallback or an unexpected no-action. CI's model-free guard and the separate QEMU transcription do not close this gate.
- [ ] 5.2 Verify the release voice path navigates the focused view and leaves a background decoy unchanged in a headless compositor where possible; publish hardware evidence for the remaining cases. Historical GNOME readbacks (3.3) and the scripted X11 action suite do not run this entire release path.
- [ ] 5.3 Exercise the **packaged** native dependencies and English inference on SandyBridge; prove an intentionally incompatible native build fails. CI uses QEMU, a release-mode CLI, distro Tesseract and a separately installed Moonshine library and Tiny model. This is useful positive evidence, not a packaged install or the native-library negative test.
- [ ] 5.4 Add independently failing microphone, portal, accessibility, model, GPU and engine probes with actionable fixes; exercise intentionally disabled engine separately from failure. `crates/cli/src/main.rs` currently combines core doctor with `crates/desktop/src/doctor.rs` for desktop-session/portal or X11 checks. Engine settings and model readiness elsewhere do not close this doctor requirement.
