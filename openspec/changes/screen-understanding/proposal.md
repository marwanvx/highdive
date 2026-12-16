# Proposal

## Why

Guessing click positions from pixels is the main source of wrong clicks and the reason models need big screenshots. Tested on the owner's GNOME 51 session (2026-12-16): Chrome page buttons, links and fields are exposed through accessibility with names and sizes when accessibility is on, but Wayland gives only window-relative positions, and GNOME refuses outside apps the window positions ("GetWindows is not allowed"). Our own GNOME extension runs inside the shell and can read window positions. Combining the two gives exact, named targets on GNOME — something no clone has.

## What Changes

- An element map per screen: named controls (role, name, exact screen rectangle) from accessibility plus window geometry from the GNOME extension (or X11/KDE directly).
- Numbered marks drawn on the frame the model sees, so the model picks "#7" instead of guessing coordinates; pixels only as fallback.
- Local "click <name>" resolution without any model when the name is unique on screen.
- Doctor and wizard turn on desktop accessibility (and Chrome/Electron accessibility) with user consent.

## Capabilities

### New Capabilities
- `screen-understanding`: knowing what is on screen as named, precisely located elements.

### Modified Capabilities

## Impact

`crates/desktop` Tree adapter (AT-SPI), GNOME extension D-Bus API for window geometry, `agent-planning` tools, `instant-commands` click-by-name.
