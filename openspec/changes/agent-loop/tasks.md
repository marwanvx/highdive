# Tasks

## 1. Engines

- [x] 1.1 Define turn-based engines and the tool registry with fixed schemas. Reject inherited shell, MCP, free-form command and unknown calls in fake-engine tests
- [x] 1.2 Implement the Codex app-server route (consent, warm thread, shell/MCP/file-write/web disabled, only catalogue tools); verify a test that a thread cannot run a shell command
- [x] 1.2b Consented live smoke on the owner's Codex: one image turn with a catalogue tool call (`live_codex_denies_send`, fake desktop, Send denied, turn ends with `done`)
- [ ] 1.2a Later, owner step: request a client ID for Sign in with ChatGPT; then implement Responses plan access for users without Codex (per-host identity, denied consent, revocation, isolated credentials)
- [x] 1.3 Implement key-based engines (OpenAI API, Claude, Gemini, OpenAI-compatible); verify recorded-response tests for each. `engine::keyed` (see ARCHITECTURE, Key-based engines): recorded streams per provider check chunk order, argument pieces, usage, the replayed conversation, one frame kept, truncated streams and a first action that runs before the second call arrives. Not run live: no keys on this machine, so the `parametersJsonSchema` and Gemini nested-frame shapes follow the docs only

## 1b. Sharing and engine choice

