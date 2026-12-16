# Proposal

## Why

Even with every speed trick, a model round trip costs 1-3 s on the owner's connection, and users repeat the same tasks (open a site, send a message to the same person, export a file). If the assistant remembers how it completed a task — as named element steps, not pixel coordinates — it can replay it next time locally in milliseconds and only ask the model when the screen no longer matches. It gets faster the more it is used.

## What Changes

- After a task succeeds, its verified steps are saved as a skill: app, request pattern, steps referencing elements by role and name, expected screen checks.
- A matching new request replays the skill locally, verifying each step; any mismatch hands over to the model from that point.
- Users can list, rename and delete skills; skills are stored locally only.

## Capabilities

### New Capabilities
- `skill-memory`: learning completed tasks and replaying them locally.

### Modified Capabilities

## Impact

`crates/agent` (skill store, matcher, replayer); depends on screen-understanding element names and agent-planning verification.
