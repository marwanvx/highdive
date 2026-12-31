# What asks, what is refused

Highdive judges every effect before it runs, whichever model proposed it. The outcomes are:

- **Run**: no question.
- **Ask**: the bar shows the action and waits for your answer.
- **Refuse**: it never runs.

## Approvals

**Settings → Ask before risky actions** has two modes. A change applies to the next task.

- **On** (the default, `approvals = "dangerous"`).
- **Off, full access** (`approvals = "never"`): Highdive sends, deletes, buys and does every other risky action without asking. The bar shows each one as it happens, too late to stop it. What the table below refuses is still refused.

To approve, click **Allow** or type **yes** in the bar (or answer `y` in `highdive ask`). A spoken yes never approves, and pressing push-to-talk while a task runs stops the task. You can say or type no. A prompt with no answer for 60 seconds counts as no. A no ends the task. Any other text typed at a prompt also means no and goes to the task as your correction.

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

Dragging never asks, also when it drops a file on the trash. Executable bits, `#!` headers and code or installer suffixes make a file a program; `file:` URLs get the same file and folder checks.

## What is detected, and in which language

A click, Enter or Space on a control is judged by what the app tells the desktop about it (the accessibility tree) and by the window. Only a few windows are risky as a whole: terminals, on Windows the Run box, and, for Enter, one whose title names a checkout, payment or chat.

**Highdive asks only when something shows danger:** a word for sending, paying, deleting or installing, a button marked destructive, or an alert. So a risky button in a language it has no words for can be pressed without a question.

**Structure, in any language.** These buttons ask, unless the label is a known dismissal such as cancel, close or later:

- a button the toolkit marks destructive;
- a button of an alert.

In a dialog that warns that changes will be lost, every button asks except cancel, save and keep editing.

**Words.** English words are in [risk.rs](../crates/core/src/risk.rs). French, German, Spanish, Portuguese, Italian, Russian, Turkish, Dutch, Polish, Chinese, Japanese, Korean, Hindi, Thai, Hebrew, Arabic and Persian are data in [words.toml](../crates/core/src/risk/words.toml). Action words of every listed language always count, because a page can be in another language than the desktop. Words that relax the rules (search fields, cancel and dismiss labels) count only in English and the detected language, which comes from the control and from your session locale.

**Enter and typed text.** Enter or Ctrl+Enter in a field asks only when something says it sends, pays or deletes: the field's name, an alert around it, the dialog's message, or a window title naming a checkout, payment or chat. Asking on every Enter would teach you to say yes unread, and it never asks in search, address and filter fields or document bodies.

The Delete key does not ask, because apps usually let you undo it, though not all do; Shift+Delete outside a text field does. A typed line break counts as Enter, and a typed space on a button as Space; either one typed right after a Tab asks. Holding Shift does not change how a button is judged.

If Highdive cannot tell what a button or field is, it does not ask for that reason.

## Passwords

Highdive does not read what is in a password box, and what it types there is not put on the clipboard, written to a log or shown on the bar.

