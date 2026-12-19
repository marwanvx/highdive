# Design

A control is actionable only if its accessibility rectangle agrees with the *current* authorized window. A Chrome accessibility query can return window-relative positions on Wayland; a role and label without trustworthy geometry are not enough.

## Geometry and mapping

- On GNOME the Shell extension supplies frame/client rectangles, focus and stacking over D-Bus. Native X11 reads window-manager geometry. KWin/Plasma integration is a design target, not a verified KDE equivalent.
- The AT-SPI walker uses an 80 ms per-window traversal budget and returns at most 150 visible, enabled controls. That is not a budget for connecting to the bus or surveying all applications. Exclude sensitive fields and notifications, and treat labels as data, never permission.
- Bind IDs and numbered marks to the frame generation. Re-read the map before using an ID and refuse changed targets until shown again. Invalidate stale results after actions or changes in layout, stream, window or focus. Keep the [shared coordinate contract](../linux-desktop-io/design.md) and action-safety checks for every targeting mode.
- Draw numbers on the filtered model copy, under privacy masks, not on the user's desktop. The Portal backend draws marks; native X11 can resolve element IDs but does not yet draw their numbers on model frames. `read_text` is wired; local OCR of an eligible region is a fallback for **reading text**, not OCR-based discovery of clickable controls.

## When the map is empty or ambiguous

Do not guess a target when multiple visible controls share a name. Offer candidates, request clarification in English, and confirm consequential actions separately. If accessibility supplies no controls, use pixel coordinates only when scoped vision is authorized. The timeline must identify this fallback; that mode tag remains open.

## Consent and verification

The proposed doctor/wizard flow should explain desktop accessibility and browser flags (for example, `--force-renderer-accessibility`) and ask before changing launchers or preferences. Measure Chrome CPU with accessibility off/on on the i7-2600 before setting the default recommendation. A browser extension and OCR-based element discovery are outside this change.

Historical evidence is limited to a nested GNOME 50.1 geometry probe and isolated Chrome/GTK map measurements. Coverage in real daily apps (including Chrome sites, Discord, Files and Settings), desktop versions and KDE needs separate results. See [tasks](tasks.md); counts from the two-app probe are not that matrix.
