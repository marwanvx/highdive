# Tasks

## 1. Adapter traits

- [x] 1.1 Define Capture/Input/Tree/Hotkey traits and capability report in `crates/desktop`; verify with a fake backend unit test

## 2. GNOME/KDE portal backend

- [x] 2.1 Probe RemoteDesktop v2 and combined ScreenCast/EIS on GNOME and KDE. Test valid restore, older portal, revoked token and re-authorization
- [x] 2.1.1 Require executor authorization for EIS input and test rejected substitutions and replay
- [x] 2.1.2 Add `highdive setup screen` and restore the same persistent pointer, keyboard and monitor selection on startup. Verify token rotation and partial grants with a fake portal
- [ ] 2.2 Implement PipeWire frame stream with on-demand fresh frame (<100 ms old); verify a change-verified latency test (toggle a test window colour, measure until the frame shows it) and record the median
- [x] 2.3 Implement EIS pointer/click/scroll/key input; verify an integration test against a test GTK window that records received events and positions
- [ ] 2.4 Verify exact text and shortcuts on AZERTY, QWERTZ, Arabic, dead keys, IME and layout switches. Test sensitive text refusal and concurrent clipboard change
- [ ] 2.5 Verify round trips within 3 logical px across negative origins, mixed 100/150% scales, rotation, crop, XWayland and stale click rejection on hotplug
- [ ] 2.6 Force DMA-BUF import failure, SHM recovery and black/frozen streams on Intel, NVIDIA proprietary, AMD, hybrid and software paths
- [ ] 2.7 Read back focused and nested navigation on the AGENTS matrix plus Chromium derivatives and Flatpak targets. Check background windows stay put

## 3. X11 backend

- [ ] 3.1 Implement X11 XShm capture + XTest input; verify in an Xvfb CI job with the test window

## 4. Overlay masking and input provenance

- [ ] 4.1 Inspect focused-window frames and metadata with overlay, notification, password field and unrelated window fixtures
- [ ] 4.2 Probe physical event provenance. Verify indistinguishable sources disable unattended work
- [ ] 4.3 Add doctor checks for portal access, GNOME version and unsupported compositors; verify doctor output on GNOME and in an Xvfb session
