# Architecture

On Linux, `highdive-ui` runs the Qt Quick status bar in its own process.
The `highdive-cli` package builds the `highdive` executable. Four library crates reserve
space for the daemon (`highdive-core`), desktop integration (`highdive-desktop`),
speech processing (`highdive-voice`), and benchmarks (`highdive-bench`).

## Dependencies

| Dependency | Version | Why | Alternative |
|---|---|---|---|
| highdive-core (workspace) | 0.1.0 | Require a single-use authorization at the desktop boundary | Separate safety crate |
| Rust standard library | 1.100.1 | CLI arguments, scoped decoder thread and bounded audio queue | clap if the CLI grows |
| tokio | 1.54.2 | Linux daemon loop, signals and bounded focus queries | async-std |
| tempfile | 3.27.0 | Atomically replace private portal tokens and isolate config and runtime paths with automatic cleanup | std::env::temp_dir with manual cleanup |
| serde | 1.0.230 | Derive typed config defaults and serialization | Manual table conversion |
| toml | 1.2.3 | Read and write the settings file | toml_edit |
| rustix | 1.1.6 | Peer UID checks and monotonic EIS timestamps | nix |
| x11rb | 0.14.0 | Local X11 MIT-SHM frame capture, XTEST input and focus, stacking and shape reads for the frame filter | libX11 with Xext and Xtst |
| serde_json | 1.0.157 | Decode JSON control requests | json crate |
| ashpd | 0.14.3 | RemoteDesktop grants, combined ScreenCast and EIS connection | Direct zbus calls |
| reis | 0.7.1 | Rust EIS sender and device lifecycle | libei via FFI |
| futures-util | 0.3.34 | Poll the reis event stream | Manual Stream polling |
| pipewire | 0.10.1 | Read raw ScreenCast buffers and SPA timestamps | GStreamer pipewiresrc |
| libc | 0.2.191 | Monotonic time, DMA-BUF mapping and CPU synchronization | rustix |
| PipeWire (Linux) | 1.6.2 locally, ≥0.3.65 | Portal video transport | GStreamer |
| libclang (build) | 21 locally | Generate SPA and PipeWire bindings | Pre-generated bindings |
| Xvfb + libX11 (manual test) | 21.1.22 + 1.8.13 | Read a throwaway colour window without a desktop grant | Headless compositor |
| zbus | 6.6.0 | Check AT-SPI terminal focus without reading text | libatspi |
| Node.js (manual test only) | 24.21.0 | Read Chrome scroll offsets through DevTools with built-in WebSocket | Playwright |
| PyGObject + GTK (manual test only) | 3.56.2 + 4.22.4 | Observe Wayland wheel events and actual page movement | Manual browser check |
| cpal | 0.18.2 | Capture default microphone audio | PipeWire directly |
| earshot | 2.0.0 | Detect speech boundaries on 16 kHz frames | WebRTC VAD |
| hound | 3.5.1 | Read PCM WAV fixtures | wav_io |
| ureq | 3.6.0 | Blocking HTTPS download of model files with Range resume (no gzip, so offsets stay byte-exact) | reqwest, curl subprocess |
| rustls | 0.23.49 | TLS for ureq with the ring provider, avoiding aws-lc-rs and its C++ build | native-tls, aws-lc-rs |
| sha2 | 0.11.3 | Check each downloaded model file against its pinned SHA-256 | Hand-written hash |
| libloading | 0.9.1 | Resolve the local Moonshine C ABI on demand | Link at build time |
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
voice_activation = "push-to-talk" # or hands-free
talk_hotkey = "Ctrl+Alt+Space" # non-empty, push-to-talk only
engine = "codex" # non-empty
stop_hotkey = "Ctrl+Alt+Esc" # non-empty
diagnostics = false
daily_spend_cap_usd = 0 # integer US cents, minimum 0
```

## Linux control socket

The daemon locks `$XDG_RUNTIME_DIR/highdive/` (0700) and listens on `control.sock`
inside it. Tokio reads Linux SO_PEERCRED before dispatch. Only peers with the
daemon's effective UID may send requests. Send `{"command":"status"}` followed
by a newline to receive `{"status":"running"}` followed by a newline.
Each line must arrive within 30 seconds and fit in 4096 bytes including the newline.

## Linux voice status bar

![Done and the heard text Scroll down during en0 replay](status-bar.png)

Build with `qt6-base-dev qt6-declarative-dev`. For the desktop install
`qt6-qpa-plugins qml6-module-qtquick qml6-module-qtquick-window qml6-module-qtqml-workerscript`
and XWayland. Windows builds a stub and requires no Qt installation.

After `cargo build`, start `target/debug/highdive daemon`, then
`target/debug/highdive-ui` in the same session. Run
`HIGHDIVE_MOONSHINE_EN=tiny target/debug/highdive debug voice-commands crates/voice/tests/fixtures/en1.wav`
for a replay with no scroll. The bar uses Qt's xcb backend with an override-redirect,
input-transparent window. GNOME controls fullscreen and system layers. The Shell
extension in jarvis-ui will handle native placement.

The UI sends `{"command":"subscribe"}` and gets the running reply followed by
live events. A voice producer opens `{"command":"listen"}` on a separate socket,
then sends one line like `{"event":"heard","text":"Scroll down.","done":true}`
after routing each final. When nothing may act, it sends `{"event":"retry","text":""}`
instead (empty text: audio was lost mid-command; otherwise the text that was heard)
and the bar asks the user to say it again. Success requires portal acknowledgement. The daemon
forwards results to current subscribers only, sends `{"event":"listening"}`
while a session is active (including to new subscribers), and emits
`{"event":"idle"}` on the last producer disconnect. Streams can wait indefinitely
between frames. The bar holds the last result for three seconds, then returns
to listening or hides. Daemon shutdown ends the UI. Voice commands work without
either process.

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
(2.048 s). Offline WAV replay can wait for capacity. Only a clean EOF, a
complete pause or a key release commits a final.

`Recognizer::on_vad` reports each utterance's onset and end (key release in
push-to-talk) from the decoding thread. Silence, including a minute of it, produces
no event and no request; the unit tests cover all 12 fixture clips and quiet noise.
Louder broadband noise can open Earshot's gate.

Push-to-talk is the default (`voice_activation`). The microphone is read all the
time but frames outside a key hold are discarded before the gate, so playback and
background speech never open an utterance. One hold is one utterance: a pause
inside it does not split the command, and release finalizes at once. The key comes
from the XDG GlobalShortcuts portal (`crates/desktop/src/hotkey.rs`, GNOME 48+
and KDE), behind the `Hotkey` adapter trait, which reports press and release.
GNOME 50.1 serves the portal (version 1). A live bind asks the owner for a new
permission, so tests drive the same code with a fake adapter and nothing binds a
shortcut automatically. If the desktop refuses the shortcut, `debug listen` fails
with a hint to set `voice_activation = "hands-free"`. Hands-free listens
continuously through the gate. It is opt-in by config. It does not reject
playback or background voices, so use it with headphones.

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
Negotiation or import failure retries once with SHM alone. Dropping the stream
ends the worker. The caller owns portal shutdown.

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

`ScreenStream::capture_for_model` is the only path from raw frames to a model. It asks a provider
for a `Scene` (trusted global logical coordinates) before and after the capture and refuses the
frame if the scene changed, the stream broke or the frame is stale. `Scene::filter` crops to the
focused window, then zeroes Highdive's published UI rectangles, notifications, AT-SPI password
fields and windows stacked above the focus. It returns packed BGR with no coordinates or IDs. Any
malformed, missing or ambiguous geometry is an error, never a full-screen fallback.

- `Transform::from_portal` maps a stream's logical rectangle and rotation to pixels. Portal
  metadata describes the monitor, never the focused window.
- `filter::x11::snapshot` reads focus, stacking and geometry from a native X11 connection and
  refuses shaped, 32-bit or unmapped focus windows. XWayland cannot see Wayland surfaces.
- `filter::accessibility::add_masks` asks AT-SPI for password and notification extents and fails
  on a lost bus, a foreign sender, an unexpected role or a full result page.
- GNOME Wayland geometry arrives later from the Shell extension. Until then a GNOME provider has
  no `Scene` and sharing stays blocked.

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
