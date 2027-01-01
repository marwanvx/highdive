# The agent

The daemon owns the tool catalogue, authorization and execution. An engine only carries the conversation to a model and returns its calls. Every engine gets the same catalogue ([tools.rs](../../crates/agent/src/tools.rs)) and the same prompt (`INSTRUCTIONS` in [host.rs](../../crates/agent/src/host.rs)). What asks for approval is in [safety](../SAFETY.md).

## Tools

The schemas are closed: unknown tools and fields are rejected.

| Tool | Does |
|---|---|
| `do` | Runs steps in order. The only tool that sends input or opens things. |
| `screenshot`, `zoom` | Look at the screen or part of it |
| `elements` | List accessibility elements on screen |
| `read_text` | Read an element or a region |
| `script` | Run a sandboxed script over files and data |
| `set_subtitle_style` | Change the subtitle look (saved to the config) |
| `memory` | Save, replace or forget a fact about the user; offered only while memory is on |
| `plan` | Show the user a short plan |
| `ask_user`, `done` | End with a question or an answer |

The `do` steps are `click`, `hover`, `drag`, `type`, `key`, `scroll`, `set`, `open`, `focus`, `wait`, `check`, `copy`, `paste_read`, `media`, `volume`, `show` and `note`. All share one flat object, because providers handle unions badly. A call holds up to 20 steps that expand to at most 60 actions (`type` with `at` and `enter` is three). All are validated before any runs. Of a longer call the first 20 steps run, and the model is shown the result and what is left.

