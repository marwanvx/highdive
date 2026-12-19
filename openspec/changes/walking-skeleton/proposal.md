# Proposal

## Why

Test the risky integration before growing separate layers: speak an English scroll request, recognize it on an i7-2600, route it to the focused GNOME window and observe real movement. Time from the end of speech, not from a convenient later stage.

## What changes

- Build the Rust workspace, single-instance daemon, validated config, local control socket and doctor; deliver microphone → speech gate → Moonshine English → focused scroll, with a non-focus-stealing status bar.
- Record per-request timing and provide an isolated replay benchmark. Publish the kind of input used: recorded finals, real-model WAV replay or live voice. Simulated actions are not evidence of real desktop movement.
- Add Ubuntu budget checks and a Windows compile check. Keep stricter release gates for paced real-model voice, verified foreground/decoy effects, complete doctor probes and no-AVX2 packaged inference.

## Capabilities and impact

`agent-runtime` defines lifecycle, config, health and local control. `performance-benchmarks` defines timings and reproducible acceptance. The historical slice and ordinary CI are implemented; [tasks 5.1–5.4](tasks.md#5-release-evidence) list the evidence still needed to release. The [architecture](../../../docs/ARCHITECTURE.md) and [compatibility matrix](../../../docs/COMPATIBILITY.md) distinguish supported use from test fixtures.
