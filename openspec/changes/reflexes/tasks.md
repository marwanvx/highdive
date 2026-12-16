# Tasks

## 1. Reflex grammar

- [ ] 1.1 Test exact stop, cancel and pause in both languages, including quotes, negations and longer sentences going to the agent
- [ ] 1.2 Add the optional scroll, volume, mute and play/pause reflexes on the agent-loop tools; verify unit tests per reflex and that "open youtube" never matches

## 2. Integration

- [ ] 2.1 Verify every reflex uses action-safety and the live voice executor, works with no network or engine, and stop takes effect while the agent waits for a model. Measure authorized local scroll within 50 ms of final text on i7-2600
