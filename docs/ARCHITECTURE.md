# Architecture

The `highdive-cli` package builds the `highdive` executable. Four library crates reserve
space for the daemon (`highdive-core`), desktop integration (`highdive-desktop`),
speech processing (`highdive-voice`), and benchmarks (`highdive-bench`).

## Dependencies

| Dependency | Version | Why | Alternative |
|---|---|---|---|
| Rust standard library | 1.100.1 | Read command-line arguments and print the version | clap if the CLI grows |
| tokio | 1.54.2 | Linux daemon event loop and signal handling | async-std |
| tempfile | 3.27.0 | Atomically replace private portal tokens and isolate config and runtime paths with automatic cleanup | std::env::temp_dir with manual cleanup |
| serde | 1.0.230 | Derive typed config defaults and serialization | Manual table conversion |
| toml | 1.2.3 | Read and write the settings file | toml_edit |
| rustix | 1.1.6 | Read the effective UID for peer checks | nix |
| serde_json | 1.0.157 | Decode JSON control requests | json crate |
| ashpd | 0.14.3 | Request persistent RemoteDesktop access and send discrete wheel events | Direct zbus calls |
| PyGObject + GTK (manual test only) | 3.56.2 + 4.22.4 | Observe Wayland wheel events and actual page movement | Manual browser check |
| cpal | 0.18.2 | Capture default microphone audio | PipeWire directly |
| earshot | 2.0.0 | Detect speech boundaries on 16 kHz frames | WebRTC VAD |
| hound | 3.5.1 | Read PCM WAV fixtures | wav_io |
| libloading | 0.9.1 | Resolve the local Moonshine C ABI on demand | Link at build time |
| Moonshine Voice | 0.1.6 (ABI 30000) | Local streaming English transcription | whisper.cpp |

## Daemon settings

`highdive daemon` creates `$XDG_CONFIG_HOME/highdive/config.toml` on first use
(fallback `$HOME/.config/highdive/config.toml`). Missing keys use these defaults.

```toml
language = "auto" # en, ar or auto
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

## English voice debugging

Linux builds need pkg-config and libasound2-dev. Run in the desktop session
with its XDG_RUNTIME_DIR for PipeWire. The official moonshine-voice 0.1.6
manylinux x86_64 wheel includes the C library and ONNX Runtime. Extract
`moonshine_voice/libmoonshine.so` and `moonshine_voice.libs/*` together under
`~/.local/share/highdive/moonshine/`, or set `HIGHDIVE_MOONSHINE_LIB` to the trusted
library's absolute path inside an extracted wheel. The model directory is
`~/.cache/moonshine_voice/download.moonshine.ai/model/medium-streaming-en/quantized_26_11_02`.
No model downloads happen at runtime. The English replay test skips if
the library or model is absent.

`highdive debug listen` prints each final utterance. `highdive debug transcribe <wav>`
replays mono 16 kHz PCM16 through the same gate. Final decode timing starts
after feeding the last gated frame (21 quiet frames of 16 ms each, or EOF) and includes
stream stop, forced transcription and copying the text. It excludes waiting
for silence and earlier streaming work.

For a paced replay, run
`taskset -c 0-2,4-6 cargo test -p highdive-voice --release paced_commands -- --ignored --nocapture`.
It schedules frames at capture time and includes any backlog from synchronous
updates. On the i7-2600, one release replay of en0–en5 measured 0.63–1.07 ms
in finish and 625–877 ms including backlog and the 336 ms pause. The pause
is measured from the last Earshot voice frame. A 300 ms gap between trimmed
en0 and en1 produced 20 consecutive quiet frames, so 21 keeps them together.
