# Design

## Context

Owner decision 2026-12-16: Jarvis-like, not a browser page. Research: Tauri docs warn WebGL lags on WebKitGTK; Electron always-on-top is a no-op on Wayland; Slint RTL unverified. GNOME has no layer-shell.

## Goals / Non-Goals

**Goals:** QML bar/orb/subtitles, target preview, settings, RTL, GNOME extension, reduced-effects fallback.
**Non-Goals:** mobile companion; themes marketplace.

## Decisions

- **Qt Quick 6 via CXX-Qt** (KDAB, stable) for all UI; switch to Qt Bridge for Rust when it leaves tech preview. GPU scene graph, ShaderEffect for the orb, mature RTL.
- **UI is a separate process** talking to the core over the control socket, so a UI crash never stops a task and the core stays small.
- **Overlay placement:** LayerShellQt on KDE/wlroots; override-redirect on X11; on GNOME a GJS Shell extension draws the bar and preview from data the core sends over D-Bus, and also serves window geometry for the element map (one extension, two small jobs).
- **Publishing UI rectangles** to the core for frame masking (see screen-capture).
- **Sound cues** short, local, off-able.

## Risks / Trade-offs

- [GNOME extension must be reviewed/updated per GNOME release] → keep it tiny (draw only), CI-test on the current GNOME.
- [Qt adds ~40-60 MB] → accepted; still far below Electron.
- [Old AMD GPU] → reduced-effects mode and software-rendering fallback.
