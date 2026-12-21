# Tasks

## 1. Remove special cases

- [ ] 1.1 Remove `create_document` (`crates/agent/src/document.rs`, `document.py`) and every instruction or test that refers to it.
- [ ] 1.2 Replace the Save-chooser state machine (`ChooserStep`, `FocusHandoff::Chooser`, `run/keys.rs` save logic, `gnome/chooser.rs`) with one generic rule for windows opened by the agent's own input. Keep the action-level safety checks.
- [ ] 1.3 Remove app-specific prompt lines and tool text. Engine instructions describe the generic loop only.
- [ ] 1.4 Stop the Codex thread from presenting its own sandbox as a limit on Highdive tools, at the configuration level.

## 2. Measure

- [ ] 2.1 Build a multi-app task suite (text editor, file manager, browser, office document, settings, calculator, dialogs) runnable in an isolated session with a real engine. It records pass/fail per task and a total pass rate.
- [ ] 2.2 Record the baseline on the owner's desktop with the Codex engine.
- [ ] 2.3 Run the same suite with a dedicated computer-use model (key-based) and compare. Choose the default from the results.

## 3. Rule

- [ ] 3.1 Add the no-special-case rule to AGENTS.md so every future change is judged by the suite pass rate.
