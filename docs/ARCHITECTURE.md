# Architecture

On Linux, `highdive-ui` runs the Qt Quick status bar in its own process.
The `highdive-cli` package builds the `highdive` executable. Four library crates reserve
space for the daemon (`highdive-core`), desktop integration (`highdive-desktop`),
speech processing (`highdive-voice`), and benchmarks (`highdive-bench`). `highdive-agent` holds
the fixed tool catalogue (JSON schemas, validated calls), the turn-based engine trait and the
tools that run through the action-safety executor. Pointer and scroll tools take pixels of the last
screenshot; the backend maps them with the per-stream transform and refuses a point whose frame is
stale. Every effect (including `Observe` for screenshots) gets its own executor, and the desktop
supplies what each input lands on (`Context`: element role and name, window, dialog text). See [Action approvals](SAFETY.md) for the full policy.
The daemon loads `approvals` for each task. A risky effect uses the same bound preview in both
modes. Full access emits a `risky` task event and allows time for Stop before rechecking focus.
Password and card fields are handed back. `stream::run_turn` runs each call as soon as its argument object closes
(or the model starts the next call), in the order written, while the engine is still sending; one
failed or refused call skips the rest of the turn, and a dropped connection never runs a half-written
call. `elements` lists the focused window's controls by number; `click`, `move`, `scroll` and `type_text` accept that number instead of a point and re-read the map first, so an id from before a change is refused until the model lists the elements (or takes a numbered screenshot) again. The element's role and name from the accessibility tree go to the executor as the input's `Context`, so a "Send" or "إرسال" button asks for confirmation and a password or card field is handed back. `open_app`, `open_url`, `open_file` and `open_folder` resolve the model's words first (installed desktop entries by name, id, other-language name or keyword; a lone word with no app becomes `https://word.com`; URLs need a scheme and no spaces; files must exist and be absolute), then the executor classifies the resolved `Effect::Open`: ordinary handlers run directly, local file URLs use file classification, and code or installer targets require approval by default. Only that authorization starts `gio launch` or `xdg-open` with one argument. `switch_window` takes an app or title, picks the most recently used match among the windows the Shell extension (or X11 window manager) lists, and returns app names only when nothing matches. `volume` and `media` resolve to `Effect::Control` and run `wpctl` or an MPRIS call with fixed arguments; the answer is read back (level, mute, play state). `wait_for_change` polls the window every 100 ms, compares the region (at least one pixel in a thousand moved) and sends a frame only when it changed, stamped with seconds waited and seconds into the task. Run the real-input check with
`xvfb-run -a env XDG_SESSION_TYPE=x11 HIGHDIVE_TEST_XVFB=1 cargo test -p highdive-agent --test x11 -- --ignored` (the tests take turns on the one pointer).

## Dependencies

| Dependency | Version | Why | Alternative |
|---|---|---|---|
| xclip | 0.13 | X11 clipboard text and target formats | native X11 selection owner |
| wl-clipboard | 2.2.1 | Wayland clipboard text and MIME types | native Wayland data device |
| highdive-core (workspace) | 0.1.0 | Require a single-use authorization at the desktop boundary | Separate safety crate |
| Rust standard library | 1.100.1 | CLI arguments, scoped decoder thread and bounded audio queue | clap if the CLI grows |
| tokio | 1.54.2 | Linux daemon loop, signals, bounded focus queries, the `codex app-server` child process and app/URL launches | async-std |
| tempfile | 3.27.0 | Atomically publish settings, private portal tokens and the daily spend totals, and isolate config and runtime paths with automatic cleanup | std::env::temp_dir with manual cleanup |
| serde | 1.0.230 | Derive typed config defaults and serialization | Manual table conversion |
| toml | 1.2.3 | Read the settings file and write its first version | toml_edit |
| toml_edit | 0.25.21 | Change settings in place: the user's comments, order and spacing in config.toml survive a save (already in the lock through proc-macro-crate) | toml (rewrites the whole file, drops comments) |
| rustix | 1.1.6 | Peer UID checks and monotonic EIS timestamps | nix |
| x11rb | 0.14.0 | Local X11 MIT-SHM frame capture, the work area (panel and dock excluded) for the status bar, XTEST input, RandR monitors, XKB layout group and focus, stacking and shape reads for the frame filter, XInput2 raw key events for the double Escape stop | libX11 with Xext and Xtst |
| xkbcommon-dl | 0.4.2 | Load libxkbcommon at run time to turn text and shortcut characters into keys, modifiers, layout groups and dead-key sequences for any keymap | xkbcommon (needs dev headers to build) |
| png | 0.18.1 | Encode model frames as PNG for Codex's image input, fast deflate | image (many codecs we do not need) |
| serde_json | 1.0.157 | Decode JSON control requests | json crate |
| ashpd | 0.14.3 | RemoteDesktop grants, combined ScreenCast and EIS connection | Direct zbus calls |
| reis | 0.7.1 | Rust EIS sender and device lifecycle | libei via FFI |
| futures-util | 0.3.34 | Poll the reis event stream; run the AT-SPI element queries concurrently under one deadline | Manual Stream polling |
| pipewire | 0.10.1 | Read raw ScreenCast buffers and SPA timestamps | GStreamer pipewiresrc |
| libc | 0.2.191 | Monotonic time, DMA-BUF mapping and CPU synchronization | rustix |
| PipeWire (Linux) | 1.6.2 locally, ≥0.3.65 | Portal video transport | GStreamer |
| libclang (build) | 21 locally | Generate SPA and PipeWire bindings | Pre-generated bindings |
| Xvfb + libX11 (manual test) | 21.1.22 + 1.8.13 | Read a throwaway colour window without a desktop grant | Headless compositor |
| zbus | 6.6.0 | Check AT-SPI terminal focus without reading text; walk AT-SPI for the element map; call the Shell extension and MPRIS players (the `atspi` crate pins zbus 5 on async-io, a second D-Bus stack); keep API keys in the desktop's Secret Service (`core/src/secret.rs`, the plain session algorithm, about 100 lines) | atspi 0.30; oo7 or secret-service for the keyring (each brings its own crypto and async stacks to encrypt a hop that stays on the user's own session bus) |
| Node.js (manual test only) | 24.21.0 | Read Chrome scroll offsets through DevTools with built-in WebSocket | Playwright |
| PyGObject + GTK (manual test only) | 3.56.2 + 4.22.4 | Observe Wayland wheel events and actual page movement | Manual browser check |
| cpal | 0.18.2 | Capture default microphone audio | PipeWire directly |
| earshot | 2.0.0 | Detect speech boundaries on 16 kHz frames | WebRTC VAD |
| hound | 3.5.1 | Read PCM WAV fixtures | wav_io |
| ureq | 3.6.0 | Blocking HTTPS download of model files with Range resume (no gzip, so offsets stay byte-exact); the key-based engines' streamed requests (read on a blocking thread, no second HTTP stack) | reqwest, curl subprocess |
| rustls | 0.23.49 | TLS for ureq with the ring provider, avoiding aws-lc-rs and its C++ build | native-tls, aws-lc-rs |
| sha2 | 0.11.3 | Check each downloaded model file against its pinned SHA-256 | Hand-written hash |
| libloading | 0.9.1 | Resolve the local Moonshine C ABI on demand | Link at build time |
| Tesseract (optional Linux executable) | 5.5.0 tested | Local English and Arabic OCR via stdin, one CPU thread | ocrs is Latin-only. PaddleOCR would need another inference runtime and model conversion. |
| Piper (piper-tts) | 1.9.2, CPU ONNX Runtime 1.32.0 | Local English and Arabic synthesis in a cancellable child process | eSpeak NG alone |
| aplay (alsa-utils) | 1.2.15.2 | Stream raw mono PCM from Piper without a temporary file | PipeWire pw-play |
| Moonshine Voice | 0.1.6 (ABI 30000) | Local streaming English and Arabic transcription | whisper.cpp |
| whisper.cpp (optional) | 1.8.2 | Local whisper-cli using libwhisper, in-memory WAV pipe | Moonshine streaming |
| Qt Quick / QML | 6.10.2 locally | Render the Linux bar and shape multilingual text | Slint |
| cxx-qt | 0.10.0 | Expose Rust signals and queue updates on the GUI thread | Handwritten QObject |
| cxx-qt-build | 0.10.0 | Compile the bridge and embed the QML module | CMake |
| cxx-qt-lib | 0.10.0 | Start the GUI application and QML engine | Custom C++ entry point |
| cxx | 1.0.206 | Rust/C++ types used by the generated bridge | Manual C ABI |

## Daemon settings

`highdive daemon` creates `$XDG_CONFIG_HOME/highdive/config.toml` on first use
(fallback `$HOME/.config/highdive/config.toml`). Missing keys use these defaults.

```toml
language = "auto" # en, ar or auto
voice_model = "medium" # tiny, small, medium or whisper
spoken_replies = true # false keeps replies on screen only
voice_activation = "hands-free" # or push-to-talk
talk_hotkey = "Super+Alt+Space" # non-empty, push-to-talk only
type_hotkey = "Ctrl+Alt+Return" # non-empty: opens the text box from idle; also `highdive type`
engine = "codex" # non-empty
codex_consent = false # true lets highdive drive your signed-in Codex; nothing goes to it before
provider_consent = false # true lets highdive send requests to the key-based engine in `engine`; nothing goes out before
model = "" # key-based engines: the provider's model id; empty uses highdive's default
base_url = "" # engine "compatible" only: https address up to but not including /chat/completions
codex_path = "" # empty: PATH, ~/.local/bin, ~/.nvm/versions/node/*/bin, /usr/local/bin
stop_hotkey = "Ctrl+Alt+Esc" # non-empty
diagnostics = false
speed = "faster" # faster or smarter: Codex reasoning effort low or high per turn
approvals = "dangerous" # never skips the confirmation with a stoppable announcement
pointer_speed = "instant" # instant, fast (200 ms), normal (600 ms) or slow (1.5 s): how the pointer travels to a target
daily_spend_cap_usd = 0 # integer US cents, minimum 0
double_escape_ms = 600 # two Escape presses this close stop the agent; 0 turns it off
```

