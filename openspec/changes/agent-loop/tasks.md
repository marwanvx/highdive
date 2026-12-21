# Agent loop tasks

A checked row is evidence for the test named, not a claim about every provider or desktop. Links to earlier runs identify what was actually exercised; open rows distinguish missing work from missing evidence. Source paths below are under `crates/agent/src/` unless qualified.

## 1. Engines and sharing

- [x] 1.1 Define turn-based engines and fixed tool schemas. `tools/tests.rs` validates a call per catalogue entry; `engine/tests.rs` rejects inherited, unknown and command calls.
- [x] 1.2 Connect to the signed-in Codex app-server only with consent; disable inherited tools and reuse the restricted thread. `crates/core/src/engine/codex/tests.rs` checks the registration and transcript; the fixed catalogue exposes no shell, MCP, web or file-write tools.
- [x] 1.2b Run one consented **live Codex, fake desktop** image task. [PR #40](https://github.com/marwanvx/highdive/pull/40) records a denied Send and a terminal `done`; this did not operate a real user's desktop.
- [ ] 1.2a Obtain a Highdive client ID and implement standalone Sign in with ChatGPT/Responses. The Codex adapter isn't this route. Verify per-host identity, separate credentials, denied consent and revocation.
- [x] 1.3 Implement OpenAI API, Claude, Gemini and OpenAI-compatible adapters. Recorded responses in `engine/keyed/tests.rs` exercise streaming arguments, replayed context, frame handling, truncation and usage. No live-key result is claimed.
- [ ] 1.3a Complete speed tiers across engines. Codex changes reasoning effort and a single-model compatible endpoint hides the control (`crates/core/src/config.rs`); demonstrate distinct lighter/stronger model selection for Codex and a key-based engine.
- [x] 1.4 Inspect outbound request shapes. `crates/core/tests/egress.rs` checks allowed network call sites; the router tests exclude partials/reflexes and `engine/keyed/tests.rs` checks no premature POST, allowed fields, exact frame bytes and provider retention documentation. These are source/recording checks, not packet captures of live providers.
- [ ] 1.4a Verify filtering **after** consent for all shared content, retention disclosure before enabling each provider, and a continuously visible, fail-closed indicator. Settings already exposes the provider and sharing state; daemon and keyed-engine tests exercise consent withdrawal. These don't establish coverage throughout remote work.
- [x] 1.5 Run the scripted 30-task English harness under Xvfb with a fake engine ([PR #43](https://github.com/marwanvx/highdive/pull/43)). `suite/tests.rs` also checks the English report rows. This validates the harness, not model success or speed.
- [ ] 1.6 On the owner's machine, publish comparative results for eligible ChatGPT models and available key-based engines, flag missing keys, and select the default from those results. No such comparison is recorded; current config defaults to Faster.

## 2. Desktop tools

- [x] 2.1 Implement screen, pointer, keyboard and scroll tools with executor checks and frame-relative coordinates. `run/tests.rs` exercises a fake desktop; [PR #37](https://github.com/marwanvx/highdive/pull/37) records actual click/type in an isolated Xvfb GTK window, not a physical desktop.
- [x] 2.2 Resolve apps only from desktop entries; open a validated URL, file or folder without a shell. `open/tests.rs` covers desktop fixtures, missing apps and rejected addresses; `run/tests.rs` covers classification of code/installer targets. The `find_app` observation checks exact desktop names and IDs without launching. Generic browser requests resolve the desktop HTTPS handler. The `generic_browser` tests in `run/tests.rs` exercise existing, ambiguous and closed default browsers without accessing personal tabs. A live research-to-PDF workflow remains unverified.
- [ ] 2.3 Verify window focus, volume, media and change waits on the owner's GNOME session as well as in fixtures. Mock D-Bus, extension, window-handle/focus and fake-desktop wait checks exist; the [owner smoke](https://github.com/marwanvx/highdive/pull/35) only read volume with no player present. The [GNOME Save run](../../../docs/GNOME-SAVE.md) verified editor focus, a delegated chooser and return to the editor through the live bridge and portal. Managed X11 focus, media/volume commands and live change waits remain unverified.
- [ ] 2.4 Finish the clipboard privacy evidence. `clipboard.rs` filters advertised sensitivity before text retrieval; `run/tests.rs` verifies default approval on read, ordinary writes without approval, and refusal of sensitive writes. Verify refusal on supported real backends and that no clipboard content reaches persisted records. Explicit clipboard writes replace the contents; they are not temporary typing.
- [x] 2.5 Read an accessibility value and use it for eligible typing read-back. Mock AT-SPI tests plus the [GTK/Xvfb run](https://github.com/marwanvx/highdive/pull/37) verify the value. Portal support shares the interface; this run did not exercise a live portal.
- [x] 2.5a Use cropped English OCR when no accessibility value is available. `ocr.rs` and `run/tests.rs` cover fallback; [PR #41](https://github.com/marwanvx/highdive/pull/41) records isolated Xvfb image-only read-back.
- [x] 2.6 Add non-input annotation and bounded subtitle styling. `run/tests.rs` checks rejected stale targets, bounds/contrast, effect type and saved valid style; `crates/agent/tests/ui.rs` checks the visible overlay is masked in an Xvfb capture.
- [x] 2.7 Enforce teach-me at the executor, not by hiding tools. `crates/core/src/action/tests.rs` and agent `run/tests.rs` deny input/open effects while permitting observation, display and separately gated clipboard reads.
- [ ] 2.8 Finish pointer-speed coverage. [PR #44](https://github.com/marwanvx/highdive/pull/44) measured instant vs. animated travel under Xvfb with the same result. The first move without a known prior position and the final drag segment can still jump; verify the setting across those paths too.

## 3. Loop

- [x] 3.1 Dispatch each complete streamed call without waiting for later calls. Fake/recorded-engine tests in `stream/` and `engine/keyed/tests.rs` witness execution before a later call arrives.
- [x] 3.2 Bound streamed batches at eight; return a fresh batch observation and support `ask_user`, `done` and the shared default 40-action limit with room for a terminal reply. `agent/tests.rs` covers the batch cut, terminal calls and a subsequent request after the pause. Codex supplies one tool callback at a time.
- [ ] 3.2a Complete change-gated delivery and elapsed stamps for **all** frames/tool results. `run.rs::wait` and its quiet/change tests already suppress unchanged wait images and measure elapsed time (default 1.5 s, capped at 3 s). Codex now skips byte-identical explicit screenshot attachments after a fresh same-window capture. Keyed engines discard previous pictures and still need the attachment. Previous-frame timing and the specified 5 s early-return case remain open.
- [x] 3.3 Verify post-action changes and detect dropped characters. `run/tests.rs` verifies eligible single-line field read-back and the reported mismatch. Password/card fields are handed back; a visual change is not proof of the exact text.

- [ ] 3.4 Verify multi-step recovery on GNOME Wayland with a configured provider. Source tests cover changed window identity, an obstructed element click, unconfirmed launch, unrelated success after failure, scoped delayed readback and matching action budgets. The local loopback smoke test covers false completion and Stop on Xvfb. The `recovery_` tests in `agent/tests.rs`, `codex/tests.rs`, `stream/tests.rs` and `run/tests.rs` cover late and ambiguous windows, duplicate launch suppression, safe candidate handles, a changed target mid-batch, one capture per explicit screenshot, replacement windows and Stop on a stalled inventory. A private GNOME Shell 50 Wayland check verified Settings cold launch, reuse, opening Text Editor and returning focus through the bridge. See [coverage](../../../docs/COMPATIBILITY.md#isolated-gnome-launch-check). Tests also cover a late window during wait, stale Enter, denied capture, encoding failure, and a lost then restored focus. Scripted 29-, 10- and 16-tool catalogues test registration and dispatch. Isolated tests cover capability lookup, missing-app recovery, delayed redraws, denied document creation, existing files and symlinks. The optional document_pdf_round_trip test checks repeated table headings and all 90 rows in an isolated XDG destination. Isolated tests cover targeted accessibility reads, explicit OCR, partial results and heading pagination. Live model comparison, Save dialog ownership and the real browser-to-PDF workflow remain open.

## 4. Policy integration

- [ ] 4.1 Verify the full streamed-policy scenarios: untrusted content, trusted confirmation, UI loss and takeover, with no subsequent effect in a blocked batch. `stream.rs` and `agent/tests.rs` already cover failure/cancellation and batch bounds; component checks do not establish the full scenario set.

## 5. Spend

- [x] 5.1 Account for priced usage and deny new paid rounds at the daily cap without disabling local reflexes. `spend/tests.rs` covers price calculation, rollover and settled usage shared between processes. This is admission against known charges, not a reservation for in-flight work.

## 5b. End-to-end routing

- [x] 5b.1 Route CLI `ask` through the daemon to the configured engine; relay tool calls, approval/denial, user answers, results and startup errors. `serve/tests.rs` uses a daemon socket and fake engine; [PR #37](https://github.com/marwanvx/highdive/pull/37) records the integrated run.
- [x] 5b.2 Route non-reflex voice finals to the task path and show progress/questions/results on the bar. The CLI router, daemon and bar fixtures cover their respective parts; spoken approval via push-to-talk is a separate [action-safety task](../action-safety/tasks.md).
- [x] 5b.3 Run the fake engine through the real daemon into a GTK window, click and type, then confirm the AT-SPI value. See `crates/agent/tests/live.rs` and the isolated [Xvfb run](https://github.com/marwanvx/highdive/pull/37).

## 6. After beta

- [ ] 6.1 Implement separately consented BYOK live audio/image sessions (OpenAI Realtime and Gemini Live). With recordings, verify early tool calls, reconnect reauthorization, no media before consent, stop within 200 ms and audio billing. Turn-based streaming does not satisfy this task.
