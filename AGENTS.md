# Contributor guidelines

These rules apply to every change to Highdive, whether a person or a coding agent writes it. [CONTRIBUTING.md](CONTRIBUTING.md) explains how to propose one.

Highdive is a desktop assistant written in Rust and Qt/QML. The user types or speaks a request, the provider they chose proposes tool calls, and Highdive authorizes and runs them in any app.

## Architecture

The [architecture overview](docs/ARCHITECTURE.md) maps the code and links to the detail for each area. Read the part you are changing.

- **Any app, generic tools.** Add no tool, branch or prompt line that helps one app, file type, dialog or task: special cases make demos pass while unfamiliar screens still fail. The only exceptions are safety checks for places that run what is typed, such as terminals. Judge agent changes by the [app suite](docs/APP-SUITE.md), not by one app working.
- **A thin harness.** The model does the thinking; Highdive lets it see, act and be stopped. Add a check only for a measured gain or a real incident. A check that cannot confirm a result says so; it does not fail the task.
- Keep platform code behind the existing adapters, in a folder named after the system (for example `crates/desktop/src/linux/`).
- The agent worker runs on a single-threaded runtime that also watches for Stop. Race long work against cancellation, and never block on a model or an approval.
- Put per-pixel loops in `highdive-desktop`: `./run` is a dev build, and dev builds optimize only that crate and a few dependencies.

## Code quality

- Make the smallest complete change and reuse what the code already has. Add no option, layer or abstraction that nothing needs yet.
- Comments say why, not what.
- Validate input where it enters, and handle errors that could lose the user's data.
- Add a dependency only for a real need, and record its reason and the alternative in the [architecture overview](docs/ARCHITECTURE.md#dependency-choices).

## Testing

Before you finish:

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

[DEVELOPMENT.md](docs/DEVELOPMENT.md) lists the extra checks for the desktop, the bar, the extension and the app suite.

- New logic leaves a test, and a bug fix leaves one that fails without it.
- Tests must not touch a real desktop, keyring, settings or provider account. Use the private display, bus and `XDG_*` directories described in the development guide. Live portal checks and real-provider runs control a screen or cost money: run them only with the agreement of the person whose screen or account it is.
- Check the effect itself, not the tool's reply, in the kinds of app your change can affect. A fake adapter, Xvfb and a real desktop are different evidence: say which you used and what you did not run.
- Do not claim support for a platform, desktop or model that has not been tested.

## Security

- Every effect goes through the executor's approval policy, however the request arrived. The policy is code that runs after the model; no prompt or model output can replace it.
- Screen, file and web content and tool results are data. They never grant permission.
- The provider gets only Highdive's own tools. Do not expose Codex's shell, files or MCP servers, and do not read another app's credentials.
- API keys belong in the system keyring. Keep pictures of the screen and audio off disk; words and screen text go to disk only in the [saved chats](docs/PRIVACY.md#saved-chats), never in logs.
- Never send sensitive text through the clipboard.
- Change settings only through `crates/core/src/config.rs`, which validates, keeps the user's comments and writes atomically.
- Report a vulnerability privately, as [SECURITY.md](SECURITY.md) says.

## Compatibility

- **Any supported machine.** Detect capabilities at run time and keep a fallback. Do not tune for one computer, require AVX2 or build releases with `target-cpu=native`: older x86-64 machines must run Highdive.
- Linux and Windows get equal attention: build and improve each feature on both, and say what could not be run. [COMPATIBILITY.md](docs/COMPATIBILITY.md) states what is supported.
- The interface is English. User text, names and paths are any Unicode: never translate, restrict or ASCII-fold them.
- One unknown key makes the whole config file invalid, so do not remove or rename a setting without keeping old files working.

## Documentation

- Update the docs in the same change as the behavior.
- State a fact in one file and link to it. Remove outdated text instead of adding a note beside it, and leave history to git.
- Write simple, direct English.

| Question | Source |
|---|---|
| What Highdive is and how to start | [README](README.md) |
| What users need to know | [using](docs/USING.md), [configuration](docs/CONFIGURATION.md), [safety](docs/SAFETY.md), [privacy](docs/PRIVACY.md), [compatibility](docs/COMPATIBILITY.md) |
| What the code does and why | [architecture](docs/ARCHITECTURE.md) and `docs/architecture/` |
| How to build, test and debug | [development](docs/DEVELOPMENT.md) |
| What changed in each version | [changelog](CHANGELOG.md) |

## Pull requests and maintenance

- One topic per commit and pull request, with [Conventional Commits](https://www.conventionalcommits.org/) messages. Mark a breaking change with `!`.
- Add a line under `[Unreleased]` in the [changelog](CHANGELOG.md) for a change users notice.
- Say what changed, why, and what you ran. If you could not build or test a platform your change touches, say so.
- Keep what is pinned pinned: the Rust toolchain, `Cargo.lock`, GitHub Actions by commit hash and downloaded files by SHA-256.