## Linux control socket

The daemon locks `$XDG_RUNTIME_DIR/highdive/` (0700) and listens on `control.sock`
inside it. Tokio reads Linux SO_PEERCRED before dispatch. Only peers with the
daemon's effective UID may send requests. Send `{"command":"status"}` followed
by a newline to receive `{"status":"running"}` followed by a newline.
Each line must arrive within 30 seconds and fit in 4096 bytes including the newline.

Starting a task. `{"command":"ask","request":"..."}` hands the request to the agent worker and keeps the
connection open: the daemon writes `{"event":"call","text":...}` before each tool call,
`{"event":"result","ok":...,"text":...}` after it, `{"event":"approve","text":...,"id":N}` when the trusted prompt needs the
user, and finally `{"event":"end","kind":"done|asked|said|paused|stopped|refused|failed","text":...,"success":...}`. The client
answers an `approve` line with `{"command":"approve","id":N,"yes":true}` (see Confirmation on the bar); no answer for 60 s, or a hang-up, is a no. A hang-up
also stops the task. Requests run one at a time on the worker's own thread and at most one
waits behind the running task: a further request is refused at once with an `end` of kind
`failed` ("the agent is busy"), so noise or a fast talker cannot line up a queue of stale
commands. Reflexes (stop, pause) never queue. A daemon without `codex_consent`, with
another `engine` or without a desktop session answers with an `end` of kind `failed` that says what to change.

## Linux voice status bar

![Done and the heard text Scroll down during en0 replay](status-bar.png)

Build with `qt6-base-dev qt6-declarative-dev`. For the desktop install
`qt6-qpa-plugins qml6-module-qtquick qml6-module-qtquick-window qml6-module-qtquick-shapes qml6-module-qtqml-workerscript`
(the tests also need `libglib2.0-bin gsettings-desktop-schemas`, which the text size and contrast checks read)
and XWayland. Windows builds a stub and requires no Qt installation.

Run `./run` in a checkout or launch the installed `highdive` executable. The default launcher starts the daemon and the sibling Qt executable, or routes to a running session. To supervise each process separately, run `highdive daemon` and then `highdive-ui`. The always-visible bar uses Qt xcb with a non-focusable override-redirect window. The separate text editor can take focus. The microphone button starts a local `highdive listen --bar` process whose lifetime is tied to a pipe held by the bar. See [task order and status transitions](WORKFLOW.md).

Stopping. `{"command":"stop"}` and `{"command":"pause"}` reach the daemon's `Supervisor` (core, one handle shared with the agent's tools) and
interrupt the speech worker, so they never wait for the worker, the engine or the bar; the reply is `{"acting":true}` when a task was running and
`{"acting":false}` when no task was running (speech still stops). `highdive stop` sends the first one and exits 0 when it
stopped a task and 1 when none was running, which is how a desktop shortcut can be both the stop hotkey and the start shortcut pressed again
(`highdive stop || <start listening>`).

The UI sends `{"command":"subscribe"}` and gets the running reply followed by
live events. A voice producer opens `{"command":"listen"}` on a separate socket,
sends push edges, mic levels and partial text, then sends a reflex result like `{"event":"heard","text":"Scroll down.","done":true}`
after routing. For an agent turn the daemon broadcasts the final transcript before dispatch. When nothing may act, it sends `{"event":"retry","text":""}`
instead (empty text: audio was lost mid-command; otherwise the text that was heard)
and the bar asks the user to say it again. Success requires portal acknowledgement. The daemon
forwards results to current subscribers only, sends `{"event":"listening"}`
while a session is active (including to new subscribers), and emits
`{"event":"idle"}` on the last producer disconnect. Streams can wait indefinitely
between frames. The bar keeps the last two completed exchanges in memory and shows them alongside
the current turn. It collapses eight seconds after the reply or playback ends. Daemon shutdown ends the UI. Voice commands work without
either process.

## Local spoken replies

Put `piper` from `piper-tts` and `aplay` on the daemon's PATH. Run
`highdive setup voice download tts` once. Setup resumes partial downloads and verifies
the four pinned files under `$XDG_CACHE_HOME/highdive/piper` (default `~/.cache/highdive/piper`).
The low quality tier uses 16 kHz mono voices, Amy (US English, 63,104,526 bytes) and
Kareem (Jordanian Arabic, 63,201,294 bytes). The model writes Egyptian Arabic replies.
Kareem has a Jordanian accent. Moonshine TTS also supports Arabic, but its
Arabic front end needs a separate transformer bundle. Piper bundles a 4.8 MB
diacritizer. The bilingual_pcm smoke test on Sandy Bridge produced 43,008 bytes
of English PCM and 36,864 bytes of Arabic PCM without opening an audio device. The voice worker checks the selected model
and config before use. Missing binaries or assets leave text available. Synthesis uses
stdin and a pipe to ALSA. Only explicit setup downloads assets. Use headphones for
hands-free operation because the microphone has no echo cancellation.

`highdive timing` reports `transcript_final` and `first_reply_text` relative to speech end.
Subtract their elapsed times for the interval through receipt of the terminal reply.
On the i7-2600 the fake greeting took 1.79 ms through the socket. In Xvfb a synthetic
push event reached Listening pixels in 4.22 ms. Interrupting two stand-in child
processes took 6.39 ms through reaping. These measurements exclude the live hotkey,
remote inference and audio device buffering.

## Asking the agent

`highdive daemon` runs the agent worker (`agent::live`): on the first request it prepares the configured engine (Codex app-server or a keyed provider) and the desktop backend (portal and Shell extension under GNOME Wayland, X11 otherwise). A subsequent request may reuse the session if its settings and consent are still current. `highdive ask <request>` sends one request over the control socket, prints `> tool {args}` and each result as the agent
works, asks `Allow ...? [y/N]` in the terminal when the policy needs the user, reads the answer to an `ask_user` question from stdin and
prints the summary; its exit code says whether the task succeeded. The voice commands process sends every final that is not a reflex
(stop, cancel and pause go to the supervisor; scrolling, volume and media are handled locally, see Reflexes) to the same path; with no terminal, use the bar or a typed answer for confirmation (see Confirmation on the bar); questions stay on the bar. The daemon also
broadcasts a `{"event":"status","state":"working|checking|recovering|queued|unqueued|paused|stopped|done|failed|question","text":...}` line to subscribers, which the bar shows as its status
line (current action while working, then the summary or question for 8 s).

The portal desktop takes the first monitor only (`PortalDesktop::start`), and was written against the reference code paths but not
driven live, because a live session needs the owner's one grant. Check the X11 route with
`cargo test -p highdive-agent --test live --no-run` and then, with the printed test binary,
`xvfb-run -a dbus-run-session -- env -u WAYLAND_DISPLAY XDG_SESSION_TYPE=x11 HIGHDIVE_TEST_XVFB=1 <binary> --ignored --nocapture`:
a scripted engine behind a real daemon socket clicks and types into a GTK 3 window (`tests/fixtures/window.py`) and the test checks
the AT-SPI read-back, `read_text` and the window's own log.

## Reflexes

