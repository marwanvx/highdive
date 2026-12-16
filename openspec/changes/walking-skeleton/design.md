# Design

## Context

Greenfield. Owner machine: i7-2600 (AVX, no AVX2), Ubuntu 26.04 GNOME 51 Wayland, slow internet. Measured 2026-12-16: portal restore 0.02 s, ~43 fps capture; Moonshine EN residual ~10 ms after speech. Research: `~/desktop-agent-notes/` (private).

## Goals / Non-Goals

**Goals:** daemon, config, doctor, thin voice→command→scroll slice on GNOME, timeline + bench, CI with budgets.
**Non-Goals:** model planning, full command set, final UI (later changes widen the slice).

## Decisions

- **Vertical slice before layers.** The slice uses the real portal session, real Moonshine and real input, so later changes add breadth, not unknowns. Alternative (layer-first) defers the riskiest integration (portal + audio + timing on old CPU) to the end.
- **Rust workspace, tokio.** One small binary, native OS access. Alternatives rejected: Electron (116-152 MB, Python portal helpers, unsigned native add-on blocks), Go (weak desktop libraries).
- **Control interface:** Unix socket in `$XDG_RUNTIME_DIR`, peer-credential check.
- **Config:** TOML in `$XDG_CONFIG_HOME/highdive/config.toml`, serde defaults, explicit validation.
- **Timeline:** monotonic timestamps per stage on every request, kept in memory (last 100), no content.
- **Bench replay:** recorded WAV clips + scripted fake desktop for CI; real desktop mode for the owner's machine. Budgets live in one file in the repo.
- **No-AVX2:** never `target-cpu=native`; CI runs the release binary under `qemu-x86_64 -cpu SandyBridge`.

## Risks / Trade-offs

- [Slice code gets thrown away] → slice code is the first version of the real crates, not a prototype.
- [CI timing noise] → budget checks use replay with a fake desktop and compare medians of 20 runs.
