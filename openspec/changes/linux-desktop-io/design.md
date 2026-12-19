# Design

Capture and input must agree about the focused window, scale and coordinate space. A portal grant, a successful send and a visible change in the intended application are three different observations. [Compatibility](../../../docs/COMPATIBILITY.md) records what has actually run; [tasks](tasks.md) names the missing evidence.

## Backends and permissions

- `crates/desktop/src/adapters.rs` defines Capture, Input, Tree and Hotkey with independent capabilities. Ability to inject events does not establish visibility of physical input. Timing correlation alone is insufficient for unattended takeover detection.
- On Wayland, probe RemoteDesktop v2 and available devices before requesting combined ScreenCast and EIS access. Explicit setup requests persistent pointer, keyboard and monitor selection. Restore requires the complete selection; rotate the token after successful Start. Refuse incomplete/revoked grants and offer explicit reauthorization. Never promise silent restore. GNOME and KDE portal diagnostics use a common path; KDE geometry/full control and real combined-session coverage remain distinct gates.
- On X11, capture with MIT-SHM and send input through XTEST (`x11rb`). The Xvfb job checks both pixels and delivered events. Real window managers, fractional scaling and driver combinations require separate evidence. Sway/Hyprland need a separate input backend; Windows and macOS backends are outside this change.

## Filtering and capture

Restrict model frames to the focused window. Mask Highdive's published overlay rectangles, detectable sensitive fields, notifications and covering windows before sending pixels or deriving marks. Refuse sharing when isolation cannot be established. GNOME supplies geometry from the Shell extension; X11 uses window-manager information. Do not rely on a hypothetical KDE per-window exclusion as a substitute for trusted geometry.

Use negotiated PipeWire formats/modifiers, invalidate cached frames on import failure and retry with shared memory. Refuse black, stale or suspect frames. A static page is not by itself evidence of a frozen stream; use a controlled visual change to distinguish the two. The measured change-to-pixel latency in task 2.2 is a SHM test, not a GPU matrix.

## Coordinates and typing

Use signed global logical units. Convert client-local extents exactly once. For each stream, subtract its logical origin, apply rotation, scale each axis to the negotiated buffer, then apply crop and model resize. Invert for input, converting to stream-local logical coordinates or X11 root pixels and rounding only at dispatch. Multiple monitors require stream selection/splitting and unambiguous target identity. Version transforms with layout, focus, stream, crop and window geometry; refuse stale or ambiguous targets. Coordinate fixture coverage does not enable multi-monitor agent sessions.

Resolve shortcuts separately from text; preserve Unicode user data regardless of the product language. Refuse characters the active layout cannot produce exactly; do not paste or touch the clipboard. Dispatch must also account for live IME composition; the current EIS/X11 backends do not detect it. Check navigation by observing viewport, caret or scrollback movement and confirming unrelated views did not move.