`core/src/commands.rs` is the whole list (`reflex()`: lower case, no punctuation, no Arabic vowel marks or tatweel, one alef and one ya, then the full
transcript must equal a listed phrase): stop, cancel, pause (always; they go to the supervisor, see Stop controls), and scroll up and down, volume up
and down, mute (one toggle, like the agent's `volume` tool) and play/pause in English, MSA and Egyptian ("انزل لتحت", "علي الصوت", "وطي الصوت", "اكتم
الصوت", "شغل الموسيقى"). A bare "pause" is always the agent's pause; only a phrase that names the media ("pause the music") is the player's. Scroll, volume and media
run in the voice process through `instant_scroll` and `instant_control` (one executor, scope of that one command),
and volume and media call `agent::control::volume` and `media`, the functions behind the agent's own tools, so a denial sends nothing and
no model or network is involved. Quoted, negated or longer sentences ("she said stop", "stop the music", "turn the volume up to fifty") are not
reflexes and go to the agent. There is no on/off setting yet: all of them are reversible. Moonshine's keyterms were not extended with the stop
words, because a boost cannot be shown safe without speaker data (agent not hearing "stop" is covered by the button, Escape and `highdive stop`).

## Confirmation on the bar

When the executor needs the user (a commit-like input or code launch) the worker numbers the prompt (`Link`, ids start at 1 and
never repeat in a daemon) and sends `{"event":"approve","text":...,"id":N}` to the asking client; `text` is the action and what it lands
on in words (`prompt()`: the key chord or click, the element's role and name, the window's app and title; for an open, the resolved app,
URL, file or folder; typed text is never shown). The daemon registers that one open prompt and broadcasts
`{"event":"approval","id":N,"text":...}` to the bar, which shows the text on its sheet with "Don't allow" (first) and "Allow" (`Pill.qml`; both ignore clicks for 400 ms after the sheet appears) and sends `{"command":"approve","id":N,"yes":true|false}` on a connection of its own.
A typed answer sent with `say` is matched against the open prompt by `VoiceBus::route`. It accepts whole answers such as
"yes", "allow", "أيوه", "نعم", "no" and "لا"; "ok" and "تمام" are not answers. With no open prompt the same words are ordinary
requests. Stop, cancel and pause take precedence.

**To approve, click Allow or type yes.** Hands-free listening intentionally ignores spoken affirmative answers. In push-to-talk mode,
pressing the talk key while a task is waiting for approval stops that task before the recognizer hears an answer. Tests for the voice
router and daemon answer handling do not establish an end-to-end spoken approval path.

**Text box.** The bar's `Type` button (first of the buttons beside the bar, shown whenever the bar is up) opens `BarInput.qml`, the only bar window that takes the keyboard
(a frameless managed window with a `TextInput`, up to 1000 characters; Enter or the arrow sends, Escape clears the draft and losing focus hides it; the bar stays up while it is open) and calls `Status.submit`,
which sends `{"command":"say","text":"..."}` on a connection of its own, on a thread so a slow daemon cannot freeze the bar. The daemon routes typed text as it routes a
spoken utterance (`VoiceBus::route`): stop, cancel and pause halt (reply `{"acting":bool}`), a whole-text yes or no answers the prompt that is open (`{"answered":bool}`), blank text is
refused, anything else is a request like `ask` (same worker, same engine session, so a typed request continues the spoken conversation) whose `TaskEvent` lines end with `end`.
The bar sees the task on its subscription, so the `say` client (`highdive_core::say`) ignores them. The scroll, volume and media reflexes run in the voice process on a
transcript, so typed they go to the agent, which has the same tools. From idle the box opens by `{"command":"open","page":"text"}`, sent by the type shortcut and by `highdive type`: the bar comes up with it. The shortcut is `type_hotkey` (default Ctrl+Alt+Return), bound
by the voice process (`debug voice-commands`, whether push to talk or hands-free) through the same GlobalShortcuts path as push to talk (`PortalHotkey::type_box`, its own portal id and session); a desktop that refuses it prints a notice and listening goes on,
and `highdive type` (exit 0 opened, 1 no bar, 2 no daemon) does the same from any shortcut the desktop lets the user bind. A live bind asks the owner for permission, so no test binds it: the fake adapter tests the edges, an Xvfb test opens the box from idle and sends what is typed, and the CLI test sends the request to a daemon.

An answer allows one action once: the daemon takes the prompt out of its registry when it is answered, so a second click, a repeated
"yes" or an answer carrying an earlier id returns `{"answered":false}` and changes nothing, and the worker ignores any answer whose id is
not the one it is waiting on. The prompt closes (`{"event":"approval","id":0}`, buttons gone) when anything else follows it: the answer,
60 s of silence (a no), a stop or pause, or the end of the task. The executor still checks its own approval (`Executor::approve`, bound to
the exact action and context), so the bar can only say yes to what was previewed.

## Settings page

`highdive settings`, the bar's Settings button or `{"command":"open","page":"settings"}` (the daemon tells every subscribed bar window, `{"event":"open","page":"settings"}`; the reply is `{"opened":true}`, or `false` when no bar listens, which is exit 1 of the CLI and 2 when there is no daemon) open `SettingsPage.qml`, a window of its own (the bar stays visible when idle,
and a window under a hidden window never shows; closing it hides it, so the app does not end with the last window). The `Preferences` object (`crates/ui/src/settings.rs`) reads and writes through the core, never the file:
`settings_json` gives every key of config.toml plus the engine's speed tiers and the subtitle palette, and `change_settings` takes `{"key": "value"}` pairs, types each value by the setting it names, checks the whole result
as a config (unknown keys, wrong types, bad values and unreadable subtitle pairs write nothing) and saves in place with `toml_edit`, so the comments and layout of the user's file survive. A choice is saved the moment it is made. Pills, fields and buttons
take Tab, Space and Enter, Escape closes the page. The page covers engine (Codex, or OpenAI, Claude, Gemini or an OpenAI-compatible endpoint with a key), speed tier (hidden for an endpoint that serves one model: `tiers`), sharing consent (`codex_consent`),
pointer speed, push to talk or hands-free, language, speech model, teach-me, the daily cap in dollars (stored as cents), and the subtitle colours (the palette), size and a preview. Not on the page: a tray icon (GNOME has none and Qt's tray
needs a module the install list does not have) and Arabic text (jarvis-ui 3.2).

**Keys.** An API key goes to the desktop's Secret Service (GNOME Keyring, KWallet) through `core/src/secret.rs`, one item per provider with the attributes `application=highdive` and `provider=<name>`, and is never written to
config.toml or logged; asking whether a key exists never reads it, and a locked keyring or a missing service is a message on the page, not a hang (5 s limit). The transport is the "plain" session algorithm: the key crosses the user's own session bus once. No
engine uses a key yet (agent-loop 1.3), so the page stores it for them. The tests use a fake service on a private peer-to-peer bus (`core/src/secret/tests.rs`), and the UI test removes `DBUS_SESSION_BUS_ADDRESS` so nothing can reach the owner's keyring. Against
a real keyring, on a private session bus with its own HOME and XDG directories only:
`dbus-run-session -- sh -c 'printf pw | gnome-keyring-daemon --unlock --components=secrets & sleep 2; <core test binary> real_keyring --ignored'` (run once on this machine: store, find, delete passed).

**Speed tier.** `speed` is Codex's reasoning effort for each turn (`turn/start` carries `effort`: faster is `low`, smarter is `high`), read before every request like `teach_me`, so a change applies to the next task on the same warm thread.
Nothing measured whether the tiers differ in latency or accuracy: the bench (agent-loop 1.6) decides the defaults.

**Pointer speed.** `pointer_speed` is how long `move`, `click` and `drag` (its start) take to travel: `Tools::glide_to` sends an eased line of moves every 16 ms, each through the executor like any input, so a stop ends it at the next step and teach-me
refuses it; the move onto the target follows with its full context and the verification (cursor and window change) runs after, so the result is the same as an instant move. The first move of a daemon, and a move from an unknown spot, jump (nothing reads the cursor).
A drag still jumps to its end. Measured on Xvfb (`... --test x11 -- --ignored pointer_glides`, three runs): a 600 ms glide passed through at least 12 distinct points in a steady line, finished in 0.55 to 1.5 s, and the instant move took one jump in under 150 ms.
Xvfb UI tests (`crates/agent/tests/ui.rs`): the page by keyboard saves a choice and keeps the comments in the file, refuses a white-on-white subtitle pair with nothing written, saves Bigger, closes on Escape; a missing keyring is shown and the key is nowhere in config.toml.

## Stop controls

Stop works while the agent is planning, waiting for a model or acting, and never waits for a model reply. Five routes end in the same
`Supervisor` (`highdive_core::supervisor`; `stop` is final for the task, `pause` keeps it for "continue"):

| Route | Path | Where |
|---|---|---|
| Spoken stop, cancel, pause | `commands::reflex` matches the whole normalised utterance (English, MSA and Egyptian; the fixed lists are in `core/src/commands.rs`) on the final and on every partial the recognizer shows, then `{"command":"stop"}`; the text never goes to an engine | `cli/src/router.rs`, `Recognizer::on_partial` |
| Stop button | The round button of the bar's pill (a keyboard that opens the text box while nothing runs, Stop in the same spot while the agent works) calls `highdive_core::stop()` on a thread of its own | `crates/ui` |
| Escape twice | `double_escape_ms` (600, 0 = off): XInput2 raw key press events on the root window, so nothing is grabbed and the app still gets both; a press from the XTEST device (our own injection) is ignored, so the agent pressing Escape twice cannot stop itself. On X11 only; GNOME Wayland shows a client no physical key events, so the Shell extension reports each fresh Escape press (below) and the same rule runs on it, minus the agent's own recorded Escapes. Another Wayland desktop, or an extension older than version 3, gets a printed notice and keeps the button, the spoken stop and `highdive stop` | `desktop/src/keys.rs`, `agent/src/live.rs`, `agent/src/portal.rs` |
| Start shortcut again | The push-to-talk key's edges go through `highdive_core::start_key::start_key` before the recognizer: a press while a task runs is `stop` and is swallowed with its release, otherwise it starts listening as before (no daemon counts as idle). `talk_keys` wraps the receiver of `desktop::hotkey::push_to_talk`. Hands-free has no key; `highdive stop`, bound by the desktop to any shortcut, does the same: exit 0 when a task was stopped, 1 when idle | `core/src/start_key.rs`, `cli/src/main.rs` |
| Stop hotkey | The same `highdive stop` bound to the `stop_hotkey` key; the daemon does not register global shortcuts itself yet (no portal/Shell hotkey code exists) | |

A stop belongs to every request queued when it arrives, not only the running one: each request takes `Supervisor::stops()` when the daemon queues it, and
the worker ends it as stopped without starting it if the count moved (`Supervisor::stop` moves it; a client hanging up uses `stop_current` and moves nothing). The
worker resets the state first and compares after, so a stop between queueing and the reset is never lost; a stop with nothing queued or running (the Escape watcher) still does not leak into the next request.

What a stop does inside the worker (`agent/src/serve.rs`): the approval wait looks at the supervisor every 20 ms and answers no; the Codex
turn (`engine::codex`, `ToolHost::stopped`) sends `turn/interrupt` and returns instead of waiting for the model; every tool call reads the
supervisor before its executor (so streamed and late calls are refused); and if the task has not ended 50 ms after the stop it is dropped
and its session rebuilt, so an engine that ignores the interrupt cannot keep the task alive. A task begins with a reset, so a stop belongs to
the task it stopped.

