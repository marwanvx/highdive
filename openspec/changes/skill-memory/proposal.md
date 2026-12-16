# Proposal

## Why

Later (not in v1): once the agent works, users can opt in to reuse a successful tool sequence locally as a speed-up, with no transcript or screen history kept.

## What Changes

- With learning enabled, preview and approve each sanitized app/tool-sequence template before saving.
- A matching new request may replay the sequence locally, verifying each step; mismatches pause and hand control back to the agent with fresh context and consent.
- Users can list, rename and delete saved sequences; they are stored locally only.

## Capabilities

### New Capabilities
- `skill-memory`: saving verified tool sequences and replaying them locally.

### Modified Capabilities

## Impact

`crates/agent` (store, matcher, replayer); depends on screen-understanding stable control IDs and agent-planning verification.
