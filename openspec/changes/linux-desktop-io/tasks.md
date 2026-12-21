# Tasks

The checks below distinguish adapter tests from delivery to a real application. For supported sessions, see [Compatibility](../../../docs/COMPATIBILITY.md).

## 1. Adapter traits

- [x] 1.1 Define Capture, Input, Tree and Hotkey contracts and runtime capabilities. `crates/desktop/src/adapters.rs::report_tracks_revocation` tests a fake adapter losing capture permission.

## 2. GNOME/KDE portal backend

- [ ] 2.1 Verify the combined RemoteDesktop v2, ScreenCast and EIS negotiation on **both** GNOME and KDE. Implemented: `crates/desktop/src/portal.rs` probes version/devices; fake-portal tests cover valid restore, old portals, revocation, partial grants and reauthorization. A remembered token or passing doctor check is not a successful combined session. Record the requested devices, granted monitor and restored session on each compositor.
- [x] 2.1.1 Gate EIS input on the executor's single-use authorization for the exact effect and target. `Input::dispatch` takes an owned `Authorized` value; substitution, stale approval and replay are covered in `crates/core/src/action/tests.rs`. See [PR #18](https://github.com/marwanvx/highdive/pull/18).
- [x] 2.1.2 Request persistent pointer, keyboard and monitor access with `highdive setup screen`; restore the same selection at startup. The setup/restore tests in `crates/desktop/src/portal.rs` verify token rotation and rejection of partial grants. This is the fake-portal gate, not the live matrix above.
- [x] 2.2 Supply a fresh PipeWire frame or refuse one aged 100 ms or more. The colour-change probe in `crates/desktop/tests/capture.rs` measured 20 Xvfb → PipeWire SHM changes on an i7-2600 (800×600, 30 Hz): median **32.38 ms**, p90 **35.48 ms**. [PR #19](https://github.com/marwanvx/highdive/pull/19) did not measure latency through a live monitor grant.
- [ ] 2.3 Verify EIS pointer, click, wheel and keyboard delivery together against a GTK window. Implemented: `crates/desktop/src/eis.rs::gtk_delivery` and `crates/desktop/tests/manual/eis.py` check ordered GTK acknowledgements and pointer coordinates. [PR #2](https://github.com/marwanvx/highdive/pull/2) measured real EIS wheel delivery; [PR #17](https://github.com/marwanvx/highdive/pull/17) reports fake-portal verification. Record all four observations from the explicitly enabled live test; the ordinary suite skips it.
- [ ] 2.4 Verify exact text **and** shortcuts under AZERTY, QWERTZ, non-Latin layouts, dead keys, IME composition and layout switches without using the clipboard. `keymap.rs` and [PR #26](https://github.com/marwanvx/highdive/pull/26) cover layout/shortcut/group behavior and refusal of unrepresentable text. The IME refusal test supplies a synthetic active flag; `x11.rs` and `eis.rs` currently supply `ime: false`. Detect live composition and verify safe refusal before closing.
- [x] 2.5 Test model/logical/root round trips within 3 logical pixels for signed origins, mixed 100/150% scales, rotation, crop and XWayland mapping; reject stale clicks on hotplug. See `coords.rs::round_trips_within_three_logical_pixels` and the Xvfb RandR check in [PR #26](https://github.com/marwanvx/highdive/pull/26). These are transform tests, not multi-monitor product certification.
- [ ] 2.6 Exercise DMA-BUF import failure, SHM recovery, and black/frozen streams on Intel, NVIDIA proprietary, AMD, hybrid and software rendering. `crates/desktop/src/capture.rs` tests cache invalidation, SHM-only retry and suspect frames; record the actual driver, stream format and observed frame change on each path.
- [ ] 2.7 Verify focus, **nested** navigation and unchanged background views across the [app matrix](../../../AGENTS.md), Chromium derivatives and Flatpak targets. [PR #8](https://github.com/marwanvx/highdive/pull/8) measured the focused view with a pointer-over-decoy on GNOME 50.1. That does not cover every nested, derivative or sandboxed case.

## 3. X11 backend

- [x] 3.1 Use MIT-SHM capture and XTEST input. In the X11 workflow, `crates/desktop/tests/x11.rs` reads window pixels and received events. [PR #21](https://github.com/marwanvx/highdive/pull/21) records the Xvfb result; this is not a packaged install under a physical window manager.

## 4. Overlay masking and input provenance

- [ ] Verify a single visible CUACursor on a live GNOME Wayland session with bridge 6, physical takeover and mixed scaling. On bridge 4 a disposable native GTK window received click, drag with 20 held motion events, release and scroll. The Qt cursor patch was visible in the original frame, fully masked in the protected view and absent after completion. The native pointer remained visible. A nested GNOME Shell with bridge 6 passed bounds and cleanup tests. An instrumented nested run verified inhibition and pointer restoration with simulated movement. The live bridge 6 check remains open. The owner saw two pointers on bridge 4, so below bridge 6 the agent cursor is no longer drawn: the native pointer alone shows agent motion, the daemon logs why and `highdive doctor --gnome-bridge` says to sign out and back in.

- [x] 4.1 Inspect focused-window frames and metadata with overlay, notification, password-field and unrelated-window fixtures. `capture/filter/x11.rs::overlay_notification_password_and_unrelated_window_never_reach_the_model` checks pixels; `capture/filter/accessibility.rs` tests private extents from a fake accessibility bus. [PR #22](https://github.com/marwanvx/highdive/pull/22) describes the crop and masks. These tests cover detectable regions, not all applications.
- [ ] 4.2 Prove physical-event provenance per backend and verify unattended work is disabled when sources cannot be distinguished. `adapters.rs::Capabilities::physical_input` defaults to false; Escape-injection correlation in `crates/desktop/tests/keys.rs` is not general physical-device attribution.
- [x] 4.3 Report session type, desktop version, portal interfaces and token status (or X11 MIT-SHM/XTEST) without prompting for access. [PR #21](https://github.com/marwanvx/highdive/pull/21) records GNOME 50.1 and Xvfb runs. `crates/cli/tests/daemon.rs` covers unsupported compositors and malformed tokens. A stored token does not prove successful restore.
