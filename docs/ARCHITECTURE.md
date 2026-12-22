# Architecture

The Linux launcher starts the daemon and a separate Qt Quick status bar. The seven
[workspace crates](../Cargo.toml) divide responsibility: `cli` owns the launcher, typed and voice entry points;
`core` owns configuration, the control protocol, authorization and supervision; `agent` owns
providers, the tool catalogue, verification and the task loop; `desktop` owns capture and input
adapters; `voice` owns speech recognition and local synthesis; `ui` draws the bar and Settings;
`bench` measures replay. Local reflexes do not require the model.

Follow a [task from request to receipt](WORKFLOW.md#who-decides-what), then see [action authorization](#action-authorization)
and [frames for models](#frames-for-models) for the boundaries. When a command below uses `xvfb-run -n 187`, choose a free display for each concurrent run.
The [compatibility matrix](COMPATIBILITY.md)
separates fixture coverage, historical hardware measurements and remaining release checks.
Display geometry, labels and model plans are observations, not user authorization.

## Dependencies

The table explains dependency choices. [Cargo.lock](../Cargo.lock) pins the Rust packages; native tool and machine versions below are reference measurements, not minimum supported versions unless marked.

| Dependency | Reference version | Why | Alternative |
|---|---|---|---|
| gtk-launch (optional) | 3.24.52 | Activate a D-Bus application by desktop ID with a graphical launch context. The first matching XDG file must be the authorized entry. | `gio launch` with the exact path when GTK is unavailable or the ID cannot be safely resolved |
| xclip | 0.13 | X11 clipboard text and target formats | native X11 selection owner |
| wl-clipboard | 2.2.1 | Wayland clipboard text and MIME types | native Wayland data device |
| highdive-core (workspace) | 0.1.0 | Require a single-use authorization at the desktop boundary | Separate safety crate |
| Rust standard library | 1.100.1 | CLI arguments, scoped decoder thread and bounded audio queue | clap if the CLI grows |
| tokio | 1.54.2 | Linux daemon loop, signals, bounded focus queries, the `codex app-server` child process and app/URL launches | async-std |
| tempfile | 3.27.0 | Atomically publish settings, private portal tokens and the daily spend totals, and isolate config and runtime paths with automatic cleanup | std::env::temp_dir with manual cleanup |
| serde | 1.0.230 | Derive typed config defaults and serialization | Manual table conversion |
| toml | 1.2.3 | Read the settings file and write its first version | toml_edit |
| toml_edit | 0.25.21 | Change settings in place: the user's comments, order and spacing in config.toml survive a save (already in the lock through proc-macro-crate) | toml (rewrites the whole file, drops comments) |
| rustix | 1.1.6 | Peer UID checks, monotonic EIS timestamps and the no-replace rename of `script`'s move | nix |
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
| zbus | 6.6.0 | AT-SPI focus/element queries, the Shell extension, MPRIS and Secret Service access | separate per-service clients |
| Node.js (manual test only) | 24.21.0 | Read Chrome scroll offsets through DevTools with built-in WebSocket | Playwright |
| PyGObject + GTK (manual test only) | 3.56.2 + 4.22.4 | Observe Wayland wheel events and actual page movement | Manual browser check |
| cpal | 0.18.2 | Capture default microphone audio | PipeWire directly |
| earshot | 2.0.0 | Detect speech boundaries on 16 kHz frames | WebRTC VAD |
| hound | 3.5.1 | Read PCM WAV fixtures | wav_io |
| ureq | 3.6.0 | Blocking HTTPS download of model files with Range resume (no gzip, so offsets stay byte-exact); the key-based engines' streamed requests (read on a blocking thread, no second HTTP stack) | reqwest, curl subprocess |
| tokio-tungstenite + futures-util | 0.28.0 + 0.3.34 | Stream Flux audio over TLS with Tokio deadlines and read JSON turn events via serde_json | External websocat process with separate key handling |
| rustls | 0.23.49 | TLS for ureq with the ring provider, avoiding aws-lc-rs and its C++ build | native-tls, aws-lc-rs |
| rhai | 1.27.0 (MIT OR Apache-2.0; features `no_module`, `no_closure`, `no_time`, `serde`; its `smartstring` dependency is MPL-2.0+, used unmodified) | Interpreter of the `script` tool: pure Rust, no file, process or network access unless registered, with operation and size limits | Lua (mlua) needs C and a library set to strip; rquickjs or boa are larger; a shell or Python gives the whole system; WASM needs a compiler for what the model writes |
| `gio trash` (libglib2.0-bin) | 2.88 | `script` deletes into the desktop's trash, or fails | the `trash` crate (marked unmaintained) |
| sha2 | 0.11.3 | Check each downloaded model file against its pinned SHA-256 | Hand-written hash |
| flate2 | 1.1.11 (already in the lockfile through other crates) | Unpack the Moonshine library wheel, a zip file, in `setup library` | Shelling out to unzip, bsdtar or python3, which a minimal system may lack |
| libloading | 0.9.1 | Resolve the local Moonshine C ABI on demand | Link at build time |
| Tesseract (optional Linux executable) | 5.5.0 tested | Local OCR via stdin in the voice language and English, one CPU thread | ocrs; PaddleOCR adds another inference runtime and model conversion. |
| Piper (piper-tts) | 1.9.2, CPU ONNX Runtime 1.32.0 | Local synthesis in the voice language in a cancellable child process | eSpeak NG alone |
| aplay (alsa-utils) | 1.2.15.2 | Stream raw mono PCM from Piper without a temporary file | PipeWire pw-play |
| Moonshine Voice | 0.1.6 (ABI 30000) | Local streaming transcription in the voice language | whisper.cpp |
| whisper.cpp (optional, downloaded on click) | release b5907 | Local whisper-cli, in-memory WAV pipe; the official Ubuntu build picks its CPU code at run time, so it needs no AVX2 | Moonshine streaming; building it from source on the user's computer |
| Qt Quick / QML | 6.10.2 locally | Render the Linux bar and its Unicode text | Slint |
| cxx-qt | 0.10.0 | Expose Rust signals and queue updates on the GUI thread | Handwritten QObject |
| cxx-qt-build | 0.10.0 | Compile the bridge and embed the QML module | CMake |
| cxx-qt-lib | 0.10.0 | Start the GUI application and QML engine | Custom C++ entry point |
| cxx | 1.0.206 | Rust/C++ types used by the generated bridge | Manual C ABI |

## Daemon settings

`highdive daemon` creates `$XDG_CONFIG_HOME/highdive/config.toml` on first use
(fallback `$HOME/.config/highdive/config.toml`). Missing keys use the defaults in [the core configuration](../crates/core/src/config.rs); common settings are shown here.
Older files can keep their `language` entry; it no longer selects a voice, interface or model.

```toml
voice_model = "" # off, or tiny, small, medium, whisper or deepgram-flux (with a key, sends speech to Deepgram)
whisper_model = "base" # tiny, base, small, medium, large-v3-turbo, or the absolute path of your own ggml file
spoken_replies = true # false keeps replies on screen only
voice_activation = "hands-free" # or push-to-talk
talk_hotkey = "Super+Alt+Space" # non-empty, push-to-talk only
type_hotkey = "Ctrl+Alt+Return" # non-empty: opens the text box from idle; also `highdive type`
engine = "" # none chosen, nothing is sent; codex, openai, anthropic, gemini or compatible
model = "" # key-based engines: the provider's model id; empty uses highdive's default
base_url = "" # compatible API root, before /chat/completions; HTTPS (HTTP allowed on loopback)
# codex_path = "/path/to/codex" # not written by default; otherwise PATH, ~/.local/bin, ~/.nvm/versions/node/*/bin, /usr/local/bin
speed = "faster" # faster or smarter: Codex reasoning effort low or high per turn
approvals = "dangerous" # never skips the confirmation with a stoppable announcement
pointer_speed = "instant" # instant, fast (200 ms), normal (600 ms) or slow (1.5 s)
teach_me = false # when on, show instead of taking input actions
daily_spend_cap_cents = 500 # for key-based providers; 0 allows no paid request
double_escape_ms = 600 # two Escape presses this close stop the agent; 0 turns it off
```

The consent keys of earlier versions (`codex_consent`, `provider_consent`, `deepgram_consent`), `daily_spend_cap_usd` (which held cents), `stop_hotkey` and `diagnostics` still parse. An old file that had not agreed to share with its engine reads as `engine = ""` (Flux without consent reads as no speech model). The next write stores that and drops the old keys, keeping comments.

## Linux control socket

The daemon locks `$XDG_RUNTIME_DIR/highdive/` (0700) and listens on `control.sock`
inside it. Tokio reads Linux SO_PEERCRED before dispatch. Only peers with the
daemon's effective UID may send requests. Send `{"command":"status"}` followed
by a newline to receive `{"status":"running"}` followed by a newline.
Each request line must arrive within 30 seconds and fit in 4096 bytes including the newline. Only the timing reply has a larger read limit of 96 KiB.

Starting a task. `{"command":"ask","request":"..."}` hands the request to the agent worker and keeps the
connection open: the daemon writes `{"event":"call","text":...}` before each tool call,
`{"event":"result","ok":...,"text":...}` after it, `{"event":"approve","text":...,"id":N}` when the trusted prompt needs the
user, and finally `{"event":"end","kind":"done|asked|said|paused|stopped|refused|failed","text":...,"success":...}`. The client
answers an `approve` line with `{"command":"approve","id":N,"yes":true}` (see Confirmation on the bar); no answer for 60 s, or a hang-up, is a no. A hang-up
also stops the task. Requests run one at a time on the worker's own thread and at most one
waits behind the running task: a further request is refused at once with an `end` of kind
`failed` ("the agent is busy"), so noise or a fast talker cannot line up a queue of stale
commands. Stop and pause do not queue. Startup failures include no chosen provider,
a missing provider key where required, or an unavailable desktop backend. API tasks also away from this computer also need a positive
daily cap. See [engine selection and session checks](../crates/agent/src/live.rs).

## Linux voice status bar

![Reference capture of a completed local scroll during replay](status-bar.png)

The stills here and in [the bar screenshot set](screenshots/bar/en/) illustrate individual states. They do not establish live speech or provider accuracy.

Build with `qt6-base-dev qt6-declarative-dev`. For the desktop install
`qt6-qpa-plugins qml6-module-qtquick qml6-module-qtquick-window qml6-module-qtquick-shapes qml6-module-qtqml-workerscript`
(the tests also need `libglib2.0-bin gsettings-desktop-schemas`, which the text size and contrast checks read)
and XWayland. Windows builds a stub and requires no Qt installation.

Run `./run` from a checkout, or launch the built `highdive` with its sibling `highdive-ui`. There is no release installer. The default launcher starts the daemon and the sibling Qt executable, or routes to a running session. To supervise each process separately, run `highdive daemon` and then `highdive-ui`. The bar uses Qt xcb with a non-focusable override-redirect window; it expands and collapses with task, input and reply state. The separate text editor can take focus. The microphone button starts a local `highdive listen --bar` process whose lifetime is tied to a pipe held by the bar. See [task order and status transitions](WORKFLOW.md).

Stopping. `{"command":"stop"}` and `{"command":"pause"}` reach the daemon's `Supervisor` (core, one handle shared with the agent's tools) and
interrupt the speech worker, so they never wait for the worker, the engine or the bar; the reply is `{"acting":true}` when a task was running and
`{"acting":false}` when no task was running (speech still stops). `highdive stop` sends the first one and exits 0 when it
stopped a task, 1 when idle, and 2 on a daemon or transport error. Do not treat an error as permission to start listening.

The UI sends `{"command":"subscribe"}` and gets the running reply followed by
live events. A voice producer opens `{"command":"listen"}` on a separate socket,
sends push edges, mic levels and partial text, then sends a reflex result like `{"event":"heard","text":"Scroll down.","done":true}`
after routing. For an agent turn the daemon broadcasts the final transcript before dispatch. When nothing may act, it sends `{"event":"retry","text":""}`
instead (empty text: audio was lost mid-command; otherwise the text that was heard)
and the bar asks the user to say it again. A heard/reflex result describes the local command outcome, not proof that a model task achieved its goal. The daemon
forwards results to current subscribers only, sends `{"event":"listening"}`
while a session is active (including to new subscribers), and emits
`{"event":"idle"}` on the last producer disconnect. Streams can wait indefinitely
between frames. The bar keeps the last two completed exchanges in memory and shows them alongside
the current turn. It collapses eight seconds after the reply or playback ends. Daemon shutdown ends the UI. Voice commands can run without the bar; agent turns and daemon Stop still need the daemon.

## Local spoken replies

Put `piper` from `piper-tts` and `aplay` on the daemon's PATH. Run
`highdive setup voice download tts` once. Setup resumes partial downloads and verifies
the pinned voice model and its config for the voice language under `$XDG_CACHE_HOME/highdive/piper`
(default `~/.cache/highdive/piper`); `highdive setup voice download tts es` names another language. One voice per
language is pinned (English: Amy, 16 kHz; the others in `piper.sha256`) and the player takes its sample rate from the
voice's own config. The voice worker checks the model and config before use. A reply in a script the voice
cannot read (Arabic letters under an English voice, say) is not spoken, and Latin text under a voice of another script
is read by the English voice if installed. A language with no Piper voice (Tagalog) stays silent: replies remain on screen. Missing binaries or assets leave text available. Synthesis uses
stdin and a pipe to ALSA. Only explicit setup downloads assets. Use headphones for
hands-free operation because the microphone has no echo cancellation.

`highdive timing` reports `transcript_final` and `first_reply_text` relative to speech end.
Subtract their elapsed times for the interval through receipt of the terminal reply.
In a previously recorded i7-2600 fixture run the fake greeting took 1.79 ms through the socket. In Xvfb a synthetic
push event reached Listening pixels in 4.22 ms. Interrupting two stand-in child
processes took 6.39 ms through reaping. These measurements exclude the live hotkey,
remote inference and audio device buffering.

## Asking the agent

`highdive daemon` runs the agent worker (`agent::live`): on the first request it prepares the configured engine (Codex app-server or a provider API) and the desktop backend (portal and Shell extension under GNOME Wayland, X11 otherwise). A subsequent request may reuse the session if its settings and consent are still current. `highdive ask <request>` sends one request over the control socket, prints `> tool {args}` and each result as the agent
works, asks `Allow ...? [y/N]` in the terminal when the policy needs the user, reads the answer to an `ask_user` question from stdin and
prints the summary; its exit code reports the terminal outcome, not independent proof of real-world success. The voice commands process routes a complete, confident, nonempty final that is not a reflex
(stop, cancel and pause go to the supervisor; scrolling, volume and media are handled locally, see Reflexes) to the same path, except that a hands-free affirmative is ignored; with no terminal, use the bar or a typed answer for confirmation (see Confirmation on the bar); questions stay on the bar. The daemon also
broadcasts a `{"event":"status","state":"working|checking|recovering|queued|unqueued|paused|stopped|done|failed|question","text":...}` line to subscribers, which the bar shows as its status
line (current action while working, then the summary or question for 8 s).

The portal path binds the granted monitors (the focused window's monitor picks the stream) and needs a user-granted GNOME session; see [Monitors and rotation](COMPATIBILITY.md#monitors-and-rotation). Component fixtures and the historical [portal checks](#linux-desktop-adapters) do not establish a full agent run on every supported compositor. Check the X11 route with
`cargo test -p highdive-agent --test live --no-run` and then, with the printed test binary,
`xvfb-run -n 187 dbus-run-session -- env -u WAYLAND_DISPLAY XDG_SESSION_TYPE=x11 HIGHDIVE_TEST_XVFB=1 <binary> --ignored --nocapture --test-threads=1` (both tests use one window title, so they must not overlap):
a scripted engine behind a real daemon socket clicks and types into a GTK 3 window (`tests/fixtures/window.py`) and the test checks
the AT-SPI read-back, `read_text` and the window's own log. A second test drives `Tools` directly, presses the Greet button and sets the entry by element id, and checks that the X pointer stayed where the test parked it.

## Reflexes

`core/src/commands.rs` matches the exact phrases that count as reflexes. They are data files, one per language
(`core/src/reflexes/<code>.txt`, `kind: phrase` lines, already normalized): English is always active and the
voice language's own table is added to it. Stop, cancel or pause
(always; they go to the supervisor), scroll up or down, volume up or down, mute, and play/pause, and yes or no for a prompt.
The tables for languages other than English were written without a native-speaker review; a word that starts ordinary sentences
does not belong in one, because a partial transcript that equals a phrase halts the task. Matching folds Arabic diacritics and alef forms.
The physical Stop button, Escape twice, `highdive stop` and the shortcut work whatever the language.
The whole normalized transcript must match, not just a word inside it. A bare "pause" is always the agent's pause; only a phrase that names the media ("pause the music") is the player's. Scroll, volume and media
run in the voice process through `instant_scroll` and `instant_control` (one executor, scope of that one command),
and volume and media call `agent::control::volume` and `media`, the functions behind the agent's own tools, so a denial sends nothing and
no model or network is involved. Quoted, negated or longer sentences ("she said stop", "stop the music", "turn the volume up to fifty") are not
reflexes and go to the agent. The fixed reflex set and routing are implemented in [commands](../crates/core/src/commands.rs) and the [voice router](../crates/cli/src/router.rs); stop and pause do not require a model. Moonshine's keyterms were not extended with the stop
words, because a boost cannot be shown safe without speaker data (agent not hearing "stop" is covered by the button, Escape and `highdive stop`).

## Confirmation on the bar

When the executor needs the user (a commit-like input or code launch) the worker numbers the prompt (`Link`, ids start at 1 and
never repeat in a daemon) and sends `{"event":"approve","text":...,"id":N}` to the asking client; `text` is the action and what it lands
on in words (`prompt()`: the key chord or click, the element's role and name, the window's app and title; for an open, the resolved app,
URL, file or folder; typed text is never shown). The daemon registers that one open prompt and broadcasts
`{"event":"approval","id":N,"text":...}` to the bar, which shows the text on its sheet with "Don't allow" (first) and "Allow" (`Pill.qml`; both ignore clicks for 400 ms after the sheet appears) and sends `{"command":"approve","id":N,"yes":true|false}` on a connection of its own.
A typed answer sent with `say` is matched against the open prompt by `VoiceBus::route`. It accepts whole answers such as
"yes", "allow" and "no"; "ok" is not an answer. With no open prompt the same words are ordinary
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

Run `highdive settings` or use the bar’s gear to open [SettingsPage.qml](../crates/ui/SettingsPage.qml). The control request is `{"command":"open","page":"settings"}`: exit 0 if a bar accepts it, 1 if no bar listens, 2 if the daemon cannot be reached. Closing Settings does not quit the bar.

[Preferences](../crates/ui/src/settings.rs) reads the supported
settings from the core; `change_settings` validates the edited values before saving them with `toml_edit`.
Comments and layout survive an edit. Settings covers provider, destination, model, approvals,
Teach me, pointer speed, voice activation and model, spoken replies, API cap (dollars in the UI;
integer cents in the file), and subtitle styling. The speed selector applies to Codex only.
Choosing a provider is the consent to send to it, and switching clears the saved model. A file's obsolete language entry does
not select another interface, speech model or OCR language.

**Keys.** A key saved in Settings goes to the desktop's Secret Service, not `config.toml`.
[Keyed session setup](../crates/agent/src/live.rs) reads the selected provider's key before a
task; the documented provider environment variable is a fallback. A compatible endpoint can run
without a key, but still needs a model ID and a base URL, and a positive API cap unless it is on this computer. The
[keyring fixture](../crates/core/src/secret/tests.rs) does not require a user's real credentials.

**Speed tier.** `speed` is Codex's reasoning effort for each turn (`turn/start` carries `effort`: faster is `low`, smarter is `high`), read before every request like `teach_me`, so a change applies to the next task on the same warm thread.
No cross-engine latency or accuracy advantage follows from this setting. The real-engine benchmark is separate from the scripted suite.

**Pointer speed.** The default is fast. Existing settings take precedence. The first glide reads the desktop position where available. Each eased motion sample passes through the executor. A drag checks the destination before pressing and holds the button across motion samples. Dropping the drag releases it on error or cancellation. The final move checks the destination again.

The agent has no pointer of its own and never hides the owner's: on GNOME Wayland EIS moves the one seat pointer, so the owner sees it move. Bridge 7 tracks that use. The first move of a pointer action records where the owner's pointer was, and when the action is verified the daemon calls `PointerRelease`: the extension warps the pointer back, but only if it is still at the point the agent moved it to. Motion from a device with a physical node while the agent holds the pointer clears the record without warping and signals Stop (`PointerTakeover`). This is a limited takeover signal and does not establish physical provenance for all devices. The record expires after 60 seconds and on owner loss. Nothing is tracked during accessibility actions, so the owner's mouse never stops them. Below bridge 7 the pointer is neither tracked nor restored and `highdive doctor --gnome-bridge` says to sign out and back in. The previous bridges (up to 6) drew a pointer image and inhibited the native one; that mechanism is removed.

On X11 and older GNOME bridges the Qt overlay renders the same icon. The older bridge leaves the normal pointer visible. On Wayland, the capture stream requests a hidden native cursor. Protected frames mask the Shell actor or the verified UI window. A drawing already in the frame continues to block input to its hidden pixels.

Previously measured on Xvfb (`... --test x11 -- --ignored pointer_glides`, three runs): a 600 ms glide passed through at least 12 distinct points in a steady line, finished in 0.55 to 1.5 s, and the instant move took one jump in under 150 ms.
Xvfb UI tests (`crates/agent/tests/ui.rs`): the page by keyboard saves a choice and keeps the comments in the file, refuses a white-on-white subtitle pair with nothing written, saves Bigger, closes on Escape; a missing keyring is shown and the key is nowhere in config.toml.

## Stop controls

Stop works while the agent is planning, waiting for a model or acting, and never waits for a model reply. Five routes end in the same
`Supervisor` (`highdive_core::supervisor`; `stop` is final for the task, `pause` keeps it for "continue"):

| Route | Path | Where |
|---|---|---|
| Spoken stop, cancel, pause | `commands::reflex` matches the whole normalised utterance (English plus the voice language; `core/src/commands.rs`) on the final and on every partial the recognizer shows, then `{"command":"stop"}`; the text never goes to an engine | `cli/src/router.rs`, `Recognizer::on_partial` |
| Stop button | The square Stop control in [Pill.qml](../crates/ui/Pill.qml) calls the daemon from the UI. The keyboard and microphone buttons are separate. | `crates/ui` |
| Escape twice | `double_escape_ms` (600, 0 = off, read at each press so Settings applies at once): XInput2 raw key press events on the root window, so nothing is grabbed and the app still gets both; a press from the XTEST device (our own injection) is ignored, so the agent pressing Escape twice cannot stop itself. On X11 only; GNOME Wayland shows a client no physical key events, so the Shell extension reports each fresh Escape press (below) and the same rule runs on it, minus the agent's own recorded Escapes. Another Wayland desktop, or an extension older than version 3, gets a printed notice and keeps the button, the spoken stop and `highdive stop` | `desktop/src/keys.rs`, `agent/src/live.rs`, `agent/src/portal.rs` |
| Start shortcut again | The push-to-talk key's edges go through `highdive_core::start_key::start_key` before the recognizer: a press while a task runs is `stop` and is swallowed with its release, otherwise it starts listening as before (no daemon counts as idle). `talk_keys` wraps the receiver of `desktop::hotkey::push_to_talk`. Hands-free has no key; `highdive stop`, bound by the desktop to any shortcut, does the same: exit 0 when a task was stopped, 1 when idle | `core/src/start_key.rs`, `cli/src/main.rs` |
| Desktop stop shortcut | Bind `highdive stop` in your desktop. The daemon registers no stop shortcut of its own. The listening process uses the GlobalShortcuts portal for the separate talk/type bindings. | [portal shortcuts](../crates/desktop/src/hotkey.rs) |

A stop belongs to every request queued when it arrives, not only the running one: each request takes `Supervisor::stops()` when the daemon queues it, and
the worker ends it as stopped without starting it if the count moved (`Supervisor::stop` moves it; a client hanging up uses `stop_current` and moves nothing). The
worker resets the state first and compares after, so a stop between queueing and the reset is never lost; a stop with nothing queued or running (the Escape watcher) still does not leak into the next request.

What a stop does inside the worker (`agent/src/serve.rs`): the approval wait looks at the supervisor every 20 ms and answers no; the Codex
turn (`engine::codex`, `ToolHost::stopped`) sends `turn/interrupt` and returns instead of waiting for the model; every tool call reads the
supervisor before its executor (so streamed and late calls are refused); and if the task has not ended 50 ms after the stop it is dropped
and its session rebuilt, so an engine that ignores the interrupt cannot keep the task alive. A task begins with a reset, so a stop belongs to
the task it stopped.

Previously recorded on the reference machine (debug build under load, not a release guarantee): socket `stop` to the end of a task whose agent never
answers 56 ms (the 50 ms wind-down, then the end); stop with an approval prompt open 20 ms; second Escape (real XInput2 events on Xvfb) to the
supervisor stopped 1.1 ms, and to the end of a hung task 52 ms. The budget is `bench::budgets::STOP_MS` = 200. For a spoken stop add the
recognizer: end of speech to the text, Moonshine tiny, paced replay of the "Open YouTube" fixture, debug build: partial 153 ms, final 343 ms
(and 430 and 402 ms for the other fixtures, which had no partial: the existing backlog rule skips a partial when the decoder could not
finish it before the next frame, always on a cold model). So end of word to input halted is about partial or final plus under 60 ms, i.e.
about 210 ms at best and 400-540 ms on a final; a Medium model decodes too slowly to offer partials, so use the button, Escape or
`highdive stop` when that matters. Reproduce with
`xvfb-run -n 187 env -u WAYLAND_DISPLAY XDG_SESSION_TYPE=x11 HIGHDIVE_TEST_XVFB=1 cargo test -p highdive-desktop --test keys -- --ignored --nocapture`,
`... cargo test -p highdive-agent --lib double_escape -- --ignored --nocapture`, `cargo test -p highdive-agent --lib serve -- --nocapture` and
`HIGHDIVE_MOONSHINE_EN=tiny cargo test -p highdive-voice partials_vs_final -- --ignored --nocapture`.

## Voice debugging

On Linux, choose a speech model in Settings → Voice. New installations start with recognition off. Local models require installed assets. The microphone uses the saved choice. File transcription and replay only accept local models.

Deepgram Flux requires push-to-talk and the `deepgram` Secret Service key; choosing it is the permission to send audio. Each detected utterance opens a new [Flux v1.5](https://developers.deepgram.com/docs/flux/migrate-to-v1-5) connection on the decoder thread. It sends mono 16 kHz linear16 in 80 ms chunks to `wss://api.deepgram.com/v2/listen`. [Manual endpointing](https://developers.deepgram.com/docs/flux/force-end-turn) uses `eot_threshold=1.0`, sets the silence timeout to 30 seconds (beyond the 20-second hold limit) and sends `ForceEndTurn` on release. Only a manual final for the first turn can reach the usual plausibility and routing checks. A timeout, gap or failed stream asks for a repeat. There is no automatic cloud fallback or retry. See [audio sharing](PRIVACY.md) for billing and permissions.

Run `cargo test -p highdive-voice --release english_commands -- --nocapture` with the
Moonshine library and model installed to compare whole transcripts against the six synthetic
English commands. A skipped model check is not evidence of recognition quality.

Moonshine receives the common English action phrases (English only: their spelling means nothing to
another language's tokenizer) and up to 256 visible app names from desktop entries, in English
or the voice language (`Name` and `Name[xx]`). These in-memory hints bias the recognizer; they do not
grant routing privileges. Clean synthetic clips do not establish accuracy across speakers or microphones.

**Voice language.** One `voice_language` setting (a code from `core/src/languages.tsv`, empty for automatic)
drives recognition, OCR, reflex phrases and the reply voice. Automatic means the system locale
(`LC_ALL`, `LC_MESSAGES`, `LANGUAGE`, `LANG`), or English when the language has no local speech model for
the chosen `voice_model` (`core/src/language.rs`; Whisper and Off keep any catalog language). The
availability of each piece per language is in [Voice languages](COMPATIBILITY.md#voice-languages);
`highdive setup voice languages` prints the same for this machine and Settings → Voice shows it.
A Moonshine size that is not published for the language gives way to the nearest published one, with
a note on stderr. A language with no Moonshine model is an error naming the languages that have one.
`HIGHDIVE_MOONSHINE_EN` overrides the size for English only. Deepgram Flux is English only and refuses
another language. Moonshine's repeat guard (`max_tokens_per_second`) is 6.5 for Latin scripts and 13 for
Arabic, Japanese and Chinese, as its documentation advises. The plausibility check counts characters per second
for Chinese and Japanese, where one character is a syllable or a word.

Linux builds need pkg-config and libasound2-dev. Run in the desktop session
with its XDG_RUNTIME_DIR for PipeWire. `highdive setup library` installs the Moonshine library: it
picks the official moonshine-voice 0.1.6 Linux wheel for this CPU (x86-64 for glibc 2.34 or newer,
aarch64 for glibc 2.31 or newer; Moonshine publishes nothing else), checks its SHA-256 from PyPI's
listing, and unpacks `moonshine_voice/libmoonshine.so` and `moonshine_voice.libs/*` (with ONNX Runtime)
under `$XDG_DATA_HOME/highdive/moonshine` (default `~/.local/share/highdive/moonshine`). Set
`HIGHDIVE_MOONSHINE_LIB` to a trusted library's absolute path to use another build. Models live
under `$XDG_CACHE_HOME/moonshine_voice/download.moonshine.ai/model/<size>-streaming-<language>/<dated
directory>` (default `~/.cache`), the layout of Moonshine's own Python package, so a copy fetched by
it is found. They use the eight files of the corresponding Moonshine model directory
(adapter, cross_kv, decoder_kv, encoder, frontend.model and frontend.weights
in ORT format, streaming_config.json and tokenizer.bin).
The daemon and the recognizer never download anything. `highdive setup voice download
tiny|small|medium|tts [language]` fetches the files of one model for the language (default: the voice
language in effect) from `https://download.moonshine.ai/model/<dir>/<quantization>/<file>` (voices
from huggingface.co/rhasspy/piper-voices). Each file goes to
`<file>.part`, resumes with an HTTP `Range` request after any dropped connection (a
server that ignores Range restarts the file, never appends at a wrong offset), is
read at most to its pinned size, and is renamed into place only if its SHA-256
matches the manifest in `crates/voice/src` (`models.sha256`, `piper.sha256`, `ocr.sha256`,
`wheels.sha256`). A mismatch deletes the partial file. Three
attempts without progress stop the download. Each pin is the SHA-256 of the file as the vendor
publishes it: the size and CRC-32C of every Moonshine file were checked against the vendor's
`moonshine-model-file-metadata` listing before it was added (Moonshine publishes no SHA-256), Piper's
come from the Git LFS object ids of the Hugging Face repository, the library wheels' from PyPI, and
Tesseract's from `tessdata_fast`. None was taken from an installed copy. The [Sandy Bridge CI recipe](../.github/workflows/ci.yml) explicitly downloads Tiny and transcribes an English WAV. That recipe is not a current availability check for every file or for Medium. The resume tests use a local server that cuts the connection
mid-file. A stalled read times out after 30 s. The English replay test skips if the
library or model is absent.

Low confidence: Moonshine's C API returns no token probabilities, so `Final.confident`
is a plausibility check on the transcript (`crates/voice/src/confidence.rs`): at least
250 ms of gated speech, 2 to 40 letters per second of speech, no word making up more
than half of four or more, and under one character in five outside letters, digits
and basic punctuation. A final that fails it is sent as `retry` with the heard text
("Heard: … say it again") and nothing acts, even if the text is an exact command.
The check does not catch a fluent hallucination: in a recorded Tiny fixture a reversed command over noise decoded as “I'm gonna go.” and passed. The current router can forward a plausible non-reflex final to the agent. An exact-match reflex classifier is **not** a general noise safeguard. Use push-to-talk or turn the mic off in noisy or private settings.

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

For whisper.cpp, set `voice_model = "whisper"` and `whisper_model`. Settings downloads
the pinned ggml sizes (from `ggerganov/whisper.cpp`, SHA-256 checked and resumable), or
takes your own `.bin` file. The program is found, not configured: `HIGHDIVE_WHISPER_CLI`,
else the build Highdive installed under `$XDG_DATA_HOME/highdive/whisper/`, else
`whisper-cli` on `PATH`. When none is found, Download also installs the official
[b5907 Ubuntu build](https://github.com/ggml-org/whisper.cpp/releases/tag/b5907) (x86-64 or
arm64; glibc 2.34, GLIBCXX 3.4.29 and `libgomp`), pinned by SHA-256. Other CPUs need their
own `whisper-cli`. `HIGHDIVE_WHISPER_MODEL` still overrides the model. Each command (up to 60 s)
is sent through stdin as PCM WAV for one final decode, including startup.
Whisper decodes in the voice language (`-l <code>`); an English-only model (`.en` in its name) is refused for any other. Long decodes can
still overflow the live queue if another command follows immediately.

Earshot forwards gated frames and up to 16 frames of onset history to a
scoped decoder thread. Hands-free input uses nonblocking sends to a 128-frame queue
(2.048 s). Push-to-talk buffers a full 20-second utterance plus onset history and an end marker. This covers keyring lookup and the Flux connection deadline. Flux partials drain buffered text independently of local decoder timing. The shortcut adapter filters repeats and cancels an active hold on session loss. A release checks for dropped audio even if no further callback arrives.

The voice client snapshots the daemon’s Stop generation and prompt ID at the start of input. It checks them before routing the final transcript. The daemon checks the original generation again at admission. Typed answers carry the prompt ID that was visible when the bar opened the input box. A late answer cannot authorize a different prompt.

Offline WAV replay can wait for capacity. The normal endpoints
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
no event and no request; the repo ships six English speech fixtures plus synthetic gate/noise tests.
Loud sustained noise can still open the gate — Earshot has no noise guarantee —
but it is bounded by the cap and filtered by the confidence rules before any
action.

Hands-free is the default activation mode, not automatic microphone permission: the listener must be started explicitly. In push-to-talk mode the started microphone stream discards frames outside a key hold. Audio during a hold can still include playback or background speech. One hold is one utterance: a pause
inside it does not split the command, and release finalizes at once unless
the cap already canceled the hold. The key comes from the XDG GlobalShortcuts portal (`crates/desktop/src/hotkey.rs`, GNOME 48+
and KDE), behind the `Hotkey` adapter trait, which reports press and release.
GNOME 50.1 serves the portal (version 1). A live bind asks the owner for a new
permission. Fixture tests use a fake adapter instead of requesting a desktop grant. If the desktop refuses the shortcut, `debug listen` fails
with a hint to set `voice_activation = "hands-free"`. A portal that drops the shortcut session
is registered again after 1 s, doubling to 30 s, with one line on stderr per outage. Hands-free listens
continuously through the gate. It does not reject
playback or background voices, so use it with headphones, and a spoken "yes" never allows an action there
(the router drops it; "no" and stop still work). Approve in the bar by clicking Allow or typing yes. Pressing the push-to-talk shortcut while a task awaits approval stops it, rather than opening a spoken approval path.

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
en0 runs per model gave the following wall times. Whisper Base
(single CPU thread) is impractical for live use on this machine.

| Model | Speech end to final | Excess over gate + final call |
|---|---:|---:|
| EN Tiny | 837–873 ms | 0.12–0.83 ms |
| EN Medium | 2.53–2.60 s | 0.10–1.05 ms |
| Whisper Base EN | 118–132 s | <0.1 ms |

## Request timing

On Linux, `highdive timing` queries the daemon with `{"command":"timing"}`.
Each model reply adds one line of numbers (milliseconds, input, cached, output and thinking tokens, actions; `?` where the engine does not say), never its content.
It prints up to 1,024 fixed milestones for the latest agent task with elapsed milliseconds since dispatch, round number and an omission count if truncated. See [task diagnostics](WORKFLOW.md) for outcome labels. Before the first agent task it prints elapsed milliseconds since speech ended and the increment since
the preceding recorded stage. Unused stages are omitted. Control requests
do not count as voice requests. Same-user producers can send
`{"command":"record","timeline":[["end_of_speech",0],["transcript_final",2500000]]}`.
The daemon accepts ordered stage names and monotonic nanosecond offsets only,
retains the latest 100 in memory and returns a null timeline before the first.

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

`highdive bench --tasks` runs 30 English tasks (web 12, files 5, settings 5, media 4,
messaging 4), through the real tool layer and agent loop against local fixture apps. It re-runs itself under
`xvfb-run` and `dbus-run-session` with `WAYLAND_DISPLAY` removed (`HIGHDIVE_BENCH_XVFB=1` marks that it did), so it
never opens a portal session and never touches the user's windows. Flags: `--engine fake|openai|anthropic|gemini|compatible`
(default `fake`), `--only <id part>`, `--json <file>`, `--list`, `--strict`. The Codex engine is
not implemented by the fixture harness; it is available to the desktop agent.

A task is data in `crates/agent/src/suite/tasks.rs`: the request, the fixture layout (rows of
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
with `--strict`. Selecting no tasks fails for either engine. A missing browser can cause a skip.
Xvfb uses `-noreset` to retain its keymap between X clients. Real engines need a key (Secret Service or the
environment) and obey the daily cap.

`HIGHDIVE_BENCH_TRACE=1` prints each call and its answer; set to an existing folder it also saves each screenshot
there. A fixture window must never be titled "Highdive ...": the X11 frame blanks those as the app's own windows.

## Scripts

[`run/script.rs`](../crates/agent/src/run/script.rs) runs Rhai on its own thread. The thread does the
file work itself and sends the worker only what needs it: each permission check (the same
`gate` as every effect, so approvals, Teach me and Stop apply) and each `tool()` call (the same
path as a grouped step). The worker never blocks, so Stop is seen inside an endless loop. Limits:
10 million operations, 60 s not counting approval prompts, 32 call levels, 4 MiB strings, 100,000
array items, 8,000 bytes of output. The thread reserves a 256 MiB stack because Rhai walks nested
values by recursion; only the pages used are backed. Closures cannot capture variables: a chain
of captures is not size-limited and overflows any stack. Moving across disks is not offered
(copy, then delete).

## Action authorization

The [tool gate](../crates/agent/src/run.rs) constructs a fresh executor for each proposed
effect. It checks the shared supervisor, Teach me setting, target and observed context.
A commit-like action or clipboard read asks by default; the never-ask policy announces a risky
action and leaves time for Stop before rechecking. A preview is bound to that exact action
and context. Credentials and card fields hand back; authorization cannot be reused.
See [the policy and its limits](SAFETY.md) and the [bar/CLI confirmation flow](#confirmation-on-the-bar).

The live desktop routes consume authorized effects for input and other tools; the voice router
and replay harness also use guarded local commands. A scope check cannot establish that an
action satisfies the person's overall intent, and Stop cannot roll back dispatched input.
Capture and UI are implemented and have separate [frame-sharing limits](PRIVACY.md).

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

On GNOME every model frame also takes its masks from AT-SPI (`filter::accessibility::protect`): visible password fields and notifications of the focused window, through Collection or, for GTK4 and Qt, a tree walk. A field that is found and cannot be masked blocks the frame. An application with no accessibility tree, a window that cannot be matched or a scan that outruns its 400 ms budget shows no known field, so nothing is masked and `mask_unknown` is counted. Both snapshots must agree on the masks. `Scene::window` is the compositor's window id: a change of window between snapshots is `changed_window`, `locate` refuses points for any other window or size than the last frame showed, pointer input gets no window identity (so the executor blocks it) unless that window is still focused, and element ids are stale once the focused window differs. Native X11 instead builds a root-sized black canvas from visible focused pixels; it does **not** use these GNOME password masks.

`highdive doctor` reads the running daemon's capture counts and total microseconds per stage
over its control socket. Ages at acquisition, filter completion and handoff are measured from
presentation. Denial codes count events and carry zero duration. Restarting clears the totals.
The first Codex turn includes image availability, a fixed reason on failure and the same totals.

- `Transform::from_portal` maps a stream's logical rectangle and rotation to pixels. Portal
  metadata describes the monitor, never the focused window.
- On native X11, `X11Desktop::grab` checks `X11::model_scene` before and after the root read. `filter::x11::snapshot` clips to focus ancestors and masks higher siblings, including override-redirect windows. Focused clients with shaped or unmapped ancestors may be refused, and so may 32-bit ones while a compositing manager owns `_NET_WM_CM_S<screen>` (only then can the server blend them with what is behind). With no compositor, a 32-bit window, such as any GTK4 toplevel, is captured. Root dimensions preserve pointer coordinates. Only focused pixels are copied to the black canvas. Coverage changes permit two retries with the same focus. The X11 path uses geometry masks and does not apply the GNOME accessibility password masks.
- `filter::accessibility::protect` asks AT-SPI for password and notification extents and fails
  on a lost bus, a foreign sender, an unexpected role or a full result page.
- `filter::gnome::Shell::snapshot` builds the GNOME Wayland `Scene` from our Shell extension
  (`gnome-extension/`): the focused window's frame rect, the buffer rects of windows stacked above it
  and the notification banner. It fails on an open overview, Shell popup menu or modal dialog, a translucent or missing/ambiguous focus,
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
[The element-map fixture](../crates/desktop/tests/manual/elements.mjs) is a manual check: on a private Xvfb, AT-SPI bus and Chrome profile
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
privacy masks (a mark never survives over a masked area) and never on the raw frame. The [tool catalogue](../crates/agent/src/tools.rs) and [dispatcher](../crates/agent/src/run.rs) consume these maps.

### GNOME Shell extension

`gnome-extension/` (GJS, GNOME 45 to 50, see [the evidence](COMPATIBILITY.md#gnome-shell-versions)) serves `io.github.marwanvx.Highdive.Windows1` at
`/io/github/marwanvx/Highdive/Windows` on `org.gnome.Shell`. `Snapshot()` returns the generation, whether the Shell covers the windows (overview, popup menu or modal dialog), notification banners, monitors (rect and scale) and visible windows bottom to top, each with id,
pid, frame rect, client content rect, buffer rect, monitor, focus, opacity and window type. Rects are
global logical pixels. `Changed(generation)` fires after layout, focus, stacking or monitor changes.
`Snapshot()` is geometry-only. A separate `Windows()` call returns (id, app class, title) to the local Highdive caller for window discovery and switching. Tool output can disclose app names to the model.

Trust model: the extension answers only the sender that owns `io.github.marwanvx.Highdive` at call
time (`Shell::connect` takes that name without queueing or replacement); everyone else gets
`AccessDenied`. `Changed` is sent to that owner only, never broadcast. This check identifies the local bus-name owner; it is not a guarantee that no other software running as that user can see window metadata.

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

- **GNOME** supports annotations from extension version 4. `Annotate(shapes json, ms)`, `ClearAnnotations()` and `Overlays() -> a(iiii)` (same owner-only trust check). `overlay.js` parses
  and validates the JSON (counts, ranges, label length), computes the drawing's bounding box and paints it with cairo into one `St.DrawingArea` sized to that box and added with
  `addChrome(actor, {trackFullscreen: false, affectsStruts: false})`. The actor is non-reactive, so clicks pass through it. It clears itself after the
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
config.toml, read before every request, an unreadable configuration stops the request) is enforced by `Executor::teach_me`: only `Observe`, `ClipboardRead` and `Display` effects run, every input, scroll, open, control and commit is denied whatever asked for it, and the tool result tells the model to show instead.
The catalogue still lists every tool in teach-me mode (the model learns from the refusal). `clipboard_write` is refused even with full access.

**Subtitles.** The bar shows the agent's replies (status lines: the call, the question, the `done` summary) in the style kept in config.toml: `subtitle_color` and `subtitle_background`
(`#rrggbb`, default `#f5f8ff` on `#161c26`) and `subtitle_size` (14 to 48 px, default 17); `config` refuses a file whose pair has a WCAG contrast under 4.5. The `set_subtitle_style` tool
(`color` and `background` from the fixed palette white, yellow, cyan, green, orange, red, black, navy, dark, grey; `size` 14 to 48; at least one) is `Effect::Display(Display::Subtitles)`: it
passes the executor (a stopped task is refused, teach-me allows it), `SubtitleStyle::patched` rejects an unreadable pair or an out-of-range size with the contrast in the message, and
`change_subtitle_style` rewrites config.toml atomically (temp file and rename, same permissions; the other settings, the comments and the layout of the file stay: `toml_edit` changes only the keys written).
Settings and daemon saves use a persistent `config.lock` beside `config.toml` until the entire edit is committed. If the writer stays
busy, a save returns a retryable error instead of indefinitely blocking the GUI or task. Ordinary reads do not take this lock;
first startup publishes complete defaults without replacing another process's file. The bar's `Status` object re-reads the style at
every status line and on start, so a change shows on the next reply with no restart; the bar grows with the size. The [Settings page](#settings-page) edits the same values.

A drawing never exceeds the screen: `overlay::fit` cuts it to the monitor (the union on X11) before the desktop sends it, and the extension cuts the actor to the stage again (`clip`). The extension places the actor with `place` and only the chrome options Shell 50 knows: it refuses an unknown one (`affectsInputRegion`) after adding the actor, which left an orphan per drawing that nothing ever removed (stacked "Click" markers that outlived a stop); a refused drawing is destroyed, and the nested test below draws, replaces and clears for real.

Tests: `gjs -m gnome-extension/test.js` (validation, bounds, clip, placement against a Shell that refuses unknown options, paint calls against a recording cairo), `cargo test -p highdive-desktop --lib filter` (fake extension on a private D-Bus connection, `blank`) and, in an
isolated Xvfb with the `highdive-ui` binary built (`cargo build -p highdive-ui`), `xvfb-run -n 187 env HIGHDIVE_TEST_XVFB=1 cargo test -p highdive-agent --test ui -- --ignored`: a scripted daemon draws a circle and a label, the test reads the
screen pixels, checks the window is override-redirect with an empty input region, blanks `own_windows` and finds nothing of the drawing left, then clears it.

Install and enable (once, owner's session; GNOME on Wayland finds new extensions only after re-login):

```sh
# From the checkout; choose the extension directory for your user session.
extensions="${XDG_DATA_HOME:-$HOME/.local/share}/gnome-shell/extensions"
mkdir -p "$extensions"
ln -s "$PWD/gnome-extension" "$extensions/highdive@marwanvx.github.io"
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
replay. Microphone listening is opt-in; the bar shows when its input stream is ready. WAV replay is not a microphone test.

The local scroll reflex accepts whole commands only; other confident requests can go to the agent. “Scroll”, “scroll down” and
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

The [tool catalogue](../crates/agent/src/tools.rs) defines what the model may ask for. The
daemon owns authorization and execution. Stop, cancel, pause and a handful of exact spoken
controls are local [reflexes](#reflexes), not model requests.

### Agent loop

The [shared batch handler](../crates/agent/src/stream.rs) parses calls, dispatches them through the executor and decides when to attach a fresh observation. Codex submits one callback at a time. The [keyed request loop](../crates/agent/src/agent.rs) can stream up to eight calls in order. Each effect still requires separate authorization. The `act` tool carries up to 20 actions in one call ([group](../crates/agent/src/run/group.rs)): each is parsed and run like a single call, proof of each effect is left out, and only focus, a short settle and whether the view moved are checked between them. The model gets one observation after the group; a Codex thread is not sent a view identical to the last one. Both routes use the same [tool policy](../crates/agent/src/tools.rs), interruption checks and completion rules.

A failed call, terminal reply or window handoff cuts off the rest of a batch. An observation that changes the native window identity also ends the batch, including the first identified window. The model must receive that observation before sending input to the new target. A failed screenshot does not trigger an immediate second capture.

Highdive chooses one launcher before dispatch. For D-Bus activation the ID must be dotted and contain only ASCII letters, digits, underscores and dots. Dashes can denote nested paths outside the flat inventory. The launcher never falls back to a second launch after dispatch.

A launch receipt means the OS accepted the request. After a focus timeout Highdive retains the resolved target, handler and any requested activation ID for this request. A subsequent screenshot or wait first checks the window inventory without activating anything. The first verified frame after a handoff fulfills a wait even on a static screen. A skipped batch tail cannot discard that image. A unique focused match must pass the normal frame and focus checks. A unique unfocused candidate can supply a short-lived handle for explicit selection. Duplicate IDs, ambiguous matches and conflicting focus cannot authorize a capture. An identical launch while pending returns the existing receipt without another OS launch. No task data is written to disk for recovery.
There is no small action budget: [progress](../crates/agent/src/run/progress.rs) pauses a task after 8 model turns that change no view and say nothing new, or when the same calls arrive 4 times with no change on screen. The safety ceiling is 200 actions, including observations; planning and terminal replies do not count. The keyed transport allows one additional billed round for a reply, and the Codex transport caps callbacks at twice the ceiling plus one. A provider or Codex that sends nothing for 90 s (scaled to the machine) is asked once more; a keyed request is repeated only if no byte of the answer had arrived. A new request resets the limits.

The last displayed frame binds pointer and keyboard input to its native window identity. Failed capture, encoding or transport invalidates that view. After observed focus loss, returning to the same window requires a fresh view. A window that takes focus within 3 s of the agent's own input becomes the target only after a fresh frame of it, and the window it left needs a fresh frame when focus returns; a focus change without such input is never adopted. Nothing depends on what kind of window it is. An unconfirmed launch blocks input until a verified handoff, but never refuses `done`. The agent tracks failed or unconfirmed actions within the request by window and call fingerprint; a successful matching retry clears one. Whatever is still open when the model calls `done` (or replies in text) is appended to the summary as `(unverified: ...)`: the action stands and the result is accepted. A verification timeout after an input was sent is reported as ok with the same `unverified:` prefix, so it neither fails the call nor skips the rest of the batch. For delayed plain-text edits the agent can recheck the same accessible object and expected value without repeating input. Neither an unrelated action nor a changed screenshot proves that an edit succeeded.

### Accessibility first, pointer last

A click or text input aimed at an element id is performed through the accessibility interfaces the element exposes, without the pointer (`Desktop::operability`, `Desktop::operate`; `Values::operate` over AT-SPI). A plain left click calls the element's click-like `Action` (click, press, activate, toggle, select, open, invoke or the default one), or `Component.GrabFocus` on an editable element. Text goes in with `EditableText.InsertText` at the caret, after deleting a selection, only when the field proves it is the focused one (`FieldTarget::is`). Nothing depends on the app: the decision comes from the interfaces and states the element exposes now, and the element must still show the same role and name it had in the map or the call fails with "look again". The input has `Target::Element` and takes the same executor path as pointer input: Effect classification, approval for send, delete and pay, hand-back for passwords and payment fields, the focus check before the effect, the stale-id refusal, and the same verification afterwards. Accessibility interfaces also reach what a person cannot, so before a click, focus, insert, value or selection the element must pass `act/cover.rs`: enabled up to its window, returned by the window's hit test at its centre, and with no later sibling over it or modal. Anything unanswered counts as covered. Inside a web document only the enabled check applies (a busy browser's hit test guesses): text, focus, numbers and combo items are sent even to a covered element, but no click-like `Action` and no tab or list selection, which would run the page's click handler. Reading, `SelectText` and scrolling into view are not gated. Known gaps: a GTK4 popover hanging from a sibling is its own surface that neither check sees, and a popup or dialog in a separate window is not in-window cover. The check adds about 3-9 ms per lookup, two per click (debug build, idle); a busy app answers each call late, so more of its operations end at the 500 ms budget and go to the pointer. Everything else uses the pointer: coordinates, right and double clicks, drag, scroll (AT-SPI has no scroll by notch), elements without a usable action, secrets and text with a newline or tab, and every backend without an accessibility route. A Windows UI Automation or macOS AX backend implements the same two `Desktop` methods. With `with_marker` the daemon rings the element's rectangle for accessibility actions (never its name) and draws nothing for pointer input. The Xvfb test `a_button_and_a_field_are_operated_through_accessibility_without_moving_the_pointer` presses a real GTK button and sets its entry through AT-SPI while the X pointer stays where it was.

Setting a result uses a third method, `Desktop::set` (`Values::set`), which reads the element back instead of trusting the toolkit's "done". `type_text` with `replace` sets an element's whole content, or, where that is not offered or the text is private, selects all of it through accessibility and types; unconfirmed selection types nothing. A plain click on a list item, tab or tree item with no click action of its own selects it. `set_value` sets a slider or spin box to a number, or picks a combo box item by name (of the toolkits tested, GTK 3 only). All three are one input through the same executor. Confirmed reports the value read back, unknown reports what the element reads now and is never retried, and only "not sent" falls back to the ordinary path. There is no bring-into-view tool: `elements` lists only what is on screen.

### Verified actions

After the initial 800 ms change check, the stability check shares a 1.6 second total deadline. A continuing redraw triggers fresh feedback and cuts the batch. A delayed click can recover on the immediate same-window feedback frame without sending another click. Metadata queries do not automatically request another screenshot.

Click, double click, drag and scroll compare a frame taken after the pointer arrived (`Desktop::peek`, which never re-aims the model's points) with frames taken for at most 800 ms after the input (`SETTLE`, polled every 20 ms, returning at the first change; a GTK 3 button took 140 to 450 ms to repaint under Xvfb, so 100 ms gave false failures). Fewer than 12 pixels over a noise of 8 per channel, outside a 48 px box at each drag end, is "no visible change" and the call fails, which cancels the rest of the batch; a shortcut with no visible change is only noted. For an exact `type_text` check, Highdive needs a complete short plain-text value, an unambiguous focused editable AT-SPI object matched to the native window, and a valid caret or a single selection. The same object must expose the full expected value after input. This verifies the field at the time of reading, not an app save. Incomplete or unbound accessibility reads, OCR and frame changes can guide follow-up but do not confirm the edit. Verification messages do not return the field value. Secrets and text with a newline or tab are never read back. An element target is clicked before its field is sampled. The check uses the existing bounded verification window and never repeats input.

`read_text` takes an element id or a region of the last screenshot and returns the accessibility text of the smallest text element under the element's or the region's centre (`Values::at`; screen coordinates on X11, window coordinates on Wayland, where clients cannot know their position). A password field under the point is never read and no element behind it stands in. For an empty or missing value the fallback reads only the requested crop. Typing uses the same fallback with bounds from the active window’s focused editable AT-SPI node. Missing bounds leave frame comparison as the last check.

Install the optional `tesseract-ocr` executable and run `highdive setup ocr download [language]` once. The existing resumable downloader verifies the SHA-256 pin for the tessdata_fast model of the voice language and English under `$XDG_CACHE_HOME/highdive/tessdata` or `~/.cache/highdive/tessdata`. Reading stays offline. Each read uses the pinned files that verify, and when the user's language is not among them, Tesseract's own installed data (`tesseract --list-langs`, asked once per process with a 2 s limit), so a distro's `tesseract-ocr-ara` package works without a download. A new Tesseract process receives only a grayscale PGM crop over stdin with `OMP_THREAD_LIMIT=1`, `-l <language>+eng` (or `eng`) and `--psm 6`. Single-line mode misread a blank field as “Be”. A crop must fit the focused window and be smaller than the window and frame, with a maximum of 4096 × 256 pixels. A missing engine or failed recognition supplies no value.

The three English fixtures are local text crops. To exercise real OCR, run
`cargo test -p highdive-agent --lib recognizes_english_fields -- --ignored --nocapture`
with Tesseract and the pinned English model installed. Test the complete image-only read path with
`env -u WAYLAND_DISPLAY GDK_BACKEND=x11 HIGHDIVE_TEST_XVFB=1 xvfb-run -n 187 dbus-run-session -- cargo test -p highdive-agent --test ocr -- --ignored`.
These synthetic crops do not establish accuracy on other fonts, scripts or small text.

### Spend

The [meter and price table](../crates/agent/src/spend.rs) count usage in integer nano-USD.
For known priced models, the meter uses its checked-in rates, **not a live provider quote**;
an unknown model of a paid provider is metered at that provider's highest known rate and reported as an estimate, so the cap still holds. Claude requests are marked for Anthropic's 5-minute prompt cache (tools and instructions, and the conversation up to the newest tool call); cache writes are metered at 1.25 times the input rate. A compatible endpoint on this computer is not capped. Compatible endpoints use the cost reported by the endpoint.
If no cost is reported, Highdive counts a turn, not a verified free request. Codex plan use
counts acknowledged turns separately and can display usage windows supplied by the app server.

Paid admissions check **settled** daily usage against `daily_spend_cap_cents` (default 500).
Zero allows no paid API task. Pending requests are not reserved; one or more in-flight requests
can exceed the cap. Interrupting a task does not cancel a charge already incurred. A metered
response may drain for late usage, but cannot run another tool. The ledger at
`$XDG_STATE_HOME/highdive/spend.json` holds totals for the UTC day, not prompts or screenshots.
Writers lock settlement, not the duration of the provider call. Damage to the ledger is an
error, not a reset to zero. Offline reflexes do not pass through the meter.

### Key-based engines

[Keyed](../crates/agent/src/engine/keyed.rs) implements OpenAI Responses, Claude Messages,
Gemini streaming content and OpenAI-compatible chat completions. Native API routes have
built-in model defaults; a compatible route needs an explicit model ID and API root
(HTTPS except on loopback). The adapters translate one internal conversation into provider
messages with tool results and available still images; they do not stream microphone audio.
The OpenAI and Gemini adapters return the model's reasoning items with its earlier turns; a
compatible route returns `reasoning_content` or `reasoning` under the name it arrived with.
OpenAI requests set `store: false`. A plain text response ends as a reply, not a verified success.

The daemon checks the chosen provider, model and endpoint before starting and again before a
new send. A terminated or incomplete stream cannot execute a partially written call.
The [recorded provider fixtures](../crates/agent/src/engine/keyed/fixtures/) exercise message
shapes and ordering without a live key. An optional `live_keys` test uses real credentials
and can incur charges; fixture success is not a live-provider result. For settings,
retention and key storage see [Settings](#settings-page) and [privacy](PRIVACY.md).

### Codex engine

`engine::codex` starts `codex app-server --stdio` (JSON-RPC lines) only when `engine = "codex"`. It finds `codex` from `codex_path` or the usual install folders (a GNOME launcher has no shell PATH) and puts that folder first on the child PATH so the npm shim finds node. MCP servers from the user's config cannot be disabled by a thread, so the app-server is started with `--disable` for the risky features (plugins and apps remove the bundled servers) and `-c mcp_servers.NAME.enabled=false` for each server `codex --disable plugins --disable apps mcp list --json` reports as enabled; a name that is not a plain TOML key stops the launch. In the previously recorded CLI 0.178.0 smoke test: without the overrides `thread/start` starts all of them (`mcpServer/startupStatus/updated`), with them none. A blanket `-c mcp_servers={}` does nothing. It never opens Codex's
credential files; the CLI uses its own ChatGPT login, and `OPENAI_API_KEY` is removed from the child so no API billing
happens by accident. One ephemeral thread per session (`thread/start`: read-only sandbox, approval `never`, no environments,
web search off, Codex's shell, image viewer, MCP, apps, plugins, hooks, goals, sleep, question and multi-agent features disabled (see above), only the catalogue as dynamic tools).
`include_permissions_instructions` and `include_environment_context` are false in the thread config, so the model is never told the sandbox is read-only (CLI 0.178.0, request captured from a fake provider: both messages absent, no "read-only" anywhere). The sandbox itself stays on. What other built-in tools a model gets is decided by Codex's model list, not by a feature: the script runner (`exec`, `wait`), `apply_patch`, MCP resources, sub-agents, the clock and tool search. So the launch takes the list from `codex debug models`, removes those fields and passes the copy as the thread's `model_catalog_json`. With CLI 0.178.0, a request captured from a provider on this computer offers only the catalogue (checked for all 13 models of a signed-in list), and pictures arrive as pictures. `debug models`, the sleep switch and `tools.experimental_request_user_input.enabled` are not in Codex's configuration reference, and another CLI version may reject any of this: a failed `debug models` or `thread/start` falls back to Codex's own list, where `exec`, `wait`, MCP resources and `apply_patch` come back. They stay harmless there: no execution environment is selected (`apply_patch` answers so), the script runner reaches only tools (no files, network or process), no MCP server is configured, the sandbox is read-only, approval is `never` and file-change items are refused. `cargo test installed_codex -- --ignored` checks both cases against the installed CLI without calling a model.
Some models are listed as code-mode-only: their tools run inside a script runner, where a screenshot is a base64 string the script must decode and show, so the model often acts without seeing. The copied list drops that setting, and the thread config also offers the catalogue directly (`features.code_mode.direct_only_tool_namespaces`) for the fallback; a CLI that rejects any of these keys gets the thread without them.
One `turn/start` per request with the focused-window frame as image input. `item/tool/call` for a name outside the catalogue is
rejected; every known call goes to `ToolHost::call`, which must pass the action-safety executor. Any approval request or thread item
other than a message or catalogue call (command, file change, MCP, web search) is refused and the turn is interrupted.
Tests replay JSON-RPC transcripts from `crates/core/src/engine/codex/transcripts/`. The live smoke needs the owner's Codex:
`HIGHDIVE_LIVE_CODEX=1 cargo test -p highdive-core live_model_list -- --ignored`.

`agent::host` connects it to the registry: `tool_specs()` registers the catalogue (and nothing else) as the thread's dynamic tools, `Host` implements `ToolHost` over `Tools` (schema parse, executor, verification, updated frames where needed, the 40-step limit, `done` and `ask_user`) and `ask()` sends one request with the first frame, counts the plan turn on the server's acknowledgement and returns the same `Outcome` as the key-based loop. Codex makes one call per round trip, so a batch is one call there. The end-to-end test `host::tests` plays a scripted app-server (handshake, `thread/start`, `turn/start`, tool calls, `turn/completed`) against the fake desktop.

The config example describes the current daemon. Its `codex` string grants no authorization to share anything.
No provider is chosen by default. The Codex
route uses the user's app-server with shell, MCP and file-write disabled. See [provider retention](PRIVACY.md).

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
