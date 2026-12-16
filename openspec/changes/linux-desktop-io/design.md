# Design

## Context

Test each desktop and portal version independently. Window geometry, stream pixels and input can use different units.

## Goals / Non-Goals

**Goals:** capture + input on GNOME/KDE Wayland and X11; overlay masking; input provenance reporting.
**Non-Goals:** wlroots backend (v1.1: needs compositor protocols, not portals); Windows/macOS backends (v2, same adapter traits); element map (see screen-understanding).

## Decisions

- **Four adapter traits: Capture, Input, Tree, Hotkey,** each with a runtime capability report. No Linux desktop offers the same set.
- **GNOME/KDE.** Probe RemoteDesktop v2 and available devices before requesting persistence for combined ScreenCast and EIS. Replace the restore token after successful Start. On unavailable persistence, rejection, revocation or changed sources, pause and offer re-authorization. Never assume a silent restore.
- **X11: XShm capture, XTest input** via `x11rb`.
- **Overlay masking:** the UI process publishes its window rectangles to the core; the core paints them out before encoding. KDE can additionally use `excludeFromCapture` when available.
- **Coordinates.** Use global logical desktop units with signed monitor origins. Normalize AT-SPI and XWayland extents from their actual coordinate space. Translate client-local rectangles by client origin exactly once. For each stream subtract its logical origin, apply output rotation and scale by negotiated pixel/logical dimensions per axis, subtract crop offset and apply model resize. Split across monitors. Invert for model clicks, convert to stream-local logical input or X11 root pixels and round only at dispatch. Version transforms with layout, focus, stream, crop and window geometry. Invalidate frames, marks and pending clicks on change or hotplug. Refuse ambiguous mappings.
- **Capture.** Negotiate DMA-BUF formats and modifiers, retry via shared memory (SHM) on import failure. Check timestamps and expected visual changes for black or frozen streams. Retry and refuse suspect frames. Restrict to the focused window by default. Mask detectable secrets and notifications before encoding or deriving marks. Block sharing when isolation fails.
- **Provenance.** Report physical event visibility separately from injection. Timing correlation cannot establish source.
- **Typing.** Separate shortcuts from Unicode text. Resolve active layouts and composition state at dispatch. Never paste sensitive text. For ordinary text use clipboard fallback only if restorable and restore only while ownership is unchanged.

## Risks / Trade-offs

- A static page can be valid. Verify freshness with a controlled visual change in tests.
- Browser, editor and terminal navigation differs. Check the intended viewport, caret or scrollback movement and unchanged background windows.