- [ ] 1.3a Add the speed tier (faster or smarter) per engine (Codex is done: `speed` sets `turn/start` effort low or high, tested by transcript, and `tiers("compatible")` is empty so the page hides the setting; the key-based engines exist but have no tier yet); verify the Codex and a key-based fake engine select different models and a single-model endpoint hides the setting
- [x] 1.4 Inspect outbound payloads for all adapters: zero upload during speech and for reflexes, nothing before the request is final and consented, only the frames the desktop produced. Done as tests, no new runtime code. `crates/core/tests/egress.rs` scans every crate for network code (only the model download and `engine/keyed/http.rs` may have any; a check proves it flags a planted connection); the keyed engine tests record every request: before a request nothing is sent, a reached cap sends zero bytes, the first request holds only the allowed fields and no frame or local state, each image sent equals the desktop frame, and docs/PRIVACY.md has a row per provider while OpenAI requests carry `store: false`; the router test shows partials and reflexes never ask the agent
- [ ] 1.4a Redaction after consent, indicator lifetime and per-provider disclosure shown before enabling (needs the consent wizard and the sharing indicator, which do not exist yet)
- [x] 1.5 Build the 30-task suite (EN + AR) with scripted success checks in `highdive bench --tasks`; verify it runs against the fake engine. See ARCHITECTURE, Task suite. The fake engine passes all 30 English tasks under Xvfb; Arabic tasks that type text are skipped where the X server does not load the `ara` layout (this machine's Xvfb does not), so the Arabic typing path is unverified here
- [ ] 1.6 Run the suite against the ChatGPT models (and key-based engines when keys exist) on the owner's machine; verify results are recorded and the default ChatGPT model is set from them

## 2. Tools

- [x] 2.1 See, pointer, keyboard and scroll tools on the executor (normalised coordinates, fresh frame, zoom); verify each against the fake desktop and one real click and type through the live path
- [x] 2.2 Open tools: app resolution from desktop entries with website fallback, URL, file and folder; verify a .desktop fixture, "youtube" opening a URL and that no tool accepts free-form shell input. `open_app` matches name, id, other-language names and keywords over the XDG data dirs (59 entries in 5 ms here); `open_url` takes any `scheme:` address without spaces; each launch is an `Effect::Open` of the resolved target, Reversible for apps, folders, plain files and http, https and mailto (no prompt), Irreversible (the prompt shows the real target) for other URL schemes and for files that can run code (`Open::Program`: executable bit, script or installer extension, `.desktop`, AppImage, `#!` line). Started with `gio launch` or `xdg-open`, one fixed argument, no shell; a test starts a no-op entry through gio. Not run against the owner's browser
- [x] 2.3 Window switch, volume and media (MPRIS/PipeWire), wait for change; verify on the owner's GNOME session (manual, recorded) and with a mocked D-Bus in CI. `switch_window` picks by app or title among windows (GNOME extension `Windows`/`Activate`, X11 `_NET_CLIENT_LIST_STACKING` and `_NET_ACTIVE_WINDOW`) and tells the model app names only; `volume` and `media` are `Effect::Control` (reversible, no prompt) run through `wpctl` and MPRIS; `wait_for_change` returns a stamped frame only when the region moved. CI: mocked MPRIS player and mocked Shell extension on p2p D-Bus, `gjs` test of the extension logic, fake desktop. Live on this GNOME session, read-only (`live_state_is_readable`): wpctl reported `volume 79%`, no MPRIS player running; nothing was changed. Not run live: the Shell `Activate`, X11 activation under a window manager and a real media command, because they change what the owner sees or hears
- [ ] 2.4 Clipboard read and write with the privacy rules; verify sensitive entries are refused, nothing is persisted and sensitive text never uses the clipboard
- [x] 2.5 `read_text` with the accessibility value, also used for typing read-back on the live X11 and portal desktops; verify on a test field (mock AT-SPI bus, and a live GTK entry under Xvfb)
- [x] 2.5a `read_text` cropped-region OCR fallback with optional Tesseract, verified on English and Arabic image-only fields under Xvfb
- [x] 2.6 Add `annotate` and `set_subtitle_style` on the executor as non-input, reversible effects; verify no input event is sent, a stale id is rejected, out-of-bounds or low-contrast styles are rejected and the drawing is absent from the next model frame. Both are `Effect::Display` (`Display::Annotate`, `Display::Subtitles`), tested on the fake desktop: no input event or approval, stale ids and outside points refused, a stopped task refused, unreadable or out-of-range styles refused with nothing written, a style change kept in config.toml. "Absent from the next frame" is proved where the pixels are: `Gnome::scene` masks the extension's `Overlays` rectangle, `X11Desktop` blanks every "Highdive ..." window, and the Xvfb test reads the screen with the overlay up, blanks it and finds nothing left (the fake desktop never draws, so its screenshot test only shows the frame is unchanged)
- [x] 2.7 Add teach-me mode; verify a test where `click`, `type_text` and `open_url` are refused while it is on. `Executor::teach_me` denies every effect but `Observe` and `Display` (core test over every source and effect kind, including approval-needing and hand-back ones); `teach_me` in config.toml is read before each request; the `run` test refuses ten tools with no input event, no open and no approval. The catalogue is not narrowed per mode: the executor is the guard
- [x] 2.8 Add the pointer speed setting; verify slow glides for the configured time and instant does not, with identical verification results. `pointer_speed` (instant 0, fast 200 ms, normal 600 ms, slow 1.5 s) read before each task; `Tools::glide_to` sends an eased line of executor-gated moves before the move onto the target. Fake-desktop tests (time, steps, stop and teach-me refuse it) and an Xvfb test with the server's own pointer position (600 ms: at least 12 distinct points, 0.55 to 1.5 s; instant: one jump) with the same tool result. Not done: the first move after the daemon starts jumps (no cursor read), a drag still jumps to its end

## 3. Loop

- [x] 3.1 Implement streamed tool-call parsing and policy dispatch; verify the fake engine test shows action 1 starting before action 3 arrives
- [x] 3.2 Implement batches ≤8 ending with a fresh frame, `ask_user`, `done` and the round limit (default 40); verify tests for batch cut and "Paused after 40 steps"
- [ ] 3.2a Add change-gated frames, elapsed-time stamps and `wait_for_change` timing to the turn-based loop; verify an unchanged window returns no image, a changing one returns a stamped frame and a 5 s wait returns early on change
- [x] 3.3 Implement post-action verification and typing read-back; verify a test where dropped characters are detected and never reported as success

## 4. Policy integration

- [ ] 4.1 Run the hostile-page, confirmation, UI loss and takeover suite through streamed tools and verify a blocked step cancels its batch

## 5. Spend

- [x] 5.1 Implement price table, usage accounting and daily cap; verify tests that requests stop at the cap and reflexes still run

## 5b. Ask end to end

- [x] 5b.1 `highdive ask` and a daemon task protocol: tool calls, terminal approvals, `ask_user` answers and the result, on the configured engine (Codex, consent required); verify a fake engine through the daemon socket (calls, approval yes and no, failed start)
- [x] 5b.2 Voice finals that are not reflexes go to the same path, and the bar shows the status line (action, done, question)
- [x] 5b.3 Live run under Xvfb: a scripted engine clicks and types into a GTK window through the daemon, with AT-SPI read-back

## 6. After beta

- [ ] 6.1 Add live mode on OpenAI Realtime (audio and images) and Gemini Live (audio and video frames) with the user's own key. Verify with recorded sessions: first tool call before end of speech, reconnect rechecks scope and consent, zero audio or frames before consent, stop ends the stream within 200 ms, spend counts audio
