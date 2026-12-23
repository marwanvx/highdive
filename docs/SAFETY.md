# Action approvals

Settings → Approvals applies to the next task. The default is **Ask before risky actions**
(`approvals = "dangerous"`). **Full access: never ask** (`approvals = "never"`) skips only
the approval question. The bar shows each risky attempt as it is sent, without a pause. The task stream carries the announcement and the in-memory timing history
records a `risky_action` stage without screen labels or content.

To approve a prompt, click **Allow** or type **yes** in the bar's text box. Hands-free voice does not
accept a spoken yes. Pressing push-to-talk while the prompt is open stops the task instead.
With an API-key engine, any other typed text at a prompt answers **no** and goes to the task as a
correction. Corrections are the user's own message, never tool data, and Stop discards unsent ones.

| Effect and tool | Dangerous | Never |
|---|---|---|
| Observe with `screenshot`, `zoom`, `elements`, `read_text`, `wait_for_change` | Run | Run |
| Move, ordinary click (including double and right), drag, scroll or scroll reflex | Run | Run |
| `type_text` in normal fields, ordinary `press_keys`, search and navigation | Run | Run |
| `open_app` installed app, `open_url` normal handler, `open_file` plain document, `open_folder` | Run | Run |
| `switch_window`, `volume`, `media` and corresponding reflexes | Run | Run |
| `clipboard_read` (even plain text) | Ask | Announce and run |
| Non-sensitive plain text `clipboard_write` | Run | Run |
| `script`: list and read files, create files and folders, append, copy or move to a free name | Run | Run |
| `script`: overwrite a file or delete (to the trash); one question for all the files of one call | Ask | Announce and run |
| `script`: read or write a path with a hidden (dot) name, after symlinks and `..` | Ask | Announce and run |
| `script`: write, copy or move to a program, script, desktop entry or installer file | Ask | Announce and run |
| `script`: change Highdive's own config or state folder; anything under `/proc`, `/sys`, `/dev` | Refuse | Refuse |
| Display with `annotate` or `set_subtitle_style` | Run | Run |
| `ask_user` and `done` end the turn without desktop effects | Run | Run |
| Send, post, submit or publish, including Enter or a newline in a field that shows a sign of sending, and Ctrl+Enter in any field that does not only navigate | Ask | Announce and run |
| Delete or overwrite files, messages, mail or accounts, discard unsaved data | Ask | Announce and run |
| Buy, pay, place an order or transfer money | Ask | Announce and run |
| Change password, security or account settings | Ask | Announce and run |
| Open a program, script, desktop entry or installer file, run or install software | Ask | Announce and run |
| Credential and payment-card fields, direct Credentials or Payment handoff | Hand back | Hand back |
| Shell, unknown effects, unsafe inline URLs, sensitive clipboard, invalid or out-of-scope actions | Refuse | Refuse |
| Input without window identity, stopped or paused task, stale approval | Block | Block |
| Teach me input, launches, controls, clipboard writes and file changes | Refuse | Refuse |

The executor checks each effect separately. Explicit Send, Publish and Delete commits bind
the destination and payload. UI input uses the window, accessible role and label when available.
It checks control labels, not the text you ask to type. The preview covers the observed context, not hidden recipients or form contents. Missing accessibility data can hide a commit or protected field. An unidentified
element alone does not trigger a question. Screen text never grants approval.

## Scripts

