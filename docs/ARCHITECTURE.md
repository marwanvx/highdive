# Architecture

The `sahm-cli` package builds the `sahm` executable. Four library crates reserve
space for the daemon (`sahm-core`), desktop integration (`sahm-desktop`),
speech processing (`sahm-voice`), and benchmarks (`sahm-bench`).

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

## Daemon settings

`sahm daemon` creates `$XDG_CONFIG_HOME/sahm/config.toml` on first use
(fallback `$HOME/.config/sahm/config.toml`). Missing keys use these defaults.

```toml
language = "auto" # en, ar or auto
engine = "codex" # non-empty
stop_hotkey = "Ctrl+Alt+Esc" # non-empty
diagnostics = false
daily_spend_cap_usd = 0 # integer US cents, minimum 0
```

## Linux control socket

The daemon locks `$XDG_RUNTIME_DIR/sahm/` (0700) and listens on `control.sock`
inside it. Tokio reads Linux SO_PEERCRED before dispatch. Only peers with the
daemon's effective UID may send requests. Send `{"command":"status"}` followed
by a newline to receive `{"status":"running"}` followed by a newline.
Each line must arrive within 30 seconds and fit in 4096 bytes including the newline.
