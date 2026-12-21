# Proposal

## Why

Highdive must operate any app the way a person does: look, act, check, continue. Recent fixes went the other way. A Save-dialog state machine, a `create_document` tool that writes files without the app, and prompt lines that correct one confusion at a time make single demos pass while unfamiliar screens still fail. Each special case adds code that only one task exercises and hides the real weakness.

## What Changes

- **No task-, app- or dialog-specific behavior.** The engine sees the screen and uses the same small set of generic tools in every app: view, read, click, type, press keys, scroll, drag, wait, list and focus windows, open an app or address. A fix that helps one app but not the others is not accepted.
- **Remove the shortcuts.** `create_document` and its helper go. Files are created and saved through the app the user named or the default one.
- **Generic window handoff.** Replace the Save-chooser state machine with one rule for any window that appears and takes focus because of the agent's own input (dialogs, pickers, pop-ups): it becomes the input target only after a fresh view of it. Safety checks stay at the action level (send, delete, pay, overwrite ask), independent of the app.
- **Engine context without misleading claims.** Do not let an engine describe capabilities Highdive does not use (for example the Codex sandbox) as limits on Highdive's tools. Fix this where the engine is configured, not with prompt corrections.
- **Measure, then choose.** A broad multi-app task suite with a pass rate is the only progress measure. Run it for each engine, including a dedicated computer-use model when a key is available, before changing defaults.

## Capabilities

### New Capabilities
- `general-agent`: app-independent operation and the evaluation that proves it.

### Modified Capabilities

## Impact

`crates/agent` (tools, run loop, Codex instructions, document helper), `crates/desktop` (GNOME chooser ownership), `crates/core/src/engine/codex.rs`, `crates/bench` (task suite). Existing per-task checks that only covered removed shortcuts are deleted with them.
