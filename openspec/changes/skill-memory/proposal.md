# Proposal

## Why

Users can choose to repeat verified workflows locally after beta without maintaining a transcript or screen history.

## What Changes

- With learning enabled, preview and approve each sanitized app/action template before saving.
- A matching new request replays the skill locally, verifying each step; mismatches pause for clarification or consented replanning.
- Users can list, rename and delete skills; skills are stored locally only.

## Capabilities

### New Capabilities
- `skill-memory`: learning completed tasks and replaying them locally.

### Modified Capabilities

## Impact

`crates/agent` (skill store, matcher, replayer); depends on screen-understanding stable control IDs and agent-planning verification.
