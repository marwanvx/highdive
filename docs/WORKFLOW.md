# Highdive task workflow

For an agent task, the model chooses which tools to request. Stop, pause and supported reflexes run locally after transcription. Highdive owns their order, permission checks, execution and feedback. The desktop never accepts an arbitrary command line from the model. Choose local recognition or opt into Deepgram push-to-talk in Settings → Voice. The current model routes consume text, tool results and still images.

## Start with a controlled task

Run `./run` from the checkout. There is no public installer yet. Check the [desktop requirements and limits](COMPATIBILITY.md), including the Shell extension and display permissions on GNOME Wayland. The first launch opens Settings if consent is missing or the API spending cap is zero. No microphone starts automatically. Pick a provider you trust and enable Sharing only for that destination. Changing providers or endpoint addresses in the UI clears the previous approval to share. A Codex session uses the local signed-in app server. Key-based providers use the system secret service or an environment key. An OpenAI-compatible endpoint also needs a model ID and a base URL. Start with the [default approval policy](SAFETY.md). A compatible endpoint can run without a key but not without consent and a positive API cap.

1. Open a disposable editor window. Make a request with a concrete target and end condition, such as “Type hello in this blank document and tell me whether the field contains hello. Leave the file unsaved.”
2. The keyboard button opens an editor below the bar. Enter and the arrow send. Escape clears a draft. Changing focus hides the editor and keeps the draft. Click the mic once and wait for “Mic on” before speaking. This means the input stream started. In hands-free mode it stays on between requests until you click the mic again. Push to talk also requires holding your configured shortcut. If voice setup fails, check the terminal where you ran `./run`.
3. During a task, the header shows the current operation. Expand the milestone row to see the model's intended route. A milestone represents intent. A successful tool receipt represents an observation by the executor. Neither alone proves the overall goal.
4. A question calls for a new answer. A permission prompt concerns one specific operation. Check the target, then click Allow or type yes. A hands-free spoken yes does not approve it, and the push-to-talk shortcut during the prompt stops the task. Refusal ends that request. An answer to a closed prompt grants nothing.
5. The square interrupts work. The microphone toggle ends the listening process launched by this bar. To pause, type “pause”. To resume, choose Carry on. Resumption is another request in the warm conversation, so Highdive must inspect the current window again.

## Who decides what

| Stage | Runtime behavior | Implementation |
|---|---|---|
| Route | Local stop and pause bypass the provider. The daemon admits one foreground task plus one waiter. A further request is refused. | [voice router](../crates/cli/src/router.rs), [daemon admission](../crates/core/src/control.rs) |
| Prepare | Recheck the engine session, consent and spending rules. Discard old pointer, element, window and image state. | [session selection](../crates/agent/src/live.rs), [worker](../crates/agent/src/serve.rs), [tool state](../crates/agent/src/run.rs) |
| Observe | Codex attempts a focused frame at the start. API engines normally begin with the request and can ask for a screenshot, window inventory or element map. A compatible-provider initial-frame experiment is opt-in, not the default. | [Codex](../crates/agent/src/codex.rs), [request loop](../crates/agent/src/agent.rs), [keyed engines](../crates/agent/src/engine/keyed.rs) |
| Plan | The shared instructions request two to six short milestones for complex tasks. The optional plan tool has no desktop effect. | [instructions](../crates/agent/src/codex.rs), [tool catalogue](../crates/agent/src/tools.rs), [bar](../crates/ui/Bar.qml) |
| Execute | Assemble streamed arguments by call index. Reject duplicate IDs. Execute complete calls in order. A failure, terminal call or window transition prevents further actions from that batch. | [stream reader](../crates/agent/src/stream.rs), [executor gate](../crates/agent/src/run.rs) |
| Check | Inspect tool results, compare frames or read back text where possible. After actions, the provider normally gets an updated picture. The bar shows checking or recovery without echoing raw results. | [verification](../crates/agent/src/run.rs), [loop](../crates/agent/src/agent.rs), [status](../crates/core/src/control.rs) |
| Finish | Ask a specific question, return a result or pause at the budget. A failed tracked effect blocks a success claim until another tracked effect succeeds. | [results](../crates/agent/src/run.rs), [keyed budget](../crates/agent/src/agent.rs), [Codex budget](../crates/agent/src/codex.rs) |

A modifying tool may already have acted before a later check fails. A timeout or an inconclusive frame is not an instruction to repeat the action. Inspect the target first.

## If a task stalls

| Symptom | Check |
|---|---|
| No bar | Run `./run` in the desktop session. Qt requires X11 or XWayland. Keep the two binaries together. |
| No model response | Open Settings. Verify consent, provider login or key, model support and the API cap. Run `./run models` only if you intend to contact that destination. |
| No screen | Focus an ordinary opaque window. On GNOME Wayland, check **Settings → Controls → Check GNOME extension** or run `./run doctor --gnome-bridge`; see setup below. A focus change, missing geometry or unsupported surface can invalidate the frame even on a working setup. |
| Voice process exits | Try `./run listen` for terminal diagnostics. This starts real listening if the device and model are available. For typed requests, no voice model is needed. |
| Unclear action order | Use `./run ask "Describe the focused window without changing anything"` with the daemon running. The terminal prints tool calls and results. These can contain private text. |

### GNOME extension setup

