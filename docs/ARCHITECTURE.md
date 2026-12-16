# Architecture

The `sahm-cli` package builds the `sahm` executable. Four library crates reserve
space for the daemon (`sahm-core`), desktop integration (`sahm-desktop`),
speech processing (`sahm-voice`), and benchmarks (`sahm-bench`).

## Dependencies

The workspace has no third-party dependencies.

| Dependency | Version | Why | Alternative |
|---|---|---|---|
| Rust standard library | 1.100.1 | Read command-line arguments and print the version | clap if the CLI grows |
