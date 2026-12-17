# Tasks

## 1. Reflex grammar

- [x] 1.1 Test exact stop, cancel and pause in both languages, including quotes, negations and longer sentences going to the agent
- [x] 1.2 Add the optional scroll, volume, mute and play/pause reflexes on the agent-loop tools; verify unit tests per reflex and that "open youtube" never matches

## 1b. Stop controls

- [x] 1.3 Add the stop button, double Escape and start-shortcut stop; verify each ends a task with a hung agent within 200 ms, a single Escape does nothing and the app still receives Escape

## 2. Integration

- [ ] 2.1 Verify every reflex uses action-safety and the live voice executor, works with no network or engine, and stop takes effect while the agent waits for a model. Measure authorized local scroll within 50 ms of final text on i7-2600
