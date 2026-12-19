# Tasks

## 1. UI process

- [x] 1.1 Render daemon status through CXX-Qt and QML. `crates/ui/src/status.rs` reads the control socket; `crates/agent/tests/ui.rs::the_bar_follows_voice_agent_and_reply_state_by_state` drives the real bar with fixture events.
- [ ] 1.2 Complete setup, confirmation, cancellation and stop using keyboard and screen reader; verify focus order, labels, configurable shortcuts and conflict handling. Keyboard UI tests and QML accessibility labels do not establish screen-reader or shortcut-conflict behavior.
- [ ] 1.3 Verify enlarged text, high contrast, reduced motion, non-audio feedback, English errors and mixed-direction recipient names together. `bar_layout_follows_desktop_text_size_and_high_contrast` covers part of the matrix; QML text isolation preserves user-supplied Unicode. Real screen-reader output and full coverage remain open.
- [ ] 1.4 Finish persistent provider/sharing state and verify that losing the UI during a task pauses sharing and input, independent stop still works, and resume is explicit. The static bar and subtitles exist. `disconnect_quits_the_ui_even_with_settings_open` tests the opposite direction: daemon disconnect → UI exits.
- [ ] 1.5 Verify real spoken-to-typed continuity, typed Stop and independent cancellation when the UI is frozen. `highdive type` opens the text box; `Request::Say` uses `VoiceBus::route`; core and Xvfb cases cover typed text and stop. The bar sends a stop request off the GUI thread **after** a click is delivered; a frozen event loop cannot deliver that click. Test the independent stop path separately, without substituting it for the button criterion.
- [x] 1.6 Show listening, mic level, partial/final text, thinking, acting, speaking, idle and recent replies. `crates/agent/tests/ui.rs` covers visible states with fixture events. The recorded Xvfb synthetic push-to-Listening result was 4.22 ms (<100 ms), not live microphone-to-screen latency.

## 2. Overlay and preview

- [ ] 2.1 Verify above-window placement on KDE/wlroots (LayerShellQt) and X11 with Sway and Xvfb screenshots. X11 rendering exists; `crates/ui/src/main.rs` selects Qt xcb. The native LayerShellQt implementation and Sway placement evidence are missing.
- [ ] 2.2 Provide the native GNOME Shell bar and target preview; record verification in an isolated supported GNOME session. `gnome-extension/` v4 declares Shell 50; the extension supplies geometry and draws marks, not the bar. Nested Shell overlay checks do not cover the complete bar/preview workflow.
- [ ] 2.3 Verify real bar rectangles are available to the capture filter and absent from a model-bound frame. `crates/desktop/src/capture/filter/{x11,gnome}.rs` obtains desktop geometry. The annotation pixel test is not an end-to-end capture of a real bar on every supported backend.
- [ ] 2.4 Render four annotation kinds in GNOME, LayerShellQt and X11; verify input passes through, model frames exclude drawings, and markers follow or clear on window movement. The Xvfb test `annotations_are_drawn_click_through_and_masked_out_of_model_frames` and GNOME overlay tests cover parts. LayerShellQt and the complete cross-backend move/masking checks are outstanding.

## 3. Settings

- [x] 3.1 Store engine, voice, privacy and spend settings through core and keep credentials out of config. `SettingsPage.qml` uses typed validated changes; `crates/core/src/secret.rs` uses Secret Service. `crates/agent/tests/ui.rs` covers saving choices and refusing to persist a typed key when the keyring is absent. Key-based engines exist; this task does not certify provider billing or accessibility.
- [ ] 3.3 Add local “heard you” and “done” cues with an off switch; test the audio and the switch. The existing spoken-replies switch in `VoiceSettings.qml` controls TTS, not either sound cue.
- [x] 3.4 Support subtitle style by agent tool and settings, reject unreadable contrast, and persist pointer speed. See `set_subtitle_style`, `crates/ui/AppearanceSettings.qml`, and the settings round-trip/contrast cases in `crates/agent/tests/ui.rs`.

## 4. After beta

- [ ] 4.1 Verify orb states across the GPU matrix. `crates/ui/Orb.qml` draws state animations and respects reduced motion. Automatic fallback under sustained slow rendering and the reference-hardware/GPU measurements remain unverified.
