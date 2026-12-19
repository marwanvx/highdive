# Tasks

Later, after beta. Not part of v1.

## 1. Store and match

- [ ] 1.1 Skill format + local store (save, list, rename, delete); verify round-trip tests and inspect disk for leaked labels, arguments and transcripts
- [ ] 1.2 Request matcher (English requests, normalisation and slots); verify tests for match, slot match and no-match

## 2. Learn and replay

- [ ] 2.1 Require opt-in and per-template approval for fully verified tasks; verify tests that failed/stopped tasks and unapproved irreversible tasks are not saved
- [ ] 2.2 Replayer with per-step resolve + checks and policy enforcement. Verify a changed control pauses, offline mode stays local and consented replanning cannot overwrite the template
- [ ] 2.3 Measure first run vs replay on 5 real tasks on the owner's machine; verify replay is faster and record the numbers in the PR