`script` runs a short [Rhai](https://rhai.rs) program the model wrote for the task, then discards it.
It can open any path your account can open; there is no folder list. It has no shell, process,
network or environment variables, and cannot import code. Its `tool()` function runs one of the other
tools with the same checks as a grouped step. An approval covers the files of that one call only;
a refusal ends the script. Delete uses the desktop's trash (`gio trash`) and fails rather than
remove permanently. An overwritten file is gone. Writes go through a temporary file and a rename, and
no function makes a file executable. Stop ends the script between two operations; what already
happened is not undone, and the result lists it. These checks are about paths: a file that is
private but not hidden (a document with a password in it) is read without asking, and what the
script prints goes to the chosen provider.

## What is detected, and in which language

A click, Enter or Space on a control is judged by three kinds of evidence, strongest first. None of
them needs the app, the dialog or the task to be known.

1. **Structure the toolkit exposes, in any language.** From AT-SPI, for the control under the
   pointer or the focused one: a role of "password text" (handed back); the *default* state of a
   button; a *destructive* hint if the toolkit publishes one in the object's attributes; and the
   dialog around it (role dialog, alert or file chooser, found from the window and from the objects
   under the point). A button of an **alert**, a **destructive** button, and the **default button of
   a dialog that has editable fields** (a form submit) ask, unless the label is a recognised
   dismissal (cancel, close, no, later, back). Enter and Space on such a button ask the same way.
2. **Words, by language.** English words are in [risk.rs](../crates/core/src/risk.rs). Other
   languages are data in [words.toml](../crates/core/src/risk/words.toml): French, German, Spanish,
   Portuguese, Italian, Russian, Turkish, Chinese, Japanese, Hindi and Arabic, each with send, post,
   submit, delete, overwrite, buy, pay, confirm, transfer, install, run and discard words, the
   words of password and payment-card fields, search and address fields (which stay free on Enter),
   and cancel and dismiss labels. Adding a language is a new section in that file, with no Rust
   change. Commit words of **every** shipped language are checked whatever the detected locale,
   because a page can be in another language than the desktop and an extra match costs one
   question. Only the words that *relax* the policy (search fields, a cancel in a discard dialog,
   a dismissal) apply to the detected languages alone.
3. **Detected locale.** The control's own locale from AT-SPI `GetLocale`, plus the session's
   (`LANGUAGE`, `LC_ALL`, `LC_MESSAGES`, `LANG`). If any detected language has no table (Dutch,
   Korean, Polish...), or a label contains letters outside ASCII that no table recognises, no word
   is trusted: any default button, and any button inside a dialog or alert, asks. This asks more
   than it needs to, on purpose.

Enter in a field asks only when something says it sends, pays or deletes: the field's own name
(message, reply, "type here", a commit word), an alert or dialog message with a commit word, a
window title that names a checkout, a payment, a message or a chat, or a label in a language that no table reads. A field that shows no such
sign is confirmed without a question. Ctrl+Enter, mostly pressed to send, asks in every field that
does not only navigate.

Scripts without letter case (Arabic, Hebrew, CJK, Thai, Devanagari) keep a conservative rule for
buttons: every labelled one is treated as a possible commit. Entry fields are judged as in any other
language: only a password role, or a password or payment-card word, is handed back. Korean, Hebrew,
Thai and Persian have only those words, in `risk.rs`; in other scripts without a table a card field is
not recognised by its label.

### Limits

- Word tables are a seed, not a dictionary: inflected forms, abbreviations and app-specific
  wordings are missed. A commit button whose language has a table but whose label is not in it, in
  a window that is not a dialog, an alert or a default button, is treated as an ordinary control.
- Structure depends on what the app exposes. Flatpak or Snap confinement, Chromium and Electron
  without accessibility enabled, canvas-drawn UIs and games expose little or nothing. Then only
  the focus and window checks, Ctrl+Enter and Delete on unknown targets and the words apply. **A
  message box that reports no name is not recognised, so Enter there sends without a question.** Toolkits that do not
  implement `GetLocale` report no locale, and the session's locale is used.
- The element map the agent shows the model (`elements`) carries role and label only. The
  structure and locale come from the accessibility lookup made at the moment of the input; when
  that lookup misses and the map supplies the control, only the words apply.
- A destructive hint is read only if the toolkit publishes one. Many do not.
- Password and card fields in a plain entry whose label is in a language without a table are not
  recognised by label; a field that the toolkit marks as a password is.
- A terminal is recognised by its AT-SPI role, and without it by the window's app id from a short
  list, so an unlisted terminal that exposes no role is not.

Local file URLs use the file and folder checks. Executable bits, script headers and known
code or installer suffixes classify program files. Known package and Steam run/install
links are risky. Other handlers can have app-specific effects Highdive cannot infer.

Clipboard helpers check advertised formats for sensitivity markers. Unmarked secrets cannot
be identified reliably. An authorized read can send clipboard text to the requesting model. Keeping the clipboard out of bar status lines does not control the provider’s retention or any traces you choose to save. In Teach me mode, reads still follow the approval policy and writes are refused. The choice of provider and Stop are independent of the approval setting. Stop cannot undo an effect already dispatched.

See the [effect classification](../crates/core/src/action.rs), [contextual input rules](../crates/core/src/risk.rs) and [tool-path tests](../crates/agent/src/run/tests.rs).
