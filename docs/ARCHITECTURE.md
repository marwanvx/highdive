# Architecture

Highdive is a Rust workspace with a Qt/QML bar. A daemon runs tasks: the user's chosen provider proposes tools, and Highdive checks and executes them.

Details are in four files:

| File | Covers |
|---|---|
| [agent.md](architecture/agent.md) | Tools, the agent loop, scripts, engines, spend |
| [desktop.md](architecture/desktop.md) | Capture, input, the element map, the GNOME extension, the overlay |
| [voice.md](architecture/voice.md) | Speech recognition, reflexes, spoken replies |
| [control.md](architecture/control.md) | The control socket, approvals, stop, the bar |

## Processes

| Process | Role |
|---|---|
| `highdive` | Launcher. Starts the daemon and the bar, or talks to a running one. |
| Daemon (`highdive daemon`) | Serves the control socket, holds the stop state, speaks replies, runs one task at a time on a worker thread. |
| `highdive-ui` | The bar, Settings and the drawing overlay. |
| `highdive listen` | Microphone, speech recognition and reflexes. The bar's microphone button starts it. |
| `highdive type-key` | Holds the type shortcut while the bar runs. |
| `highdive release-guard` | Windows only: hides and shows the user's pointer, and shows it and releases held keys and buttons if Highdive is killed. |
| `codex app-server` or `claude -p` | Child of the daemon, only when the provider is that plan. |

They talk over a same-user Unix socket (a named pipe on Windows). The key-based engines call the provider from the daemon over HTTPS (HTTP only for an endpoint on this computer).

## Crates

| Crate | Owns |
|---|---|
| [core](../crates/core/src/) | Configuration, the provider table, control socket, daemon, supervisor, action policy, reflex phrases, keyring, memory store, saved chats, Codex, Claude Code and Antigravity clients; the system calls in [linux](../crates/core/src/linux/) and [windows](../crates/core/src/windows/) |
| [desktop](../crates/desktop/src/) | Screen capture and input, accessibility elements, shortcuts; shared types at the crate root, X11 and GNOME Wayland in [linux](../crates/desktop/src/linux/), Windows in [windows](../crates/desktop/src/windows/) |
| [agent](../crates/agent/src/) | Tool catalogue, executor, agent loop, key-based engines, spend, task suite |
| [voice](../crates/voice/src/) | Audio, recognizers, text-to-speech, pinned downloads |
| [cli](../crates/cli/src/) | The `highdive` binary and the listener |
| [ui](../crates/ui/) | The `highdive-ui` binary (QML through cxx-qt) |
| [bench](../crates/bench/src/) | Replay latency budgets and the voice model benchmark |

`core` depends on no other workspace crate, and `voice` only on `core` and `desktop`. The toolchain is pinned in [rust-toolchain.toml](../rust-toolchain.toml).

## Path of a request

1. The request arrives as speech (the listener), typed text (the bar) or `highdive ask`.
2. Stop, cancel and pause are matched locally on the whole utterance and never reach the provider that plans tasks. A yes or no answers an open prompt; with none open it is ordinary text.
3. Anything else, "scroll down" and "volume up" included, goes to the daemon. With no provider chosen, the task ends there and nothing is sent.
4. The worker prepares the engine and the desktop backend, and reuses them for later requests while the settings match.
5. The engine sends the request with a filtered picture of the focused window. The model replies with tool calls.
6. Each call is parsed against a fixed schema. Each effect goes through the executor, which refuses it, asks for approval or dispatches it.
7. A fresh view goes back to the model until it finishes, asks a question, pauses or is stopped.

## Invariants

Keep these when changing code, with the product rules in the [contributor guidelines](../AGENTS.md).

