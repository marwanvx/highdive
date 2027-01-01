# Control: socket, approvals, stop and the bar

The daemon is the one place where requests, answers and stop signals meet. The CLI, the listener, the bar and the GNOME extension all reach it. The code is [control.rs](../../crates/core/src/control.rs), [task.rs](../../crates/core/src/task.rs) and [supervisor.rs](../../crates/core/src/supervisor.rs).

## The socket

`$XDG_RUNTIME_DIR/highdive/control.sock`. The directory is mode 0700, a lock on it keeps a second daemon out, and daemon and client each check that the other has the same user id.

On Windows the channel is a named pipe whose descriptor lets in only the current user, never from another computer. Claiming its name keeps a second daemon out, and a client sends nothing until it has checked that its own user owns the pipe. The protocol is the same ([linux/ipc.rs](../../crates/core/src/linux/ipc.rs), [windows/ipc.rs](../../crates/core/src/windows/ipc.rs)).

Messages are one JSON object per line. A request or correction holds at most 8000 characters (`MAX_REQUEST_CHARS`).

| `command` | Fields | Reply |
|---|---|---|
| `status` | | `{"status":"running"}` |
| `ask` | `request` | Task events until `end` |
| `say` | `text`, `context` | Routed like speech, see below |
| `voice` | `bytes`, `context`; that many bytes of WAV follow the line | Task events until `end`. Refused above five minutes, or unless it is 16 kHz mono PCM16 |
| `approve` | `id`, `yes` | `{"answered":bool}` |
| `stop`, `pause` | | `{"acting":bool}`: was a task running |
| `composing` | `open` | Holds actions while the user types |
| `open` | `page`: `settings` or `text` | `{"opened":bool}`: was a bar listening |
| `subscribe` | | A stream of bar events |
| `listen` | | The listener sends its events here |
| `context` | | The open prompt and stop count, to tag an utterance |
| `timing`, `record` | `timeline` for `record` | [Request timing](../DEVELOPMENT.md) |
| `capture` | | Capture stage counts and times, for `doctor` |
| `tool`, `view`, `live` | | A live model's tool call, picture of the screen and handed-over task ([door.rs](../../crates/core/src/control/door.rs)); none of them answers an approval |

## Tasks

