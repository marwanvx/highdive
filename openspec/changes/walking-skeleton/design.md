# Design

## Context

Reference CPU is an i7-2600 with AVX and no AVX2. Use measured paced latency from docs/ARCHITECTURE.md.

## Goals / Non-Goals

**Goals:** daemon, config, doctor, thin voice→command→scroll slice on GNOME, timeline + bench, CI with budgets.
**Non-Goals:** model planning, full command set, final UI (later changes widen the slice).

## Decisions

- **Vertical slice before layers.** The slice uses the real portal session, real Moonshine and real input, so later changes add breadth, not unknowns. Alternative (layer-first) defers the riskiest integration (portal + audio + timing on old CPU) to the end.
- **Rust workspace, tokio.** One small binary, native OS access. Alternatives rejected: Electron (116-152 MB, Python portal helpers, unsigned native add-on blocks), Go (weak desktop libraries).
- **Control interface:** Unix socket in `$XDG_RUNTIME_DIR`, peer-credential check.
- **Config:** TOML in `$XDG_CONFIG_HOME/highdive/config.toml`, serde defaults, explicit validation.
- **Timeline:** monotonic timestamps per stage on every request, kept in memory (last 100), no content.
- **Bench replay.** Keep recorded finals and fake input for isolated regression checks. Release CI requires installed, checksum-verified models, paced WAV injection at the mic boundary and the live router, safety checks and focused action dispatch. Observe actual navigation in an isolated headless compositor where possible. Record equivalent desktop evidence on hardware for unsupported cases. Keep budgets in one file.
- **Doctor.** Register mic, portal, accessibility, model, GPU and engine probes as adapters land. Distinguish intentionally disabled from failed. Report actionable fixes without secrets.
- **No-AVX2:** never `target-cpu=native`; CI runs the release binary and loads native dependencies under `qemu-x86_64 -cpu SandyBridge`, exercising real inference.

## Risks / Trade-offs

- [Slice code gets thrown away] → slice code is the first version of the real crates, not a prototype.
- [CI timing noise] → budget checks use replay with a fake desktop and compare medians of 20 runs.