- Before it types or pastes into a password box, it asks for your **Allow** (not with approvals off). Clicking the box does not ask.
- It knows a password box only when the app marks it as one. Where an app does not, typing there does not ask. A card number box is an ordinary field, so typing into it does not ask either.
- A password or card number you write or say in a request goes to your AI company with it. To keep a password from the AI, type it into the box yourself, then say "continue". A card number stays readable on the screen, so finish a payment yourself to keep it from the AI.
- Pictures sent to the AI black out password boxes where Highdive can find them; [privacy](PRIVACY.md#what-the-images-hide) says when it cannot.

## Known gaps

- Highdive judges a button by its name. It does not check the words it types, and the question does not show everything, such as hidden recipients or what a form holds: look before you allow.
- Highdive's word lists are short, and most languages have none. A button whose words they miss is pressed without a question unless it is marked destructive or sits in an alert.
- On Windows, a command typed into the Start menu, a search or an address bar runs without a question.
- Some apps expose little or no structure: Chromium and Electron without accessibility, confined Flatpak or Snap apps, canvas-drawn interfaces, games. Then control labels cannot be checked and **a password field is not known as one**: typing there does not ask. The window title, dialog message and terminal app list still count.
- A message box with no name, in a window whose title names no message or chat, is not recognised: **Enter there sends without a question.**
- On Linux a terminal is recognised by its accessibility role, by xterm.js inside another program such as VS Code when accessibility reports it, or, when accessibility reports no control at all, by a short list of app ids. Any other terminal is not recognised, and typing there does not ask.
- On Windows a terminal is recognised by its window class or package, by a list of program names, and inside another program only when it is built on xterm.js, as VS Code's is. A terminal a program draws itself is not recognised. If accessibility reports no control, an xterm.js one is not recognised either.
- On Windows, double Escape does nothing while an administrator window is in front, because Windows hides the keys from ordinary programs. Highdive sends no input there; the Stop button still works.
- The Windows download is not signed, so Windows cannot tell who made it. [Check it yourself](USING.md#windows).
- **The assistant can run code.** With approvals off it can use a terminal without a question and do anything your user account can. In every mode it can also write a program and run it from an app that runs code, such as a Python editor, where the run key is an ordinary key and does not ask.

## Memory

A memory outlives its task and returns to the model in later ones, so a page or file that talks the model into saving something could steer it for weeks. For this reason:

- Every save, replacement and forget asks you, showing the text, in both approval modes. Nothing is saved behind your back, and a script cannot save memories. A no does not end the task.
- A memory or a custom instruction can never allow anything: Highdive itself decides what asks, whatever the AI was told.
- A text with nine or more digits (spaced or dashed too), or a run of 16 or more letters mixed with digits, is refused: cards, account, ID and phone numbers, and most keys. **The check misses a password made of words, a PIN or other short code, and any private fact.** Read each memory before you allow it, and say no to anything secret.

Known gap: a script can read Highdive's own files, saved memories included even while memory is off and [saved chats](PRIVACY.md#saved-chats) included, and what it reads goes to your AI company. Where they are in a hidden folder, as they are by default, it asks first unless approvals are off. It cannot change them.

## Scripts

To work on files, the AI writes a short script (in [Rhai](https://rhai.rs)) that Highdive runs and then throws away.

- **It can read any file you can open, without asking, unless a name in its path starts with a dot, and what it reads goes to your AI company.** You cannot limit it to certain folders.
- It cannot run programs or use the network itself. Anything else it asks Highdive to do is checked as usual.
- An approval covers the files of that one call. A refusal or Stop ends the script.
- Delete moves to the trash (`gio trash`; the Recycle Bin on Windows) and fails rather than remove permanently. **A file it overwrites cannot be brought back.** It cannot make a file runnable by changing its permissions.

## Clipboard

Highdive does not read a copied text that is marked as secret, as many password managers mark passwords. It cannot tell that other copied text is secret. Reading the clipboard asks you first (not with approvals off), and up to 16 KiB of the text goes to your AI company.

## Live models

A live model's calls pass the same policy and ask the same questions. A step aims by a control's name or at a position on the last picture the model got. A position is refused if that picture is older than 20 seconds or another window is in front, and what is under it is judged as for any click. **A spoken or live "yes" never answers a question**: only a click or typing does. Whatever the microphone hears, from anyone in the room or a video, can ask the model for something; risky actions still ask, unless approvals are set to never. Nothing it hears or sees can allow anything.

## Stop

The ways to stop are in [Using Highdive](USING.md#stopping-and-pausing). **Stop cannot undo anything already sent.**

The code is in [action.rs](../crates/core/src/action.rs) and [risk.rs](../crates/core/src/risk.rs). What leaves your computer is in [Privacy](PRIVACY.md).
