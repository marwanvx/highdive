# Action approvals

Settings → Approvals applies to the next task. The default is **Ask before risky actions**
(`approvals = "dangerous"`). **Full access: never ask** (`approvals = "never"`) skips only
the approval question. The bar announces each risky attempt for one second before dispatch.
Stop cancels it. The task stream carries the announcement and the in-memory timing history
records a `risky_action` stage without screen labels or content.

To approve a prompt, click **Allow** or type **yes** in the bar's text box. Hands-free voice does not
accept a spoken yes. Pressing push-to-talk while the prompt is open stops the task instead.

| Effect and tool | Dangerous | Never |
|---|---|---|
| Observe with `screenshot`, `zoom`, `elements`, `read_text`, `wait_for_change` | Run | Run |
| Move, ordinary click (including double and right), drag, scroll or scroll reflex | Run | Run |
| `type_text` in normal fields, ordinary `press_keys`, search and navigation | Run | Run |
| `open_app` installed app or site, `open_url` normal handler, `open_file` plain document, `open_folder` | Run | Run |
| `switch_window`, `volume`, `media` and corresponding reflexes | Run | Run |
| Requested plain text `clipboard_read`, non-sensitive `clipboard_write` | Run | Run |
| Display with `annotate` or `set_subtitle_style` | Run | Run |
| `ask_user` and `done` end the turn without desktop effects | Run | Run |
| Send, post, submit or publish, including Enter, Ctrl+Enter or newline in compose/chat | Ask | Announce and run |
| Delete or overwrite files, messages, mail or accounts, discard unsaved data | Ask | Announce and run |
| Buy, pay, place an order or transfer money | Ask | Announce and run |
| Change password, security or account settings | Ask | Announce and run |
| Open a program, script, desktop entry or installer file, run or install software | Ask | Announce and run |
| Credential and payment-card fields, direct Credentials or Payment handoff | Hand back | Hand back |
| Shell, unknown effects, unsafe inline URLs, sensitive clipboard, invalid or out-of-scope actions | Refuse | Refuse |
| Input without window identity, stopped or paused task, stale approval | Block | Block |
| Teach me input, launches, controls and clipboard writes | Refuse | Refuse |

The executor checks each effect separately. Explicit Send, Publish and Delete commits bind
the destination and payload. UI input uses the window, accessible role and label when available.
In the default mode, a button labelled in a script without letter case is treated as a possible
commit; similarly labelled input fields can require manual entry. This is a conservative fallback,
not a way to recognize every language. It checks control labels, not the text you ask to type.
The preview covers the observed context, not hidden recipients or form contents. Missing accessibility data can hide a commit or protected field. An unidentified
element alone does not trigger a question. Screen text never grants approval.

Local file URLs use the file and folder checks. Executable bits, script headers and known
code or installer suffixes classify program files. Known package and Steam run/install
links are risky. Other handlers can have app-specific effects Highdive cannot infer.

Clipboard helpers check advertised formats for sensitivity markers. Unmarked secrets cannot
be identified reliably. Clipboard text goes to the requesting model, stays out of task
status lines and is never written to a Highdive file. Model sharing consent and Stop
are independent of this setting.
