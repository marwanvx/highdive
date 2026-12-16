# Proposal

## Why

Requests that need to look at the screen go to a model. On the owner's PC Opensky took 3-6 s per round and paused constantly ("target changed", "you took control"). The loop must be fast, verify its own work, and only stop for real reasons.

## What Changes

- Pluggable engines. Default: the user's ChatGPT subscription through the Codex CLI sign-in (no API key, no extra cost beyond plan limits), with local speech-to-text supplying the text. Optional: OpenAI API, Claude, Gemini (incl. Gemini Live) and any OpenAI-compatible endpoint with the user's key.
- Actions execute as the model streams them; batches of up to 8 actions end with a fresh frame.
- Work starts while the user is still speaking: the engine session opens at voice onset and planning starts on stable partial transcripts, so the model already has the screen and most of the request when speech ends.
- A task suite of 30 real desktop tasks (English and Arabic) runs against each engine; results are published and drive the recommended model within the ChatGPT plan and the advice for key-based engines.
- The model acts on numbered elements from the element map when available (see screen-understanding).
- Post-action verification (screen change, typed text read back) instead of trusting API results.
- Safety that only interrupts for real takeover, irreversible actions or the stop hotkey.
- Spend meter and daily cap.

## Capabilities

### New Capabilities
- `agent-planning`: deciding and carrying out multi-step tasks from the screen with a model.
- `action-safety`: when the assistant pauses, asks, or stops, and how the user takes control.

### Modified Capabilities

## Impact

New crate `crates/agent` (engines, loop, guard); uses screen-capture, desktop-input, instant-commands, voice-input; network access to the selected provider.
