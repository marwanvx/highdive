# highdive: guide for contributors and coding agents

highdive is a voice-and-screen desktop assistant: say what you want in English or Arabic and it operates your computer
(apps, browser, settings) with the real mouse and keyboard. Rust core, Qt Quick UI, Linux first.

Plan and requirements: `openspec/` (`openspec list`, `openspec show <change>`, order in `openspec/ROADMAP.md`).

## Commands (keep this table true)
| What | Command |
|---|---|
| Build | `cargo build` |
| Everything CI checks | `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test && cargo test --locked -p highdive-bench --lib -- --ignored --nocapture` |
| OpenSpec | `npx -y @fission-ai/openspec@latest validate --all` |

## Rules
- **Runs on CPUs without AVX2** (the reference machine is an i7-2600): never `target-cpu=native` or `-C target-cpu`
  above x86-64-v2 in release builds; native deps (ggml, ONNX) need runtime CPU dispatch or an AVX-only build.
- **No shell tool for the model.** The model acts only through the fixed tool list.
- **No content on disk by default**: no screenshots, audio or transcripts unless diagnostic logging is on.
- **Every speed claim has a timeline or bench number**; latency budgets live in one file.
- Every guard gets a failure proof: a test that shows it failing on bad input.
- **Input and capture work in every app, not one.** Any change to scrolling, clicking, typing or capture is verified by the agent itself (never by asking the owner) on the app matrix: Chrome and an Electron app (native Wayland and XWayland), Firefox, a GTK4 app, a Qt app, a terminal, LibreOffice. Use throwaway profiles/windows and read the result back (DevTools scrollY, event-logging test window, screenshot); never touch the owner's open apps.
- Dependencies: latest stable, each with a row in docs/ARCHITECTURE.md (version, why, alternative).
- Comments only for the why the code cannot show. Conventional Commits, one task per commit, no AI attribution.
- Run builds and tests on 3 of 4 cores on the owner's machine: `taskset -c 0-2,4-6 cargo …`.

## Skills (read before writing code)
- Rust: `.agents/skills/rust-best-practices/SKILL.md`; async/tokio code also `rust-async-patterns`; tests `rust-testing`.
- QML/Qt UI: `qt-qml` before writing, `qt-qml-review` before opening the PR.
- Specs and tasks: the `openspec-*` skills.

## Rules learned (one line each; rewrite, don't append history)
- GNOME refuses `org.gnome.Shell.Introspect.GetWindows` to normal clients; window geometry comes from our Shell extension.
- On GNOME Wayland AT-SPI "screen" extents equal window-relative extents; add the window origin.
