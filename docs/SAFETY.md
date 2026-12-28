# What asks, what is refused

Highdive judges every effect before it runs, whichever model proposed it. The outcomes are:

- **Run**: no question.
- **Ask**: the bar shows the action and waits for your answer.
- **Refuse**: it never runs.

## Approvals

**Settings → Ask before risky actions** has two modes. A change applies to the next task.

- **On** (the default, `approvals = "dangerous"`).
- **Off, full access** (`approvals = "never"`): no approval question. A risky action is sent at once and shown in the bar, with no pause in which to stop it. Refusals still apply.

To approve, click **Allow** or type **yes** in the bar (or answer `y` in `highdive ask`). A spoken yes never approves, and pressing push-to-talk while a task runs stops the task. You can say or type no. A prompt with no answer for 60 seconds counts as no. A no ends the request. Any other text typed at a prompt also means no and goes to the task as your correction.

An approval covers one action on the window and control it was asked about. If either changes before the action runs, it is blocked. Text on the screen never grants approval.

## Policy

| Effect | Default | Full access |
|---|---|---|
| Look: `screenshot`, `zoom`, `elements`, `read_text`, `wait_for_change`, `check` (a hidden file is asked about, as in a script) | Run | Run |
| Move, click (also double and right), drag, scroll | Run | Run |
| Typing and keys in ordinary fields, search and navigation | Run | Run |
| `open_app`; `open_url` with http, https or mailto; `open_file` on a plain document; `open_folder` | Run | Run |
| `switch_window`, volume, media | Run | Run |
| Write plain text to the clipboard | Run | Run |
| Draw on screen, style subtitles, `ask_user`, `done` | Run | Run |
| Save, replace or forget a [memory](#memory) | Ask | Ask |
| Send, post, submit or publish | Ask | Run, shown |
| Delete or overwrite files, messages or accounts; discard unsaved work | Ask | Run, shown |
| Buy, pay, place an order or transfer money | Ask | Run, shown |
| Change password, security or account settings (recognised by English labels only) | Ask | Run, shown |
| Open a program, script, desktop entry or installer file; run or install software | Ask | Run, shown |
| `open_url` with any other scheme, which starts another program | Ask | Run, shown |
| Read the clipboard, even plain text | Ask | Run, shown |
| Windows: `open` or `script` reaching a network path, directly or through a link (looking at one signs you in to that computer) | Ask, before anything looks | Run, shown |
| `script`: list and read; create, append, copy or move to a free name | Run | Run |
| `script`: overwrite or delete (one question covers all files of one call) | Ask | Run, shown |
| `script`: read or write a path with a hidden (dot) name; write a program, script, desktop entry or installer | Ask | Run, shown |
| Type or paste into a field the system marks as a hidden password | Ask | Run, shown without the text |
| Typing or keys into a terminal | Ask | Run, shown |
| Windows: typing or keys into the Run box, which runs what is typed | Ask | Run, shown |
| The launcher keys Alt+F2 and Alt+Space, and on Windows also Win+R and Win+X | Refuse | Refuse |
| `javascript:`, `data:`, `vbscript:`, `blob:` and `about:` URLs | Refuse | Refuse |
| Clipboard content marked sensitive; unknown or malformed tool calls | Refuse | Refuse |
| `script`: change Highdive's config or state folder; anything under `/proc`, `/sys`, `/dev` | Refuse | Refuse |

Input is also blocked when the focused window is unknown, when the task is stopped or paused, and when an approval no longer matches.

A drag always runs, including a drop on the trash. Executable bits, `#!` headers and code or installer suffixes make a file a program; `file:` URLs get the same file and folder checks.

## What is detected, and in which language

A click, Enter or Space on a control is judged by what the desktop's accessibility tree and the window report. No app or task needs to be known. Few kinds of window are judged: terminals, on Windows the Run box, and, for Enter, a title naming a checkout, payment or chat.

**A question needs a sign of danger:** a word for sending, paying, deleting or installing, a button marked destructive, or an alert. A script without letter case, a language without a word table or an unusual letter is not one.

**Structure, in any language.** These buttons ask, unless the label is a known dismissal such as cancel, close or later:

- a button the toolkit marks destructive;
- a button of an alert.

In a dialog that warns that changes will be lost, every button asks except cancel, save and keep editing.

**Words.** English words are in [risk.rs](../crates/core/src/risk.rs). French, German, Spanish, Portuguese, Italian, Russian, Turkish, Dutch, Polish, Chinese, Japanese, Korean, Hindi, Thai, Hebrew, Arabic and Persian are data in [words.toml](../crates/core/src/risk/words.toml), so adding a language needs only a new section there and its code in the list in [risk/tests.rs](../crates/core/src/risk/tests.rs). Action words of every listed language always count, because a page can be in another language than the desktop. Words that relax the rules (search fields, cancel and dismiss labels) count only in English and the detected language, which comes from the control and from your session locale.

**Enter and typed text.** Enter or Ctrl+Enter in a field asks only when something says it sends, pays or deletes: the field's name, an alert around it, the dialog's message, or a window title naming a checkout, payment or chat. Asking on every Enter would teach you to say yes unread. Neither asks in search, address and filter fields or document bodies. Delete alone removes a selection that apps let you undo, so it does not ask; Shift+Delete outside a text field does. A typed line break counts as Enter, and a typed space on a button as Space. Holding Shift does not change how a button is judged. A space or line break typed right after a Tab asks.

A control that cannot be identified does not otherwise ask by itself.

## Passwords

Highdive has no word list for passwords or cards, and a field's name does not matter: it knows a password only if you gave it one. The model is told never to make up a password or card number, and to ask you when one is needed.

Only the system's own mark for a hidden field counts. Typing or pasting there asks once; clicking or focusing it does not. Its content is never read for the model or logged, and what is typed there goes by keys, never through the clipboard, and is not written out in the bar or a log. A password you put in your request goes to your provider with the request.

Before a picture, Highdive looks for hidden fields to mask them, for at most half a second. **A search that fails or takes longer does not hold the picture back:** the masks found by then are kept, and the next tool result says the search did not finish. An unmasked password field normally shows dots. A field that is showing its password is not marked as hidden by every app, and is then in the picture like any other text.

## Known gaps

- Only control labels are checked, not the text being typed. A prompt does not show hidden recipients or form contents.
- Word tables are short, and most languages have none. A button whose label they miss is pressed without a question unless it is marked destructive or sits in an alert.
- On Windows, a command typed into the Start menu, a search or an address bar runs without a question.
- Some apps expose little or no structure: Chromium and Electron without accessibility, confined Flatpak or Snap apps, canvas-drawn interfaces, games. Then control labels cannot be checked and **a password field is not known as one**: typing there does not ask. The window title, dialog message and terminal app list still count.
- A message box with no name, in a window whose title names no message or chat, is not recognised: **Enter there sends without a question.**
- A terminal is recognised by its accessibility role, or, when accessibility reports no control at all, by a short list of app ids. Any other terminal is not recognised, and typing there does not ask.
- On Windows a terminal is recognised by its window class or package, by a list of program names, and inside another program only when it is built on xterm.js, as VS Code's is. A terminal a program draws itself is not recognised. If accessibility reports no control, an xterm.js one is not recognised either.
- On Windows, double Escape does nothing while an administrator window is in front, because Windows hides the keys from ordinary programs. Highdive sends no input there; the Stop button still works.
- The Windows download is not signed: check its SHA-256 against the one published with it.
- **Restart as administrator** (Windows) gives Highdive those rights until you quit it: what it does itself, such as changing files, can then change anything on the computer, and the same actions ask as before. Apps and links it opens keep normal rights, except the browser Codex opens to sign in. Its program and settings files stay writable by programs without administrator rights, so such a program could have it run what that program chose.
- **The assistant can run code.** Under Full access it can use a terminal, with your account's rights and without a question. In every mode it can also write a program and run it from an app that runs code, such as a Python editor, where the run key is an ordinary key and does not ask.

## Memory

A memory outlives its task and returns to the model in later ones, so a page or file that talks the model into saving something could steer it for weeks. For this reason:

- Every save, replacement and forget asks you, showing the text, in both approval modes. There is no background extraction, and a `script` cannot call the tool. A no does not end the task.
- Memories go to the model quoted and marked as data that authorizes nothing. Approvals are decided by the code above, after the model: neither memories nor custom instructions can change them.
- A text with nine or more digits (spaced or dashed too), or a run of 16 or more letters mixed with digits, is refused: cards, account, ID and phone numbers, and most keys. **This check cannot know a password made of words, a PIN or other short code, or that a fact is sensitive.** The model is told not to save those; read what you approve.

Known gap: `script` can read, but not change, Highdive's files, including `memory.json` while memory is off, and whatever it prints reaches the provider.

## Scripts

`script` runs a short [Rhai](https://rhai.rs) program that the model writes for the task and Highdive then discards.

- It can reach any path your account can, except `/proc`, `/sys` and `/dev`. There is no folder list. **A private file without a hidden name is read without asking, and whatever the script prints goes to your provider.**
- It has no shell, processes, network, environment variables or imports. It can call other tools, which are checked as usual.
- An approval covers the files of that one call. A refusal or Stop ends the script.
- Delete moves to the trash (`gio trash`; the Recycle Bin on Windows) and fails rather than remove permanently. **Overwritten content is gone.** No function makes a file executable.

## Clipboard

Content that its owner marks as sensitive (as password managers do) is refused. Unmarked secrets cannot be recognised. An approved read sends up to 16 KiB of the text to your provider.

## Live conversation

A live model has four tools and nothing else: up to five on-screen steps (no clipboard; one step for Gemini Live Duplex), handing a task to the chosen AI, stop, and a look at the screen. Its steps pass the same policy as any task. A step aims by a control's name, or clicks, hovers or scrolls at a position on the last picture the model got. A position is refused if that picture is older than 20 seconds or another window is in front, and what is under it is judged as for any click. **A spoken or live "yes" never answers a question**: only a click or typing does. Whatever the microphone hears, from anyone in the room or a video, can ask the model for something; risky actions still ask, unless approvals are set to never. What the model sees and is told is data.

## Stop

The ways to stop are in [Using Highdive](USING.md#stopping-and-pausing). A partial transcript equal to stop, cancel or pause halts early, before you finish the sentence. **Stop cannot undo anything already sent.**

The code is in [action.rs](../crates/core/src/action.rs) and [risk.rs](../crates/core/src/risk.rs). What leaves your computer is in [Privacy](PRIVACY.md).
