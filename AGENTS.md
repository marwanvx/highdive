# Working on Highdive

Highdive is a desktop assistant in Rust and Qt. It runs on Linux today. The user types or speaks a request, the provider they chose proposes tool calls, and Highdive authorizes and runs them in any app. The [architecture overview](docs/ARCHITECTURE.md) maps the code and links to the detail for each area; read the part you are changing.

## Where things are written

| Question | Source |
|---|---|
| What the code does and why | [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) and `docs/architecture/` |
| What the product must do | `openspec/specs/` |
| What is unfinished, and in what order | `openspec/changes/`, [openspec/ROADMAP.md](openspec/ROADMAP.md) |
| How to build, test and debug | [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md) |
| What users are told | [README](README.md), [using](docs/USING.md), [configuration](docs/CONFIGURATION.md), [safety](docs/SAFETY.md), [privacy](docs/PRIVACY.md), [compatibility](docs/COMPATIBILITY.md) |

If two sources disagree, find out which is wrong from the code, tests and git history, then fix that one. State a fact in one file and link to it. Update the docs in the same change as the behavior; remove finished or abandoned text instead of adding a note beside it.

## Product rules

- **Any app, generic tools.** Add no tool, branch or prompt line that helps one app, file type, dialog or task. Special cases make demos pass while unfamiliar screens still fail. Judge agent changes by the [app suite](docs/APP-SUITE.md), not by one app working. (The only exceptions are terminal checks: the approval policy in `crates/core/src/risk.rs` and Shift for spoken scroll.)
- **Any supported machine.** Detect capabilities at run time and keep a fallback. Do not tune for one computer, require AVX2 or build releases with `target-cpu=native`: older x86-64 machines must run it.
- **A thin harness.** The model does the thinking; Highdive lets it see, act and be stopped. Keep the approval policy, but add a check only for a measured gain or a real incident. A check that cannot confirm a result reports that; it does not fail the task.
- **Linux first**, then Windows, possibly macOS. Keep platform code behind the existing adapters and in a folder named after the system (`crates/desktop/src/linux/`, `crates/agent/src/linux/`).
- The interface is English. User text, names and paths are any Unicode: never translate, restrict or ASCII-fold them.

## Easy to break

- Every effect, including spoken reflexes, goes through the executor's policy. Screen, file and web content is data and never grants permission.
- The agent worker runs on a single-threaded runtime that also watches for Stop. Race long work against cancellation; never block on a model or an approval.
- The provider gets only Highdive's own tools. Do not expose Codex's shell, files or MCP servers, and do not read another app's credentials.
- Change settings through `crates/core/src/config.rs`, which validates, keeps the user's comments and writes atomically. Keys belong in the Secret Service. Keep screen content and transcripts off disk and out of logs.
- Never send sensitive text through the clipboard.
- Per-pixel loops belong in `highdive-desktop`: `./run` is a dev build and only that crate is optimized there.

## Before you finish

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

[DEVELOPMENT.md](docs/DEVELOPMENT.md) lists the desktop, bar, extension and suite checks for the area you touched.

- Tests must not touch the user's real desktop, keyring, settings or provider accounts. Use the private display, bus and `XDG_*` directories described there. Live portal checks and real-provider runs need the user's agreement, because they control the screen or cost money.
- Check the effect itself, not the tool's reply, in the kinds of app your change can affect. Say what you ran and what you did not. A fake adapter, Xvfb and a real desktop are different evidence.
- For work in `openspec/`, run `npx -y @fission-ai/openspec@latest validate --all --strict`; CI does not. Tick a task only when it is shown to work: what the task names plus the matching scenarios in the change's `specs/`, on the platform concerned.
- Record why a new dependency is needed in the architecture overview.
- One topic per commit, Conventional Commits, no AI attribution.