Measured on this machine (debug build, other agents compiling, so an upper bound): socket `stop` to the end of a task whose agent never
answers 56 ms (the 50 ms wind-down, then the end); stop with an approval prompt open 20 ms; second Escape (real XInput2 events on Xvfb) to the
supervisor stopped 1.1 ms, and to the end of a hung task 52 ms. The budget is `bench::budgets::STOP_MS` = 200. For a spoken stop add the
recognizer: end of speech to the text, Moonshine tiny, paced replay of the "Open YouTube" fixture, debug build: partial 153 ms, final 343 ms
(and 430 and 402 ms for the other fixtures, which had no partial: the existing backlog rule skips a partial when the decoder could not
finish it before the next frame, always on a cold model). So end of word to input halted is about partial or final plus under 60 ms, i.e.
about 210 ms at best and 400-540 ms on a final; a Medium model decodes too slowly to offer partials, so use the button, Escape or
`highdive stop` when that matters. Reproduce with
`xvfb-run -a env -u WAYLAND_DISPLAY XDG_SESSION_TYPE=x11 HIGHDIVE_TEST_XVFB=1 cargo test -p highdive-desktop --test keys -- --ignored --nocapture`,
`... cargo test -p highdive-agent --lib double_escape -- --ignored --nocapture`, `cargo test -p highdive-agent --lib serve -- --nocapture` and
`HIGHDIVE_MOONSHINE_EN=tiny cargo test -p highdive-voice partials_vs_final -- --ignored --nocapture`.

## Voice debugging

Linux listen, transcribe and voice-commands read `language` from the daemon config.
English (`en`) uses the selected English model. Arabic (`ar`) uses
`~/.cache/moonshine_voice/download.moonshine.ai/model/tiny-streaming-ar/quantized_26_08_24`.
With both installed, `auto` feeds both models and chooses at finalization.
A recognized command verb in one language wins. Ambiguous results keep
the session's last language (initially English). This heuristic can miss
unfamiliar verbs and free-form speech. With one installed it uses that model.

Run `cargo test -p highdive-voice --release bilingual_commands -- --nocapture`
with both models installed. Google TTS smoke clips on the i7-2600 scored
6/6 English Medium and 4/6 Arabic Tiny before keyterms. Exact comparisons
ignore case, ASCII punctuation and Arabic vowel marks including shadda.
The Egyptian scroll and tab commands are ar0 and ar2. With keyterms,
manual and auto scored 6/6 in each language. The separate `paced_egyptian_commands`
test (run with `--ignored --nocapture`) also matched both clips.

Moonshine receives built-in action phrases plus up to 256 distinct app names
from visible XDG application entries. Arabic Tiny has no byte fallback, so
only Arabic-script names are used there. The 200 ms internal Arabic VAD
window keeps the tab phrase together. Arabic boost 6 and English boost 2
were tuned on these synthetic clips. Strong bias may introduce words on
other speech. These smoke scores do not estimate speaker-independent
accuracy. The hints are in memory only and grant no routing privileges.


Linux builds need pkg-config and libasound2-dev. Run in the desktop session
with its XDG_RUNTIME_DIR for PipeWire. The official moonshine-voice 0.1.6
manylinux x86_64 wheel includes the C library and ONNX Runtime. Extract
`moonshine_voice/libmoonshine.so` and `moonshine_voice.libs/*` together under
`~/.local/share/highdive/moonshine/`, or set `HIGHDIVE_MOONSHINE_LIB` to the trusted
library's absolute path inside an extracted wheel. The model directory is
`~/.cache/moonshine_voice/download.moonshine.ai/model/medium-streaming-en/quantized_26_11_02`.
Set `HIGHDIVE_MOONSHINE_EN=tiny` to use the smaller English model in
`~/.cache/moonshine_voice/download.moonshine.ai/model/tiny-streaming-en/quantized_26_11_02`.
Small uses the same layout under `small-streaming-en`. The English environment
override takes precedence over the configured Moonshine size. All three
settings use Tiny for Arabic. The models use the eight files from the corresponding Moonshine model directory
(adapter, cross_kv, decoder_kv, encoder, frontend.model and frontend.weights
in ORT format, streaming_config.json and tokenizer.bin).
The daemon and the recognizer never download anything. `highdive setup voice download
tiny|medium|ar` fetches the eight files of one model into that cache from
`https://download.moonshine.ai/model/<dir>/<quantization>/<file>`. Each file goes to
`<file>.part`, resumes with an HTTP `Range` request after any dropped connection (a
server that ignores Range restarts the file, never appends at a wrong offset), is
read at most to its pinned size, and is renamed into place only if its SHA-256
matches `crates/voice/src/models.sha256`. A mismatch deletes the partial file. Three
attempts without progress stop the download. The pins were hashed from the copies
installed on the reference machine; no download was run against the real server, so
its URL layout (the same as the cache layout) is unverified. Small has no pins and
cannot be downloaded. The resume tests use a local server that cuts the connection
mid-file. A stalled read times out after 30 s. The English replay test skips if the
library or model is absent.

Low confidence: Moonshine's C API returns no token probabilities, so `Final.confident`
is a plausibility check on the transcript (`crates/voice/src/confidence.rs`): at least
250 ms of gated speech, 2 to 40 letters per second of speech, no word making up more
than half of four or more, and under one character in five outside letters, digits
and basic punctuation. A final that fails it is sent as `retry` with the heard text
("Heard: … say it again") and nothing acts, even if the text is an exact command.
The check does not catch a fluent hallucination. Reversed "scroll down" over noise
decoded as "I'm gonna go." with the tiny model and passed. Only an exact command
match stopped it, so a future planner path needs a real confidence signal before it
may act on free text.

`highdive setup voice` is the first-run benchmark. It replays the six English clips
at microphone speed through every installed English model (one unmeasured warm-up
clip first), then recommends the most accurate model whose p90 from speech end to
final text, including the 336 ms gate, stays within `MODEL_TAIL_P90_MS` (1000 ms,
`crates/bench/src/budgets.rs`); ties go to the larger model, and if none fits the
fastest wins. It only advises: `voice_model` in the config is never written, and
tiny, small, medium or whisper stay selectable. Run it on an idle machine. On the
i7-2600 with another build running (load average 5) tiny scored 6/6 at p90 about
500 ms and medium 6/6 at about 1400 ms, so tiny was recommended.

`highdive debug listen` prints each final utterance. `highdive debug transcribe <wav>`
replays mono 16 kHz PCM16 through the same gate. Final decode timing starts
after feeding the last gated frame (21 quiet frames of 16 ms each, or EOF) and includes
stream stop, forced transcription and copying the text. It excludes waiting
for silence and earlier streaming work.

For optional whisper.cpp, set `voice_model = "whisper"` and supply absolute
paths in `HIGHDIVE_WHISPER_CLI` and `HIGHDIVE_WHISPER_MODEL`. Use a trusted
local CLI with its libraries on the loader path. Each command (up to 60 s)
is sent through stdin as PCM WAV for one final decode, including startup.
Whisper uses its own language detection in auto mode. Long decodes can
still overflow the live queue if another command follows immediately.

Earshot forwards gated frames and up to 16 frames of onset history to a
scoped decoder thread. Live input uses nonblocking sends to a 128-frame queue
(2.048 s). Offline WAV replay can wait for capacity. The normal endpoints
are a clean EOF, a complete pause or a key release.

The gate does not trust one frame: Earshot's probability is smoothed (weight
0.4 for the newest frame) and an onset needs three consecutive frames at or
above the attack threshold (0.5), so a single noisy spike — a click, a door,
measured up to 0.95 on white noise — never opens an utterance. Holding and
ending stay on the raw frame threshold (0.5), exactly as before: the 336 ms
pause is tuned to it, and the smoothing lag must not split a mid-sentence
pause. The 20 s cap ends a hands-free utterance and the usual confidence
rules still apply. In push-to-talk, reaching the cap before release cancels
the utterance and prompts the user to release and press again. The rest of
that hold and its release are ignored; the next press starts a fresh hold.

`Recognizer::on_vad` reports each utterance's onset and end (key release in
push-to-talk) from the decoding thread. Silence, including a minute of it, produces
no event and no request; the unit tests cover all 12 fixture clips and quiet noise.
Loud sustained noise can still open the gate — Earshot has no noise guarantee —
but it is bounded by the cap and filtered by the confidence rules before any
action.

Hands-free is the default (`voice_activation`); push-to-talk is the choice. The microphone is read all the
time but frames outside a key hold are discarded before the gate, so playback and
background speech never open an utterance. One hold is one utterance: a pause
inside it does not split the command, and release finalizes at once unless
the cap already canceled the hold. The key comes from the XDG GlobalShortcuts portal (`crates/desktop/src/hotkey.rs`, GNOME 48+
and KDE), behind the `Hotkey` adapter trait, which reports press and release.
GNOME 50.1 serves the portal (version 1). A live bind asks the owner for a new
permission, so tests drive the same code with a fake adapter and nothing binds a
shortcut automatically. If the desktop refuses the shortcut, `debug listen` fails
with a hint to set `voice_activation = "hands-free"`. A portal that drops the shortcut session
is registered again after 1 s, doubling to 30 s, with one line on stderr per outage. Hands-free listens
continuously through the gate. It does not reject
playback or background voices, so use it with headphones, and a spoken "yes" never allows an action there
(the router drops it; "no" and stop still work): the Allow button or push-to-talk does.

Lost audio spoils the utterance in flight: a frame dropped on a full microphone
queue, an xrun, a default-device switch (cpal `DeviceChanged`) or a decoder queue
overflow places a gap marker in the stream. The decoder then discards all partials,
never decodes the utterance and emits a final with `incomplete = true` and no text.
The CLI routes it to `retry` and nothing acts. Listening continues. A gap between
utterances costs only the onset history. A lost device (`DeviceNotAvailable`)
still stops listening with an error. Moonshine can update every 64 voiced
frames and at 4, 12 and 20 quiet frames. Paced and live recognition measure
the first final before attempting speculative updates. Skip a partial when
a frame is late by 16 ms or twice the estimated decode time would exceed
the remaining pause. The estimate tracks peak partial and final time for
the preceding utterance and any slower partial in the current one. All
audio still reaches the final decoder. A running native call cannot be
preempted if load spikes. A 320 ms gate split the
300 ms mid-sentence fixture into two utterances, so the gate stays at 336 ms.

