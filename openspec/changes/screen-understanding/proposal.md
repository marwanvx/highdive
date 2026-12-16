# Proposal

## Why

Named controls allow precise targeting when accessibility data and window geometry agree. The desktop transform ties those controls to a fresh frame.

## What Changes

- An element map per screen: named controls (role, name, exact screen rectangle) from accessibility plus window geometry from the GNOME extension (or X11/KDE directly).
- Numbered marks drawn on the frame the model sees, so the model picks "#7" instead of guessing coordinates; pixels only as fallback.
- Resolve unique names locally. Submit all named, numbered and visual targets to action-safety.
- Doctor and wizard turn on desktop accessibility (and Chrome/Electron accessibility) with user consent.

## Capabilities

### New Capabilities
- `screen-understanding`: knowing what is on screen as named, precisely located elements.

### Modified Capabilities

## Impact

`crates/desktop` Tree adapter (AT-SPI), GNOME extension D-Bus API for window geometry, `agent-planning` tools, `instant-commands` click-by-name.
