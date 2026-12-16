# Proposal

## Why

A permission grant, stream geometry and input capabilities can change between sessions. Verify outcomes on each supported combination.

## What Changes

- Screen capture through a capability-probed RemoteDesktop+ScreenCast portal session on GNOME and KDE (widening the walking-skeleton session), XShm on X11. wlroots compositors (Sway, Hyprland) move to v1.1: their portals have no input path yet, so they need a separate backend.
- Pointer, keyboard and scroll input through EIS (portal) on GNOME/KDE and XTest on X11.
- Default to filtered focused-window capture with DMA-BUF to SHM fallback and invalid-frame checks.
- Share one coordinate transform across input and capture. Verify layout-aware typing, navigation outcomes and physical event visibility.
- Capability reporting per desktop so later changes can fall back cleanly.

## Capabilities

### New Capabilities
- `screen-capture`: obtaining current, privacy-filtered frames of the user's screen.
- `desktop-input`: performing pointer, keyboard and scroll actions on the user's desktop.

### Modified Capabilities

## Impact

Extends `crates/desktop` (backends `portal`, `x11`); doctor checks; depends on `agent-runtime`.
