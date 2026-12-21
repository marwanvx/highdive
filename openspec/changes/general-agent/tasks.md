# Tasks

## 1. Remove special cases

- [x] 1.1 Remove `create_document` (`crates/agent/src/document.rs`, `document.py`) and every instruction or test that refers to it. The tool, its effect, policy, renderer, docs and tests are gone; the catalogue has 28 tools (`cargo test --locked`).
- [x] 1.2 Replace the Save-chooser state machine (`ChooserStep`, `FocusHandoff::Chooser`, `run/keys.rs` save logic, `gnome/chooser.rs`) with one generic rule for windows opened by the agent's own input. Keep the action-level safety checks. `Tools::follow_focus` is the rule; `run::tests` cover a dialog opened by a shortcut (typing blocked until a fresh frame), return of focus (fresh frame again), and a window that takes focus without our input or long after it (never adopted). Fake desktop only: no live GNOME run.
- [x] 1.3 Remove app-specific prompt lines and tool text. Engine instructions describe the generic loop only. `INSTRUCTIONS` no longer mentions files, documents or saving; `CODEX_INSTRUCTIONS` is removed.
- [x] 1.4 Stop the Codex thread from presenting its own sandbox as a limit on Highdive tools, at the configuration level. `thread/start` config sets `include_permissions_instructions` and `include_environment_context` to false; a request captured from a fake provider (CLI 0.178.0, model gpt-6-luna) has neither message and no "read-only" text. `view_image` is now disabled. `apply_patch` cannot be disabled by config and stays blocked by the read-only sandbox and the file-change refusal.

## 2. Measure

- [x] 2.1 Build a multi-app task suite (text editor, file manager, browser, office document, settings, calculator, dialogs) runnable in an isolated session with a real engine. It records pass/fail per task and a total pass rate. `highdive bench --apps` ([guide](../../../docs/APP-SUITE.md)) runs 22 outcome-checked tasks, each in its own Xvfb, D-Bus and temporary HOME; `crates/agent/src/suite/apps/tests.rs` and the CI X11 job (`--engine fake --strict`) prove the checks and the harness, and `--engine codex` drives the signed-in Codex CLI. Open: three real tasks were run as a smoke check and none passed yet: GTK4 windows are refused by the X11 capture filter (`x11_opacity`) and the office tasks are skipped without LibreOffice. The baseline is 2.2. Dialogs are covered by the Save and rename dialogs of the editor and file tasks, not by a separate dialog task.
- [ ] 2.2 Record the baseline on the owner's desktop with the Codex engine.
- [ ] 2.3 Run the same suite with a dedicated computer-use model (key-based) and compare. Choose the default from the results.

## 3. Rule

- [x] 3.1 Add the no-special-case rule to AGENTS.md so every future change is judged by the suite pass rate. Added as "No special cases". The suite itself (2.1) does not exist yet, so no pass rate is recorded.