`ask` streams `call`, `result`, `risky` (a risky action sent without a question), `answer` (the agent's words while its task goes on), `waiting`, `approve` and finally `end` with `kind`, `text` and `success`. The kinds are `done`, `partial`, `asked`, `said`, `paused`, `stopped`, `refused` (spend cap, or the provider changed) and `failed`.

One task runs and one request may wait behind it. A further one ends as `failed` with "The agent is busy", so background noise cannot queue stale commands. A client that hangs up stops its own task only. A queued request whose client hangs up never runs.

## Routing typed text

`say`, and `ask` while a task is running, are routed in this order.

1. Stop, cancel and pause words halt.
2. A whole yes or no answers the open prompt. With no prompt, the words are ordinary text. "ok" is not an answer.
3. Text during a task is added to it as a correction, and the sender gets "Added to the running task." Typed text also answers an open prompt with no.
4. Anything else is a new request.

A `voice` recording has no words to read, so it is never a stop or an answer: it corrects a task whose model hears, or is a new request (see [agent](agent.md#corrections)).

Each utterance carries the stop count and prompt id from when it began. Text begun before a stop is discarded, and a yes can only answer the prompt that was open then.

While the text box has the keyboard, the running task's actions wait, so keystrokes do not land in the app an action focuses. The hold ends at most 60 s after the last keystroke, in case the bar dies with the box open.

## Approvals

The worker numbers each prompt, and ids never repeat while the daemon runs. It sends `{"event":"approve","id":N,"text":...}` to the asking client and `{"event":"approval",...}` to the bar. The text is a plain sentence: what will happen, on which control, and in which app and window, or the resolved thing to open. Typed text is never shown, only its length. Names come from apps and the model, so each is quoted, put on one line, stripped of control and direction-override characters and cut to 40 characters (paths and addresses to 80) with the middle left out. A [memory](agent.md#instructions-and-memories) prompt shows the whole text.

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
| Push-to-talk key while a task runs | The press stops and is not recorded. |
| `highdive stop` | Bind it to a desktop shortcut |
| Mouse used during an agent pointer action | GNOME, and Windows during a drag, see [desktop.md](desktop.md#pointer-and-keys) |

A task also stops when its client disconnects or the provider changes.

A stop covers the requests already queued: each records the stop count when queued and does not start if it has moved. A stop with nothing running does not carry over to the next request; after a paused task, which has already ended, it takes that task off the bar. A hang-up leaves the count alone, so queued requests survive it.

Inside the worker ([serve.rs](../../crates/agent/src/serve.rs)), a waiting approval answers no, a plan's program gets an interrupt, and every tool call checks the supervisor before its executor, so late calls are refused. A task that has not ended 50 ms after the stop (150 ms with a plan, whose program has to confirm the interrupt) is dropped and its session rebuilt ([what is kept](agent.md#the-conversation)). The latency budget is `STOP_MS` in [budgets.rs](../../crates/bench/src/budgets.rs). Stop does not undo effects already sent.

## Bar events

`subscribe` answers with the running status, then live events. Past transcripts are not replayed. A subscriber that stalls for 2 s is dropped.

| `event` | Meaning |
|---|---|
| `listening`, `idle` | A listener connected, or the last one left |
| `push`, `level`, `partial`, `speaking` | Talk key, microphone level, live transcript, spoken reply playing |
| `heard` | A transcript or local command result (`done`) |
| `retry` | Nothing may act. Empty text means audio was lost; otherwise it is what was heard. |
| `speecherror`, `talktimedout` | Local speech problem, talk key held too long |
| `status` | `state` is `working`, `model`, `capturing`, `checking`, `recovering`, `queued`, `unqueued`, `steer`, `question`, `paused`, `stopped`, `done`, `partial` or `failed`; `answer` carries the agent's words while its task goes on; `waiting` says what only the user can do before it goes on, and with an empty text that the wait is over |
| `approval` | The open prompt; id 0 closes it |
| `annotate` | Shapes for the overlay |
| `words` | From the listener only: what the user or a live model said, for the [saved chat](#saved-chats). Never passed on to subscribers. |
| `open` | Show Settings or the text box |

The listener may send only `heard`, `speecherror`, `retry`, `talktimedout`, `push`, `partial` and `level`. A result reported by `heard` is a local outcome, not proof that a model task met its goal.

## Saved chats

[chats.rs](../../crates/core/src/chats.rs) writes [what was asked, said and done](../PRIVACY.md#saved-chats) on a thread of its own, so no task waits for the disk; a full queue or a failed write loses lines. It is on only in the `highdive` program. Nothing reads the files back.

- The worker writes requests, questions and ends ([serve.rs](../../crates/agent/src/serve.rs)), the model's text, and each call and result ([run/chat.rs](../../crates/agent/src/run/chat.rs)), the steps of each `do`, and what the model was then sent: the size of the picture, whether it was new, and the words added with it. The supervisor writes corrections.
- A live model's words come from the listener as `words` events, in pieces, and the daemon joins them.
- Typed text is kept only when the accessibility layer reported the field of every input of the call just before it was sent, and none was a password field. A Tab hides it, and after a line break the field with the keyboard is checked too.
- A new file starts with a new conversation of the worker, after two quiet hours, and at 5 MB.

## The bar and Settings

The bar ([Bar.qml](../../crates/ui/Bar.qml) holds the state, [Pill.qml](../../crates/ui/Pill.qml) draws the pill and [Drop.qml](../../crates/ui/Drop.qml) the character) is an override-redirect window that stays on top and never takes focus. It runs on X11 or XWayland even under Wayland, because GNOME lets a native Wayland window take focus. Only the text box ([BarInput.qml](../../crates/ui/BarInput.qml)) takes the keyboard. It is never resized while it closes: GNOME would not draw it again for as long as the bar runs ([mutter issue 5080](https://gitlab.gnome.org/GNOME/mutter/-/issues/5080)). The bar ignores clicks on a new approval for 400 ms, so a click already on its way cannot allow it.

Replies ([Reply.qml](../../crates/ui/Reply.qml)) have a window of their own, just larger than the words. Each window's title starts with "Highdive", which is how X11 frames mask it; on GNOME anything above the app is masked. The bar's window never changes size, and moves only when the user drags it or it would leave the screen: under XWayland a window and its new picture arrive separately, so a moved one shows its old picture in the wrong place for a frame. What it uses at the moment is its X input shape, one rectangle for the drop and one for the pill (`settle` in [status.rs](../../crates/ui/src/status.rs)): only that takes clicks and only that is masked (`own_windows` in [x11.rs](../../crates/desktop/src/linux/x11.rs); on GNOME, where the Shell knows only the whole window, the same shape is read from XWayland). GNOME cuts that shape to the window size it knows at that moment, so the bar announces it again after a resize; Xvfb does not show this, so try hover and clicks in a private GNOME session after changing it. It changes once per change of the bar, because each change discards a frame being taken. Without a compositor the rest of the window is cut off, because it would show black.

On Windows the same QML gets a small native part ([ui/src/windows](../../crates/ui/src/windows/mod.rs)): the windows never take focus (except the text box), and the keyboard goes back to the window that had it. Windows can leave a topmost window under ordinary ones, so every two seconds the bar looks and puts ours back on top. **Quit Highdive** in Settings ends the bar and with it the daemon.

Every way of closing the bar asks the daemon to stop the task as the bar ends ([main.rs](../../crates/ui/src/main.rs)). The tray icon ([Tray.qml](../../crates/ui/Tray.qml)) is Qt's own, loaded by the bar; without a tray, or without its QML module, the bar runs without it.

The drop is painted by hand on a canvas, the same with and without a graphics card, so the bar needs no shader. It moves 30 times a second (20 without a graphics card) while Highdive listens, thinks, acts or speaks, and otherwise only blinks; nothing runs while the window is hidden, and with reduced motion only its face changes. Its reactions to being carried, shaken or poked are decoration: a new state shows over them at once.

The pill is as wide as its words and slides to a new width inside the unchanged window. The input shape takes the old and the new shape at once and gives the unused part back half a second later (eight seconds while a task runs), so that a change costs one change of the shape, not one per frame. While Highdive shows playful words, it keeps the room of the longest. While the pointer is on the bar, the right end of the words stays put, so Stop does not move from under it. An `answer` status is shown like a reply while the task goes on and stays through its next steps. A `waiting` status shows **Waiting for you** and its text until an empty `waiting` or another state.

While a speech model is chosen, the bar runs `highdive listen --bar` on a pipe it holds, so the listener dies with the bar even after a crash. The listener binds the talk shortcut and opens the microphone only while the shortcut is held or the microphone button is on. The type shortcut is held by a second helper, `highdive type-key`, as long as the bar runs. `highdive type` works from any desktop shortcut.

A new install shows the logo once ([Welcome.qml](../../crates/ui/Welcome.qml)) in a window of its own, drawn live from one clock, and the guide opens when it closes. With reduced motion or without shaders it is the still logo.

Settings ([SettingsPage.qml](../../crates/ui/SettingsPage.qml)) opens on rows in groups (AI, Talking, Controls, About you, Safety), each named with the word a person has in mind and showing what is set now, then the safety switches and the daily limit. Each row opens one small page, and each long list (providers, models, languages, speech models) has a page of its own; Escape goes back, to where the page was opened from. A setting gets the control made for it: a switch for yes or no, `Choice` for two to four short answers, `OptionRow` for a few that need explaining, `PickList` for many, `ShortcutRow` for keys, `Stepper` for a number. The dots at the top ([Mind.qml](../../crates/ui/Mind.qml)) draw only while something changes. It saves through the same [settings code](../../crates/core/src/config.rs) as everything else: the whole change is validated, comments are kept and the file is replaced atomically. API keys go to the desktop keyring, not the file. See [configuration](../CONFIGURATION.md).
