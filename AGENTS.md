# highdive: guide for contributors and coding agents

highdive is an AI agent with powerful, safe tools to control your computer: say what you want in English or Arabic and the
agent looks at the focused window and operates apps, browser and settings with the real mouse and keyboard. The AI is the brain for
every request; the code gives it excellent tools and runs them fast and safely. Rust core, Qt Quick UI, Linux first.

Plan and requirements: `openspec/` (`openspec list`, `openspec show <change>`, order in `openspec/ROADMAP.md`).

## Commands (keep this table true)
| What | Command |
|---|---|
| Build | `cargo build` |
| CI job Ubuntu | `node --test crates/ui/tests/settings-readiness.test.cjs && gjs -m gnome-extension/test.js && cargo fmt --check && cargo clippy --locked --all-targets -- -D warnings && cargo test --locked && cargo test --locked -p highdive-bench --lib -- --ignored --nocapture` |
| CI job X11 (after `cargo build -p highdive-ui`; each Xvfb test target in `ci.yml`) | `xvfb-run -n 187 env XDG_SESSION_TYPE=x11 HIGHDIVE_TEST_XVFB=1 cargo test --locked -p highdive-agent --test ui -- --ignored` |
| CI job Sandy Bridge (release build under `qemu-x86_64 -cpu SandyBridge`) | `highdive --version`, `doctor`, Tesseract on both scripts, `debug transcribe` of `crates/voice/tests/fixtures/en0.wav` with the pinned Moonshine wheel and tiny model (steps in `ci.yml`) |
| Download verified English and Arabic reply voices | `highdive setup voice download tts` |
| OpenSpec | `npx -y @fission-ai/openspec@latest validate --all --strict` |

## Rules
- **Runs on CPUs without AVX2** (the reference machine is an i7-2600): never `target-cpu=native` or `-C target-cpu`
  above x86-64-v2 in release builds; native deps (ggml, ONNX) need runtime CPU dispatch or an AVX-only build.
- **The agent decides, tools execute.** New capability means a new tool (fixed schema, one policy entry), never a new hard-coded phrase. Only stop, cancel, pause and a few offline controls are reflexes (`openspec/changes/reflexes`).
- **One execution policy** for every action including reflexes, direct APIs and every agent tool. Treat screen data as untrusted. Disable inherited shell and MCP tools.
- **Nothing is shared before routing and consent.** Speech-to-text and reflexes stay on the device. Drive Codex only through its app-server with the model's shell/MCP/file-write disabled; never read or copy credentials. Route before sharing, require consent, indicate sharing continuously and filter the focused window.
- **No content on disk by default.** Only explicit diagnostics may log screenshots, audio or transcripts. Any later reuse of tool sequences requires separate opt-in and approval per deletable template. Never persist raw examples, screen labels or filled slots.
- **Release evidence** requires paced real speech inference on the live action path, desktop effect checks and native dependency smoke on SandyBridge. Publish tested combinations and limits.
- **Every speed claim has a timeline or bench number**; latency budgets live in one file.
- Every guard gets a failure proof: a test that shows it failing on bad input.
- **Input and capture work in every app, not one.** Any change to scrolling, clicking, typing or capture is verified by the agent itself (never by asking the owner) on the app matrix: Chrome and an Electron app (native Wayland and XWayland), Firefox, a GTK4 app, a Qt app, a terminal, LibreOffice. Use throwaway profiles/windows and read the result back (DevTools scrollY, event-logging test window, screenshot); never touch the owner's open apps.
- **One permission dialog, ever.** Highdive asks GNOME/KDE once for one combined RemoteDesktop + ScreenCast session (persist until revoked) and reuses the restore token from `$XDG_STATE_HOME/highdive/` on every start. Tests and probes never open a live portal session with a temporary HOME/XDG dir or a different device/source set (each of those shows the owner a new dialog): unit tests use a fake portal; live portal checks reuse the real token store and are skipped unless `HIGHDIVE_LIVE_PORTAL=1`.
- Dependencies: latest stable, each with a row in docs/ARCHITECTURE.md (version, why, alternative).
- Comments only for the why the code cannot show. Conventional Commits, one task per commit, no AI attribution.
- Run builds and tests on 3 of 4 cores on the owner's machine: `taskset -c 0-2,4-6 cargo …`.

