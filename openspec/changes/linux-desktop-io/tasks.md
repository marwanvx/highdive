# Tasks

## 1. Adapter traits

- [x] 1.1 Define Capture/Input/Tree/Hotkey traits and capability report in `crates/desktop`; verify with a fake backend unit test

## 2. GNOME/KDE portal backend

- [x] 2.1 Probe RemoteDesktop v2 and combined ScreenCast/EIS on GNOME and KDE. Test valid restore, older portal, revoked token and re-authorization
- [x] 2.1.1 Require executor authorization for EIS input and test rejected substitutions and replay
- [x] 2.1.2 Add `highdive setup screen` and restore the same persistent pointer, keyboard and monitor selection on startup. Verify token rotation and partial grants with a fake portal
- [x] 2.2 Implement PipeWire frame stream with on-demand fresh frame (<100 ms old); verify a change-verified latency test (toggle a test window colour, measure until the frame shows it) and record the median. Isolated Xvfb → PipeWire SHM on i7-2600, 20 changes at 800×600 and 30 Hz, median 32.38 ms and p90 35.48 ms. Portal verification pending a monitor grant.
- [x] 2.3 Implement EIS pointer/click/scroll/key input; verify an integration test against a test GTK window that records received events and positions
- [x] 2.4 Verify exact text and shortcuts on AZERTY, QWERTZ, non-Latin layouts, dead keys, IME and layout switches. Test refusal of text the layout cannot type (the clipboard paste fallback was removed)
- [x] 2.5 Verify round trips within 3 logical px across negative origins, mixed 100/150% scales, rotation, crop, XWayland and stale click rejection on hotplug
- [ ] 2.6 Force DMA-BUF import failure, SHM recovery and black/frozen streams on Intel, NVIDIA proprietary, AMD, hybrid and software paths
- [ ] 2.7 Read back focused and nested navigation on the AGENTS matrix plus Chromium derivatives and Flatpak targets. Check background windows stay put

## 3. X11 backend

- [x] 3.1 Implement X11 XShm capture + XTest input; verify in an Xvfb CI job with the test window

## 4. Overlay masking and input provenance

- [x] 4.1 Inspect focused-window frames and metadata with overlay, notification, password field and unrelated window fixtures. Xvfb fixtures check every pixel; AT-SPI password and notification extents come from a fake bus. GNOME window geometry comes from the Shell extension (screen-understanding 1.1)
- [ ] 4.2 Probe physical event provenance. Verify indistinguishable sources disable unattended work
- [x] 4.3 Add doctor checks for portal access, GNOME version and unsupported compositors; verify doctor output on GNOME and in an Xvfb session
