# Action safety

## Why

Sending a message by clicking and sending it with a shortcut have the same consequence. Authorization must follow the effect and its target, not which model or input mechanism requested it.

## What Changes

- Route desktop input and direct system actions through one executor. Default to review before risky actions, including disclosure of clipboard contents; full access changes the approval question, not the hard limits.
- Bind any approval to the specific task, target, effect and context. Treat content read from the screen or a provider as data, never as permission.
- Keep cancellation independent of the model. The plan also requires evidence of physical takeover and end-to-end Stop timings for each supported desktop; component tests are not that evidence.

## Capabilities

### New Capabilities

- `action-safety`: trusted scope, confirmation, manual handoff, supervision and stop.

## Impact

Core owns classification and authorization; the agent, reflexes and adapters use authorized effects. The bar presents trusted prompts. See [tasks](tasks.md) for completed policy work, open cross-caller tests and hardware gates.
