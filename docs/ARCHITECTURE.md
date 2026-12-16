# Architecture

The `sahm-cli` package builds the `sahm` executable. Four library crates reserve
space for the daemon (`sahm-core`), desktop integration (`sahm-desktop`),
speech processing (`sahm-voice`), and benchmarks (`sahm-bench`).

## Dependencies

| Dependency | Version | Why | Alternative |
|---|---|---|---|
| Rust standard library | 1.100.1 | Read command-line arguments and print the version | clap if the CLI grows |
| tokio | 1.54.2 | Linux daemon event loop and signal handling | async-std |
| tempfile (tests) | 3.27.0 | Isolate config and runtime paths with automatic cleanup | std::env::temp_dir with manual cleanup |
| serde | 1.0.230 | Derive typed config defaults and serialization | Manual table conversion |
| toml | 1.2.3 | Read and write the settings file | toml_edit |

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
