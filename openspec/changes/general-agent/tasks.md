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

## 4. Own pointer

- [x] 4.1 Accessibility first, pointer last. An input that targets an element id runs through AT-SPI without moving the pointer (`Action` for a plain left click, `GrabFocus` for an editable element, `EditableText` for text, only when the field proves it has focus); coordinates, right/double click, drag, scroll and elements without a usable action keep the pointer. The owner's pointer is put back after a pointer action (bridge 7 `PointerAt`/`PointerRelease`, restored only if still at the agent's target); the custom agent cursor image and the hiding of the native pointer are removed, and accessibility actions get a ring at the element. Physical mouse motion stops only pointer actions. The executor path is shared (`Target::Element`): approval, hand-back, focus check, stale refusal and verification are unchanged, and the code has no per-app branch. Evidence: `cargo test --locked` (core scope/risk test for `Target::Element`, fake-desktop tests that an element click and a text set dispatch no pointer event and still ask, hand back and verify, pointer fallback releases, the owner's motion does not stop an accessibility task, AT-SPI fake-bus tests for action choice, stale refusal and caret/selection insert), `gjs -m gnome-extension/test.js`, and the Xvfb GTK test in `crates/agent/tests/live.rs` (a real button pressed and an entry set through AT-SPI, X pointer unchanged). Not run: a live GNOME Wayland session with bridge 7 (needs a logout) and a nested Shell, so the restore and the takeover signal are checked only in gjs and fakes. Why the native pointer showed beside the agent cursor on bridge 6 was found by reading the code (the hide lasted only while a cursor session was open and any plain annotation or the takeover path ended it), not reproduced; the mechanism no longer exists.

## 5. Short scripts

- [x] 5.1 A generic `script` tool (Rhai, `crates/agent/src/run/script.rs`) with file functions and `tool()`, under the existing approval policy and Stop. Evidence: `cargo test --locked` (temporary folders and the fake desktop: every function, one question per overwrite or delete call, refusal, never-ask, hidden and symlinked paths, Highdive's own folders, limits and Stop, `tool()` approval, a temporary trash) and two suite tasks whose fake-engine script is checked on disk. Not run: any real model, the live desktop, or the user's real trash.
- [ ] 5.2 Measure with a real engine whether many-file tasks take fewer replies and pass more often.
