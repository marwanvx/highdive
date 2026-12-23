# Highdive task workflow

For an agent task, the model chooses which tools to request. Stop, pause and supported reflexes run locally after transcription. Highdive owns their order, permission checks, execution and feedback. The desktop never accepts an arbitrary command line from the model. Choose local recognition or opt into Deepgram push-to-talk in Settings → Voice. The current model routes consume text, tool results and still images.

## Start with a controlled task

Run `./run` from the checkout. There is no public installer yet. Check the [desktop requirements and limits](COMPATIBILITY.md), including the Shell extension and display permissions on GNOME Wayland. The first launch opens Settings at Provider, with none chosen; it also opens when a paid API has a zero spending cap. No microphone starts automatically. Pick a provider you trust: choosing it is the permission to send it your requests and focused-window screenshots, and what its tools return, including the output of scripts it writes to work on your files. A Codex session uses the local signed-in app server. Key-based providers use the system secret service or an environment key. An OpenAI-compatible endpoint also needs a model ID and a base URL. Start with the [default approval policy](SAFETY.md). A compatible endpoint on this computer can run without a key and is not capped.

1. Open a disposable editor window. Make a request with a concrete target and end condition, such as “Type hello in this blank document and tell me whether the field contains hello. Leave the file unsaved.”
2. The keyboard button opens an editor below the bar. Enter and the arrow send. Escape clears a draft. Changing focus hides the editor and keeps the draft. Click the mic once and wait for “Mic on” before speaking. This means the input stream started. In hands-free mode it stays on between requests until you click the mic again. Push to talk also requires holding your configured shortcut. If voice setup fails, check the terminal where you ran `./run`.
3. During a task, the header shows the current operation. Expand the milestone row to see the model's intended route. A milestone represents intent. A successful tool receipt represents an observation by the executor. Neither alone proves the overall goal.
4. A question calls for a new answer. A permission prompt concerns one specific operation. Check the target, then click Allow or type yes. A hands-free spoken yes does not approve it, and the push-to-talk shortcut during the prompt stops the task. Refusal ends that request. An answer to a closed prompt grants nothing.
5. The square interrupts work. The microphone toggle ends the listening process launched by this bar. To pause, type “pause”. To resume, choose Carry on. Resumption is another request in the warm conversation, so Highdive must inspect the current window again.
6. To correct a running task, type into the box. With an API-key engine, the call already running finishes, the calls behind it are skipped and your words follow their results; a correction that arrives too late runs next, and Stop discards it. With Codex, and for anything spoken, it waits as the next request. While the box is open during a task, further actions wait (up to a minute) so your keystrokes do not land in another app; Stop still works.

## Who decides what

