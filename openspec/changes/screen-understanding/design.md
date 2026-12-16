# Design

## Context

Chrome on GNOME Wayland can expose window-relative positions even for AT-SPI screen queries. Probe coordinate space and browser accessibility in each session. Standard clients cannot rely on GNOME Shell GetWindows.

## Goals / Non-Goals

**Goals:** element map (AT-SPI + window geometry), set-of-marks frames, element-id tools for the agent, consent-based enablement.
**Non-Goals:** OCR-based element detection (later if vision fallback proves weak); a browser extension (only if accessibility proves insufficient on real sites — measure first).

## Decisions

- **Window geometry from our GNOME extension** over D-Bus (frame rect + client rect per window, focus, stacking). KDE: KWin scripting/Plasma window management; X11: direct. Alternative rejected: guessing window position by matching screenshots (fragile).
- **Map.** Apply linux-desktop-io stream transforms to visible, enabled controls in the authorized focused window. Limit to 150. Exclude sensitive fields and notifications. Treat labels as untrusted. Bind marks to the frame generation and authorize every target through action-safety.
- **Set-of-marks:** numbers drawn on the downscaled frame for the model only; the user sees the target preview instead.
- **Caching:** rebuild the map on layout, stream, window or focus changes and after actions, not per frame.
- **Browser accessibility:** wizard offers to set desktop accessibility on (gsettings) and add `--force-renderer-accessibility` to the user's browser launcher; measure Chrome CPU cost before recommending by default.

## Risks / Trade-offs

- [Accessibility trees can be slow or huge (Electron)] → time-boxed walk (≤80 ms), prune by visibility.
- [Enabling accessibility costs some CPU in browsers] → measure on the i7-2600; keep opt-in if cost is high.
- [Extension API changes across GNOME versions] → small surface, CI on current GNOME.

## Open Questions

- Real coverage across the owner's daily apps (Chrome sites, Discord, Files, Settings) — measured in task 1.3; does not change the approach (vision fallback exists).