Install or update the [included GNOME extension](ARCHITECTURE.md#gnome-shell-extension), sign out and back in, then enable it in the GNOME Extensions app or run `gnome-extensions enable highdive@marwanvx.github.io`. If the extension is already installed but unregistered, sign out and back in before trying to enable it. If GNOME reports it as incompatible, check the supported GNOME release rather than disabling GNOME's version checks.

The extension check reads only local GNOME status. A compatible advertised version does not prove a task can observe or act, and does not restore the screen/input grant. Use `./run doctor` to check the saved permission separately and `./run setup screen` only when you intend to open the system authorization prompt. KDE and other Wayland portal availability do not replace the GNOME bridge.

## Limits

- The task plan is model-authored and optional. A provider may skip it. The code enforces order and gates. It cannot prove that a valid action matches a person's intent. A changed image can be inconclusive. The failure guard tracks recent modifying calls and does not independently verify every milestone.
- Batches are limited to eight calls. The default budget is 40 model rounds for keyed engines and 40 tool calls for Codex. A plan call counts toward the applicable batch/call limits; several calls can share one keyed round. Stop cancels queued work. A completed external effect cannot be undone by Stop.
- The API cap checks settled daily use; it does not reserve pending charges or guarantee that the provider bill will stop at precisely the configured amount. Codex plan turns are tracked separately.
- A warm conversation retains text and tool receipts. Keyed requests discard prior images when beginning another request. Codex maintains its own thread. The remote service's retention is outside this code.
- Native X11 supports one monitor on this route. Frames keep desktop dimensions and mask unrelated areas. X11 geometry filtering cannot identify every secret in a focused app. Keep sensitive windows and fields out of the task. The GNOME portal and extension have separate capture logic.
- Local tests exercise scripted decisions and real fixture windows. Live-provider accuracy, hardware microphone quality and the full desktop compatibility matrix require separate evaluation.

## Reproduce the desktop smoke test

Build both binaries with `./run --version`. The test needs Xvfb, xauth, Python 3 and Tk. Pass the built CLI path as the last argument. Use a free display number in place of 207. Xvfb must be a dedicated server because the test moves and clicks the pointer.

```bash
xvfb-run -n 207 env -u WAYLAND_DISPLAY HIGHDIVE_TEST_XVFB=1 \
  python3 -I crates/agent/tests/fixtures/provider_smoke.py /path/to/debug/highdive
```

The [smoke fixture](../crates/agent/tests/fixtures/provider_smoke.py) starts a loopback HTTP server, uses temporary settings with no provider key, opens a single disposable button, and drives the real launcher, control socket, model adapter and X11 executor. It checks for exactly one activation and verifies that the next request excludes old screenshots. It then tests an out-of-bounds click followed by a false success claim, and Stop during an intentionally stalled stream. The fixture never needs a cloud account or an audio device.

### Cold-start editor check

The model-free `launch_closed_editor_write_and_read_second_line_without_manual_setup` test starts with only a browser window, then checks app launch, confirmed focus, both typed lines, and an exact readback. Missing-app and unconfirmed-focus cases must not send input. This checks execution with a scripted engine, not a live model’s choice of tools.

For a separate native validation, close the editor and use a disposable desktop with only a browser open. With the chosen provider’s sharing enabled, ask Highdive to launch Text Editor, start a blank note, write two distinct lines, and reply with exactly the second line. Verify both lines in the editor and the reply. Opening or focusing the editor by hand does not pass. This uses a live provider; do not use private text or windows.

## Diagnosing a slow task

Starting Highdive again can reuse its running daemon even after you rebuild. When testing a new build, finish any active work, close the existing bar and its daemon, then run `./run` again. `packaging/highdive-start` is a developer helper for a specific prebuilt cache layout, not an installer or updater. Its `--restart` option only restarts the release build it recognizes behind the user's control socket.

Run `./run timing` during or after a task from the checkout. If you use the developer cache launcher, use `highdive-start --timing` instead. The daemon keeps the latest 64 milestones for the current or most recent agent request. Each entry has milliseconds since dispatch, a round number and a fixed event name. The cache launcher also writes those milestones to `$XDG_STATE_HOME/highdive/launcher.log` (normally `~/.local/state/highdive/launcher.log`). Task numbering restarts with each daemon. Speech timing is separate.

| Interval | How to interpret it |
|---|---|
| prepare to send | Building provider input, including picture encoding if present |
| send to first_data | HTTP setup, upload, network and provider processing up to the first nonempty event. This can include protocol metadata. |
| first_data to stream_end | Remaining response stream. A validated tool may already be running. |
| tool to tool_ok or tool_error | Local call, including approvals, verification or capture within the call |
| verify | Comparing screen changes or reading back a typed value |
| capture | Obtaining a fresh view. After a modifying call this can fall between tool completion and the next round. |

To diagnose an open request, inspect the tool name and the milestones that follow it. `open_unresolved` means Highdive could not resolve the target and did not launch it. `launch_focus` means the OS launch call returned, not that the intended window was found. `focus_unconfirmed` means Highdive could not verify the target window; a following `tool_ok` is not proof of focus. A missing `open_app` is evidence it was not attempted only when the trace covers the matching request from `start` to its end.

Times can overlap. Use the event order and avoid adding overlapping intervals. Codex uses a separate app-server connection, so it only has local milestones and model boundaries. The HTTP transport for keyed providers allows 15 seconds to connect, 60 seconds per read and 120 seconds total per request. These are failure limits. A timeout does not retry the desktop action. Check the current screen before resuming.
