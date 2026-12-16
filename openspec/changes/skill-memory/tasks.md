# Tasks

## 1. Store and match

- [ ] 1.1 Skill format + local store (save, list, rename, delete); verify round-trip tests and that no frame data is stored
- [ ] 1.2 Request matcher (normalised + slots, EN/AR); verify tests for match, slot match and no-match

## 2. Learn and replay

- [ ] 2.1 Save skills from fully verified tasks only; verify tests that failed/stopped tasks and unapproved irreversible tasks are not saved
- [ ] 2.2 Replayer with per-step resolve + checks and model hand-off on mismatch; verify a fixture where step 2's link is renamed and the model continues from step 2
- [ ] 2.3 Measure first run vs replay on 5 real tasks on the owner's machine; verify replay is faster and record the numbers in the PR