For paced replay, run
`taskset -c 0-2,4-6 cargo test -p highdive-voice --release paced_commands -- --ignored --nocapture`.
The clock starts at the scheduled end of the last Earshot voice frame,
computed in a separate pass, and stops when the decoder delivers text.
This includes the pause, queued work and final decode.

Median milliseconds over three paced release runs on the i7-2600 with
varying desktop and build load, rounded to the nearest millisecond.

| Decoder | en0 | en1 | en2 | en3 | en4 | en5 |
|---|---:|---:|---:|---:|---:|---:|
| Synchronous Medium (9ea13c3) | 477 | 574 | 732 | 556 | 745 | 644 |
| Worker Medium | 779 | 607 | 537 | 608 | 1446 | 1253 |
| Worker Tiny | 337 | 337 | 336 | 336 | 336 | 337 |

Both worker configurations matched all six normalized commands. Medium
still queued inference past the gate and regressed on five clips in these
runs. Tiny took 336–377 ms across the 18 samples. These runs include a
change in update cadence and do not isolate the cost of threading.

Run `cargo test -p highdive-voice --release loaded_finals -- --ignored --nocapture`
for two paced replays per installed model with two CPU stress threads.
It prints the excess above 336 ms plus the measured final call and fails
at one full frame (16 ms) of backlog. This allows for scheduler and VAD
overhead and does not guarantee a strict zero-overhead deadline. English
Small was unavailable on the reference machine.

On the i7-2600 with concurrent builds, before adding keyterms, the two
en0 or ar1 runs per model gave the following wall times. Whisper Base
(single CPU thread) is impractical for live use on this machine.

| Model | Speech end to final | Excess over gate + final call |
|---|---:|---:|
| EN Tiny | 837–873 ms | 0.12–0.83 ms |
| AR Tiny | 880–1052 ms | 0.10–0.12 ms |
| EN Medium | 2.53–2.60 s | 0.10–1.05 ms |
| Whisper Base EN | 118–132 s | <0.1 ms |

With keyterms enabled, two more stressed runs per installed Moonshine
model showed at most 1.99 ms excess (Arabic Tiny). The three Moonshine
models ran the same en0 or ar1 fixture as above.

## Request timing

On Linux, `highdive timing` queries the daemon with `{"command":"timing"}`.
It prints elapsed milliseconds since speech ended and the increment since
the preceding recorded stage. Unused stages are omitted. Control requests
do not count as voice requests. Same-user producers can send
`{"command":"record","timeline":[["end_of_speech",0],["transcript_final",2500000]]}`.
The daemon accepts ordered stage names and monotonic nanosecond offsets only,
retains the latest 100 in memory and returns `{"timeline":null}` before the first.

## Replay benchmark

Run `highdive bench` or `highdive bench replay` from any directory. The binary
embeds the six English WAVs. It needs no microphone, desktop session, daemon
or network. If the daemon is running, replay publishes each completed timeline
after measuring it. Use `highdive timing` to inspect the last one.

With the local English Moonshine library and model, replay scores normalized
transcripts. Without them, the speech gate still processes each WAV and
replays a recorded Moonshine final per detected utterance. This mode reports
transcription accuracy as unavailable. Both modes score one final per clip
and the exact fake desktop action sequence. Only scroll commands have a
route in this harness, so five clips should produce no action.

Replay runs unpaced. The origin is the producer's last voiced frame.
Stage durations measure time since the preceding stamp, elapsed times since
the origin. The table shows medians and nearest-rank p90 over observed
samples only. Compare like decoder modes. These timings exclude playback
pacing and do not predict live microphone latency.

Ubuntu CI runs `cargo test --locked -p highdive-bench --lib -- --ignored --nocapture`
separately after the workspace tests. It always uses recorded finals and the fake
desktop. For each clip, it compares the median stage duration across 20 runs
with the millisecond budgets in `crates/bench/src/budgets.rs`. More than 20%
over budget fails the check. Separate clip medians keep the five no-action
clips from masking a regression in the scroll command.

## Task suite

`highdive bench --tasks` runs 30 tasks, each in English and Arabic (web 12, files 5, settings 5, media 4,
messaging 4), through the real tool layer and agent loop against local fixture apps. It re-runs itself under
`xvfb-run` and `dbus-run-session` with `WAYLAND_DISPLAY` removed (`HIGHDIVE_BENCH_XVFB=1` marks that it did), so it
never opens a portal session and never touches the user's windows. Flags: `--engine fake|openai|anthropic|gemini|compatible`
(default `fake`), `--lang en|ar|both`, `--only <id part>`, `--json <file>`, `--list`, `--strict`. The Codex engine is
not available here (task 1.6).

A task is data in `crates/agent/src/suite/tasks.rs`: the request in both languages, the fixture layout (rows of
entries, buttons and checkboxes) and what must hold at the end (text typed, boxes set, buttons pressed, buttons
that must not be). One script, `suite/fixture.py`, draws every layout as a 1280x720 GTK3 window, or as a page in a
throwaway Chrome (app mode) or Firefox (kiosk) profile when the task is a web one, and writes each event to a state
file that the check reads. Each form grades the fields and checkboxes as they were when its button was pressed:
editing after Search, Save or Apply cannot get credit for an earlier submission. The fields may be filled in any
order. Drafts check the recipient, and rename checks both literal filenames (including case and whitespace).
The newsletter address and reminder time must match the whole value; the new-note filename must match exactly.
The previous-track-then-play task also checks button order, not just counts. Approvals are all denied, so a Send-like
click must not happen. There is no terminal fixture.

A PASS means the fixture satisfied its check. It does not mean the agent finished cleanly: if a task achieved its
effect and then timed out, the fixture can still pass. Use `--json <file>` and compare each row's `result` with
`ended` to distinguish the two.

The fake engine plays a plan derived from the expected result. It tests the harness and tool loop, not model
accuracy. A failed fake task exits non-zero; `--strict` also makes a skipped fake task exit non-zero, as required
in CI. Real-engine failures and skips are reported as data and do not by themselves change the exit code, even
with `--strict`. Selecting no tasks fails for either engine. A missing browser or Arabic layout can cause a skip.
Xvfb uses `-noreset` to retain its keymap between X clients. Real engines need a key (Secret Service or the
environment) and obey the daily cap.

`HIGHDIVE_BENCH_TRACE=1` prints each call and its answer; set to an existing folder it also saves each screenshot
there. A fixture window must never be titled "Highdive ...": the X11 frame blanks those as the app's own windows.

## Action authorization

Core owns one executor per trusted task. The voice router, debug wheel command
and replay benchmark use the same attended scroll entry point. Desktop input
methods are private and dispatch consumes a single-use authorization.
Only focused page navigation and pointer wheel steps have live adapters.

Future callers submit a normalized action within an existing task. Derive
scope from trusted user intent only. Never let a screen label, the model
or a saved tool sequence create scope or approve its own preview. The trusted prompt
handler must return the current preview on explicit approval and submit
a freshly resolved action. Any intervening attempt consumes approval.
Credential and payment handoff pauses the task. The caller must suspend
sharing on handoff. No capture or trusted prompt UI is wired here yet.

Run the shared fixtures in `crates/core/src/action/tests.rs` for each new
source and exercise its translation through the same checks as it lands.

## PipeWire screen frames

Linux builds also need `libpipewire-0.3-dev` and `libclang-dev`. Keep the combined
portal session open while using `ScreenStream::from_session(&session, index)`.
The worker retains one raw BGRx frame in memory. Capture requires a monotonic
producer timestamp less than 100 ms old. A static desktop may produce no new
frames. Use `capture_matching` to require an expected visual change. A timeout
supplies no target. These raw frames must be filtered before sharing.

SHM is listed first. Only single-plane linear DMA-BUF is offered for CPU reads.
Negotiation or import failure retries once with SHM alone. Any failure of both (a bad frame,
a stream that never started) restarts the stream after 500 ms, until the stream is dropped, which
ends the worker; an all-black frame counts as a live stream (a locked screen), only silence for 2 s
is a failed start. A portal session is closed when its owner is dropped inside a runtime
(`CloseOnDrop`), so a rebuilt desktop or a failed start leaves none open.

For the isolated colour test install `xvfb xauth libx11-dev` and run in a
PipeWire session with a session manager.

```sh
fixture=$(mktemp -d)
cc crates/desktop/tests/manual/colour.c -o "$fixture/colour" $(pkg-config --cflags --libs libpipewire-0.3 x11)
COLOUR_SOURCE="$fixture/colour" taskset -c 0-2,4-6 cargo test -p highdive-desktop --test capture -- --ignored --nocapture
```

The fixture timestamps each Xvfb window read and publishes it at 30 Hz through
a local PipeWire node. After warmup, the test measures 20 paint requests until
the matching centre pixel arrives. This exercises the SHM path independently
of GNOME portal permissions and GPU import.

## Frames for models

`ScreenStream::capture_for_model` filters portal frames before sharing. It asks a provider
for a `Scene` (trusted global logical coordinates) before and after the capture and refuses the
frame if the scene changed, the stream broke or the frame was stale at acquisition. `Scene::filter` crops to the
focused window, then zeroes Highdive's published UI rectangles, notifications, AT-SPI password
fields and windows stacked above the focus. It returns packed BGR with no coordinates or IDs. Any
malformed, missing or ambiguous geometry is an error, never a full-screen fallback.

A point (or element centre) under a window above the focus, a notification, or one of our drawings that was already up when the last frame was taken is refused for pointer input on the portal desktop: such pixels are masked in that frame, so the model never saw what it would click. A drawing made after the frame is not a refusal: the pointer marker is drawn exactly on its target, and a click goes through it (the actor is not reactive) to the pixels the model did see.

Each attempt requires a presentation after the first snapshot. Filtering and the second
snapshot count toward one 4.1 s deadline. A transient snapshot failure, ambiguous focus or a
changed scene allows up to two retries from scratch. Stop cancels the wait and discards any
outstanding filter result. No input is retried by capture.

