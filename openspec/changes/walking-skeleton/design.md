# Design

The first vertical slice answers a concrete question: can English speech scroll the **focused** application on an i7-2600 without AVX2? Real GNOME/microphone routing, recorded WAV replay and simulated desktop input prove different parts. [Tasks](tasks.md) links the original measurements and remaining release gates.

## Runtime

Use a native Rust workspace with Tokio; the Linux CLI and Qt bar are separate executables. The daemon accepts same-user commands on a Unix socket in the private runtime directory; a second daemon cannot take the existing lock. Configuration lives at `$XDG_CONFIG_HOME/highdive/config.toml` (default `~/.config/highdive/config.toml`) with validated defaults. Do not persist user content without explicit diagnostic opt-in.

Keep monotonic content-free timings in memory (last 100 requests). Report stages a request actually entered; a direct reflex should not report a fictional model-token or screen-capture time. Core doctor currently checks config, runtime directory and daemon; Linux adds desktop/portal or X11 checks. The release doctor must distinguish optional features intentionally disabled from broken microphone, portal, accessibility, models, GPU and engine.

## Benchmarks and release evidence

- Use bounded voice decoding and paced real speech fixtures for latency on the reference machine. The historical Tiny/GNOME focused-scroll measurements are not a latency bound for every model, desktop or command.
- For ordinary CI, use inline fixtures, model-free recorded finals and simulated navigation with per-stage budgets in `crates/bench/src/budgets.rs`. Compare medians of 20 replay runs. When available, the replay command may transcribe with a real model; it is still an unpaced fake-desktop benchmark.
- Release CI must require verified installed models and pace audio at the mic boundary through live routing, authorization and dispatch. Verify observable effects in the intended window (and no motion in its decoy), under an isolated compositor where possible. Record equivalent hardware evidence for cases it cannot cover. A portal acknowledgement or printed transcript alone is insufficient.
- Build without `target-cpu=native`. QEMU SandyBridge CI starts the release-mode CLI and exercises separate English OCR and Tiny inference fixtures. Keep the **packaged** dependency/inference and incompatible-native-build checks open until a release bundle is tested.

The whole agent, final UI and packaged installer have their own changes. The initial status bar and test fixtures are retained as integration evidence; their age or scope is not a reason to mark later release gates complete.
