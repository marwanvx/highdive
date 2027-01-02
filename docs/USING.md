# Using Highdive

This starts after [installation and the first task](../README.md). It is written for Linux; [Windows](#windows) lists what differs. If you run Highdive from a checkout, use `./run` in place of `highdive` in the commands here. All commands are in [Settings and commands](CONFIGURATION.md).

## First start

A new install shows the Highdive logo for a moment, then opens a short setup guide in the Settings window: choose who answers and, on GNOME Wayland only, allow Highdive to see and control the screen. When all is in place, **Try it now** runs a first task that looks at your screen and changes nothing. **Skip setup** or **Finish** ends the guide; if you only close the window, it returns at the next start. After the log-out the GNOME extension needs, Highdive opens by itself, once, and the guide goes on. To see it again, use **Setup guide** at the bottom of Settings.

## The bar

The bar is a small drop of water with two eyes over a black pill, on top of your windows. Recordings and screen sharing of the whole screen show it; sharing a single window does not. The drop shows what Highdive is doing by its colour, face and movement, and the pill says it in words. When there is nothing to say, only the drop is there.

Point at it to see the buttons for the microphone, typing, Settings and closing Highdive (**X**); rest the pointer on one to see what it does. Clicking the drop also opens the text box. While Highdive is busy, a round Stop button stands beside the words and Settings is hidden.

The drop also reacts to you: it looks at the pointer, swings when you carry it, gets dizzy if you shake it, giggles if you poke it several times and dozes off after two quiet minutes. With animations turned off in your desktop, only its face changes.

While you talk the bar says **Listening**. While a task runs it names what it is doing now, or shows a few playful words, such as "Diving in…", when there is nothing to tell. The reply, and often that line, is written by the AI and can be wrong, so check the result yourself when it matters. Highdive may also answer you while the task goes on. When it can go on only after you do something, the bar says **Waiting for you**, with what to do under it.

Replies are written on the screen under the bar and leave after a few seconds. They stay while the pointer is on them.

While it works, Highdive shows an orange pointer of its own where it clicks, types or scrolls. You can click through it. There is only one real mouse pointer, so Highdive moves yours to each place it clicks and leaves it there, hidden under the orange one. Move the mouse and it is back. You can move it between steps.

- Drag the drop or the pill to move it, also to the bottom of the screen. Drag it back to the top centre to undo that.
- Drag a reply to move it. Later ones appear there too. Drag it back under the bar to undo that.
- Roll the wheel over it to change the text size.
- Click it to send it away.

Colours and size are in Settings → Reply text, or ask for others in words ("yellow text on navy").

To quit, click **X**, or choose **Quit Highdive** from the right-click menu or from the Highdive icon beside the desktop's other small icons. Quitting stops a running task. The icon needs a desktop with a tray: on GNOME, the AppIndicator extension that Ubuntu turns on by default. Starting Highdive while it is already open reuses the running copy.

Highdive looks for a new version once a day, downloads it and tells you. Press **Install** in Settings when it suits you, and Highdive starts again. On Linux, Ubuntu first asks for your password in its own window, as it does for any install; Highdive never sees it. **Check for updates** looks at once. A copy built from source is updated with git.

## Giving a task

Say what to act on and when it is done: "Describe this window without changing it" or "Type hello in this empty document and check the text. Leave it unsaved." A request starts from the focused window.

A task can click, type, scroll, switch windows, open apps, files and links, read text, adjust media and work on your files. It can read any file you can open whose path has no name starting with a dot, without asking, and what it reads goes to your AI company. [Safety](SAFETY.md) says what asks first.

One task runs at a time and one more can wait; a third is refused. Highdive remembers the conversation between requests while it runs. [The conversation](#the-conversation) says what starts a new one.

For "my browser", Highdive uses your default browser and its open window. Name a browser to use a different one. If several windows match and none is focused, say which.

## Typing

Press Ctrl+Alt+Return in any app, click the keyboard button, or run `highdive type`. The first time, your desktop may ask you to allow the shortcut; if you refuse, it asks again only for another one. Enter or the arrow sends, Shift+Enter starts a new line, and Escape clears and closes the box. It takes up to 8000 characters and says when it has cut what you pasted.

A typed "stop", "cancel" or "pause" acts at once. A typed "yes" or "no" answers an open approval. Everything else goes to the provider.

## Talking to a running task

Type into the box or say it while the task runs: a correction, or a question such as "what are you doing?".

The current action finishes, the planned ones are dropped and the model reads your words next. It answers a question in the bar (and aloud when spoken replies are on) and the task goes on. To end the task, say so or stop it. If the task is already ending, your words run as the next request.

While you are typing in the box, the task holds further actions so your keys do not land in another app. It carries on after a minute without typing. Stop still works.

## The conversation

Highdive remembers the conversation while it runs, so "continue" or "no, the other one" works. Quitting forgets it: Highdive never reads it back. A copy for you to look at is [saved on your computer](PRIVACY.md#saved-chats); **Settings → Save chats** switches that off. Your AI company keeps what it was sent [under its own terms](PRIVACY.md#retention).

The conversation survives a stop, a lost connection, a busy provider and changes to approvals, limits or pointer speed. With an API key it also survives new custom instructions, and a change of model with Anthropic or an OpenAI-compatible service.

A new one starts when you change the provider, server or key, edit or delete a memory, after an error that would repeat, and two quiet hours after a finished task. With the ChatGPT, Claude or Google plan, a change of model, thinking level or instructions starts one too. Highdive tells you when it began a new conversation, and why.

## Approving

Before a risky action, the bar shows **Allow this?** with the action and its target. Click **Allow** or **Don't allow**, or type yes or no. [Safety](SAFETY.md#approvals) says what asks, what else answers a prompt and what changes if you turn prompts off.

## Stopping and pausing

To stop, use any of these:

- the Stop button beside the bar
- Escape twice (Windows, GNOME Wayland and X11; can be turned off)
- say or type "stop" or "cancel"
- `highdive stop`, which suits a desktop shortcut (from a checkout `target/debug/highdive stop`, because `./run` builds first)
- press the talk key while the task runs
- on GNOME Wayland, move the mouse while Highdive is using the pointer; on Windows, while it is dragging

Stop ends the task but cannot undo what was already done. Typing on the keyboard does not stop it, and stopping does not turn the microphone off: the mic button does.

Say or type "pause" to pause. **Carry on** (shown for a minute), or saying or typing "continue", resumes with a fresh look at the window. A task that stops making progress pauses by itself.

When a task needs a password, type it into the password box yourself and say "continue": while it shows as dots, the AI cannot read it. A card number stays readable on the screen, so to keep it from the AI, stop the task and finish the payment yourself. Anything you write or say in a request goes to your AI company ([Safety](SAFETY.md#passwords)).

## Voice

Speech recognition is off on a new install, and the microphone is open only while you hold the talk key or have the mic button on. In **Settings → Voice and microphone**:

1. Pick how Highdive hears you, and download the model if asked:
   - **GPT-6.3 Astra hears you directly**. Your recording is the request, with no text step, so it needs an AI model that takes audio (marked **Audio** under **Model**). Your computer does not turn your words into text, so a spoken "stop" or "no" does not act at once: use Escape twice, the Stop button or **Don't allow**. What that sends is in [privacy](PRIVACY.md#speaking-to-the-ai-model-directly).
   - **On this computer**. **Use it** takes a speech model another app already downloaded; otherwise **Download** shows the size and fetches Parakeet, or Whisper for languages Parakeet does not know. The model is first tried on a short clip, and nothing changes if it does not work. **Other models** lists what was found, the Whisper sizes and your own `.bin` or `.gguf` file. Text appears after you stop speaking.
   - **Deepgram** (their Flux model, in the cloud), in every [language](COMPATIBILITY.md#voice-languages) Highdive knows. It needs your Deepgram key ([a new account](https://console.deepgram.com/signup) starts with $200 of [free credit](https://deepgram.com/pricing)), and sends your speech to Deepgram. Deepgram charges for it, and your daily limit does not cover that.
2. Leave **Spoken language** on Automatic (your system language), or change it.
3. To change the talk key, click the shortcut beside **Hold to talk** and press the new keys. It is also under **Keyboard shortcuts**, with the key that opens the text box and **Stop with Escape**.

There are two ways to talk, with every engine:

- **Mic button**: click it and wait for "Mic on". Each request ends when you pause; if you stop on a word such as "and" or "to", Highdive waits longer for the rest. Click again to turn the mic off; what you were saying is still sent.
- **Talk key** (default Super+Alt+Space): hold it, speak and release.

The talk key needs the desktop's GlobalShortcuts portal, which GNOME has from version 48 (Ubuntu 24.04 ships 46, so use the button there). From a checkout, newer desktops also need an [application entry](DEVELOPMENT.md#build-from-source) before they accept the shortcut.

While the mic button is on, anything it hears can become a request: other people, a video or Highdive's own voice. Use headphones, and turn the mic off in noisy or private places. When Highdive is unsure what it heard it asks you to repeat, but it can still mishear.

With **On this computer** or **Deepgram**, stop, cancel, pause, yes and no act at once, without the AI, when they are the whole sentence. They work in English and in your voice language. A spoken "yes" never allows a risky action: click **Allow** or type yes. Stop, cancel and pause can act before you finish speaking, so a sentence that begins with one may halt the task. Everything else you say, "scroll down" and "volume up" included, is a request for your provider: it needs a connection and may cost money.

### Spoken replies

Replies are spoken if the `piper` program (from the PyPI package `piper-tts`) and `aplay` (package `alsa-utils`) are on your PATH and a voice is downloaded with `highdive setup voice download tts`. Otherwise they are only written on the screen. **Read replies aloud**, under Settings → Voice and microphone, says what is missing and can download the voice.

### Live models

A live model hears you, answers aloud and can watch your screen while you talk. It does tasks like any other model, and the same risky actions wait for your click on **Allow**. Saying yes does not approve one.

1. In Settings, open **Model** and pick one. With Google Gemini as your provider there are Gemini Live, Gemini 4 Live and Gemini Live Duplex; with OpenAI there is GPT-Live; with ModelBest there is MiniCPM-o 5.5. It uses the key you saved for that provider under **AI provider and key**.
2. Press the microphone button on the bar and talk, or press the talk key once (no need to hold it). You can talk over the model. Press the button again, or **Stop**, or Escape twice, to end.
3. Or type, as always. Gemini Live, Gemini 4 Live and MiniCPM-o 5.5 take what you type too, with the microphone closed. Gemini Live Duplex and GPT-Live take no typed text, so the usual model of the same provider does it. GPT-Live cannot use a computer itself, so it hands that model everything you ask it to do.

The page of the model says what it costs; [privacy](PRIVACY.md#live-models) says what it sends. Talking costs money by the minute and counts toward your daily spending limit. Google's free plan allows only a few talks a day, reconnections included.

The bar shows the model's name, whether it is listening, speaking or which step it is on, and **Sees screen** when pictures are sent. Its light moves with your voice; if the microphone gives no sound at all, the bar says so. The model's words are on the screen too; to only read them, switch off **Read replies aloud** under Settings → Voice and microphone (from the next talk).

It sees the window in front and knows the names of the other open apps, so you can ask for one of those. If the connection is lost, the bar says so and Highdive connects again by itself; what you say meanwhile is not heard. A talk needs a steady upload of about 50 KB a second, or about 150 KB with MiniCPM-o 5.5 watching the screen. It ends by itself after two quiet minutes, and never starts by itself.

GPT-Live gets the screen as video, through Cisco's OpenH264 library, which Highdive downloads by itself (about 630 KB) at the first talk that needs it. OpenH264 Video Codec provided by Cisco Systems, Inc., under [its licence](http://www.openh264.org/BINARY_LICENSE.txt); the screen switch turns its use on and off. If the library cannot be downloaded or the video connection cannot be made, GPT-Live says so and goes on with sound only.

To go back, pick any other model.

## Custom instructions

**Settings → Custom instructions** takes your own words on how it should work and answer, in any language, up to 4000 characters. They go to the provider you chose, from your next request. They rank below Highdive's own rules and never change what needs your approval.

## Memory

Memory is off until you turn it on in **Settings → Memory**. Then you can say things like "remember that I write dates day first", or "forget that". Highdive may also offer to keep a lasting fact you state. It [always asks first](SAFETY.md#memory), showing the exact text.

The same page lists every memory, and edits or deletes them one at a time or all at once. There are at most 50, of 200 characters each. Turning memory off stops saving and sending but keeps the list. A change there applies from your next request, and after an edit or a deletion that request starts a new conversation. `highdive memory` lists them in a terminal and `highdive memory clear` deletes them all.

## Windows

What it needs is in [Compatibility](COMPATIBILITY.md#windows). The installer installs for your account only, without administrator rights, in `%LOCALAPPDATA%\Programs\Highdive`, and adds a Start menu entry. Starting with Windows is off unless you tick it. A newer installer upgrades in place.

It is not signed, so Windows SmartScreen warns about an unknown publisher, and antivirus software may warn or block. To check that your download is the real one, run `certutil -hashfile Highdive-windows-x64-setup.exe SHA256` where you saved it and compare the result with the `.sha256` file on the [releases page](https://github.com/marwanvx/highdive/releases/latest).

The first start opens the setup guide. **Quit Highdive** is also at the bottom of Settings. To remove Highdive, uninstall it in Windows Settings; your settings, saved chats and saved keys stay unless you answer that they should go.

What differs from the rest of this page:

- Run a command as `highdive <command>` in a terminal opened in that folder (`.\highdive` in PowerShell). There is no extension and no `setup screen`.
- The type shortcut is Ctrl+Alt+Enter and the talk key Windows+Alt+Space. The talk key works once a voice model is chosen.
- While an administrator window, a permission prompt or the lock screen is in front, the bar says what it is waiting for. The task goes on when you are back in another window. To let Highdive control an administrator window, press **Restart as administrator** on the bar (shown if your account is an administrator) and allow it when Windows asks. The task ends, and until you quit, Highdive has administrator rights. Starting it with **Run as administrator** does the same, also while it is already running. Any program of yours could change Highdive's files, which are in your own folder, so do this only on a computer you trust. Double Escape does not work over an administrator window; use Stop.
- Spoken replies use the voices Windows has (Settings > Time & language > Speech), with no Piper. Deleted files go to the Recycle Bin.

## Troubleshooting

Start with `highdive doctor`.

| Problem | What to do |
|---|---|
| No bar | Start Highdive inside your desktop session. The bar needs X11 or XWayland. On Windows, the bar's log is `%LOCALAPPDATA%\highdive\highdive-ui.log`. |
| "Screen and input access required" | Run `highdive setup screen`, or use Settings → Permissions → **Allow…**, and allow access with persistence. |
| GNOME extension missing or out of date | Open Settings → Permissions: the button there turns it on, or says **Log out…** when GNOME has to load it first. `highdive doctor --gnome-bridge` shows the same. After installing Highdive, log out and in once; later updates do not normally need it. Do not disable GNOME's version check. |
| No screen picture | Focus an ordinary window and try again. A window that keeps changing focus or cannot be captured gives no picture. |
| No reply from the model | In Settings, check the sign-in or key under **AI provider and key**, the **Model** and the daily limit under **Safety**. `highdive models` asks the provider for its model list. A provider that does not answer is retried, then the task pauses or ends; check the screen before asking again. |
| Daily limit reached | Raise it or turn it off in Settings, under **Safety**, or wait for the next day (UTC). |
| Voice setup fails | Quit Highdive, start it from a terminal and read what it prints. `highdive listen` shows diagnostics and turns your microphone on. |
| Unclear what a task is doing | With Highdive running, `highdive ask "Describe the focused window without changing anything"` prints each tool call and result. That can include private text from your screen or files, so read it before you share it. |
| Something went wrong and you want to report it | Turn on **Settings → Record problems**, do it again, then press **Open folder** and send the newest `debug-*.jsonl` file. It holds [nothing you typed, said or had on screen](PRIVACY.md#debug-log). What was asked, said and done is in the [saved chat](PRIVACY.md#saved-chats): read it before you share it. In a terminal: `highdive debug log on`, `path` and `off`. |
| A task is slow | `highdive timing` lists the steps of the latest request with times, without your text or screen contents. [Development](DEVELOPMENT.md#timing-trace) explains the entries. |

## Limits

- A result can be partial; the reply says what is left.
- Some apps expose little to accessibility, which makes them harder to operate. On Linux, **See buttons and text in apps** in Settings → Permissions must be on, as it is after a new install: browsers and many others share nothing without it. Restart apps that were open when it was turned on. If an app built on Chrome still shares nothing, start it with `--force-renderer-accessibility`.
- What each desktop supports is in [Compatibility](COMPATIBILITY.md).