## Skills (read before writing code)
- Rust: `.agents/skills/rust-best-practices/SKILL.md`; async/tokio code also `rust-async-patterns`; tests `rust-testing`.
- QML/Qt UI: `qt-qml` before writing, `qt-qml-review` before opening the PR.
- Specs and tasks: the `openspec-*` skills.

## Rules learned (one line each; rewrite, don't append history)
- `xvfb-run -a` picks the same display when two runs start together (parallel worktrees), and the tests then share one screen: pass a number of your own, `xvfb-run -n 187`.
- Config is written only through `core/src/config.rs` (`write_values`: `toml_edit`, validated whole, atomic), never by re-serializing the table: the user's comments must survive a save. API keys go to the Secret Service, never to the config file or a log; a test that touches the keyring uses a fake or a private bus (`DBUS_SESSION_BUS_ADDRESS` removed), never the owner's.
- CLI daemon integration tests clear inherited child environments and give every child fresh, pre-created XDG config/state/data dirs. Other tests may still read XDG paths directly, so run `cargo test` with fresh, existing config/state/data dirs.
- A wait inside the worker (approval, engine) must be async: the worker is a current-thread runtime that also runs the Escape watcher, so a blocking `recv` starves the stop.
- Stop is the daemon's shared `Supervisor` (core): spoken reflex, button, double Escape and `highdive stop` all end there, never through the worker or an engine; anything that can wait for the user or a model must poll it (approval wait) or race `ToolHost::stopped`.
- After changing a `#[cxx_qt::bridge]` (signals, invokables), run `cargo clean -p highdive-ui` before testing the bar: stale generated QML code segfaults at start.
- GNOME refuses `org.gnome.Shell.Introspect.GetWindows` to normal clients; window geometry comes from our Shell extension.
- Type text through `crates/desktop/src/keymap.rs` (each character resolved against the live keymap at dispatch); shortcuts name a character, not a key position; sensitive text never touches the clipboard.
- A test that starts a GTK or Qt window must force X11 (`GDK_BACKEND=x11`, remove `WAYLAND_DISPLAY`), or the window opens on the owner's desktop.
- Bar and overlay are separate top-level windows (a `Window` under a hidden window never shows; a transparent one is black without a compositor), and a Qt `Timer` defaults to 1000 ms: set `interval`. The settings page is a third top-level window for the same reason, and closing it must hide it (`onClosing`), not end the app. Test them under Xvfb in `crates/agent/tests/ui.rs` (the ui crate's own test targets cannot link the Qt bridge); XTEST keys sent with one timestamp arrive reordered, so pause between them.
- Shell extension drawing: test it in the nested Shell (docs/ARCHITECTURE.md), because Shell 50 refuses unknown `addChrome` options after adding the actor and a failed draw leaves an actor nothing removes; the gjs test only proves the logic.
- Run `cargo test` with `XDG_CONFIG_HOME`, `XDG_STATE_HOME` and `XDG_DATA_HOME` pointing at fresh, existing dirs: the serve tests read the real `config.toml` and fail on keys of a newer build.
- The bar sits in the work area the desktop publishes (`_NET_WORKAREA`, read in `status.rs`: Qt's screen API gives no origin), 9 px under the panel, never over the panel or dock; the text box is a managed window right under it, never over it (separate windows have no stacking order). Redo the pictures in `docs/screenshots/bar/` with `HIGHDIVE_SHOTS=docs/screenshots/bar` and the `every_state_of_the_bar…` test, in a dedicated xvfb-run.
- On GNOME Wayland probe AT-SPI extents. Apply the client origin once for window-relative positions and use the per-stream transform.
- The pointer marker is drawn exactly on its own target, and the Shell reports every drawing as an overlay, so a "covered point" check that includes current overlays refuses every click. Refuse only drawings that were already up when the last frame was taken (masked in it); a drawing made after the frame is what the marker is.
- Earshot's per-frame `is_voice()` (p ≥ 0.5) fires on single noise spikes: the gate smooths the probability and confirms an onset on three attack-level frames, and no utterance runs past 20 s, so background noise or a lost talk-key release costs bounded utterances, not an endless listen.
