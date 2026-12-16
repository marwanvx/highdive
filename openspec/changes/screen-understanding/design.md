# Design

## Context

Tested 2026-12-16 on GNOME 51: AT-SPI SCREEN and WINDOW extents are identical for Chrome page elements (so "screen" is really window-relative on Wayland); GTK4 apps expose names without usable positions; `org.gnome.Shell.Introspect.GetWindows` is denied to normal clients. Chrome needs `ACCESSIBILITY_ENABLED=1` or `--force-renderer-accessibility` (or desktop accessibility on) to expose pages. Research: a compressed accessibility tree raised OSWorld success 7.0% → 20.7% for one model with 22% of the tokens (A11y-Compressor, 2605.00551).

## Goals / Non-Goals

**Goals:** element map (AT-SPI + window geometry), set-of-marks frames, click-by-name, consent-based enablement.
**Non-Goals:** OCR-based element detection (later if vision fallback proves weak); a browser extension (only if accessibility proves insufficient on real sites — measure first).

## Decisions

- **Window geometry from our GNOME extension** over D-Bus (frame rect + client rect per window, focus, stacking). KDE: KWin scripting/Plasma window management; X11: direct. Alternative rejected: guessing window position by matching screenshots (fragile).
- **Map = AT-SPI window-relative extents + window client origin.** Only visible, enabled, interactive roles; capped at 150 elements per frame, prioritised by focus window.
- **Set-of-marks:** numbers drawn on the downscaled frame for the model only; the user sees the target preview instead.
- **Caching:** rebuild the map on window/focus change events and after actions, not per frame.
- **Browser accessibility:** wizard offers to set desktop accessibility on (gsettings) and add `--force-renderer-accessibility` to the user's browser launcher; measure Chrome CPU cost before recommending by default.

## Risks / Trade-offs

- [Accessibility trees can be slow or huge (Electron)] → time-boxed walk (≤80 ms), prune by visibility.
- [Enabling accessibility costs some CPU in browsers] → measure on the i7-2600; keep opt-in if cost is high.
- [Extension API changes across GNOME versions] → small surface, CI on current GNOME.

## Open Questions

- Real coverage across the owner's daily apps (Chrome sites, Discord, Files, Settings) — measured in task 1.3; does not change the approach (vision fallback exists).
