# Proposal

## Why

A desktop session can change its permissions, focus or geometry between planning an action and delivering it. A successful API call does not establish which view received the action or which pixels were shared.

## What changes

- Implement `screen-capture`: obtain fresh frames for the authorized focused window; exclude the overlay and detectable private regions. Use PipeWire on permitted Wayland sessions and MIT-SHM on X11; recover from failed DMA-BUF import or refuse the frame.
- Implement `desktop-input`: authorize pointer, keyboard and scroll actions; deliver through EIS or XTEST and map coordinates consistently with capture. Check text, shortcuts, focus, navigation outcomes and physical-event provenance separately.
- Expose backend-specific capabilities and doctor diagnostics. GNOME/KDE Wayland and X11 are the design targets, not equally verified support. wlroots compositors require a separate backend.

## Impact

The adapters live in `crates/desktop` and use `agent-runtime` and the shared action policy. [Tasks](tasks.md) separates the tests already recorded from real session, IME, graphics and input-provenance work. See [Compatibility](../../../docs/COMPATIBILITY.md) before promising a platform.
