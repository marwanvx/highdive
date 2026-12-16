# Tasks

## 1. Grammar

- [ ] 1.1 Test deterministic stop, cancel, numbers and explicit commands in both languages
- [ ] 1.1a Version ≥300 EN and ≥300 AR paraphrases plus negations, quoted speech, background talk and ambiguous cases. Check speaker splits for leakage
- [ ] 1.1b Compare static embeddings and Moonshine intent against planner-only on the same set. Publish all design metrics and intervals before selecting a matcher
- [ ] 1.1c Verify opt-in alias approval, wrong-app rejection, deletion, no automatic learning and clarification without a planner
- [ ] 1.2 Add repeat/adjust state ("again", "more", "a little more"); verify unit tests after scroll, zoom and volume

## 2. Direct actions

- [ ] 2.1 Implement app resolution from desktop entries with website fallback; verify tests with a fixture of .desktop files and "open youtube" opening a URL
- [ ] 2.2 Implement volume and media via MPRIS/PipeWire; verify on the owner's GNOME session (manual, recorded) and with a mocked D-Bus in CI
- [ ] 2.3 Expose direct actions as planner tools with a fixed schema; verify a test that no tool accepts free-form shell input

## 3. Integration

- [ ] 3.1 Verify grammar and selected routes use action-safety and the live voice executor. Measure authorized local scroll within 50 ms of final text on i7-2600
