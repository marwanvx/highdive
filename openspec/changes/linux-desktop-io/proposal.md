# Proposal

## Why

The agent must see the screen and act on it. On the owner's GNOME 51 Wayland session the portal path measured well (permission once, restore in 0.02 s, first frame 0.07 s, about 43 fps), while every clone struggles with Wayland (issues on freefall, opensky, DeskDive). Doing this right is a core advantage.

## What Changes

- Screen capture through one persisted RemoteDesktop+ScreenCast portal session on GNOME and KDE (widening the walking-skeleton session), XShm on X11. wlroots compositors (Sway, Hyprland) move to v1.1: their portals have no input path yet, so they need a separate backend.
- Pointer, keyboard and scroll input through EIS (portal) on GNOME/KDE and XTest on X11.
- The assistant's own overlay is masked out of every frame sent to a model.
- Synthetic input is tagged so takeover detection never reacts to the assistant's own actions.
- Capability reporting per desktop so later changes can fall back cleanly.

## Capabilities

### New Capabilities
- `screen-capture`: obtaining current, privacy-filtered frames of the user's screen.
- `desktop-input`: performing pointer, keyboard and scroll actions on the user's desktop.

### Modified Capabilities

## Impact

Extends `crates/desktop` (backends `portal`, `x11`); doctor checks; depends on `agent-runtime`.
