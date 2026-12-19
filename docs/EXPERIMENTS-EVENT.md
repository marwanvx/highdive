# Event-paced verification: offline comparison

Event pacing is **test-only**, not a live capture option. `HIGHDIVE_EXPERIMENT_CAPTURE=event` is rejected before opening a desktop grant. Ordinary Highdive still uses the original verification cadence.

The comparison changes only the wait between unchanged protected observations after input. An ordinary frame-ready notification can wake the wait. It carries no pixels or coordinate target and is **not evidence** that a click succeeded. The actual protected sampling logic requires a producer frame from **after** its protection snapshot. The separate outbound screenshot is freshly captured, never the observation that woke a wait.

## Run without desktop input, grants or a model

With the repository's Rust and system build dependencies already cached:

```sh
cargo test --locked --offline -p highdive-agent --lib verification_pacing -- --nocapture
cargo test --locked --offline -p highdive-desktop --lib capture::event
```

The first command runs both arms through the actual Agent loop with an in-process fake app and fake engine. It prints task time, time to the next correct app commit, rounds and images, unknown outcomes, comparison counts, wake attempts and actual app input. Clocks are simulated. The second command checks a separate PipeWire-style watch receiver without a native compositor: valid PTS, old/future/reset/closed notifications, and the independent capture cursor. Neither command opens a capture session, sends pictures or calls a provider.

## Why it stays offline

On a quiet fake stream, the event arm can avoid repeated checks without changing the task result; on a dense stream, the 20 ms minimum can leave counts unchanged. The stock check cadence returns near the original deadline and Stop/Pause remain bounded. These are mechanism fixtures, not evidence of native time or CPU savings.

The negative control is decisive: a sparse producer offers an initial frame, a one-off redraw, and one later stable frame. Stock polling protects and acquires the redraw and the later sample, so it observes settling. The event arm wakes **at** the redraw, but its next protection snapshot comes after that frame; it starts sampling at the later stable frame and lacks a second one. The same fixture click happened, but the candidate can take the four-second deadline and report unverified where stock verifies. No single-frame shortcut is accepted: changing this to treat an already-arrived unprotected hint as a model frame would weaken protection and freshness.

A stronger native event design needs safe pre-arming with the same before/after protection and a controlled native A/B comparing all observations, ages, unknowns and the next correct app state. Current capture already waits on the fresh producer after its before snapshot; adding a separate readiness wait is not equivalent.
