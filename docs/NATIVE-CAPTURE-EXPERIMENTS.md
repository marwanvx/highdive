# Native capture experiments

These are opt-in diagnostics, not faster settings or a change to Highdive's default. Compare one variable at a time on a disposable native GNOME/Wayland session. Close personal windows. Use a synthetic local window with a small repeating animation and keep its size, position, display settings and load fixed. Do not start Highdive's daemon, microphone or an AI provider for these commands.

## Monitor packing: Latest versus Demand

Build before timing, with the repository's Rust and system dependencies already installed:

```sh
cargo build --locked --offline --release -p highdive-cli
HIGHDIVE_EXPERIMENT_CAPTURE=latest target/release/highdive debug capture-source 30
HIGHDIVE_EXPERIMENT_CAPTURE=demand target/release/highdive debug capture-source 30
```

Use the same disposable monitor in both ScreenCast dialogs. The grant is temporary and capture-only; neither arm requests keyboard or pointer access, reads or saves a restore token, shows/saves pixels or uses a provider. Cancel the chooser if the source is wrong. Repeat in reverse order. Also try a separate static-after-idle case and keep timeout, closed-grant and incomplete results in the record. Use the actual binary location if `CARGO_TARGET_DIR` is set.

The reader schedules samples 50 ms apart after the first accepted frame. Both arms require a fresh PTS at or after each request and newer than the previous accepted sample. Demand dequeues and returns buffers during idle gaps without making an owned pixel copy. Compare requested/accepted samples, p95 request wait and PTS age, process CPU, and producer counts, including skipped, copied, invalid and late-discarded content. Keep failures; don't substitute the p95 of a good subset. The timed sampling window is at most 12 seconds; the user still controls when to accept or cancel the chooser. Copy bytes are raw owned payload, not memory bandwidth, process memory, or model upload. The independently negotiated monitor sessions can choose different memory types; use the strict diagnostic below before attributing a difference to transport.

### Decision: keep Latest for ordinary use

Three paired GNOME/Wayland monitor runs at 1920×1080 accepted all 30 requests in each arm, with no import errors. Demand copied 48–55% fewer bytes into owned buffers and used 43–45% less capture-process CPU time. In absolute terms it saved 59–65 ms over roughly 1.5 seconds, about half a percentage point of aggregate CPU time normalized across eight logical CPUs. Total elapsed time was nearly unchanged, while p95 request wait rose by 1.7–19.9 ms. This is one machine's capture-only result, not a measure of compositor CPU use or whole-task completion. Latest remains the ordinary runtime; Demand is available only through this probe.

## An explicitly selected window

```sh
HIGHDIVE_EXPERIMENT_CAPTURE=window target/release/highdive debug capture-source 30
```

Select the disposable fixture window. This requires exactly one portal response explicitly identified as a WINDOW source. Unsupported, ambiguous or refused grants do not fall back to sharing a monitor. This is a comparison of capture sources only, not support for controlling a selected window. Do not interpret fewer window bytes as a speedup for a task that needs cross-app context.

## Other comparisons and scope

- [Strict SHM versus linear DMA-BUF](NATIVE-CAPTURE-TRANSPORT.md) checks actual negotiated buffer kinds. Linear DMA is **CPU import**, not GPU rendering or masking.
- [Event pacing](EXPERIMENTS-EVENT.md) is offline-only. An observed synthetic regression kept it out of runtime. The selector rejects `event`, unknown and combined values.
- The capture-only probes do not test protected scene masks, end-to-end input, Stop latency, app postconditions, network transport or subsequent model decisions. Native task-level A/B still needs an isolated fixture and an in-process scripted provider. Running ordinary `highdive ask` on your desktop is not that offline test.
- Unset `HIGHDIVE_EXPERIMENT_CAPTURE` for ordinary use. The `demand` and `window` selections are limited to `debug capture-source`. No input grant or config migration is needed for these commands.