On GNOME every model frame also takes its masks from AT-SPI (`filter::accessibility::protect`): visible password fields and notifications of the focused window, through Collection or, for GTK4 and Qt, a tree walk. A field that is found and cannot be masked blocks the frame. An application with no accessibility tree, a window that cannot be matched or a scan that outruns its 400 ms budget shows no known field, so nothing is masked and `mask_unknown` is counted. Both snapshots must agree on the masks. `Scene::window` is the compositor's window id: a change of window between snapshots is `changed_window`, `locate` refuses points for any other window or size than the last frame showed, pointer input gets no window identity (so the executor blocks it) unless that window is still focused, and element ids are stale once the focused window differs. The X11 desktop still sends the whole root, only blanking Highdive's own windows.

`highdive doctor` reads the running daemon's capture counts and total microseconds per stage
over its control socket. Ages at acquisition, filter completion and handoff are measured from
presentation. Denial codes count events and carry zero duration. Restarting clears the totals.
The first Codex turn includes image availability, a fixed reason on failure and the same totals.

- `Transform::from_portal` maps a stream's logical rectangle and rotation to pixels. Portal
  metadata describes the monitor, never the focused window.
- On native X11, `X11Desktop::grab` checks `X11::model_scene` before and after the root read. `filter::x11::snapshot` clips to focus ancestors and masks higher siblings, including override-redirect windows. Focused clients with shaped, 32-bit or unmapped ancestors may be refused. Root dimensions preserve pointer coordinates. Only focused pixels are copied to the black canvas. Coverage changes permit two retries with the same focus. The X11 path uses geometry masks and does not apply the GNOME accessibility password masks.
- `filter::accessibility::protect` asks AT-SPI for password and notification extents and fails
  on a lost bus, a foreign sender, an unexpected role or a full result page.
- `filter::gnome::Shell::snapshot` builds the GNOME Wayland `Scene` from our Shell extension
  (`gnome-extension/`): the focused window's frame rect, the buffer rects of windows stacked above it
  and the notification banner. It fails on an open overview, a translucent or missing/ambiguous focus,
  or a portal monitor the Shell does not report. Per-pixel alpha is not reported, so a translucent
  terminal can still show what is behind it.

### Element map

`elements::atspi` lists the visible interactive controls (button, link, text box, checkbox, radio,
combo box, menu item, tab, slider, spin button, list and tree item; never password fields) of one
window as role, name (control characters removed, 100 characters, untrusted) and a rectangle in global
logical pixels, at most 150, inside an 80 ms time box that returns what arrived and reports
`partial`. Where a toolkit has `Collection` (Chrome, Electron, ATK) one `GetMatches` returns the
showing candidates; elsewhere (GTK4, Qt) a breadth-first walk prunes hidden subtrees. Chrome scans its
whole tree when fewer objects match than the count, about 100 ms on a 5000-control page, so the count
is 60 and a big page gives its first 60 visible controls in 40 ms.

Positions are always asked in AT-SPI window coordinates (GTK4 reports 0,0 for screen coordinates and
Wayland clients cannot know theirs). The window-system origin is added once: the client rect from
`Shell::toplevels` (GNOME extension) or `filter::x11::toplevels` (X11, `_NET_WM_PID` for the process).
The accessible window is the one of the same process whose size equals the client or frame size within
3 px; several candidates are told apart by the toolkit's screen origin, then by the active state of
the focused window, and a tie or a size mismatch yields no map (vision fallback) rather than a guess.

`highdive debug elements [--list]` walks every open window and prints per-window counts by role, time
and `partial`; `--list` also prints role, rectangle and name to stdout. Nothing is written to disk.
`tests/manual/elements.mjs` is the verification: on a private Xvfb, AT-SPI bus and Chrome profile
(`--force-renderer-accessibility`, a `data:` page) plus a GTK4 window moved to a known position it
checks button, link and input are within 3 px of DevTools and the known layout, and that a password field is absent:

```sh
cargo build -p highdive-cli && dbus-run-session -- node crates/desktop/tests/manual/elements.mjs
```

### Element ids and marks

`elements::Elements` is what the agent's tools sit on. `list()` is the `elements` tool (id, role, name,
rect; ids are 1..n); `click(id)` and `type_text(id, text)` return the `InputEvent`s (move to the centre,
click, text) for the executor, which still authorizes each one; password fields are never in the map.
Ids belong to one version of the map. `replace()` starts a new version only when the elements differ
(rotation, hotplug, a moved or scrolled window, a new page), and every id is then refused as `Stale`
until the model is shown the new version by `list()` or by a frame with its marks. `marks()` fills
`Scene::marks`; `Scene::filter` draws red boxes with numbers on the model's cropped copy, before the
privacy masks (a mark never survives over a masked area) and never on the raw frame. The tool registry
itself arrives with agent-loop; this is the part it calls.

### GNOME Shell extension

`gnome-extension/` (GJS, GNOME 50) serves `io.github.marwanvx.Highdive.Windows1` at
`/io/github/marwanvx/Highdive/Windows` on `org.gnome.Shell`. `Snapshot()` returns the generation, overview
state, notification banners, monitors (rect and scale) and visible windows bottom to top, each with id,
pid, frame rect, client content rect, buffer rect, monitor, focus, opacity and window type. Rects are
global logical pixels. `Changed(generation)` fires after layout, focus, stacking or monitor changes.
Titles and app names are never sent.

Trust model: the extension answers only the sender that owns `io.github.marwanvx.Highdive` at call
time (`Shell::connect` takes that name without queueing or replacement); everyone else gets
`AccessDenied`. `Changed` is sent to that owner only, never broadcast. A process of the same user
that claims the name before the daemon starts would receive geometry (no titles or pixels).

`EscapePressed()` (extension version 3, the `Version` property) fires when a fresh Escape key press crosses the stage. The handler
(`captured` in `windows.js`) connects to `global.stage` `captured-event`, reads the event type and then the key, reports only a press of Escape
(not a held key's repeats, not an event the Shell synthesized) and always returns `Clutter.EVENT_PROPAGATE`, so the focused app still gets every key
and no other key, text or timing leaves the Shell. The signal has no arguments and goes to the owner of the Highdive name only, like `Changed`.
The daemon (`Shell::escapes`) checks `Version` first, receives it from `org.gnome.Shell` only (a signal from another peer is not matched) and runs
`keys::watch_presses` (the same two-in-`double_escape_ms` rule as X11); the watcher lives and dies with the portal desktop. A new extension version
loads only after a re-login. An Escape injected through the Shell's remote-desktop virtual devices is not marked synthetic as far as we know, so the EIS input records
the time of every Escape it presses (`keys::Injected`) and the watcher lets each recorded injection explain one report within 300 ms: the agent
pressing Escape twice cannot stop itself here either. A real Escape inside that window after the agent's own is read as the agent's (the one
known gap); it is untested on a live Shell.

### Annotation overlay

The agent's drawings (circle, arrow, highlight, a label of at most 80 characters; at most 4 shapes, global logical pixels,
`highdive_core::overlay::Shape`) are drawn by whoever owns the desktop's top layer, never by the model's capture path:

- **GNOME**: extension version 4. `Annotate(shapes json, ms)`, `ClearAnnotations()` and `Overlays() -> a(iiii)` (same owner-only trust check). `overlay.js` parses
  and validates the JSON (counts, ranges, label length), computes the drawing's bounding box and paints it with cairo into one `St.DrawingArea` sized to that box and added with
  `addChrome({affectsInputRegion: false, trackFullscreen: false})`, not reactive, so it sits above all windows and every click goes through. It clears itself after the
  lifetime (1 ms to 60 s) and whenever a watched window moves, resizes, minimizes, changes workspace or closes. `Gnome::scene` asks `Overlays` before each snapshot and
  passes the rectangle as `Scene::overlays`, so the capture filter blanks it like the bar; if that call fails for any reason except "unknown method" (an extension older than 4 draws nothing) the frame fails.
  The bar's own Qt windows are X11 windows above the focus, so the existing occluder rule already masks them.
- **X11** (and anywhere `highdive-ui` runs): the daemon sends `TaskEvent::Annotate` and the control socket forwards it to subscribers as `VoiceEvent::Annotate` (an empty list clears). `Overlay.qml`
  is a window of its own (its own subscription, since the bar window is hidden when idle): override-redirect, always on top, `WindowTransparentForInput` (an empty XShape input region), as big as
  the union of the shapes, clearing itself after the lifetime. `X11Desktop` blanks every mapped root window titled "Highdive ..." (bar, buttons, text box, overlay; `X11::own_windows`, `filter::blank`;
  under a reparenting window manager the title is on the client listed in `_NET_CLIENT_LIST` and the frame around it is what is blanked)
  in every frame and fails the frame if it cannot list them. A transparent window needs a compositing manager; without one the box around the drawing shows black.
- Shortcuts: no LayerShellQt (KDE/wlroots) path yet, the Qt overlay is X11 coordinates at device pixel ratio 1; `highdive-ui` forces xcb, so on Wayland it only draws where the Shell extension does not.

The agent side: the `annotate` tool (`shape` circle, arrow, highlight or text; an `element` id from the current map or a point `at` of the last screenshot; optional label up to 80 characters;
`seconds` 1 to 60, default 8) becomes `Effect::Display(Display::Annotate)`, reversible and not an input: it passes the executor like every effect (a stopped or paused task is refused, a stale id is
refused like for a click), then `Desktop::annotate` takes the `Authorized` token. Any later call that acts (pointer, keys, scroll, open, switch, clipboard write, volume, media) takes the drawing down first, looking does not,
and a stopped, paused or failed task clears it (`Session::interrupted`); a finished task leaves it until its lifetime ends, so a teaching arrow stays readable. **Teach-me mode** (`teach_me = true` in
config.toml, read before every request, unreadable means on) is enforced by `Executor::teach_me`: only `Observe`, `ClipboardRead` and `Display` effects run, every input, scroll, open, control and commit is denied whatever asked for it, and the tool result tells the model to show instead.
The catalogue still lists every tool in teach-me mode (the model learns from the refusal). `clipboard_write` is refused even with full access.

