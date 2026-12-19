# Proposal

## Why

The agent is the brain for every request, but a few controls must work instantly, offline and even when the agent is busy or unreachable: stopping above all. Opensky's local scroll took 266 ms versus 1.2-3.5 s through a model.

## What Changes

- A tiny deterministic set of whole-utterance reflexes in English: stop, cancel and pause; optionally scroll up/down, volume up/down/mute and play/pause.
- Stop is also a button, Escape pressed twice and the start shortcut pressed again, all through the independent supervisor.
- Reflexes call the same tools as the agent through the same action-safety executor.
- Everything else, including "open youtube" and "click send", goes to the agent. There is no general local meaning matcher or learned phrase set; the matcher recognizes only explicitly listed aliases.
- The walking-skeleton "scroll down" path is the first reflex.

## Capabilities

### New Capabilities
- `reflexes`: instant, offline execution of a few fixed controls.

### Modified Capabilities

## Impact

`crates/core/src/commands.rs` owns the grammar. `crates/cli/src/router.rs` handles spoken reflexes and routes other requests to the daemon; `crates/cli/src/commands.rs` sends authorized scroll/volume/media operations. Non-speech stop controls reach the independent daemon supervisor. Their end-to-end timing and the reference-machine scroll budget are still [open checks](tasks.md).
