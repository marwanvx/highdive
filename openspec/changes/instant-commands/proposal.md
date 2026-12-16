# Proposal

## Why

The biggest speed win is not calling a model at all. Opensky's local scroll took 266 ms versus 1.2-3.5 s through a model, and on the owner's link every model round trip costs seconds. A wide set of instant commands in English and Arabic makes everyday use feel immediate.

## What Changes

- Deterministic grammar plus an evaluated semantic route for reversible paraphrases. Ask for clarification when uncertain.
- Built-in actions in English and Arabic (MSA + Egyptian): scrolling, tabs, windows, zoom, keys, typing, media, volume, opening apps, URLs, files and folders.
- Opt-in, deletable aliases approved individually for one app and action. All routes require action-safety.
- A fixed list of safe direct system actions (no shell) that the planner can also call as tools.
- App resolution through installed desktop entries, with a browser fallback for websites.
- "Click <name>" by element name is part of screen-understanding and plugs into the same grammar.

## Capabilities

### New Capabilities
- `instant-commands`: recognising common requests and executing them locally without a remote planner.

### Modified Capabilities

## Impact

New crate `crates/commands`; uses `desktop-input`; exposes tools to `agent-planning`.
