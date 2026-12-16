# Proposal

## Why

A reflex, a click by element id and a keyboard shortcut can send the same message as any other agent tool. One authorization must cover every tool before the toolset grows.

## What Changes

- Put one policy between intent and every desktop or direct API effect.
- Bind permissions to the user's task and keep cancellation independent of planning and UI availability.

## Capabilities

### New Capabilities
- `action-safety`: scope, confirmation, supervision and stop for all actions.

## Impact

Core owns dispatch and cancellation. Desktop adapters supply fresh observations and capability evidence. The bar supplies trusted prompts and a liveness signal.