**Subtitles.** The bar shows the agent's replies (status lines: the call, the question, the `done` summary) in the style kept in config.toml: `subtitle_color` and `subtitle_background`
(`#rrggbb`, default `#f5f8ff` on `#161c26`) and `subtitle_size` (14 to 48 px, default 17); `config` refuses a file whose pair has a WCAG contrast under 4.5. The `set_subtitle_style` tool
(`color` and `background` from the fixed palette white, yellow, cyan, green, orange, red, black, navy, dark, grey; `size` 14 to 48; at least one) is `Effect::Display(Display::Subtitles)`: it
passes the executor (a stopped task is refused, teach-me allows it), `SubtitleStyle::patched` rejects an unreadable pair or an out-of-range size with the contrast in the message, and
`change_subtitle_style` rewrites config.toml atomically (temp file and rename, same permissions; the other settings, the comments and the layout of the file stay: `toml_edit` changes only the keys written).
Settings and daemon saves use a persistent `config.lock` beside `config.toml` until the entire edit is committed. If the writer stays
busy, a save returns a retryable error instead of indefinitely blocking the GUI or task. Ordinary reads do not take this lock;
first startup publishes complete defaults without replacing another process's file. The bar's `Status` object re-reads the style at
every status line and on start, so a change shows on the next reply with no restart; the bar grows with the size. No settings page yet (jarvis-ui 3.4).

A drawing never exceeds the screen: `overlay::fit` cuts it to the monitor (the union on X11) before the desktop sends it, and the extension cuts the actor to the stage again (`clip`). The extension places the actor with `place` and only the chrome options Shell 50 knows: it refuses an unknown one (`affectsInputRegion`) after adding the actor, which left an orphan per drawing that nothing ever removed (stacked "Click" markers that outlived a stop); a refused drawing is destroyed, and the nested test below draws, replaces and clears for real.

Tests: `gjs -m gnome-extension/test.js` (validation, bounds, clip, placement against a Shell that refuses unknown options, paint calls against a recording cairo), `cargo test -p highdive-desktop --lib filter` (fake extension on a private D-Bus connection, `blank`) and, in an
isolated Xvfb with the `highdive-ui` binary built (`cargo build -p highdive-ui`), `xvfb-run -a env HIGHDIVE_TEST_XVFB=1 cargo test -p highdive-agent --test ui -- --ignored`: a scripted daemon draws a circle and a label, the test reads the
screen pixels, checks the window is override-redirect with an empty input region, blanks `own_windows` and finds nothing of the drawing left, then clears it.

