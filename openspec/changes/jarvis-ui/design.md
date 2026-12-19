# Design

## Context

Owner decision 2026-12-16: Jarvis-like, not a browser page. Research: Tauri docs warn WebGL lags on WebKitGTK; Electron always-on-top is a no-op on Wayland. GNOME has no layer-shell.

## Goals / Non-Goals

**Goals:** QML bar/orb/subtitles, target preview, settings, GNOME extension, reduced-effects fallback.
**Non-Goals:** mobile companion; themes marketplace.

## Decisions

- **Qt Quick 6 via CXX-Qt** (KDAB, stable) for all UI; switch to Qt Bridge for Rust when it leaves tech preview. GPU scene graph, ShaderEffect for the orb.
- **Accessibility first.** Build keyboard-only workflows with visible focus, configurable shortcuts, screen reader labels and announcements, scalable text, high contrast, reduced motion and visual equivalents for every cue. Write clear English errors and isolate user-provided names and URLs in confirmations so surrounding text cannot change their display order. Defer elaborate orb animation until after beta.
- **UI supervision.** The separate UI reports liveness and visible sharing state over the control socket. On loss the core pauses input and sharing, invalidates approvals and requires explicit resume. Keep global cancellation independent.
- **Overlay placement:** LayerShellQt on KDE/wlroots; override-redirect on X11; on GNOME a GJS Shell extension draws the bar and preview from data the core sends over D-Bus, and also serves window geometry for the element map (one extension, two small jobs).
- **Annotations.** The same overlay that draws the target preview draws `annotate` shapes: the GNOME extension on GNOME, the Qt layer-shell or X11 override-redirect window elsewhere. Input-transparent (empty input region), excluded from capture by the same published rectangles as the bar, positioned from element geometry and cleared when the target window moves or the task ends.
- **Subtitles, text box, stop.** Subtitles are bar text with a style (colour, background, size) stored in settings and changed by the `set_subtitle_style` tool or the settings page. The text box submits to the same entry point as a final transcript, so typing and talking share one session. The stop button calls the supervisor directly, like the stop hotkey.
- **Publishing UI rectangles** to the core for frame masking (see screen-capture).
- **Sound cues** short, local, off-able.

## Risks / Trade-offs

- [GNOME extension must be reviewed/updated per GNOME release] → keep it tiny (draw only), CI-test on the current GNOME.
- [Qt adds ~40-60 MB] → accepted; still far below Electron.
- Test rendering separately from capture on Intel, NVIDIA proprietary, AMD, hybrid and software paths. Fall back to reduced effects.
