# Proposal

## Why

The biggest speed win is not calling a model at all. Opensky's local scroll took 266 ms versus 1.2-3.5 s through a model, and on the owner's link every model round trip costs seconds. A wide set of instant commands in English and Arabic makes everyday use feel immediate.

## What Changes

- No fixed wording: requests are understood by meaning, not by exact phrases. A small local multilingual meaning matcher maps any phrasing ("move the page lower", "نزل شوية", "I can't see the bottom") to a built-in action in milliseconds; anything it is not sure about goes to the AI planner, which understands everything.
- Built-in actions in English and Arabic (MSA + Egyptian): scrolling, tabs, windows, zoom, keys, typing, media, volume, opening apps, URLs, files and folders.
- It learns the user's way of speaking: when the planner resolves a request to a single built-in action, that phrasing is saved locally as a new example, so next time it is instant.
- A fixed list of safe direct system actions (no shell) that the planner can also call as tools.
- App resolution through installed desktop entries, with a browser fallback for websites.
- "Click <name>" by element name is part of screen-understanding and plugs into the same grammar.

## Capabilities

### New Capabilities
- `instant-commands`: recognising common requests and executing them locally without a model.

### Modified Capabilities

## Impact

New crate `crates/commands`; uses `desktop-input`; exposes tools to `agent-planning`.
