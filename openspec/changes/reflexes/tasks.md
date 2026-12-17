# Tasks

## 1. Reflex grammar

- [x] 1.1 Test exact stop, cancel and pause in both languages, including quotes, negations and longer sentences going to the agent
- [x] 1.2 Add the optional scroll, volume, mute and play/pause reflexes on the agent-loop tools; verify unit tests per reflex and that "open youtube" never matches

## 1b. Stop controls

- [x] 1.3 Add the stop button, double Escape and start-shortcut stop; verify each ends a task with a hung agent within 200 ms, a single Escape does nothing and the app still receives Escape

- [x] 1.4 A stop also cancels every request queued when it arrives (a stop token taken at queueing), so a stop between queueing and the worker's reset is never lost; verify with a test that stops while a second request waits behind a hung one
- [x] 1.5 Double Escape on GNOME Wayland: the Shell extension (version 3) reports a fresh Escape press, never another key and never consuming it, to the daemon only; verify the handler with fake events (gjs) and the daemon with a fake extension on D-Bus. Not yet run on a live or nested Shell
- [ ] 1.6 Wrap the push-to-talk key edges in `highdive_core::start_key::start_key` (done and tested; needs the push-to-talk hotkey, still in the open voice-robust PR), so the start shortcut pressed while the agent acts is a stop

## 2. Integration

- [ ] 2.1 Verify every reflex uses action-safety and the live voice executor, works with no network or engine, and stop takes effect while the agent waits for a model. Measure authorized local scroll within 50 ms of final text on i7-2600
