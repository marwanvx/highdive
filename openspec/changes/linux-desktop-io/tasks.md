# Tasks

## 1. Adapter traits

- [ ] 1.1 Define Capture/Input/Tree/Hotkey traits and capability report in `crates/desktop`; verify with a fake backend unit test

## 2. GNOME/KDE portal backend

- [ ] 2.1 Extend the walking-skeleton portal session with ScreenCast and full EIS devices; verify on GNOME and KDE: one dialog on first run, none afterwards (manual check recorded in PR)
- [ ] 2.2 Implement PipeWire frame stream with on-demand fresh frame (<100 ms old); verify a change-verified latency test (toggle a test window colour, measure until the frame shows it) and record the median
- [ ] 2.3 Implement EIS pointer/click/scroll/key input; verify an integration test against a test GTK window that records received events and positions
- [ ] 2.4 Implement Unicode typing with layout keysyms + clipboard fallback; verify English and Arabic sentences arrive exactly in the test window
- [ ] 2.5 Handle fractional scaling and multi-monitor coordinates; verify click accuracy within 3 px at 100% and 150% in the test window

## 3. X11 backend

- [ ] 3.1 Implement X11 XShm capture + XTest input; verify in an Xvfb CI job with the test window

## 4. Overlay masking and own-input tagging

- [ ] 4.1 Mask published UI rectangles from frames sent to models; verify a test frame with a fake bar has the bar area masked
- [ ] 4.2 Record synthetic events and expose `is_own_input()`; verify a unit test where an Enter sent by the agent is not reported as user input and a later real Enter is
- [ ] 4.3 Add doctor checks for portal access, GNOME version and unsupported compositors; verify doctor output on GNOME and in an Xvfb session
