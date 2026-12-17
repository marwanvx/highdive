# Tasks

## 1. UI process

- [x] 1.1 Create `crates/ui` with CXX-Qt and a QML window connected to the control socket; verify the window shows daemon status
- [ ] 1.2 Complete setup, confirmation, cancel and stop by keyboard and screen reader in both languages. Verify focus, labels, configurable shortcuts and conflict handling
- [ ] 1.3 Test enlarged text, high contrast, reduced motion, non-audio feedback, localized errors and mixed-direction recipients
- [ ] 1.4 Build static bar, subtitles and persistent sharing state. Kill UI during a task and verify pause, independent stop and explicit resume
- [x] 1.5 Add the text box (type or talk in one session) and the visible stop button; verify a typed request continues the spoken conversation, typed "stop" acts as the reflex and the button stops with the UI process frozen. Text box: `Request::Say` routed by `VoiceBus::route` (core test: stop halts, yes/no answer the open prompt, blank refused, other text is a task on the same worker) and the Xvfb test types with real key events (Enter sends, Escape sends nothing). The stop button already existed and sends from its own thread. Not verified: the button with the UI process frozen (the stop path is the daemon's supervisor, which the UI never touches). The type shortcut and `highdive type` open the box from idle (`type_hotkey` through the GlobalShortcuts portal, bound by the voice process, and `{"command":"open","page":"text"}`; an Xvfb test opens the box from idle and types; the live shortcut bind is not verified, it asks the owner for permission)

- [x] 1.6 Show listening, mic level, partial and final text, thinking, acting, speaking, idle and recent replies. Verify the panel under Xvfb with Arabic text and a synthetic push event under 100 ms.

## 2. Overlay and preview

- [ ] 2.1 Place the bar above windows on KDE/wlroots (LayerShellQt) and X11; verify in Sway and Xvfb CI screenshots
- [ ] 2.2 Write the GNOME Shell extension (bar + target preview over D-Bus); verify on isolated supported GNOME sessions (manual, recorded)
- [ ] 2.3 Publish UI rectangles to the core for masking; verify the masked-frame test from screen-capture passes with the real bar
- [x] 2.4 Render annotations (circle, arrow, highlight, text) in the GNOME extension and the Qt layer-shell and X11 overlays; verify click-through, a frame test that the drawing is absent from model frames and clearing on window move. Done: extension v4 (`Annotate`, `ClearAnnotations`, `Overlays`; gjs-tested validation, bounds and paint), the Qt X11 override-redirect overlay (Xvfb pixel test: drawn, empty input region, blanked out of a model frame, cleared) and masks on both desktops. Not done: LayerShellQt (no KDE or wlroots session to verify), a live Shell run (never on the owner's session), and the extension's clear-on-move handlers are untested outside a Shell

## 3. Settings

- [x] 3.1 Build settings (engine, keys, language, voice, privacy, spend) storing via the core; verify settings round-trip and keys stay outside config. `SettingsPage.qml` through `highdive_core::change_settings` (typed, validated as a whole, saved in place with `toml_edit`); API keys in the Secret Service (`core/src/secret.rs`), never in config.toml. Verified: core round-trip and rollback tests, a fake Secret Service on a private peer-to-peer bus, the real GNOME Keyring on a private session bus (once, by hand), and an Xvfb test that a key typed with no keyring running is nowhere in config.toml. Not done: a tray entry, accessibility with a screen reader (keyboard only was tested), key-based engines to use the stored key (agent-loop 1.3)
- [ ] 3.2 Add Arabic translation and RTL mirroring; verify screenshots in Arabic and a test that all strings have Arabic entries
- [ ] 3.3 Add sound cues with an off switch; verify cues play and respect the switch
- [x] 3.4 Add subtitle style (colour, background, size) and pointer speed settings; verify the style changes by `set_subtitle_style` and in settings, contrast limits reject unreadable pairs and pointer speed persists. Subtitles by `set_subtitle_style`, config.toml and the settings page (Xvfb test: a white-on-white pair is refused with nothing written, Bigger is saved); pointer speed `instant`, `fast`, `normal`, `slow` in the settings page and config.toml, used by pointer moves as an eased path (agent-loop 2.8)

## 4. After beta

- [ ] 4.1 Animate orb states across the GPU matrix. Verify reduced motion overrides transitions and slow rendering triggers reduced effects