- **Local before shared.** With local speech recognition a reflex works without a network and costs nothing. Choosing a provider is the consent to send to it.
- **One gate for effects.** Every agent tool passes an executor, and input adapters accept only the single-use authorization it mints ([action.rs](../crates/core/src/action.rs)). A new route to input cannot skip the checks.
- **Policy follows the effect and its target,** whatever the model says or the input method is: clicking Send and pressing its shortcut have the same consequence. See [safety](SAFETY.md).
- **Screen content is data.** Window text, accessibility names, clipboard text and tool results never grant permission.
- **No shell or MCP tool.** The model has a fixed catalogue, for every engine.
- **Stop never waits.** The daemon owns the stop state and every effect reads it, so stopping does not depend on the worker, the engine or the bar. Long waits must be cancellable: the agent worker's single-threaded runtime also drives the GNOME Escape watcher. Stop cannot undo an effect already sent.
- **The next picture is the proof.** A dispatched input is not a verified outcome, and Highdive does not claim one.
- **Settings are not a content log.** Keys go to the desktop keyring (Credential Manager on Windows). Pictures and audio stay off disk. Words and tool results go only to the [saved chats](PRIVACY.md#saved-chats) ([chats.rs](../crates/core/src/chats.rs)), which leave out what a password field got and the clipboard.

## Dependency choices

[Cargo.lock](../Cargo.lock) holds versions. These choices are the ones whose reason is not obvious. Record a new dependency here with its reason and the alternative.

| Choice | Reason | Rejected |
|---|---|---|
| `sonora` for echo removal | A Rust port of WebRTC's canceller: no C++ to build, AVX2 only if the CPU has it, BSD-3 | WebRTC's C++ processing module (needs a C++ toolchain); `aec3`; asking users to wear headphones |
| `toml_edit` for saving settings | Keeps the user's comments, order and spacing | `toml`, which rewrites the file |
| `image`, JPEG only, beside `png` | Detailed frames are a third the size as JPEG, and upload time dominates on slow lines | Pure-Rust JPEG encoders (their SIMD needs AVX2); `turbojpeg` (needs NASM and CMake, or a system library); no maintained pure-Rust lossy WebP |
| `base64` | Encodes a picture for every request, far faster in a dev build than a loop of our own. `ureq` already brings it in | A loop of our own |
| `fast_image_resize` | Shrinks a frame to what the model sees in tens of milliseconds, detecting SIMD at run time | `image`'s own resize, far slower |
| `str0m` for WebRTC, only for GPT-Live's view of the screen | Sans-I/O, so it runs on our runtime. Its cryptography is `aws-lc-rs` on Linux, which builds C, and Windows' own on Windows | `webrtc` (webrtc-rs: far larger, with tasks of its own); OpenSSL (a system library) |
| `opus`, with libopus built in by CMake | WebRTC carries Opus; libopus picks SIMD at run time | `unsafe-libopus` (an old libopus translated to Rust, unmaintained); `opus-rs` (young) |
| Cisco's own OpenH264 build, downloaded when first needed, through `openh264` | Cisco's H.264 patent licence covers only the binary Cisco publishes, downloaded by the user | OpenH264 built from source (not covered); system codecs (not everywhere, and new packages for the `.deb`) |
| `bzip2`, its pure-Rust backend | Cisco publishes the library as `.bz2` | Shelling out |
| `ureq` for downloads and model streams | One HTTP stack. No gzip, so Range resume offsets stay byte-exact | `reqwest`, `curl` |
| `rustls` with `ring`, trusting what the system trusts (`rustls-platform-verifier`, `rustls-native-certs`) | No C++ or cmake build. A company network or antivirus program that opens HTTPS adds its own certificate to the system | Mozilla's list built in (fails there); `aws-lc-rs`, `native-tls` |
| `libc` | `localtime_r` for the date sent with a request, and the screen buffers' `mmap` | `chrono` or `time`, a crate for one call |
| `xkbcommon-dl` | Loads libxkbcommon at run time, so builds need no headers | `xkbcommon` |
| `reis` | Pure-Rust EIS input sender | libei through FFI |
| `pipewire` (0.3.65 or newer) | Raw ScreenCast buffers and timestamps | GStreamer `pipewiresrc` |
| `zbus` | One client for accessibility, the Shell extension, media and the keyring | A client crate per service |
| `rhai` for `script` | Pure Rust with operation and size limits and no file, process or network access unless registered. `no_module` stops scripts loading files as code. `no_closure` because captured-variable chains have no size limit and overflow the stack | Lua (C, library set to strip), `rquickjs` and `boa` (larger), a shell or Python (whole system), WASM (needs a compiler) |
| `windows` (Microsoft's own bindings, already needed by `cpal`), with `cc` in the Windows build scripts | Typed Win32 calls for known folders, Credential Manager, pipe security, job objects, the shell, the clipboard, Core Audio, the media session and speech voices; `cc` finds the SDK's resource compiler for the icon and version | `windows-sys` (no owned types); a crate per service, such as `keyring`; hand-written FFI declarations; a resource-compiler crate |
| `flate2` for the speech engine archives | A minimal system may lack `unzip` and `tar` | Shelling out |
| transcribe.cpp 0.6.0, official build downloaded on request, through its C API with `libloading` | Runs `.gguf` speech models (Parakeet and others), picks CPU code at run time, and Highdive starts without it | The `transcribe-cpp` crate: it builds the library with CMake and a C++ toolchain, or links a prebuilt one at build time, so the program could not start before the download. A Whisper library in process: loading is about 4 % of `whisper-cli`'s time |
| Qt Quick with `cxx-qt` | Unicode text rendering | Slint |
| `Qt.labs.platform` for the tray icon | Qt's own StatusNotifierItem and Windows tray with their menus, without Qt Widgets; a runtime QML module, no new crate | `QSystemTrayIcon` (needs `QApplication`); our own StatusNotifierItem and menu over `zbus` (Linux only) |
| Piper and `aplay` for speech | Cancellable child process, no temporary file | eSpeak NG alone; `pw-play` |
| `gio trash` for script deletes | Fails rather than delete permanently | `trash` crate (unmaintained) |
| Official `whisper-cli` build, downloaded on request | Picks CPU code at run time, and the user compiles nothing | Building from source |

Other programs used at run time on Linux (Windows needs none of these but the first two): `codex`, `claude`, `xclip` or `wl-clipboard`, `wpctl` (volume), `gtk-launch`, `gio` and `xdg-utils` (opening things), and `gsettings` (GNOME text size, contrast and animation settings for the bar).

The dev profile in [Cargo.toml](../Cargo.toml) optimizes the pixel, D-Bus and request-encoding crates because `./run` is a dev build and unoptimized they cost hundreds of milliseconds per action. The release profile uses thin LTO and one codegen unit, trading a longer build for a smaller program. Build and test commands are in [DEVELOPMENT.md](DEVELOPMENT.md).