| Stage | Runtime behavior | Implementation |
|---|---|---|
| Route | Local stop and pause bypass the provider. The daemon admits one foreground task plus one waiter. The bar reports a refused submission without clearing the active task. | [voice router](../crates/cli/src/router.rs), [daemon admission](../crates/core/src/control.rs) |
| Prepare | Recheck the engine session, the chosen provider and spending rules. Discard old pointer, element, window and image state. | [session selection](../crates/agent/src/live.rs), [worker](../crates/agent/src/serve.rs), [tool state](../crates/agent/src/run.rs) |
| Observe | Every request starts with a view of the focused window when one can be taken. The model can ask for another screenshot, a window inventory or an element map. | [Codex](../crates/agent/src/host.rs), [request loop](../crates/agent/src/agent.rs), [keyed engines](../crates/agent/src/engine/keyed.rs) |
| Plan | The model can use a plan for multi-stage work. The optional plan tool has no desktop effect. | [instructions](../crates/agent/src/host.rs), [tool catalogue](../crates/agent/src/tools.rs), [bar](../crates/ui/Bar.qml) |
| Note | The model can record a fact it found (name, value, where) with a `note` step in `do`, alone or beside its next action, because keyed engines keep only the newest screenshot. Up to 50 per request. A note is only that call's arguments in the engine's conversation, so it lasts as long as the conversation does, is never written to disk or the timing log, and grants no approval. | [tool catalogue](../crates/agent/src/tools.rs), [tool state](../crates/agent/src/run.rs) |
| Execute | Assemble streamed arguments by call index. Reject duplicate IDs. Execute complete calls in order. A failure, terminal call or new window identity stops the batch, and so does a launch that did not take focus. `do`, the only tool that acts, runs up to 20 steps as ordinary calls and returns one view at the end; a failure, refused approval, unexpected window, private field or Stop ends the group, and positions from the old view are not used once it changed. A later `do` of keyboard and wait steps alone may follow a window an earlier `do` opened. | [stream reader](../crates/agent/src/stream.rs), [executor gate](../crates/agent/src/run.rs) |
| Check | After an input, wait for the window to hold still (at most 500 ms) and send the provider the updated picture: the picture is the evidence. The bar shows checking without echoing raw results. | [settle](../crates/agent/src/run.rs), [loop](../crates/agent/src/agent.rs), [status](../crates/core/src/control.rs) |
| Finish | Ask a specific question, return a result or pause when nothing changes any more. `done` or a plain text reply is the finished answer as the model wrote it. A call fails only when its input was not sent or was refused, or a selection or number reads back wrong. Only a declined approval, Stop, a focus mismatch before input and a detected private region block. | [results](../crates/agent/src/run.rs), [keyed budget](../crates/agent/src/agent.rs), [Codex budget](../crates/agent/src/host.rs) |

A modifying tool may already have acted before a later failure such as Stop. An unchanged picture is not an instruction to repeat the action. Inspect the target first.

## If a task stalls

| Symptom | Check |
|---|---|
| No bar | Run `./run` in the desktop session. Qt requires X11 or XWayland. Keep the two binaries together. |
| No model response | Open Settings. Verify the chosen provider, its login or key, model support and the API cap. Run `./run models` only if you intend to contact that destination. |
| No screen | Focus an ordinary opaque window. On GNOME Wayland, check **Settings → Controls → Check GNOME extension** or run `./run doctor --gnome-bridge`; see setup below. A focus change, missing geometry or unsupported surface can invalidate the frame even on a working setup. |
| Voice process exits | Try `./run listen` for terminal diagnostics. This starts real listening if the device and model are available. For typed requests, no voice model is needed. |
| Unclear action order | Use `./run ask "Describe the focused window without changing anything"` with the daemon running. The terminal prints tool calls and results. These can contain private text. |

### GNOME extension setup

