# Changelog

Highdive follows [Semantic Versioning](https://semver.org/). Before 1.0, a minor version may change settings or behavior.

## [Unreleased]

- Speech on your computer no longer uses Moonshine, which got most words wrong. If you used it, choose a speech model again in **Settings → Voice and microphone**; the files it downloaded stay where they are.
- Highdive uses the speech models other apps already downloaded (Handy, Buzz, Vibe and others), and suggests one to download if you have none: Parakeet by NVIDIA, or Whisper. A choice is tried on your computer before it is saved.
- Text no longer appears while you speak with a model on your computer; live captions now need Deepgram.
- Settings are easier to find your way in: **Model** is on the first page and opens the list, with **Change provider** at its end; **Keyboard shortcuts**, **Highdive's pointer**, **Reply text**, **Voice and microphone** and, on Linux, **Permissions** are rows of their own; the daily limit is under **Safety**.
- On GNOME, turning the extension off no longer leaves a timer behind or runs a call that was still on its way.
- A debug log for testers, off by default: **Record problems** in Settings, or `highdive debug log on`, writes what happened, never what was said, typed or on screen, to a small daily file you can send.
- With the microphone on, stopping to think no longer sends half a sentence: one that ends in "and", "to" or a comma waits up to 2.5 seconds for the rest, and Deepgram no longer ends a request at a pause shorter than the local engines allow.
- Highdive shows where it acts with an orange pointer of its own, which replaces the circle around a control. Your pointer stays as it is. On GNOME Wayland it needs the updated extension.
- Drawings on a scaled screen on X11 and Windows are now where they should be.
- The "Teach me" switch is gone. Ask to be shown how to do something and Highdive points it out; an old `teach_me` line in your settings file is ignored.
- Ask a question while a task runs: the answer appears at once and the task goes on.
- The conversation is no longer forgotten after a stop, a lost connection, a busy provider or a change of model (where the provider allows it), and lasts two hours of quiet instead of 15 minutes. When a new one has to start, Highdive says so.
- The model list says how many models it leaves out and why, no longer offers Gemini's live models, and a model that cannot work says to choose another.
- On Windows, a task held up by an administrator window, a permission prompt or the lock screen says so instead of looking stuck.
- Replies no longer go missing: an answer overtaken by your next message is shown first, an empty one is asked for again, one that was cut off or refused is shown, and a long one in any script reaches the bar.
- The bar is lower: 44 pixels instead of 52.
- The bar no longer stretches to fit what you wrote, and gives back room it no longer uses.
- A request can have up to 8000 characters: the text box grows to six lines, keeps line breaks (Shift+Enter) and says when it cuts.
- What Highdive tells you while a task runs stays on screen, and the bar says **Waiting for you** when only you can go on.
- Asking for Settings again brings a minimized window back.
- A moment of load, such as a game, no longer leaves the bar plain until restart.

## [0.2.2] - 2026-12-26

- Tasks finish sooner: an action and its closing answer now come in one reply of the AI model.
- On Linux, buttons and fields on a page with many links are found by name.
- Highdive is told which apps are open, and finds a window by the name people use for its app.
- The very first start opens with a short logo animation, then the setup guide.
- On Linux, Settings opens in the middle of the screen instead of where the desktop puts it.
- Highdive checks that a file it saved or an item it added is really there before it says so.
- When Codex does not answer, Highdive asks again after 30 seconds instead of 90.
- Highdive looks again before it says "done" when typed text may not have reached a text field.
- When several controls share a name, Highdive picks among them at once instead of waiting.
- On X11, the picture sent to the AI model is only the window, without the black area around it.
- Highdive is told which field you are in when you ask, so "write it here" needs no hunting.
- Highdive is told which text you have selected when you ask, so "translate this" or "shorten this" means the selection.
- The AI model is told your computer's date, time and UTC offset with each request, so "today" or "next Friday" mean what you mean.
- The AI model is told where your Documents and Downloads folders are, also when their names are translated or you moved them. Your account name is not sent.
- With more than one screen, the AI model is told their sizes and which one the window it sees is on.
- The AI model is told your operating system and desktop, so it need not guess their shortcuts and app names from the picture.
- On GNOME, an update no longer needs you to log out and in. **This one still does, once**, because the extension from 0.2.1 or older cannot replace itself.
- Drag the bar anywhere on the screen. It stays there after a restart, and near the bottom its text box, replies and questions open upward.
- **Check** under Settings → Pointer and shortcuts says when GNOME still runs an older extension and a log out is needed. Before, it said all was well.
- Waiting for something slow, such as a long installation, no longer counts as being stuck.
- No terminal needed for setup: a button turns on the GNOME extension, or opens the log out dialog when GNOME has to load it first, and **Sign in** opens Codex's sign-in in the browser.
- **See buttons and text in apps**, a new switch in the setup guide on GNOME and in Settings → Pointer and shortcuts on Linux: Firefox and other apps then tell Highdive their buttons, links and text. A new install turns it on; after an update from an older version, turn it on yourself.
- Reading a long page or list no longer jumps over parts of it, and a scroll that moves nothing says so instead of looking like a frozen page.

## [0.2.1] - 2026-12-26

- What you say or type while a task runs now joins that task, with Codex too. The end of a sentence after a short pause no longer starts a new request.
- Highdive takes the likeliest meaning of misheard words, keeps going until the request is done, and answers in a sentence or two.
- Your personal Codex instructions (`AGENTS.md`) no longer reach Highdive on Linux when Codex keeps its sign-in in a file, your Codex skills are no longer listed to it, and your Codex `notify` program no longer runs after its replies. Codex itself is unchanged.
- Several key presses in a row are faster.
- On GNOME, a window that is still opening no longer interrupts the task.
- On GNOME, Highdive types text in any language, whichever keyboard layout is active. Log out and in once after the update.
- GNOME no longer asks for Highdive's shortcuts at every start: it asks once for each, and Cancel is remembered until you choose another shortcut.
- Clicking a row of a list or sidebar opens it where a click does, such as a folder in the file manager. Before, it was only marked.
- The bar folds again when the pointer leaves it.
- Ask Highdive to highlight or circle something and it draws on the screen, also round a whole paragraph.
- A locked keyring now asks for its password when you click the microphone or start a task. Before, Highdive kept listening without a word when a key was in a keyring that your login does not open.
- When cloud speech recognition fails, the bar says so at your first pause.

## [0.2.0] - 2026-12-26

- **GPT-6.3 Astra hears you directly**: choose it under Voice, and your voice goes to the model that does the task, with no transcription step before it. It works with a ChatGPT plan that offers an audio model or with an OpenAI key. Models that take audio are marked **Audio**.
- The microphone button works on its own: click to talk, click again to stop. The talk key works beside it, always.
- Speech is no longer cut off at a short pause or after 20 seconds. Highdive waits longer when a sentence sounds unfinished.
- Better speech recognition on your computer: choosing it now starts with the most accurate model instead of the smallest, and Whisper uses up to four processor cores instead of one. **If you chose the small English model in 0.1.0, pick "Most accurate" under Settings → Voice → Speech model.**
- No daily spending limit unless you turn one on in Settings → AI. A file from 0.1.0 keeps its limit until you turn it off.
- Clearer sound for speech recognition, and Deepgram now works in every language Highdive knows.
- The bar has an **X** that closes Highdive, words on every button when you rest on it, and an icon in the system tray with a menu.
- Closing Highdive stops a running task.
- Windows: screen recordings and shared screens show the bar.
- Updates: Highdive finds and downloads a new version, and **Install** in Settings installs it and starts Highdive again.
- One `.deb` per processor type, for Ubuntu 24.04 and every later version.

## [0.1.0] - 2026-12-26

The first release.

- Carries out typed or spoken requests in any app, with the mouse, keyboard, accessibility controls and small sandboxed scripts for files.
- Works with a ChatGPT plan through Codex, API keys for several providers, or your own OpenAI- or Anthropic-compatible server.
- Asks before risky actions, hands password and payment fields back to you, and stops on Escape twice, the Stop button or a spoken "stop".
- Recognizes speech on your computer with Moonshine or Whisper, or in the cloud with Deepgram Flux, and can speak its replies.
- Offers custom instructions, a memory you control, a daily spending cap and a setup guide.
- Runs on X11 and GNOME Wayland, with a `.deb` for Ubuntu 24.04 and 26.04 on Intel, AMD and ARM.
- Includes an untested preview for Windows 10 and 11, as an installer.

[Unreleased]: https://github.com/marwanvx/highdive/compare/v0.2.2...HEAD
[0.2.2]: https://github.com/marwanvx/highdive/compare/v0.2.1...v0.2.2
[0.2.1]: https://github.com/marwanvx/highdive/compare/v0.2.0...v0.2.1
[0.2.0]: https://github.com/marwanvx/highdive/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/marwanvx/highdive/releases/tag/v0.1.0