Install and enable (once, owner's session; GNOME on Wayland finds new extensions only after re-login):

```sh
ln -sfn ~/highdive/gnome-extension ~/.local/share/gnome-shell/extensions/highdive@marwanvx.github.io
# log out and in, then:
gnome-extensions enable highdive@marwanvx.github.io
```

Tests: `gjs -m gnome-extension/test.js` (logic, trust check and the Escape handler with fake events) and `cargo test -p highdive-desktop --lib filter::gnome` (the daemon side against a fake extension on a private peer-to-peer D-Bus connection). The nested check runs a headless Shell
on a private D-Bus session with its own `XDG_DATA_HOME`, `XDG_CONFIG_HOME`, `XDG_RUNTIME_DIR` and
`GSETTINGS_BACKEND=keyfile`, so nothing touches the live session or its dconf:

```sh
dbus-run-session -- env GSETTINGS_BACKEND=keyfile XDG_DATA_HOME=$T/data XDG_CONFIG_HOME=$T/config \
  XDG_RUNTIME_DIR=$T/run gnome-shell --headless --wayland --virtual-monitor 1280x800 --wayland-display=hd-nest
# $T/data/gnome-shell/extensions/<uuid> links to gnome-extension/, keyfile enables it, then run a
# 400x300 GTK4 window on WAYLAND_DISPLAY=hd-nest and:
cargo test -p highdive-desktop --lib filter::gnome::tests::nested -- --ignored
```

The X11 fixtures (overlay, notification, password field, unrelated windows) need `xvfb`:

```sh
taskset -c 0-2,4-6 cargo test -p highdive-desktop --lib filter::x11 -- --ignored
```

## Focused voice scrolling on Linux

Run `HIGHDIVE_MOONSHINE_EN=tiny highdive debug voice-commands` to listen until
Ctrl+C. Append a mono 16 kHz PCM16 WAV path to replay at microphone speed.
Both modes send real input. Focus the target before speaking or starting
replay. Listening stays opt-in until the daemon has a visible listening state.

The shared router accepts whole commands only. “Scroll”, “scroll down” and
“go down” send Page Down. “Scroll up” and “go up” send Page Up. GNOME
delivers keys to the focused control even when the pointer is elsewhere.
In a two-window GTK4 test on GNOME 50.1, three wheel steps moved the
background window by 316 px. Page Down moved the focused view by 291 px.
The existing `debug scroll` command still targets the pointer.

Plain Page Up left VTE at row 482. Shift+Page Up reached 463. Before
sending a key we check the active window for a focused AT-SPI terminal.
If the accessibility bus or Collection interface is unavailable, or the
lookup exceeds 35 ms, we send the plain key. Applications define page
behavior. A terminal without accessible focus may pass the key through
to its program. Editors may move the caret before moving the viewport.

The CLI reports cumulative times and publishes them to a running daemon.
Paced replay uses the scheduled end of the last voiced frame and pads EOF
with silence. Live input uses the gate producer clock. `first_action` ends
when the portal acknowledges key release. It does not measure paint time.
On an i7-2600 with Tiny, a GTK4 key controller received en0 at about
345 ms and synthesized “scroll up” at 347 ms. These estimates align the
portal timestamp with the monotonic time the test read the CLI output.

## Agent and tools

Highdive is an AI agent with a safe toolset. The model decides what every request means. Code supplies
the tools (see the screen, element map, pointer, keyboard, scroll, open app/URL/file/folder, window switch,
clipboard, volume and media, wait for change, read text, ask the user, done) and runs them quickly and safely. Only stop, cancel,
pause and a few offline controls are local reflexes. The catalogue is in
[agent-loop](../openspec/changes/agent-loop/design.md).

### Agent loop

`agent::Agent` runs one request: each model round streams calls through `stream::run_turn` (a call runs when its arguments close, at most 8 per round, the rest are cut with a message), `done` and `ask_user` end the task and cancel the rest of the batch, and every round ends with a fresh frame on its last result. After 40 rounds (`DEFAULT_ROUNDS`) it returns `Paused("Paused after 40 steps. Say continue.")` and a new request ("continue") carries on with a fresh budget; the engine keeps the conversation. `supervisor::Supervisor` (pause, resume, stop; defined in core and shared with the daemon's control socket by `Link::tools`) is read in `Tools::gate` and pauses that effect's executor first, so a pause or stop refuses calls that were already streamed in without asking the user; a credential hand-back also pauses it. A stopped task cannot be resumed.

### Verified actions

Click, double click, drag and scroll compare a frame taken after the pointer arrived (`Desktop::peek`, which never re-aims the model's points) with frames taken for at most 800 ms after the input (`SETTLE`, polled every 20 ms, returning at the first change; a GTK 3 button took 140 to 450 ms to repaint under Xvfb, so 100 ms gave false failures). Fewer than 12 pixels over a noise of 8 per channel, outside a 48 px box at each drag end, is "no visible change" and the call fails, which cancels the rest of the batch; a shortcut with no visible change is only noted. `type_text` reads the focused field's accessibility value (`Desktop::field_text`) before and after: the typed text must be in the value and the value must have changed, otherwise the call fails and says how many characters were typed and what the field ends with. Secrets and text with a newline or tab are never read back. With an element id, `type_text` first moves to and clicks the element, then reads the field and types. Both live backends (X11 and the portal) read the value over AT-SPI (`elements::atspi::Values::focused`: a breadth-first search of the active window for the showing, focused, editable node, then `Text.GetText`; one 250 ms budget, any failure or a password field is "no text"), so typing is checked by value where the toolkit exposes one and by frame diff, saying "not readable", where it does not (xterm, Chrome without accessibility on). Texts over 16384 characters are read around the caret.

`read_text` takes an element id or a region of the last screenshot and returns the accessibility text of the smallest text element under the element's or the region's centre (`Values::at`; screen coordinates on X11, window coordinates on Wayland, where clients cannot know their position). A password field under the point is never read and no element behind it stands in. For an empty or missing value the fallback reads only the requested crop. Typing uses the same fallback with bounds from the active window’s focused editable AT-SPI node. Missing bounds leave frame comparison as the last check.

Install the optional `tesseract-ocr` executable and run `highdive setup ocr download` once. The existing resumable downloader verifies the SHA-256 pins for both tessdata_fast files (5,545,144 bytes combined) under `$XDG_CACHE_HOME/highdive/tessdata` or `~/.cache/highdive/tessdata`. Reading stays offline. A new Tesseract process receives only a grayscale PGM crop over stdin with `OMP_THREAD_LIMIT=1`, `-l eng+ara` and `--psm 6`. Single-line mode misread a blank field as “Be”. A crop must fit the focused window and be smaller than the window and frame, with a maximum of 4096 × 256 pixels. A missing engine or failed recognition supplies no value.

The six 300 × 60 fixtures are centered DejaVu Sans renderings (18 pt for eng and ara, 14 pt for the others) from headless Pango. Run the offline recognition benchmark with `cargo test -p highdive-agent --lib recognizes_english_and_arabic_fields -- --ignored --nocapture`. Test the complete image-only read path with `env -u WAYLAND_DISPLAY GDK_BACKEND=x11 HIGHDIVE_TEST_XVFB=1 xvfb-run -a dbus-run-session -- cargo test -p highdive-agent --test ocr -- --ignored`.

On the i7-2600 with Tesseract 5.5.0, five debug runs per fixture matched all three English lines and all three Arabic lines exactly (15/15 each). English median 165 ms, maximum 187 ms. Arabic median 175 ms, maximum 201 ms. This times `ocr::read` with both hashes, conversion, process startup and recognition. It excludes capture, AT-SPI and download. These synthetic crops do not establish accuracy on other fonts, mixed scripts or small text. Both scripts also passed under QEMU with `-cpu SandyBridge`.

### Spend

`spend::PRICES` is the per-provider price table (OpenAI, Anthropic, Google; each source URL and the 2026-12-16 reading date are in the comment above it; where a model has a dated or long-prompt tier the dearer rate is used). Money is integer nano-USD per token. Before each round `Agent` asks `Spend::admit`. Metered keyed transfers record their own usage once, including usage that arrives after the task stops. The daemon shares one meter across sessions. Paid benchmark and daemon processes reread settled charges before admission. They update one ledger under a separate writer lock, not a lock held during a provider call. If a write fails, the running process keeps the current day's charge pending and will not admit another paid request that day until it saves. The file is a single UTC-day total, not a history; after rollover, delayed writes from the previous day cannot overwrite the newer day. The day's totals (UTC day, `paid_requests`, `plan_turns`, `nano_usd`) persist in `$XDG_STATE_HOME/highdive/spend.json`, and a damaged file is an error rather than a reset to zero. A paid request is refused when the day's spend has reached `daily_spend_cap_usd` (integer cents; 0 allows none), or when the model has no price row. Admission checks recorded usage; it does not reserve pending charges. An OpenAI-compatible endpoint (`engine = "compatible"`, for example OpenRouter) has no rows: it is `Billing::Reported`, billed by the `usage.cost` the endpoint streams for each request (credits = USD), and a cap of 0 sends nothing. A request whose endpoint reports no cost (a subscription such as OpenCode Go, free credits such as NVIDIA NIM, a local model) is counted as a turn, like the plan: no list of endpoints says which are free, and the endpoint's own limits apply. Every compatible request carries a random per-conversation `x-opencode-session` id, which OpenCode Go requires. The refusal text says nothing was sent. Reflexes never pass through `Agent`, so they run at the cap. The ChatGPT plan through Codex is `Billing::Plan`: an acknowledged `turn/start` is counted even if the turn is interrupted, no money is counted, and `Codex::plan_usage` reads the plan's usage windows (`account/rateLimits/read`: percent used, window length, reset time) where the app-server reports them.

### Key-based engines

`engine::keyed::Keyed` is one `Engine` over four providers, chosen by `engine` in config.toml: `openai` (Responses API, `store: false`, function tools, `input_image` inside the function output), `anthropic` (Messages, `tool_use`, images inside `tool_result`), `gemini` (`streamGenerateContent?alt=sse`, `functionDeclarations` as `parametersJsonSchema`, frame nested in `functionResponse`) and `compatible` (chat completions at `base_url`; the frame follows the tool messages as a user message, and plain http is refused except to localhost, because the key travels in a header). Default models are the ids of the price table (`gpt-6.2-sol`, `claude-sonnet-5-5`, `gemini-3.8-flash`); `compatible` has none, so set `model`; it is billed by the cost the endpoint reports (OpenRouter's `usage.cost`), so a cap above 0 is required. A turn the model answers in plain text, with no `done`, ends as `Outcome::Said` with that text (`Engine::take_text`). The conversation is provider-neutral and rendered into each provider's request every round; only the newest screenshot stays in it, a task that ended on `done` or `ask_user` has its open calls answered before the next request, and the provider's own opaque items (OpenAI reasoning items with `encrypted_content`, Gemini signed parts) go back untouched, which stateless mode needs. Each round runs on a blocking thread and sends `Chunk`s as events arrive, so a call runs while the model writes the next (OpenAI and Anthropic stream arguments; Gemini sends a call whole). A stream that ends before its terminal event is an error and never runs a half-written call; a stopped task drops the tool receiver. An already-sent metered response can drain within the existing HTTP deadline to record late usage, but it cannot run more tools or start another round. Consent is required to build the engine and is checked again before sending a new round (`highdive_core::provider_consent`). Keys come from the Secret Service entry the settings page saves (`core::secret`: attributes `application highdive` and `provider <engine>`, the engine being `openai`, `anthropic`, `gemini` or `compatible`; read on a thread of its own because it runs its own runtime), then `OPENAI_API_KEY`, `ANTHROPIC_API_KEY`, `GEMINI_API_KEY` or `HIGHDIVE_COMPATIBLE_API_KEY`; a key has no Display, a redacted Debug, and sits only in a request header. Anthropic cache writes are counted at the input rate (the price table has no write row). Tests replay recorded event streams (`engine/keyed/fixtures/`, shaped as the vendor docs show them); `HIGHDIVE_LIVE_KEYS=1 cargo test -p highdive-agent --lib live_keys -- --ignored` sends one tiny real request per provider that has a key.

### Codex engine

`engine::codex` starts `codex app-server --stdio` (JSON-RPC lines) only after `codex_consent = true`. It finds `codex` from `codex_path` or the usual install folders (a GNOME launcher has no shell PATH) and puts that folder first on the child PATH so the npm shim finds node. MCP servers from the user's config cannot be disabled by a thread, so the app-server is started with `--disable` for the risky features (plugins and apps remove the bundled servers) and `-c mcp_servers.NAME.enabled=false` for each server `codex --disable plugins --disable apps mcp list --json` reports as enabled; a name that is not a plain TOML key stops the launch. Verified on the installed CLI (0.178.0): without the overrides `thread/start` starts all of them (`mcpServer/startupStatus/updated`), with them none. A blanket `-c mcp_servers={}` does nothing. It never opens Codex's
credential files; the CLI uses its own ChatGPT login, and `OPENAI_API_KEY` is removed from the child so no API billing
happens by accident. One ephemeral thread per session (`thread/start`: read-only sandbox, approval `never`, no environments,
web search off, Codex's shell, MCP, apps, plugins, hooks and multi-agent features disabled (see above), only the catalogue as dynamic tools),
one `turn/start` per request with the focused-window frame as image input. `item/tool/call` for a name outside the catalogue is
rejected; every known call goes to `ToolHost::call`, which must pass the action-safety executor. Any approval request or thread item
other than a message or catalogue call (command, file change, MCP, web search) is refused and the turn is interrupted.
Tests replay JSON-RPC transcripts from `crates/core/src/engine/codex/transcripts/`. The live smoke needs the owner's Codex:
`HIGHDIVE_LIVE_CODEX=1 cargo test -p highdive-core live_model_list -- --ignored`.

`agent::codex` connects it to the registry: `tool_specs()` registers the catalogue (and nothing else) as the thread's dynamic tools, `Host` implements `ToolHost` over `Tools` (schema parse, executor, verification, a fresh PNG frame on every result, the 40-step limit, `done` and `ask_user`) and `ask()` sends one request with the first frame, counts the plan turn on the server's acknowledgement and returns the same `Outcome` as the key-based loop. Codex makes one call per round trip, so a batch is one call there. The end-to-end test `codex::tests` plays a scripted app-server (handshake, `thread/start`, `turn/start`, tool calls, `turn/completed`) against the fake desktop.

The config example describes the current daemon. Its `codex` string grants no authorization to share anything.
The [release plan](../openspec/ROADMAP.md) requires independent Highdive consent before any request reaches an engine, and the default
engine is the user's Codex through its app-server with shell, MCP and file-write disabled. See [provider retention](PRIVACY.md).

All tools and reflexes must use one policy before desktop input or direct system calls. Release benchmarks must inject paced audio into that same path and verify effects. Recorded finals and simulated wheel events cover isolated regression checks only.

## Linux desktop adapters

The executor can use `highdive_desktop::adapters` traits to query current capabilities.
Injection alone leaves `physical_input` false. EIS chords take Linux evdev
codes and release them in reverse order. A successful dispatch means the
connection flushed. Verify the effect in the target application separately.

Run `highdive setup screen` once to replace an input-only or revoked grant.
Allow pointer, keyboard and monitor access and remember the selection.
Setup omits the old token, requests persistence until revoked, reports the
monitor count and closes the session without connecting to EIS. It leaves
the previous token in place if the fresh grant is incomplete or temporary.

`Desktop::start` and `PortalSession::open(Authorization::Restore)` restore
the same combined RemoteDesktop v2 and ScreenCast session with an embedded
cursor. They rotate the token under `$XDG_STATE_HOME/highdive/` (default
`~/.local/state/highdive/`). Missing or partial access stops the request
without a second attempt. Only the EIS adapter needs the descriptor from
`take_eis()`. Keep the session open during use and close it explicitly.
EIS dispatch requires a single-use executor authorization for the exact
physical event and target. Raw clicks and chords require confirmation.

On GNOME 50.1 Wayland with a remembered combined grant, run
`HIGHDIVE_LIVE_PORTAL=1 cargo test -p highdive-desktop gtk_delivery -- --ignored --nocapture`
in an isolated session. The fullscreen GTK4 window checks a move and click
at (307, 223), downward wheel input and F8, in order. The separate
`restore_combined_live` check requires a grant that includes a monitor.

Three EIS wheel notches moved a test page 360 px in native Wayland Chrome
and Electron and 240 px in fresh XWayland windows. The first notch can be
lost on XWayland. Keep the existing portal wheel path for debug scrolling.
Its Chrome test measured 0 → 360 → 0 on both backends.
