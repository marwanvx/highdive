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
