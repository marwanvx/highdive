# Design

## Context

Measured on the owner's GNOME 51 session (2026-12-16): portal start with dialog 2.8 s, restore 0.02 s, first frame 0.07 s, about 43 fps. AT-SPI on Wayland has no screen coordinates (at-spi2-core #158, Mutter #4919). wlroots portals have no RemoteDesktop (xdpw #2/#323, xdph #252).

## Goals / Non-Goals

**Goals:** capture + input on GNOME/KDE Wayland and X11; overlay masking; own-input tagging.
**Non-Goals:** wlroots backend (v1.1: needs compositor protocols, not portals); Windows/macOS backends (v2, same adapter traits); element map (see screen-understanding).

## Decisions

- **Four adapter traits: Capture, Input, Tree, Hotkey,** each with a runtime capability report. No Linux desktop offers the same set.
- **GNOME/KDE: one RemoteDesktop session with ScreenCast source, `persist_mode=2`, save the new restore token after every Start** (tokens are single-use; docs make RemoteDesktop the only persistable combined session). Libraries: `ashpd` + `pipewire` + `reis` (EIS).
- **X11: XShm capture, XTest input** via `x11rb`.
- **Overlay masking:** the UI process publishes its window rectangles to the core; the core paints them out before encoding. KDE can additionally use `excludeFromCapture` when available.
- **Own-input tagging:** record every synthetic event (time, kind, key/position) in a short ring buffer; takeover detection ignores input matching it within 150 ms. Fixes the false-pause class seen in opensky #79.
- **Unicode typing:** EIS keysyms for the active layout, clipboard paste fallback (restore clipboard after) for characters the layout lacks.

## Risks / Trade-offs

- [GNOME versions before 51 had input-only RemoteDesktop bugs] → doctor checks GNOME version; minimum supported GNOME 50.
- [Frame-change latency not yet measured, only frame arrival (5 ms median)] → add a change-verified latency test in this change.
- [Clipboard paste fallback touches user clipboard] → save and restore; skip paste if save fails.
