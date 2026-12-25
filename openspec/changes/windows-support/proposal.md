## Why

Highdive runs only on Linux. Most desktop users are on Windows, and about two thirds of the code (policy, engines, tools, voice, interface) does not depend on the system.

## What Changes

- A Windows desktop backend: see the focused window, list and use its controls, click, type, scroll, switch windows and open things, behind the traits Linux already uses.
- The approval policy learns Windows' own dangers: its terminals, Win+R and Win+X, program files, and protected paths under every spelling Windows accepts.
- Double Escape, the Stop button and taking the mouse back stop a task.
- Highdive says so and hands over where Windows does not let it act: administrator windows, permission prompts, the lock screen, and windows that hide from capture.
- The bar, Settings, voice, stored keys and media controls work on Windows.
- A portable x86-64 zip built by CI, and Windows tests on every code change.
- Until someone runs it on a real Windows 11 PC it is published as **untested preview**, not as supported.

Not included: a signed installer, updates, the Microsoft Store, ARM64, control of administrator windows, and a second interface toolkit.

## Capabilities

### New Capabilities

### Modified Capabilities

- `desktop-control`: Windows joins the supported sessions; masking and typing are stated for it; unreadable windows, unconfirmed input and unresponsive apps get requirements.
- `action-safety`: Windows run shortcuts, terminals, program files and protected paths; input the system blocks; takeover and stop on Windows.
- `assistant-ui`: the bar on Windows.
- `runtime`: per-user files, keys and child processes on Windows.
- `voice`: spoken replies with the voices Windows has.

## Impact

- `crates/desktop` and `crates/agent` gain a `windows/` folder beside `linux/`. Types both need move out of `linux/` first, with no change in behaviour.
- `crates/core`: control channel, key store, config paths, appearance and risk rules. `crates/voice`, `crates/ui`, `crates/cli`: small platform parts.
- One direct dependency, Microsoft's `windows` crate, already in the lock file through `cpal`.
- CI uses `windows-2025` machines, which count against the private repository's monthly minutes.
