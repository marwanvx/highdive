# Skill memory tasks

**Post-beta; not implemented.** The repository's contributor skills are not a product feature. The current agent's in-memory plans, request-local element handles and English task benchmark are not a persistent workflow store or replay evidence.

## 1. Store and match

- [ ] 1.1 Implement the local template format and save/list/rename/delete operations. Verify round-trips, deletion including indexes, and an on-disk inspection showing no labels, arguments, approvals or transcripts.
- [ ] 1.2 Match an English request to its approved app/action scope using normalized requests and empty slots. Test exact/slot/no-match cases and require clarification on ambiguity; preserve user-supplied Unicode values without storing them.

## 2. Learn and replay

- [ ] 2.1 With learning off by default, offer a review only after all steps were verified and require explicit approval before saving or replacing a template. Test failed, stopped and unapproved irreversible tasks are not learned.
- [ ] 2.2 Replay locally with fresh target resolution, expected-effect checks and ordinary action-safety policy at **every** step. Verify mismatch pauses, no network call during successful replay, and consented replanning cannot silently overwrite the template.
- [ ] 2.3 After the feature exists, record first-run and replay times and verified results for five real owner tasks. The existing 30-task agent benchmark neither exercises template replay nor supplies these measurements.
