# Control: socket, approvals, stop and the bar

The daemon is the one place where requests, answers and stop signals meet. The CLI, the listener, the bar and the GNOME extension all reach it. The code is [control.rs](../../crates/core/src/control.rs), [task.rs](../../crates/core/src/task.rs) and [supervisor.rs](../../crates/core/src/supervisor.rs).

## The socket

`$XDG_RUNTIME_DIR/highdive/control.sock`. The directory is mode 0700, a lock on it keeps a second daemon out, and daemon and client each check that the other has the same user id.

Messages are one JSON object per line. A request line must fit in 4096 bytes and arrive within 30 s. Only the timing reply may be larger (256 KiB). An unknown command gets `{"error":"invalid request"}`.

| `command` | Fields | Reply |
|---|---|---|
| `status` | | `{"status":"running"}` |
| `ask` | `request` | Task events until `end` |
| `say` | `text`, `context` | Routed like speech, see below |
| `approve` | `id`, `yes` | `{"answered":bool}` |
| `stop`, `pause` | | `{"acting":bool}`: was a task running |
| `composing` | `open` | Holds actions while the user types |
| `open` | `page`: `settings` or `text` | `{"opened":bool}`: was a bar listening |
| `subscribe` | | A stream of bar events |
| `listen` | | The listener sends its events here |
| `context` | | The open prompt and stop count, to tag an utterance |
| `timing`, `record` | `timeline` for `record` | [Request timing](../DEVELOPMENT.md) |
| `capture` | | Capture stage counts and times, for `doctor` |

## Tasks

`ask` streams `call`, `result`, `risky` (a risky action sent without a question), `approve` and finally `end` with `kind`, `text` and `success`. The kinds are `done`, `partial`, `asked`, `said`, `paused`, `stopped`, `refused` (spend cap) and `failed`.

One task runs and one request may wait behind it. A further one ends as `failed` with "The agent is busy", so background noise cannot queue stale commands. A client that hangs up stops its own task only. A queued request whose client hangs up never runs.

## Routing typed text

`say`, and `ask` while a task is running, are routed in this order.

1. Stop, cancel and pause words halt.
2. A whole yes or no answers the open prompt. With no prompt, the words are ordinary text. "ok" is not an answer.
3. Typed text during a keyed-engine task is added to it as a correction: an open prompt is answered no, and the sender gets "Added to the running task."
4. Anything else is a new request.

Each utterance carries the stop count and prompt id from when it began. Text begun before a stop is discarded, and a yes can only answer the prompt that was open then.

An open or focused text box holds the running task's actions, so keystrokes do not land in the app an action focuses. The hold ends 60 s after the last keystroke, in case the bar dies with the box open.

## Approvals

The worker numbers each prompt, and ids never repeat while the daemon runs. It sends `{"event":"approve","id":N,"text":...}` to the asking client and `{"event":"approval",...}` to the bar. The text names the action, the element and the window, or the resolved thing to open. Typed text is never shown.

Either side answers with `approve`. An id works once, and an old id changes nothing, so an answer allows exactly the action previewed. The prompt closes (`approval` with id 0) on an answer, after 60 s of silence (a no), on stop or pause, or when the task ends. The executor separately binds its own authorization to the exact action and context.

A spoken yes never approves; see [safety](../SAFETY.md).

## Stop

Every route ends in the same supervisor. Stop is final for the task. Pause keeps it for "continue".

| Route | Notes |
|---|---|
| Spoken stop, cancel, pause | Matched locally, also on partial transcripts, so it works before the utterance ends |
| Typed words, `highdive ask` | As above |
| The bar's Stop button | |
| Escape twice | Within `double_escape_ms`. See [desktop.md](desktop.md#pointer-and-keys). |
| Push-to-talk key while a task runs | The press stops and is not recorded. Hands-free mode has no key. |
| `highdive stop` | Bind it to a desktop shortcut |
| Mouse used during an agent pointer action | GNOME, see [desktop.md](desktop.md) |

A task also stops when its client disconnects or the provider changes, and pauses when a password or payment field needs the user.

A stop covers the requests already queued: each records the stop count when queued and does not start if it has moved. A stop with nothing running does not carry over to the next request. A hang-up leaves the count alone, so queued requests survive it.

Inside the worker ([serve.rs](../../crates/agent/src/serve.rs)), a waiting approval answers no, Codex gets `turn/interrupt`, and every tool call checks the supervisor before its executor, so late calls are refused. A task that has not ended 50 ms after the stop is dropped and its session rebuilt. The latency budget is `STOP_MS` in [budgets.rs](../../crates/bench/src/budgets.rs). Stop does not undo effects already sent.

## Bar events

`subscribe` answers with the running status, then live events. Past transcripts are not replayed. A subscriber that stalls for 2 s is dropped.

| `event` | Meaning |
|---|---|
| `listening`, `idle` | A listener connected, or the last one left |
| `push`, `level`, `partial`, `speaking` | Talk key, microphone level, live transcript, spoken reply playing |
| `heard` | A transcript or local command result (`done`) |
| `retry` | Nothing may act. Empty text means audio was lost; otherwise it is what was heard. |
| `speecherror`, `talktimedout` | Local speech problem, talk key held too long |
| `status` | `state` is `working`, `model`, `capturing`, `checking`, `recovering`, `queued`, `unqueued`, `steer`, `question`, `paused`, `stopped`, `done`, `partial` or `failed` |
| `approval` | The open prompt; id 0 closes it |
| `annotate` | Shapes for the overlay |
| `open` | Show Settings or the text box |

The listener may send only `heard`, `speecherror`, `retry`, `talktimedout`, `push`, `partial` and `level`. A result reported by `heard` is a local outcome, not proof that a model task met its goal.

## The bar and Settings

The bar ([Bar.qml](../../crates/ui/Bar.qml), [Pill.qml](../../crates/ui/Pill.qml)) is an override-redirect window that stays on top and never takes focus. It runs on X11 or XWayland even under Wayland, because GNOME lets a native Wayland window take focus. Only the text box ([BarInput.qml](../../crates/ui/BarInput.qml)) takes the keyboard. The bar ignores clicks on a new approval for 400 ms, so a click already on its way cannot allow it.

The microphone button starts `highdive listen --bar` on a pipe held by the bar, so the listener dies with the bar even after a crash. The talk and type shortcuts are bound by the listener, so they exist only while the microphone is on. `highdive type` works from any desktop shortcut.

Settings ([SettingsPage.qml](../../crates/ui/SettingsPage.qml)) saves through the same [settings code](../../crates/core/src/config.rs) as everything else: the whole change is validated, comments are kept and the file is replaced atomically. API keys go to the desktop keyring, not the file. See [configuration](../CONFIGURATION.md).