Install or update the [included GNOME extension](ARCHITECTURE.md#gnome-shell-extension), sign out and back in, then enable it in the GNOME Extensions app or run `gnome-extensions enable highdive@marwanvx.github.io`. If the extension is already installed but unregistered, sign out and back in before trying to enable it. If GNOME reports it as incompatible, check the supported GNOME release rather than disabling GNOME's version checks.

The extension check reads only local GNOME status. A compatible advertised version does not prove a task can observe or act, and does not restore the screen/input grant. Use `./run doctor` to check the saved permission separately and `./run setup screen` only when you intend to open the system authorization prompt. KDE and other Wayland portal availability do not replace the GNOME bridge.

## Limits

- The task plan is model-authored and optional. A provider may skip it. The code enforces order and gates. It cannot prove that a valid action matches a person's intent. A changed image can be inconclusive. The failure guard tracks recent modifying calls and does not independently verify every milestone.
- A streamed batch is limited to eight calls and a `do` call to 20 steps (60 actions). A task runs while the screen, focus or results change. It pauses after 8 turns with nothing new, or when the same calls come 4 times with no effect on screen; say "continue" to carry on. A ceiling of 200 actions and model turns and the API cap still apply. A model that sends nothing for about 90 s (longer on slow machines) is asked once more, then the request ends. Stop cancels queued work. A completed external effect cannot be undone by Stop.
- The API cap checks settled daily use; it does not reserve pending charges or guarantee that the provider bill will stop at precisely the configured amount. Codex plan turns are tracked separately.
- A warm conversation retains text and tool receipts. Keyed requests discard prior images when beginning another request. Codex maintains its own thread. The remote service's retention is outside this code.
- Native X11 frames cover the monitors the focused window touches, in desktop pixels, and mask unrelated areas. X11 geometry filtering cannot identify every secret in a focused app. Keep sensitive windows and fields out of the task. The GNOME portal and extension have separate capture logic.
- Local tests exercise scripted decisions and real fixture windows. Live-provider accuracy, hardware microphone quality and the full desktop compatibility matrix require separate evaluation.

## Checking required applications

By default, `find_app` checks one exact desktop name or ID privately. With `by_capability`, it returns up to eight desktop IDs matching a role, category or MIME type. A match means the desktop entry advertises that capability. Launch and focus need separate verification.

The agent reuses the latest view for metadata reads. A changing screen interrupts queued pointer actions. A redraw alone cannot prove that a file was saved.

For a partial result it submits `done` with `success=false`, a summary of completed work and `remaining` describing the gap. Partial results retain a false success flag. A failure without a declared partial result stays unsuccessful.

To fill a form in fewer calls, the agent can replace a field's whole content with `type_text` and `replace`, and set a slider, spin box or (where the toolkit allows) combo box with `set_value`. A text that reads back differently, or a value that cannot be read, is said on an ok result; a wrong number or selection fails. Neither is retried.

Use `elements` with an optional `query` to narrow accessible names. Use `read_text` with `ocr=true` to inspect visible text in a region when accessibility provides only a short label. Password refusal still takes precedence. Check another permitted source when a requested fact is missing. A fresh Codex screenshot identical to the last full view of the same window reports `frame_unchanged` and omits the duplicate attachment.

## Browser requests

For “my browser”, Highdive can use the default HTTPS handler and focus its existing window. If several matching windows are open and none has focus, specify the intended window. An explicit browser name still selects that application. Opening a URL confirms a launch at most. Check the visible page and its source before using it as evidence, and search again if a link returns a 404.

## Reproduce the desktop smoke test

Build both binaries with `./run --version`. The test needs Xvfb, xauth, Python 3 and Tk. Pass the built CLI path as the last argument. Use a free display number in place of 207. Xvfb must be a dedicated server because the test moves and clicks the pointer.

```bash
xvfb-run -n 207 env -u WAYLAND_DISPLAY HIGHDIVE_TEST_XVFB=1 \
  python3 -I crates/agent/tests/fixtures/provider_smoke.py /path/to/debug/highdive
```

The [smoke fixture](../crates/agent/tests/fixtures/provider_smoke.py) starts a loopback HTTP server, uses temporary settings with no provider key, opens a single disposable button, and drives the real launcher, control socket, model adapter and X11 executor. It checks for exactly one activation and verifies that the next request excludes old screenshots. It then tests an out-of-bounds click followed by a success claim, which is accepted, and Stop during an intentionally stalled stream. The fixture never needs a cloud account or an audio device.

### Cold-start editor check

The model-free `launch_closed_editor_write_and_read_second_line_without_manual_setup` test starts with only a browser window, then checks app launch, confirmed focus, both typed lines, and an exact readback. In the missing-app and unconfirmed-focus cases the scripted engine asks instead of typing. This checks execution with a scripted engine, not a live model’s choice of tools.

For a separate native validation, close the editor and use a disposable desktop with only a browser open. With the chosen provider’s sharing enabled, ask Highdive to launch Text Editor, start a blank note, write two distinct lines, and reply with exactly the second line. Verify both lines in the editor and the reply. Opening or focusing the editor by hand does not pass. This uses a live provider; do not use private text or windows.

## Diagnosing a slow task

Starting Highdive again can reuse its running daemon even after you rebuild. When testing a new build, finish any active work, close the existing bar and its daemon, then run `./run` again. `packaging/highdive-start` is a developer helper for a specific prebuilt cache layout, not an installer or updater. Its `--restart` option only restarts the release build it recognizes behind the user's control socket.

Run `./run timing` during or after a task from the checkout. If you use the developer cache launcher, use `highdive-start --timing` instead. The daemon keeps the latest 1,024 milestones for the current or most recent agent request in memory. The command reports any omitted milestones. Read it before submitting another request or restarting the daemon. Each entry has milliseconds since dispatch, a round number and a fixed event name. The cache launcher also writes those milestones to `$XDG_STATE_HOME/highdive/launcher.log` (normally `~/.local/state/highdive/launcher.log`). Task numbering restarts with each daemon. Speech timing is separate.

| Interval | How to interpret it |
|---|---|
| callback_received to call_validated | Codex tool receipt and local schema validation. A rejection can end this interval early. |
| call_validated to dispatch_finished | Execution and any verification inside the tool. Automatic feedback can follow dispatch. |
| capture_ok to png_ready | A protected view became available and was then encoded. On HTTP routes this can include waiting for the end of the batch and building the data URL. |
| png_ready to response_flushed | On Codex this includes building the reply, checking readiness and the chosen provider, and flushing the local pipe. |
| response_flushed to first_inbound | Time until Highdive reads the next app-server message. It can be metadata. Look for the next callback_received to locate an actual tool request. Neither interval measures inference alone. |
| prepare to send | Building provider input, including picture encoding if present |
| send to first_data | HTTP setup, upload, network and provider processing up to the first nonempty event. This can include protocol metadata. |
| first_data to stream_end | Remaining response stream. A validated tool may already be running. |
| tool to tool_ok or tool_error | Local call, including approvals, verification or capture within the call |
| verify | Waiting for the window to hold still after an input; `visual_changing` (the 500 ms cap ended it) or `visual_unchanged` (nothing changed) may follow |
| capture | Obtaining a fresh view. After a modifying call this can fall between tool completion and the next round. |

To diagnose an open request, inspect the tool name and the milestones that follow it. `open_unresolved` means Highdive could not resolve the target and did not launch it. `launch_focus` means the OS launch call returned, not that the intended window was found. `focus_unconfirmed` means the launched window did not take focus, and a following `tool_ok` is not proof of it. `launch_already_sent` means a repeat of the same launch within 5 s was suppressed. Look for `capture_ok` to confirm that an image was available. `unknown_tool` and `invalid_tool_arguments` distinguish a missing tool from a rejected invocation without recording arguments. A missing `open_app` is evidence it was not attempted only when the trace covers the matching request from `start` to its end.

A `launch_timeout` marks the verification deadline. The last observation can distinguish `inventory_unavailable`, `handler_unknown`, `no_matching_window`, `ambiguous_windows`, `activation_failed` and `activation_unconfirmed`. A `focus_changed` or `frame_mismatch` stops the launch from raising a window. A failed encoding reports `encode_failed`. Labels are fixed, except the engine and model names and the short reason after a failure.

For a browser request, `browser_reuse` and `browser_launch` identify the attempted route. Check for `focus_confirmed` before assuming either worked. A `find_app` call reports `app_entry_found` or `app_no_exact_match`. A miss only rules out that exact desktop entry. An automatic screenshot has its own outcome, such as `capture_ok`, `capture_focus_blocked` or `capture_timeout`.

If the task ends in failure, look for `agent_reported_failure` (the agent explicitly called done with success false), or `runtime_failed` (execution failed, sometimes with a preceding engine error category). For rejected arguments, the new trace records the recognized tool name before `invalid_tool_arguments`. The reason after `tool_error` or `runtime_failed` is the error's first line without quoted text, paths, addresses or non-ASCII text; `script`, `read_text` and `clipboard_read` give none. The trace excludes tool arguments, page contents and the agent's reply. Read the bar for the agent's own explanation.

Times can overlap. Use the event order and avoid adding overlapping intervals. Codex uses a separate app-server connection, so it only has local milestones and model boundaries. The HTTP transport for keyed providers allows 15 seconds to connect, 60 seconds per read and 120 seconds total per request. These are failure limits. A timeout does not retry the desktop action. Check the current screen before resuming.
