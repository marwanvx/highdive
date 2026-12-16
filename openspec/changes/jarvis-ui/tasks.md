# Tasks

## 1. UI process

- [ ] 1.1 Create `crates/ui` with CXX-Qt and a QML window connected to the control socket; verify the window shows daemon status
- [ ] 1.2 Complete setup, confirmation, cancel and stop by keyboard and screen reader in both languages. Verify focus, labels, configurable shortcuts and conflict handling
- [ ] 1.3 Test enlarged text, high contrast, reduced motion, non-audio feedback, localized errors and mixed-direction recipients
- [ ] 1.4 Build static bar, subtitles and persistent sharing state. Kill UI during a task and verify pause, independent stop and explicit resume
- [ ] 1.5 Add the text box (type or talk in one session) and the visible stop button; verify a typed request continues the spoken conversation, typed "stop" acts as the reflex and the button stops with the UI process frozen

## 2. Overlay and preview

- [ ] 2.1 Place the bar above windows on KDE/wlroots (LayerShellQt) and X11; verify in Sway and Xvfb CI screenshots
- [ ] 2.2 Write the GNOME Shell extension (bar + target preview over D-Bus); verify on isolated supported GNOME sessions (manual, recorded)
- [ ] 2.3 Publish UI rectangles to the core for masking; verify the masked-frame test from screen-capture passes with the real bar
- [ ] 2.4 Render annotations (circle, arrow, highlight, text) in the GNOME extension and the Qt layer-shell and X11 overlays; verify click-through, a frame test that the drawing is absent from model frames and clearing on window move

## 3. Settings

- [ ] 3.1 Build settings (engine, keys, language, voice, privacy, spend) storing via the core; verify settings round-trip and keys stay outside config
- [ ] 3.2 Add Arabic translation and RTL mirroring; verify screenshots in Arabic and a test that all strings have Arabic entries
- [ ] 3.3 Add sound cues with an off switch; verify cues play and respect the switch
- [ ] 3.4 Add subtitle style (colour, background, size) and pointer speed settings; verify the style changes by `set_subtitle_style` and in settings, contrast limits reject unreadable pairs and pointer speed persists

## 4. After beta

- [ ] 4.1 Animate orb states across the GPU matrix. Verify reduced motion overrides transitions and slow rendering triggers reduced effects
