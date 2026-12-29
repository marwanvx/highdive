# Using Highdive

This starts after [installation and the first task](../README.md). It is written for Linux; [Windows](#windows) lists what differs. If you run Highdive from a checkout, use `./run` in place of `highdive` in the commands here. All commands are in [Settings and commands](CONFIGURATION.md).

## First start

A new install shows the Highdive logo for a moment, then opens a short setup guide in the Settings window: choose who answers and, on GNOME Wayland only, allow Highdive to see and control the screen. When all is in place, **Try it now** runs a first task that looks at your screen and changes nothing. **Skip setup** or **Finish** ends the guide; if you only close the window, it returns at the next start. After the log-out the GNOME extension needs, Highdive opens by itself, once, and the guide goes on. To see it again, use **Setup guide** at the bottom of Settings.

## The bar

The bar is a small black pill that stays on top of your windows. Recordings and screen sharing of the whole screen show it; sharing a single window does not. It has buttons for the microphone, typing, Settings and closing Highdive (**X**); rest the pointer on one to see what it does. Clicking its name also opens the text box. The buttons appear when the pointer is on the bar. While Highdive is busy, a round Stop button stands beside it and Settings is hidden.

While you talk the bar says **Listening**. While a task runs it names what it is doing now, or shows a few playful words, such as "Diving in…", when there is nothing to tell. That and the reply may be the model's own words. Check the result yourself when it matters. Highdive may also answer you while the task goes on. When it can go on only after you do something, the bar says **Waiting for you**, with what to do under it.

Replies are written on the screen under the bar and leave after a few seconds. They stay while the pointer is on them.

While it works, Highdive shows an orange pointer of its own where it clicks, types or scrolls. Yours stays yours: it is never hidden, and you can click through the orange one. There is only one real mouse pointer, so for a click or a scroll Highdive borrows it and puts it back at once.

- Drag the bar to move it, also to the bottom of the screen. Drag it back to the top centre to undo that.
- Drag a reply to move it. Later ones appear there too. Drag it back under the bar to undo that.
- Roll the wheel over it to change the text size.
- Click it to send it away.

Colours and size are in Settings → Reply text, or ask for others in words ("yellow text on navy").

To quit, click **X**, or choose **Quit Highdive** from the right-click menu or from the Highdive icon beside the desktop's other small icons. Quitting stops a running task. The icon needs a desktop with a tray: on GNOME, the AppIndicator extension that Ubuntu turns on by default. Starting Highdive while it is already open reuses the running copy.

Highdive looks for a new version once a day, downloads it and tells you. Press **Install** in Settings when it suits you: the system asks for your password, and Highdive starts again. **Check for updates** looks at once. A copy built from source is updated with git.

## Giving a task

Say what to act on and when it is done: "Describe this window without changing it" or "Type hello in this empty document and check the text. Leave it unsaved." A request starts from the focused window.

A task can click, type, scroll, switch windows, open apps, files and links, read text, adjust media, and work on files with small sandboxed scripts. [Safety](SAFETY.md) says which of these ask first.

One task runs at a time and one more can wait; a third is refused. Highdive remembers the conversation between requests while it runs. [The conversation](#the-conversation) says what starts a new one.

For "my browser", Highdive uses your default browser and its open window. Name a browser to use a different one. If several windows match and none is focused, say which.

## Typing

Press Ctrl+Alt+Return in any app, click the keyboard button, or run `highdive type`. The first time, your desktop may ask you to allow the shortcut. If you refuse, it asks again only for another shortcut. Enter or the arrow sends. Escape clears the text and closes the box. If you click elsewhere, the box stays open while it holds text. The box grows to six lines and then scrolls, and Shift+Enter starts a new line. It takes up to 8000 characters and says when it has cut what you pasted.

A typed "stop", "cancel" or "pause" acts at once. A typed "yes" or "no" answers an open approval. Everything else goes to the provider.

## Talking to a running task

Type into the box or say it while the task runs: a correction, or a question such as "what are you doing?".

The action already running finishes, the queued ones are skipped and the model reads your words next; a wait for something on screen ends at once. It answers a question in the bar (and aloud when spoken replies are on) and the task goes on. To end the task, say so or stop it. If the task is already ending, your words run as the next request.

While you are typing in the box, the task holds further actions so your keys do not land in another app. It carries on after a minute without typing. Stop still works.

## The conversation

Highdive remembers the conversation while it runs, so "continue" or "no, the other one" works. It keeps nothing on disk.

It survives a stop, a lost connection, a busy provider and changes to approvals, limits or pointer speed. With an API key it also survives new custom instructions, and another model of Anthropic or of an OpenAI-compatible server.

A new one starts when you change the provider, server or key, turn sharing off, edit or delete a memory, or change a model that cannot read another's work; after an error that would repeat; and after two quiet hours that followed a finished task. With the ChatGPT plan, a change of model or instructions or a stop that Codex does not confirm also starts one. The next reply says "This is a new conversation" and why.

## Approving

Before a risky action, the bar shows **Allow this?** with the action and its target. Click **Allow** or **Don't allow**, or type yes or no. A spoken "no" also declines, but a spoken "yes" never approves. No answer in 60 seconds counts as no.

[Safety](SAFETY.md#approvals) says what asks, what else answers a prompt and what changes if you turn prompts off.

## Stopping and pausing

To stop, use any of these:

- the Stop button beside the bar
- Escape twice (Windows, GNOME Wayland and X11; can be turned off)
- say or type "stop" or "cancel"
- `highdive stop`, which suits a desktop shortcut (from a checkout `target/debug/highdive stop`, because `./run` builds first)
- press the talk key while the task runs
- on GNOME Wayland, move the mouse while Highdive is using the pointer; on Windows, while it is dragging

Stop ends the task but cannot undo what was already done. Typing on the keyboard does not take over. Stopping does not turn the microphone off.

Say or type "pause" to pause. **Carry on** (shown for a minute), or saying or typing "continue", resumes with a fresh look at the window.

Highdive also pauses by itself when a task stops making progress. It does not stop at password or card fields: give it what to type, or it asks you (see [Safety](SAFETY.md#passwords)).

## Voice

Speech recognition is off on a new install, and the microphone is open only while you hold the talk key or have the mic button on. In **Settings → Voice and microphone**:

1. Pick how Highdive hears you, and download the model if asked:
   - **GPT-6.3 Astra hears you directly**. Your recording is the request, with no text step, so it needs an AI model that takes audio (marked **Audio** under **Model**). Nothing you say is read on this computer: spoken stop, yes and no do not work, so stop with Escape twice or the button. What that sends is in [privacy](PRIVACY.md#speaking-to-the-ai-model-directly).
   - **On this computer**. If a speech model that another app downloaded is found, **Use it** takes that one; otherwise **Download** fetches one (Parakeet, or Whisper for languages it does not know) after showing its size. The choice is tried on a short bundled clip first, and nothing changes if it does not work. **Other models** (later **Speech model**) lists what was found, the Whisper sizes and your own `.bin` or `.gguf` file. Text appears after you stop speaking.
   - **Deepgram** (their Flux model, in the cloud), in every [language](COMPATIBILITY.md) Highdive knows. It needs your Deepgram key ([a new account](https://console.deepgram.com/signup) starts with $200 of [free credit](https://deepgram.com/pricing)), sends your speech to Deepgram, and Deepgram bills it separately from a daily limit.
2. Leave **Spoken language** on Automatic (your system language), or change it.
3. To change the talk key, click the shortcut beside **Hold to talk** and press the new keys. It is also under **Keyboard shortcuts**, with the key that opens the text box and **Stop with Escape**.

There are two ways to talk, with every engine:

- **Mic button**: click it and wait for "Mic on". Each request ends when you pause; if it stops on a word such as "and" or "to", Highdive waits longer for the rest. Click again to turn the mic off; what you were saying is still sent.
- **Talk key** (default Super+Alt+Space): hold it, speak and release. It needs no click.

The talk key needs the desktop's GlobalShortcuts portal, which GNOME has from version 48 (Ubuntu 24.04 ships 46, so use the button there). Newer desktops also want an installed application entry before they accept the shortcut. The package has one; from a checkout, add it:

```sh
apps="${XDG_DATA_HOME:-$HOME/.local/share}/applications"; mkdir -p "$apps"
for id in io.github.marwanvx.highdive io.github.marwanvx.highdive.voice; do
  sed "s|^Exec=.*|Exec=$PWD/target/debug/highdive|" "packaging/linux/$id.desktop" > "$apps/$id.desktop"
done
```

The open mic has no echo cancellation: use headphones, and turn the mic off in noisy or private places. When Highdive is unsure what it heard it asks you to repeat, but it can still mishear fluently.

These spoken commands run locally when they are the whole sentence: stop, cancel, pause, yes and no. They work in English and in your voice language. Stop, cancel and pause can act before you finish speaking, so a sentence that begins with one may halt the task. Everything else you say, "scroll down" and "volume up" included, is a request for your provider: it needs a connection and may cost money.

### Spoken replies

Replies are spoken if the `piper` program (from the PyPI package `piper-tts`) and `aplay` (package `alsa-utils`) are on your PATH and a voice is downloaded with `highdive setup voice download tts`. Otherwise they are only written on the screen. **Read replies aloud**, under Settings → Voice and microphone, says what is missing and can download the voice.

### Live conversation

Talk and be answered aloud, and let a model that can see watch your screen while you talk. It is off until you turn it on. It is new, so expect rough edges, and tell us what breaks.

1. In Settings, open **Live conversation** and pick a model. Each says whether it can see your screen, and its maker and price.
2. It uses your Google Gemini or OpenAI key, the same one as under **AI provider and key**. If none is saved, paste it there.
3. Read what leaves your computer, beside the button: your voice for the whole conversation and, with **Let it see your screen** on, a picture of the window in front about once a second. Gemini Live and Gemini 4 Live also get a sharp one when you start to speak or after something was done. The switch starts on for a model that can see; switch it off if you only want to talk. Off counts at once, also if you leave without pressing **Turn on**, and another model you pick stays off. It costs money for every minute and counts toward your daily spending limit. On its free plan Google allows only a few talks a day (connection checks and reconnections count too) and may use what you send to improve its products.
4. Press **Turn on**. Highdive checks the connection with your key, then shows **Ready** or says why not and what to do. If the check fails, Live stays as it was.

   GPT-Live gets the screen as video, through Cisco's OpenH264 library, which Highdive downloads by itself (about 630 KB) when you press **Turn on**, or else at the first talk that needs it. OpenH264 Video Codec provided by Cisco Systems, Inc., under [its licence](http://www.openh264.org/BINARY_LICENSE.txt); the switch turns its use on and off. If the library cannot be downloaded or the video connection cannot be made, GPT-Live says so and goes on with sound only.

To talk, press the microphone button on the bar, or the talk key once (no need to hold it). The bar says **Live** and whether it is listening, speaking or working, and **Sees screen** when pictures are sent. The bar's light moves with your voice; if the microphone gives no sound at all, the bar says so. You can talk over the model. Its words are on the screen too; to only read them, switch off **Read replies aloud** under Settings → Voice and microphone (from the next talk).

It sees the window in front and knows the names of the other open apps, so you can ask for one of those. If Settings is open, it is minimized when a talk with the screen starts. If the connection is lost, the bar says so and Highdive connects again by itself; what you say meanwhile is not heard. A live conversation needs a steady upload of about 50 KB a second.

 The model does small things itself and hands longer work to your AI model. To stop, press the microphone button or **Stop**, or Escape twice. It also ends by itself, for example after two quiet minutes, and the bar says why. It never starts by itself. A risky action still waits for your click on **Allow**: saying yes does not approve it.

It can click by the name of a control, or at a place on the picture it sees. Gemini Live Duplex takes one step at a time.

On the same page, **Check connection** tries a model that is on again, and lets you replace a key it refuses. To go back to the normal way of talking, choose **Off**. A live model cannot do typed tasks, so it is not offered under **Model**.

## Custom instructions

**Settings → Custom instructions** takes your own words on how it should work and answer, in any language, up to 4000 characters. Save with the button or Ctrl+Return; Clear removes them. They go to the provider you chose, from your next request. With the ChatGPT plan (Codex) that request starts a new conversation. They rank below Highdive's own rules and never change what needs your approval.

## Memory

Memory is off until you turn it on in **Settings → Memory**. Then you can say things like "remember that I write dates day first", or "forget that". Highdive may also offer to keep a lasting fact you state. It asks before saving, replacing or forgetting one, with the exact text, even when "Ask before risky actions" is off; a no leaves the task running. The reply ends with what was remembered or forgotten.

The same page lists every memory with its date, and edits or deletes them one at a time or all at once. There are at most 50, of 200 characters each. Turning memory off stops saving and sending but keeps the list. A memory you add, edit or delete there applies from your next request, which starts a new conversation. `highdive memory` lists them in a terminal and `highdive memory clear` deletes them all.

## Windows

What it needs is in [Compatibility](COMPATIBILITY.md#windows). Run `Highdive-<version>-windows-x64-setup.exe`: it installs for your account only, without administrator rights, in `%LOCALAPPDATA%\Programs\Highdive`, and adds a Start menu entry. Starting with Windows is off unless you tick it. A newer installer upgrades in place.

It is not signed, so Windows SmartScreen warns about an unknown publisher, and antivirus software may warn or block. Check the file against its `.sha256` before you run it.

The first start opens the setup guide. **Quit Highdive** is also at the bottom of Settings. To remove an installed Highdive, uninstall it in Windows Settings; your settings and saved keys stay unless you answer that they should go. `README.txt` in its folder says what Windows may warn about.

What differs from the rest of this page:

- Run a command as `highdive <command>` in a terminal opened in that folder (`.\highdive` in PowerShell). There is no extension and no `setup screen`.
- The type shortcut is Ctrl+Alt+Enter and the talk key Windows+Alt+Space. The talk key works once a voice model is chosen.
- While an administrator window, a permission prompt or the lock screen is in front, the bar says what it is waiting for. The task goes on when you are back in another window. Windows does not let Highdive control an app that runs as administrator. Double Escape does not work over an administrator window; use Stop.
- Highdive does not act on a picture taken before you last typed or clicked; it looks again.
- Spoken replies use the voices Windows has (Settings > Time & language > Speech), with no Piper. Deleted files go to the Recycle Bin.

The bar's log is `%LOCALAPPDATA%\highdive\highdive-ui.log`.

## Troubleshooting

Start with `highdive doctor`.

| Problem | What to do |
|---|---|
| No bar | Start Highdive inside your desktop session. The bar needs X11 or XWayland. |
| "Screen and input access required" | Run `highdive setup screen`, or use Settings → Permissions → **Allow…**, and allow access with persistence. |
| GNOME extension missing or out of date | Open Settings → Permissions: the button there turns it on, or says **Log out…** when GNOME has to load it first. `highdive doctor --gnome-bridge` shows the same. After installing Highdive, log out and in once; later updates do not normally need it. Do not disable GNOME's version check. |
| No screen picture | Focus an ordinary window and try again. A window that keeps changing focus or cannot be captured gives no picture. |
| No reply from the model | In Settings, check the sign-in or key under **AI provider and key**, the **Model** and the daily limit under **Safety**. `highdive models` asks the provider for its model list. |
| Daily limit reached | Raise it or turn it off in Settings, under **Safety**, or wait for the next day (UTC). |
| Voice setup fails | Quit Highdive, start it from a terminal and read what it prints. `highdive listen` shows diagnostics and really listens. |
| Unclear what a task is doing | With Highdive running, `highdive ask "Describe the focused window without changing anything"` prints each tool call and result. They can contain private text. |
| Something went wrong and you want to report it | Turn on **Settings → Record problems**, do it again, then press **Open folder** and send the newest `debug-*.jsonl` file. It holds [no content](PRIVACY.md#debug-log). In a terminal: `highdive debug log on`, `path` and `off`. |
| A task is slow | `highdive timing` lists the steps of the latest request with times, without your text or screen contents. [Development](DEVELOPMENT.md) explains the entries. |

A provider that does not answer is retried and then the request ends. A retry does not repeat a desktop action; check the screen before asking again.

## Limits

- A task pauses after 8 turns with nothing new, or when the same actions have no effect 4 times; say "continue". It also pauses after 1000 steps.
- A result can be partial; the reply says what is left.
- Some apps expose little to accessibility, which makes them harder to operate. On Linux, **See buttons and text in apps** in Settings → Permissions must be on, as it is after a new install: browsers and many others share nothing without it. Restart apps that were open when it was turned on. Chrome and apps built on it, such as VS Code, also need to be started with `--force-renderer-accessibility`.
- What each desktop supports is in [Compatibility](COMPATIBILITY.md).
