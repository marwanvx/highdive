# Tasks

## 1. UI process

- [ ] 1.1 Create `crates/ui` with CXX-Qt and a QML window connected to the control socket; verify the window shows daemon status
- [ ] 1.2 Build the bar with orb states and live subtitles; verify a scripted demo cycles idle → listening → thinking → acting → paused
- [ ] 1.3 Add reduced-effects fallback on low fps; verify by forcing a frame-time limit in a test build

## 2. Overlay and preview

- [ ] 2.1 Place the bar above windows on KDE/wlroots (LayerShellQt) and X11; verify in Sway and Xvfb CI screenshots
- [ ] 2.2 Write the GNOME Shell extension (bar + target preview over D-Bus); verify on the owner's GNOME 51 session (manual, recorded)
- [ ] 2.3 Publish UI rectangles to the core for masking; verify the masked-frame test from screen-capture passes with the real bar

## 3. Settings

- [ ] 3.1 Build settings (engine, keys, language, voice, privacy, spend) storing via the core; verify each field round-trips through config
- [ ] 3.2 Add Arabic translation and RTL mirroring; verify screenshots in Arabic and a test that all strings have Arabic entries
- [ ] 3.3 Add sound cues with an off switch; verify cues play and respect the switch
