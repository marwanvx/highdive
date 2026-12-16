# Tasks

## 1. Grammar

- [ ] 1.1 Build the paraphrase set (≥300 EN, ≥300 AR incl. Egyptian, plus planner-only negatives) from varied real phrasings; verify it is versioned in the bench
- [ ] 1.1b Implement the local meaning matcher (multilingual static embeddings, Arabic normalisation, slot extraction) with confidence + margin thresholds; verify precision ≥99% and report coverage on the paraphrase set, ≤5 ms per request on the i7-2600, no AVX2
- [ ] 1.1c Route low-confidence requests to the planner with built-in actions as tools, and learn phrasings the planner maps to one action; verify a test where a phrasing goes to the planner once and runs locally the second time
- [ ] 1.2 Add repeat/adjust state ("again", "more", "a little more"); verify unit tests after scroll, zoom and volume

## 2. Direct actions

- [ ] 2.1 Implement app resolution from desktop entries with website fallback; verify tests with a fixture of .desktop files and "open youtube" opening a URL
- [ ] 2.2 Implement volume and media via MPRIS/PipeWire; verify on the owner's GNOME session (manual, recorded) and with a mocked D-Bus in CI
- [ ] 2.3 Expose direct actions as planner tools with a fixed schema; verify a test that no tool accepts free-form shell input

## 3. Integration

- [ ] 3.1 Replace the walking-skeleton fixed scroll phrases with the matcher; verify "move the page a bit lower" and "نزل شوية" scroll locally under 50 ms from transcript to input on the i7-2600
