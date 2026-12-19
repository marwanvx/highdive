# Local workflow templates (post-beta)

## Why

A repeated, verified task could avoid another model round trip. Its reusable part is the sequence of approved app/control operations, not the user's transcript, screenshot, recipient or filled-in text.

## What Changes

- Offer a content-free template for review **only** when learning was enabled and the full workflow verified. Saving and replacing each template need explicit approval.
- Match a later English request locally; resolve targets afresh and verify every action. Pause on ambiguity or mismatch. Any return to remote planning requires fresh routing and consent.
- Keep templates and their list/rename/delete controls on-device. This is a post-beta proposal; the current agent has no user workflow store or replayer.

## Capabilities

### New Capabilities

- `skill-memory`: approved local templates and verified, policy-gated replay.

## Impact

A future store, matcher and replayer would depend on stable non-content controls from screen-understanding and on agent verification/action-safety. See the [five open tasks](tasks.md). Contributor skills in the repository do not implement this feature.