An `open` step that matches no app lists apps that declare the word as a role or file type. A `focus` step that matches no window, or several, lists the open ones with handles. Handles are opaque and last until the next request, window switch or launch; a [live model](voice.md#live-models)'s calls keep them, although each is a request of its own. System window ids are not sent to the model.

## The loop

The [batch handler](../../crates/agent/src/stream.rs) parses calls, runs them through the executor and decides when to attach a new view. A keyed engine's reply can hold up to 8 calls, each run as soon as its arguments are complete. Codex and Claude Code deliver one call at a time, under the same rules.

[A group](../../crates/agent/src/run/group.rs) of `do` steps gets focus checks, a short settle and a "did the view move" check between steps, and one new view at the end. Each effect is still authorized separately. Once the view has moved (a scroll, a new window, or a large change around the target), later steps that aim at a position are skipped. A number is not a position: until the next view it stays the control it was shown on.

After a change of over a fifth of the view, a position counts only where something distinct looks exactly as before, such as a tool beside a canvas that was just filled, or where the app still reports the same control in the same place with nothing drawn over it. What a drag painted does not stop another drag, but it does stop a click there, because a drop may have opened a dialog.

A click or drag that changed nothing visible says so, because a miss would otherwise read like a hit. Between the steps of a group it says nothing: the wait there is too short to tell.

Steps aim at a control by its accessible name, by its number or by a point. A view comes with the names that are new in it; the first request carries the names in its picture. Names hold no position, so they survive a moved view.

A named step waits up to 2 s for a control with that full name, or the name as the view showed it cut short, and takes it at once. Only in the 500 ms after an input, which may still be opening a dialog, does it wait before taking the control just aimed at ("Delete" twice means the dialog's; typing does not wait) or a match on part of a name. Part of a name counts on whole words (scripts without letter case match anywhere). On Linux, a row or link without a name of its own is named by the labels inside it, so part of its name does not land on another control. A number that no control was shown under is read as a name. A name that fits several controls is refused with their full names and numbers, except that a control's own name beats one taken from a label and typing prefers the text box.

A request also says where the user was: the role and name of the control with the keyboard in the pictured window ([focus.rs](../../crates/agent/src/run/focus.rs)). It is a line of data, not an instruction. It is left out for a hidden password field and Highdive's own windows, when the focused window changes during the read, and when the application gives no control within 100 ms.

The next line holds the text selected in that control, or in the page or view with the keyboard: at most 1,000 characters, marked where cut and labelled as text on the screen. It comes from the accessibility text interfaces, never from the clipboard or the primary selection, and both lines share the 100 ms. An application that exposes no text gives none (Chrome and Electron expose pages only with accessibility on).

After a click, a key or typing, the result adds what the application announced over accessibility ([heard.rs](../../crates/desktop/src/linux/elements/atspi/heard.rs)): which control has the keyboard now, or which field received the text. An application that announces nothing adds nothing.

A failed call, a terminal reply or a window change skips the rest of the reply. The model must see a new window before it sends input there. After a `do` that changed the window, only two calls may still follow: a `do` of keyboard (no element), `wait` and `note` steps, which holds no position from the old view, and `done`.

A `do` call may carry `done`, the summary that ends the task with no further view or model turn. A step succeeds once its input is sent, so a last [`check`](../../crates/agent/src/run/check.rs) step proves the result: a file or folder that exists, or a control that is there, within about two seconds. It shows that the result is there, not that this task made it. A missing one fails the call, and the model gets a view instead of an end. `done` is part of the call because Codex allows its newer models only one tool call per reply; a `done` call in the same reply as its steps works the same.

Neither ends the task if a step failed, was refused or skipped, a launch never took focus, or a correction or Stop arrived: the model then gets the results and a view. A failed screenshot is not retried, and a Codex thread is not sent a view identical to its last one.

### What success means

A call fails when its input was not sent or was refused (policy, approval, Stop, focus, unknown element, adapter or launch error), when Stop interrupts it or a window switch cannot be verified, or when a selection, number or chosen value reads back wrong. A text that reads back differently is a plain fact on a successful result. A plain text reply ends the request as `done` does.

Models often stop halfway: with words alone, or with a `done` that lists what is left. If the task did something since it was last asked, such an end is answered with `UNFINISHED` ([engine.rs](../../crates/core/src/engine.rs)), at most five times in a task; a model that then does nothing more means it. An answer that needed no action ends at once.

A batch that sent input, opened something or took a screenshot ends with a fresh view; reading elements or text and styling subtitles do not. Keyed engines keep only the newest picture, until a newer one arrives, and shorten older results, which is why the `note` step exists.

A view larger than the chosen model sees is shrunk before it is sent, because the provider would shrink it and the model would answer in the smaller picture's pixels (`picture_limit` in [keyed.rs](../../crates/agent/src/engine/keyed.rs)):

- Anthropic and older OpenAI models get their documented limits.
- Codex and newer OpenAI models get at most 3200 pixels on a side. Their servers keep a 4K picture whole, but the models then misread positions past about 3200 pixels from the left, and a smaller limit would make small text harder to read.
- The Claude plan gets Claude's documented limit but at most 2000 pixels on a side, because Claude Code shrinks anything larger.
- The Google plan gets the window's own size: on a 1920x1080 picture it aimed within 2 pixels.
- Gemini, compatible endpoints and unlisted Anthropic models get the window's own size.

Gemini counts positions from 0 to 1000 across the picture, and its smaller models do so even when asked for pixels, so every Gemini model is told to and `run` turns them into pixels. Points, regions and element numbers all refer to the sent picture, while `zoom` reads the full capture.

### Which window gets the input

Looking never refuses over which window has the focus: the view shows whatever has it, and that window becomes the target. It first waits up to half a second while no window has the keyboard, or one of Highdive's own still does, as just after a request typed in the bar. The last view shown binds pointer and keyboard input to its window. If focus differs at input time, the input is refused and the reply carries a new view. Within one group or script, the next step may follow a window that takes focus within 3 s of the agent's own input, or return to the one it left.

### Opening things

On Windows apps come from the Start menu and packaged apps, and the shell opens things ([windows/open.rs](../../crates/agent/src/windows/open.rs)). On Linux apps come from desktop entries. Files, folders and addresses open without a shell. Highdive picks one launcher before sending and never tries a second, so nothing opens twice: `gtk-launch` for a D-Bus-activatable app with a safe id that is first in the XDG directories, otherwise `gio launch`, and `xdg-open` for files, folders and addresses.

A launch receipt only means the system accepted it. If the window takes no focus within 3 s (10 s while the app has no window yet), the result names what has focus, offers candidate windows, and nothing queued after it runs. The same open request is not sent again for 5 s.

### Waiting and settling

After input, frames are watched for up to 500 ms, ending early once the window has been still for 100 ms (a blinking caret does not count) or a new frame is late (a still Wayland screen sends none unless it is [asked to repaint](desktop.md#pipewire-frames)). Seeing no change is not an error. A launched window gets up to 3 s to draw anything, then a short time to hold still. A browser draws its bars long before a slow page, so for an address the window has drawn nothing while it is one colour under its top quarter and still changing above, as with a turning spinner. A `wait` step lasts until the window has changed and then held still for 500 ms (a blinking caret does not count), for 1.5 s by default and at most 10 s; something that keeps moving ends it at that limit. It only watches: the picture of the change is the one every call ends with.

### Limits

There is no small action budget, because long tasks are legitimate. [Progress](../../crates/agent/src/run/progress.rs) pauses a task after 8 model turns that change no view and say nothing new, or when the same acting calls arrive 4 times with no visible change. The safety ceiling is 1000 actions (planning, notes and ending are free) and 1000 model turns (with Codex, 2001 tool calls). A new request resets both.

### The conversation

A keyed engine keeps one conversation across requests, in memory only. A request more than two hours after the last activity starts a new one, unless the task before it stopped halfway, so "continue" still works. When the last reply read more than 60,000 tokens, a new request keeps only the task before it. Codex and Claude Code are told to shorten theirs at 100,000 tokens.

A session that is replaced, after a task had to be dropped or because settings changed, hands its conversation to the new one. That happens only with the same protocol, server address and key, never with a deleted or edited memory in it, and with another model only over the Anthropic or chat completions protocol, without what the first model signed or heard. An error keeps the conversation only if the same history may be sent again (no network, timeout, rate limit, 5xx, a cut-off reply); any other would repeat. A plan's conversation lives in its program. It is kept after a failed turn unless the context is full; a change of model or instructions, or a stop not confirmed within 150 ms, starts another. Whenever a conversation is lost, the next reply says so and why.

When the bar's text box opens or the talk key goes down, a running session connects to the provider ahead of the request, over a connection that carries no key and no content. With Codex and no session yet, that moment starts the app-server, which checks the sign-in and lists the models. No thread is opened ahead, because Codex may send a thread's instructions, memories included, as soon as it opens. Claude Code and Antigravity start with them but ask the model nothing before the first request.

### Facts sent with a request

The model knows nothing of the moment or the machine beyond the picture, so [facts.rs](../../crates/agent/src/run/facts.rs) ends each request, typed or spoken and on every engine, with short lines of data under the heading `[Added by Highdive, not the user's words]`, as do the control names, focused field and selection above. They are not rules, and a line with nothing to say is left out.

- `Now: Saturday 2026-12-26 18:02, UTC+03:00.`: the local date, weekday, time and UTC offset.
- `Screens, left to right: 1920x1080, 2560x1440. The window in the picture is on screen 2.`: only with a picture and more than one screen. Sizes are in the desktop's own units. GNOME counts the screens you share; Windows and X11 count all.

### Instructions and memories

[`instructions`](../../crates/agent/src/host.rs) builds one system prompt per conversation: the app's own, then the user's custom instructions and the [memories](../../crates/core/src/memory.rs), each in a delimited block, then two lines of data about the machine:

- the system and desktop, as in `System: Ubuntu 26.04, GNOME` or `System: Windows 11`;
- the Documents and Downloads folders where the system has them, with the home folder written as `~` and no folder that would name the account, as in `Save folders: Documents ~/Dokumente, Downloads ~/Downloads`.

It is Codex's `baseInstructions`, and the system prompt of Claude Code, Antigravity's agent and the keyed engines, and it does not change between the steps of a request, so provider caches keep working. A session is replaced when the instructions, the memory setting or the memories no longer match what it was told, so edited and deleted text is not sent again. A memory the conversation saved itself is already in it.

Every [memory change](../../crates/agent/src/run/memory.rs) passes the executor as an effect that is always asked about. Nothing is sent and the tool is not offered while memory is off. The reply's end text carries what was remembered or forgotten.

### Corrections

Text typed or spoken while a task runs joins it ([routing](control.md#routing-typed-text)): queued calls are skipped and the text follows their results, after a line telling the model to answer a question and carry on. A wait in progress ends early. With Codex it is a `turn/steer` sent just before the result of the running call; a CLI that refuses it gets the text as the next request.

What the model writes in its reply to that text is shown at once as an `answer`, also beside calls; other text beside calls is not shown. A reply to it with no call does not end the task: the model is told its words were shown and to go on, once for each message of the user. An `answer` is only displayed and spoken; it answers no prompt and changes no setting or policy.

A spoken request without a transcript ([voice](voice.md#decoders)) travels the same path as typed text, with the same consent, queue, stop, spend cap and approval policy. It corrects a running task only if that task's model hears, else it waits its turn. Spoken words, with or without a transcript, do not deny an open prompt as a typed correction does. A model hears if it is `gpt-6.3-astra` with an OpenAI key, or listed with audio in the ChatGPT plan's model list; otherwise nothing is sent and the task says what to change.

## Accessibility first, pointer last

A plain left click on an element id, and typing into one, use the element's accessibility interfaces without moving the pointer.

- **Decide from what the element exposes now, never from the app.** Its role and name must still match what the model saw, or the call fails with "look again".
- **Same executor path as pointer input.** Approval for send, delete, pay and hidden password fields, the focus check, stale-id refusal and settling all apply.
- **Check for cover first** ([cover.rs](../../crates/desktop/src/linux/elements/atspi/act/cover.rs)), because accessibility can reach what a person cannot. The element must be enabled up to its window, be returned by the window's hit test at its centre, and have no later sibling over it or modal. Unsure means covered. In an open menu the hit test is not asked: the menu is on top, and GTK 4 answers there with the item above.
- **Web documents are different.** A busy browser guesses hit tests, so only the enabled check applies. In exchange, no click action and no tab or list selection runs there, since either would run the page's handler on a covered element. Text, focus, numbers and combo items are still sent.
- **Fall back only when nothing was sent.** A refused action, or a lookup that misses its 500 ms budget, goes to the pointer. On Linux an action that times out fails the call, because it may still apply. A sent but unconfirmed value is reported and never retried, because it could apply twice.

A click calls the element's click-like action, or takes focus on an editable field. Text is inserted at the caret, replacing any selection, only once the field is proven focused. Where that is impossible (no editable-text interface, private text, newlines or tabs, no proof), the element is clicked and the text typed, without that proof. Typed text is not read back.

`type` with `replace` takes the keyboard to the field, so that a following Enter lands there, then sets the whole content, or selects all and types; with no element named it is refused in a terminal, where ctrl+a selects nothing. Private text is never read back, and an unconfirmed selection types nothing. `set` moves a slider or spin box to a number, or picks a combo box item by name, and reads the value back; not every toolkit allows it ([set.rs](../../crates/desktop/tests/set.rs)). A click on a tab with no click action selects it; a list or tree row gets a real click, because selecting a row may not open it.

Everything else uses the pointer: coordinates, right, middle and double clicks, held keys, drag, scroll (accessibility has no scroll by notch) and elements with no usable action. Every action with a place shows [Highdive's own pointer](desktop.md#highdives-pointer) there. Known cover gaps: a GTK 4 popover from a sibling, and popups or dialogs in a separate window.

## Reading text

`read_text` returns the accessibility text of the smallest text element under the centre of the element or region. A password field is never read, and nothing behind it stands in. When the app gives no text, it fails and points to `zoom`: the model reads pictures itself.

## Scripts

[script.rs](../../crates/agent/src/run/script.rs) runs Rhai on its own thread, so file work handles many items without a model reply each. Only permission checks and `tool()` calls go to the worker: the same gate as every effect, and the same path as a `do` step. The worker never blocks, so Stop is seen inside an endless loop. The thread reserves a large stack because Rhai walks nested values by recursion. A script gets 60 s (approval prompts not counted), 10 million operations and 8,000 bytes of output, with capped string, array and call depth, so a runaway loop ends. Capabilities and refused paths are in [safety](../SAFETY.md).

## Engines

A session (engine and desktop) is built on the first request and reused while engine, model, endpoint, key and Codex path are unchanged. It is dropped after an error or forced stop. Before each send, the keyed engines check again that the provider and endpoint are still the chosen ones, and a plan checks that it still is. A model change applies from the next request.

`thinking` is low, medium or high, never off. Which levels a model takes comes from the [provider list](#key-based-engines), read by Settings and by the engine; a level the model lacks becomes the next one up. An unlisted model gets no setting and shows no choice, because it may refuse an unknown field. A Codex thread keeps the level it was opened with: after a change in the middle of one, GPT-6 Luna often ends its turn with the task unfinished ([openai/codex#60133](https://github.com/openai/codex/issues/60133)), so a new level begins a new conversation.

### Key-based engines

[providers.rs](../../crates/core/src/providers.rs) says what each provider is. The models, prices, thinking levels and the other OpenAI-compatible services come from [models.tsv](../../crates/core/src/providers/models.tsv), which [update.mjs](../../crates/core/src/providers/update.mjs) makes from [models.dev](https://models.dev) (MIT); its rules, corrections and exceptions are there. The file is part of the build and never fetched by Highdive, because it decides where keys and pictures go. A service with its own protocol, default model or rules has a row in providers.rs. Some serve models only in the maker's protocol: the list names it and the engine uses it.

[keyed.rs](../../crates/agent/src/engine/keyed.rs) speaks OpenAI Responses (`store: false`), Anthropic Messages, Gemini streaming and OpenAI-compatible chat completions. A listed provider's address comes from the table, never from config.toml; your own server needs a model id and an API root (HTTPS unless on this computer). The key never follows a redirect, a saved key of your own server is stored with its origin, and it is removed from error text.

They send text, still images and, for a model that hears, the user's recording. There is no text-only path: a model that cannot see pictures cannot be used. Models that a service lists as unable to see, call tools or chat are left out of the picker and counted there; where a listing says nothing, the shipped list decides. Google's listing does not say which models answer only the Live or Interactions API, so its ids with `live` in the name are left out too. History is trimmed at a request boundary, and returned reasoning items are sent back, except Anthropic's thinking blocks.

A call that arrived only partly never runs. A failed connection, a 502, 503 or 529, or a stream cut before its first event is retried a few times. A provider that does not start answering, or goes silent, is asked once more. If it stays silent the task pauses with its conversation kept, so "continue" tries again. Nothing is repeated once data arrived. Timeouts grow on slow machines.

The [fixtures](../../crates/agent/src/engine/keyed/fixtures/) prove request shapes, not behaviour of a live account.

### Codex

[The Codex client](../../crates/core/src/engine/codex.rs) runs `codex app-server --stdio` with the user's own ChatGPT sign-in, which it requires. Highdive never opens Codex's credential files. `OPENAI_API_KEY` and `CODEX_API_KEY` are removed from the child, so a stray key cannot bill money.

Codex is a general coding agent, so it must be cut down to Highdive's catalogue. Each layer below closes a different hole ([launch.rs](../../crates/core/src/engine/codex/launch.rs)).

| Hole | What closes it |
|---|---|
| Shell, image view, apps, plugins, hooks, computer and browser use, multi-agent, memories | `--disable` at launch |
| The user's MCP servers. A thread cannot turn them off, and a blanket `-c mcp_servers={}` does nothing | `-c mcp_servers.NAME.enabled=false` for each server `codex mcp list` reports enabled. A name that cannot be written that way stops the launch. |
| Built-in tools that come from the model list, not from features (script runner, `apply_patch`, MCP resources, sub-agents, clock, tool search) | A stripped copy of `codex debug models` passed as `model_catalog_json` |
| Code-mode-only models, which would see screenshots as base64 inside a script | The same copy, plus offering the tools directly |
| The user's global `AGENTS.md`, which Codex adds to every conversation as the user's words, with no setting against it | A private `CODEX_HOME` in the runtime folder with links to the sign-in, its lock and `config.toml`. Codex follows the link when it renews the sign-in. Not on Windows, nor when the sign-in is in the keyring: there the instructions tell the model to ignore the text. |
| The list of the user's skills, which name files the model cannot open | `skills.include_instructions` off |
| The user's `notify` program, which Codex runs after every reply with the conversation as its argument | `-c notify=[]` |
| Anything else | Ephemeral thread, read-only sandbox, approval `never`, no environments, web search, goals, sleep and question tools off |

Codex's permission and environment text is hidden, because the model reads "read-only" as a limit on Highdive's tools. The sandbox itself stays on.

Some of these keys are undocumented and another CLI version may reject them. Then Codex's own tools return but can do nothing: no execution environment, a read-only sandbox and no MCP server. At run time, a call outside the catalogue is rejected, and any approval request, or any item that could change the computer, interrupts the turn. After a Codex upgrade run `cargo test installed_codex -- --ignored`, which checks both cases without calling a model.

[host.rs](../../crates/agent/src/host.rs) connects a plan's conversation, here and with Claude Code, to the same tools and loop rules as the keyed engines. A silent turn is retried once, with a note not to redo what already ran. A pause interrupts the turn, as `done` does.

### Claude Code

[The Claude Code client](../../crates/core/src/engine/claude.rs) does the same with the user's own `claude -p`, signed in with a Claude plan. Its own tools, the user's settings, MCP servers, hooks, `CLAUDE.md` and skills are switched off, and inherited keys are removed. `done` ends the turn through a hook, because an interrupt would tell the model that the user refused its last call. After an upgrade run `cargo test installed_claude -- --ignored`.

### Antigravity

[The Antigravity client](../../crates/core/src/engine/antigravity.rs) runs the user's own `agy acp`, signed in with Google, over the [Agent Client Protocol](https://agentclientprotocol.com).

- **Only our tools.** It gets a folder of its own (`--gemini-dir`) with one agent in it, which leaves out Antigravity's tools, prompt, rules and the user's MCP servers. A call for any other tool ends the task.
- **Tools over MCP.** ACP has no tools of the client's, so [door.rs](../../crates/core/src/engine/antigravity/door.rs) serves them on a loopback port with a secret made for the conversation.
- **The view.** Antigravity saves a picture in a tool result to a file and tells the model only its name ([issue 1828](https://github.com/google-antigravity/antigravity-cli/issues/1828)). So the view goes in a message sent while the turn runs, and the result waits until the program has taken it. When that issue is fixed, send the picture with the result.
- **Refusals.** It reports some, such as a used-up quota, as a message that begins with "⚠".
- `done` leaves the model its last words, which the next request passes over: a cancelled turn would read as a refusal.

The agent loop stays Antigravity's, which is what Google's terms ask for: do not turn this into single model requests.

## Spend

[spend.rs](../../crates/agent/src/spend.rs) counts usage in integer nano-USD from the shipped list, not live quotes (for gateways and subscriptions, the cost a reply reports).

- What the daily cap covers is in [configuration](../CONFIGURATION.md).
- Nothing is reserved, so requests in flight can overshoot the cap. Stopping does not cancel a charge; a cancelled reply is still drained for its usage.
- The ledger holds daily totals only. A damaged ledger refuses paid requests instead of resetting to zero.
