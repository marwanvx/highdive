# Proposal

## Why

A named click or a shortcut can send the same message as a planner tool. Authorization must cover all three before command coverage grows.

## What Changes

- Put one policy between intent and every desktop or direct API effect.
- Bind permissions to the user's task and keep cancellation independent of planning and UI availability.

## Capabilities

### New Capabilities
- `action-safety`: scope, confirmation, supervision and stop for all actions.

## Impact

Core owns dispatch and cancellation. Desktop adapters supply fresh observations and capability evidence. The bar supplies trusted prompts and a liveness signal.
