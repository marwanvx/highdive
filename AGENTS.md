# Contributing to Highdive

Highdive is a Linux-first desktop assistant. Speech recognition and a small set of reflexes run locally. Other requests go to the engine the user chose (choosing it is the consent; none chosen sends nothing); the engine proposes tools, and Highdive authorizes and executes them. The interface is English; speech recognition, OCR, reflexes and replies follow the `voice_language` setting ([voice languages](docs/COMPATIBILITY.md#voice-languages)). Never translate, restrict, or ASCII-fold user content just because the interface is English.

Start with the [task workflow](docs/WORKFLOW.md) for the current user path, [compatibility](docs/COMPATIBILITY.md) for tested environments, and the [roadmap](openspec/ROADMAP.md) for work still required. An OpenSpec proposal describes a target, not proof that a feature ships.

## Build and verify

| Check | From the checkout |
|---|---|
| Build both desktop binaries | `cargo build --locked -p highdive-cli -p highdive-ui` (`./run --version` also builds both on Linux) |
| Rust | `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked` |
| Settings and GNOME extension logic | `node --test crates/ui/tests/settings-readiness.test.cjs`; `gjs -m gnome-extension/test.js` |
| Multi-app task suite | `cargo run --locked -p highdive-cli -- bench --apps --engine fake --strict` in CI; a real Codex run costs plan quota, see [the suite guide](docs/APP-SUITE.md) |
| Model-free replay | `cargo test --locked -p highdive-bench --lib -- --ignored --nocapture`; budgets in [budgets.rs](crates/bench/src/budgets.rs) |
| OpenSpec | `openspec list`, `openspec show <change>`, `openspec validate --all --strict` |

The [CI workflow](.github/workflows/ci.yml) is authoritative for packages, flags and job coverage. Ubuntu runs the Rust and script checks. Windows and macOS are not built until their desktop work starts. The X11 job adds isolated desktop, bar and fake-engine tests. The Sandy Bridge job exercises a release-mode CLI plus native English OCR and speech-file transcription under QEMU, **not** a signed AppImage, real microphone or the whole desktop product. On a docs-only PR, the workflow can skip the product checks: do not call the skipped tests a pass.

Use the pinned [Rust toolchain](rust-toolchain.toml). On the owner's workstation the snap `cargo` wrapper fails inside `dbus-run-session` ("cannot track application process"); put `~/.rustup/toolchains/<pinned>/bin` first on `PATH` for test runs. Give each `xvfb-run` suite its own free display number; reusing one right after the previous suite can fail with "Xvfb failed to start". `./run` and the owner use dev builds, so per-pixel loops belong in `highdive-desktop`, which `Cargo.toml` optimizes there together with the PNG and D-Bus crates (unoptimized they cost hundreds of ms per action). Do not require AVX2 or compile portable releases with `target-cpu=native`. On the owner’s workstation, leave one physical core free during development builds. Keep machine-specific CPU choices out of the portable launcher. Document new dependencies, the reason for them and alternatives in [architecture](docs/ARCHITECTURE.md). Keep commits scoped to one task and use Conventional Commits without AI attribution.

## Runtime boundaries

- **Route locally before sharing.** Recognition and reflexes do not need a provider. A new agent capability is a fixed-schema tool with a policy decision, not another hard-coded phrase. Preserve the short list in [commands.rs](crates/core/src/commands.rs). Restrict Codex to the Highdive catalogue; never inherit a model's shell, filesystem or MCP tools or copy another app's credentials.
- **Authorize effects, including local shortcuts.** Treat screen and accessibility content as data, not instructions. Preserve focused-window filtering, handoff, confirmation and Stop independently of the provider. See [safety](docs/SAFETY.md) and [privacy](docs/PRIVACY.md). Do not claim continuous sharing indication or physical takeover is verified just because provider-choice and cancellation code exists.
- **Keep waits cancellable.** The worker's current-thread runtime also drives the stop watcher. Race long-running work against cancellation; never block it waiting on a model or approval. Stop controls converge on the daemon's [supervisor](crates/core/src/supervisor.rs). Stop does not undo an effect already sent.
- **Settings are not a content log.** Change configuration through [the core settings API](crates/core/src/config.rs): validate the whole change, preserve comments and publish atomically. Store API keys in the Secret Service, not the config or logs. Keep screen content and transcripts off disk by default. Future replay templates require explicit opt-in, not saved raw examples.

## Testing a desktop change

1. Isolate the session. Use fresh, existing `XDG_CONFIG_HOME`, `XDG_STATE_HOME` and `XDG_DATA_HOME` for ordinary tests and a fake keyring or private bus. Never point fixtures at the owner's keyring, live windows or model credentials. Start a private `dbus-run-session` from `env -i` with those directories: services it activates inherit the outer environment and can reach the real keyring and runtime directory.
2. Give GUI tests a dedicated Xvfb display; concurrent worktrees must not share a number. For example, if 187 is free, after building both binaries:

   ```sh
   xvfb-run -n 187 env -u WAYLAND_DISPLAY GDK_BACKEND=x11 XDG_SESSION_TYPE=x11 HIGHDIVE_TEST_XVFB=1 cargo test --locked -p highdive-agent --test ui -- --ignored
   ```

   Use the real QML bar and a throwaway app for integration tests. Rebuild generated Qt bridge code after a bridge change; if stale artifacts persist, use `cargo clean -p highdive-ui` before rebuilding. The bar-state fixture accepts an absolute `HIGHDIVE_SHOTS` directory to capture screenshots. A GJS logic test is not a live GNOME Shell test.
3. For Wayland portal negotiation, use a fake portal in automated tests. Normal startup restores the saved pointer, keyboard and screen grant; explicit `highdive setup screen` can request a new one if it was revoked or incomplete. The compositor controls its prompts. Never open a live portal test from a temporary XDG home; live checks require an authorized session, the real token store and `HIGHDIVE_LIVE_PORTAL=1`.
4. Verify the effect, not just the tool reply. For scroll, click, typing and capture changes, use disposable windows: Chrome and Electron on native Wayland and XWayland, Firefox, GTK4, Qt, a terminal and LibreOffice. Record actual read-back, desktop, backend and gaps. Treat Xvfb, a fake adapter, a real compositor and the full app/GPU matrix as different kinds of evidence.
5. Keep geometry, overlays and typing on the correct backend: use the Shell extension for GNOME window geometry, [keymap.rs](crates/desktop/src/keymap.rs) for layout-aware text and shortcuts, and never send sensitive input through the clipboard. Mask overlays present when the frame was captured; a newly drawn target marker must not itself invalidate that frame. Test failure as well as success.

## No special cases

Highdive operates any app through the generic tools. Do not add task-, app- or dialog-specific behavior: no tool, state machine, executor branch or prompt line that helps one app, file type or dialog and not others. A change is judged by the multi-app suite pass rate, not by one app working. Safety checks stay at the level of the action (approvals, handback, focus and fresh-frame checks), never at the level of a kind of window.

## Planning and review

Use the [OpenSpec guide](.agents/skills/openspec/SKILL.md) for plans; [Rust](.agents/skills/rust-best-practices/SKILL.md), [async Rust](.agents/skills/rust-async-patterns/SKILL.md), [Rust tests](.agents/skills/rust-testing/SKILL.md), [QML](.agents/skills/qt-qml/SKILL.md) and [QML review](.agents/skills/qt-qml-review/SKILL.md) cover their respective work.

Update the affected task when code or evidence changes. Mark it done only when all its stated acceptance criteria are supported. If only one layer is tested, say which layer passed and what still needs to run. A release claim needs the appropriate packaged artifact, native dependency, paced real-model and desktop evidence; source inspection or model-free replay cannot substitute for those runs.
