# Proposal

## Why

Some tasks need visual reasoning beyond built-in commands. Users must control when a provider receives context and which actions it can propose.

## What Changes

- Local-only installation with optional Sign in with ChatGPT for plan usage or BYOK for OpenAI, Claude, Gemini and OpenAI-compatible endpoints.
- Stream complete tool calls through action-safety in batches of up to eight, then refresh the frame.
- Prepare locally during speech. Share only after routing and consent with a persistent indicator. Realtime engines follow beta.
- A task suite of 30 real desktop tasks (English and Arabic) runs against each engine; results are published and drive the recommended model within the ChatGPT plan and the advice for key-based engines.
- The model acts on numbered elements from the element map when available (see screen-understanding).
- Post-action verification (screen change, typed text read back) instead of trusting API results.
- Require scoped authorization and verified outcomes at each step.
- Spend meter and daily cap.

## Capabilities

### New Capabilities
- `agent-planning`: deciding and carrying out multi-step tasks from the screen with a model.

### Modified Capabilities

## Impact

New crate `crates/agent` (engines, loop, action-safety client); uses screen-capture, desktop-input, instant-commands, voice-input; network access to the selected provider.
