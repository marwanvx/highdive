# Design

## Context

Owner decision 2026-12-16: Jarvis-like, not a browser page. Research: Tauri docs warn WebGL lags on WebKitGTK; Electron always-on-top is a no-op on Wayland. GNOME has no layer-shell.

## Goals / Non-Goals

**Goals:** QML bar/orb/subtitles, target preview, settings, GNOME extension, reduced-effects fallback.
**Non-Goals:** mobile companion; themes marketplace.

## Decisions

- **Qt Quick 6 via CXX-Qt** for the current bar, settings and orb. A possible later migration to Qt Bridge for Rust is a design option, not a shipped change. The Linux UI selects the xcb platform. `Orb.qml` uses QML shapes and animations with reduced motion; automatic slow-frame fallback is still a target.
- **Accessibility first.** Build keyboard-only workflows with visible focus, configurable shortcuts, screen reader labels and announcements, scalable text, high contrast, reduced motion and visual equivalents for every cue. Write clear English errors and isolate user-provided names and URLs in confirmations so surrounding text cannot change their display order. Defer elaborate orb animation until after beta.
- **UI supervision.** Target: loss of the UI pauses input and sharing, invalidates approvals and requires explicit resume; global cancellation must remain independent. Today the UI follows daemon events and exits on socket loss. That is not a daemon-side liveness interlock (task 1.4).
- **Overlay placement:** X11 uses Qt; the bar still runs under XWayland on GNOME. The GJS extension supplies geometry, marks and annotations over D-Bus but does not render the bar. Native GNOME bar placement and LayerShellQt on KDE/wlroots are still targets.
- **Annotations.** GNOME Shell and the Qt X11 overlay draw `annotate` shapes. Intended behavior across all backends: input transparency, exclusion from model frames, and following a target or clearing on move/end. X11 and nested GNOME probes cover parts; the native layer-shell backend and full movement/capture matrix remain open.
- **Subtitles, text box, stop.** Subtitles are bar text with a style (colour, background, size) stored in settings and changed by the `set_subtitle_style` tool or the settings page. The text box submits ordinary requests via `Request::Say` to the same daemon worker used by voice. Final spoken desktop reflexes are routed separately by the CLI. The button sends a supervisor stop request from a separate thread once Qt delivers the click; use an independently bound `highdive stop` if the UI itself hangs.
- **Frame masking.** X11 uses window geometry, GNOME uses extension data. Verify real bar exclusion on each supported compositor (task 2.3).
- **Sound cues (planned):** short local “heard you” and “done” cues, switchable independently from spoken replies.

## Risks / Trade-offs

- The extension declares Shell 45 to 50. Its window geometry, input observation and drawing were reviewed against the sources of each release ([evidence](../../../docs/COMPATIBILITY.md#gnome-shell-versions)); only 50.1 has run in a headless Shell. Extend the range only after the same review.
- [Qt adds ~40-60 MB] → accepted; still far below Electron.
- Test rendering separately from capture on Intel, NVIDIA proprietary, AMD, hybrid and software paths. Fall back to reduced effects.
