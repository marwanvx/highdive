# Proposal

## Why

Building layer by layer (runtime, then capture, then voice, then UI) hides integration problems until late. A thin end-to-end slice first — say "scroll down", the page scrolls on GNOME Wayland in under 400 ms — proves the hardest path on the owner's i7-2600 in week one, and every later milestone widens a path that already works. A measurement harness from day one keeps "fast" honest: users asked clones for real benchmarks (freefall #72, #818) and none publish one.

## What Changes

- Rust workspace with a single-instance daemon, validated config, local control socket and `doctor` covering mic, portal, accessibility, models, GPU and engine.
- Thin slice: microphone → voice gate → Moonshine English → one instant command ("scroll down") → GNOME portal scroll, plus a minimal status bar.
- Per-request timeline (every stage timed) and `highdive bench` that replays recorded audio and screens through the real pipeline and reports latency and accuracy.
- Ubuntu CI budgets plus release tests with real models, paced voice, desktop effects and native inference on SandyBridge. Windows build only.

## Capabilities

### New Capabilities
- `agent-runtime`: process lifecycle, configuration, health checks and local control interface.
- `performance-benchmarks`: measuring and reporting the assistant's speed and accuracy reproducibly.

### Modified Capabilities

## Impact

New repository layout (`crates/core`, `crates/cli`, `crates/bench`), thin first versions of `crates/desktop` and `crates/voice` that later changes extend.
