# Who receives what

**Choosing a provider is the consent** to send it your requests. Choosing Deepgram Flux and saving a key is the consent to send Deepgram your speech. Choosing under Voice that your AI model hears you directly is the consent to send your provider what you say. A new install has none of these, so no request, screenshot or speech is sent.

Speech recognition with a model on this computer and matching the spoken controls (stop, cancel, pause, yes and no) happen on your computer. Speech recognition is off on a new install.

While **Settings → Voice and microphone** is open, Highdive looks for speech models that other apps already downloaded: in the model folders of Highdive, Handy, Buzz, Vibe, OpenWhispr, Whispering, Voxtype, Vocalinux, hyprwhspr, Speech Note and the Hugging Face cache, in your Downloads folder and, on Linux, in system whisper.cpp packages. It lists those folders one level deep and reads the header of model files. Nothing is copied, moved or sent.

## Your provider

Choose it in **Settings → AI provider and key**. The ChatGPT plan goes through the signed-in Codex program on your computer the Claude plan through the signed-in Claude Code and the Google plan through the signed-in Antigravity CLI; the others go to the chosen provider's API or your own server. A saved key goes only to the provider or server it was [saved for](CONFIGURATION.md#providers), and redirects are not followed. A request can contain:

- what you typed or said, as text, and the conversation so far;
- your computer's local date, time and UTC offset;
- the name and version of your operating system and the name of your desktop (no computer name, user name or hardware);
- with more than one screen, their number and sizes and which one holds the pictured window;
- where your Documents and Downloads folders are, with your home folder written as `~` (a folder whose path holds your account name elsewhere is left out);
- images of the focused window (or the [whole monitor](#what-the-images-hide)), control labels and text read from the screen;
- the kind and name of the field you are in when you ask, never for a hidden password field;
- the text you have selected there when you ask, at most 1,000 characters, never from a hidden password field;
- tool results, and the model's notes of facts it found;
- the names of installed and running apps (not the titles of other windows);
- clipboard text, if a read is allowed;
- your custom instructions, and the saved memories while memory is on;
- what a [script](SAFETY.md#scripts) reads from your files, such as file names and contents.

Your desktop's screen-sharing sign can stay on between tasks. Pictures go to the provider only during a task or a live talk. The provider receives **no microphone audio**, unless you choose [to speak to it directly](#speaking-to-the-ai-model-directly) or use a [live model](#live-models).

Listing models also contacts the provider. With an API-key provider, so does opening the bar's text box or pressing the talk key after a first request: this opens a connection with a request that has no key and no content. With ChatGPT through Codex, doing either before the first request starts Codex, which checks your sign-in and lists the models with OpenAI. The Claude plan does the same with Claude Code and Anthropic, and the Google plan with Antigravity and Google. Nothing you typed or said, no picture of your screen and none of your instructions or memories goes with it.

## Speaking to the AI model directly

With "GPT-6.3 Astra hears you directly" under Voice, your recording is the request: each held talk key, or each turn with the microphone on, goes to your AI provider with the same data as a typed request, and nothing is transcribed first. Sending starts only after speech is detected on your computer, and the recording includes a short lead-in, pauses and background voices. It is at most five minutes long.

It stays in memory and is never written to disk, but the provider receives it again with each later step and request of the same conversation; the oldest recordings drop out before the total would exceed the provider's limit. Your daily limit counts a recording only as far as the provider reports what it used.

## Deepgram Flux (cloud speech)

Flux needs three things: you select it, you save a Deepgram key, and you hold the talk key or turn the microphone on. Holding the key connects to Deepgram, without audio. Once speech is detected on your computer, the audio of that hold or turn is streamed to Deepgram, including a short lead-in, pauses, background voices and spoken controls. Deepgram processes the audio and transcript, keeps usage metadata and can charge even when nothing is then done. Your daily limit does not cover it. Every stream opts out of [Deepgram's Model Improvement Program](https://developers.deepgram.com/trust-security/your-data). With the audio go the language and up to 50 words to listen for: command phrases and names of installed apps.

To end an active stream, turn the microphone off. To remove the saved key, use **Remove key** under Flux before switching to another speech model.

## Live models

This applies only if you pick a live model under **Model**. While you talk to it (from the mic button until the talk ends), everything the microphone hears is streamed to Google, OpenAI or ModelBest, the maker of the chosen live model, including other people and sounds nearby. The model's page in Settings says what it gets; picking a live model turns **Let it see your screen** on, and nothing is sent before you talk or type. No other provider gets anything.

With **Let it see your screen** on:

- a picture of the focused window goes too, about once a second, masked as [below](#what-the-images-hide);
- Gemini Live and Gemini 4 Live also get a full-size one when you start to speak, with each request you type, after each step they take and when they ask to look;
- a Google model also gets the names of the open apps, not their window titles, and, with a request you type and after each step, the names of the buttons and other controls in the window (after a step, only those not sent before);
- GPT-Live gets the screen as video over a WebRTC connection, which also carries the sound; setting it up tells OpenAI this computer's address on its local network.

With the switch off, a Google model still gets a picture when it asks to look, and GPT-Live gets none.

What a live model reads to do its work (files, text on the screen, an approved clipboard read) goes to its maker, and so do your custom instructions and, if they are on, your memories. Requests typed for GPT-Live or Gemini Live Duplex, and all work GPT-Live hands on, go to the usual model of the same maker as a typed task does, with pictures of the window.

If a lost connection cannot be joined again, or you start another talk within 30 minutes, the new session is sent the last part of the talk as text. Highdive writes no audio to disk; the words of the talk are in the [saved chat](#saved-chats). It asks Google, for Gemini Live and Duplex, and OpenAI not to store the session. The service of Gemini 4 Live has no such switch and holds the session so that a dropped connection can resume. What each maker keeps is set by its own terms; on its free plan, Google may use what you send to improve its products. The connection check sends no audio.

## What the images hide

A picture shows the focused window, with the menus and drop-downs its app opened. Everything else is blacked out. When the desktop, the taskbar or a panel has the focus (on GNOME also when no window has it), the picture is the whole monitor, so every window on it is seen; Highdive's own windows are still blacked out, and password fields are looked for only in the focused one. This is filtering, not a guarantee:

- On GNOME, password fields and notifications are masked where accessibility reports them, as far as a search of at most half a second finds them. **If that search fails or takes longer, or the app exposes no accessibility information or its window cannot be matched, the screenshot still goes to the provider, with only the masks found by then.** After a failed or slow search the next tool result says it did not finish. A password field, or a notification only accessibility reports, that appears or moves between the scan and the picture is not masked.
- On native X11 **password fields are not masked**: a hidden one still shows dots.
- On Windows, password fields that the app reports are masked, as far as a search of at most half a second (one second if UI Automation hangs) finds them. **If that search fails or takes longer, the screenshot still goes to the provider without these masks**, and the next tool result says the search did not finish. A field in an app that does not report it is not masked, nor one on a very long web page that has only just opened, until the browser reports it. Windows of other programs that cover the focused one are blacked out, but what a click-through overlay draws is in the picture, and notifications have not been checked.
- A password field normally shows dots. One that is showing its password is not marked as hidden by every app, and is then in the picture.
- Private text in ordinary fields and documents is visible.

The setting **See buttons and text in apps** makes more apps share the names of their controls and their text, and report their password fields. It turns on your desktop's accessibility support, which other programs of your account can use too. A new install on Linux turns it on; the switch in Settings turns it off.

## Stopping and switching

Changing the provider or endpoint stops a running task before anything more is sent to the old one. Changing only the model does not stop it; the new model applies from the next request. Replacing or removing a key does not stop a running task either: press Stop first. Stop cannot retract a request already sent or delete the provider's logs.

## Other network use

An installed Highdive asks GitHub once a day whether there is a new release and downloads it, unless **Settings → Update automatically** is off; the request says nothing about you beyond your IP address. Downloading a speech model, voice, a speech program or [GPT-Live's video library](USING.md#live-models) (from `ciscobinary.openh264.org`) contacts its host. So can actions such as opening a URL.

## Retention

Each service has its own terms. Check them for your account before sharing.

| Destination | What to check |
|---|---|
| ChatGPT plan via Codex | Your ChatGPT account and workspace data controls. |
| Claude plan via Claude Code | The [privacy settings](https://code.claude.com/docs/en/data-usage) of your Claude account. |
| Google plan via Antigravity | The [terms](https://antigravity.google/terms) and your Antigravity settings, which say whether Google may use what you send. Highdive switches off the program's own telemetry. |
| [OpenAI API](https://developers.openai.com/api/docs/guides/your-data) | Highdive sets `store=false` on each request. That does not govern all provider logs; check your project's data controls. |
| [Claude API](https://privacy.claude.com/en/articles/7996866-how-long-do-you-store-my-organization-s-data) | The API retention terms and any agreement for your organization. |
| [Gemini API](https://ai.google.dev/gemini-api/terms) | The data-use terms for your account tier and region. |
| [Google Cloud](https://cloud.google.com/terms/service-terms) | Your Google Cloud agreement. Google chooses the region that serves a request. |
| [OpenRouter](https://openrouter.ai/docs/guides/privacy/data-collection) | Your logging settings, and the policy of the company that hosts the chosen model. |
| [Vercel AI Gateway](https://vercel.com/docs/ai-gateway/capabilities/zdr) | The policy of the model's host. Zero data retention has [conditions](https://vercel.com/docs/ai-gateway/capabilities/zdr). |
| [DeepSeek](https://cdn.deepseek.com/policies/en-US/deepseek-privacy-policy.html) | Data is stored in China and may be used for training unless you opt out. |
| [OpenCode Go and Zen](https://opencode.ai/docs/console/models/) | Retention and training differ by model, and some models train on what you send. |
| [Databricks](https://docs.databricks.com/aws/en/machine-learning/foundation-model-apis/supported-models) | Your company's agreement and workspace settings, and the policy of the model's host. |
| Any other listed provider | Its own terms, and the policy of the model's host where it passes requests on. Highdive has not reviewed them. |
| OpenAI-compatible endpoint or Anthropic-compatible server of your own | The operator's retention policy. "Compatible" describes a protocol, not a privacy policy. |

## Saved chats

Highdive saves every chat on your computer, so that when something goes wrong you can see what was asked, what the AI said and what it did. It does this until you switch off **Settings → Save chats** (`save_chats` in the config file).

**Where:** `~/.local/state/highdive/chats/` (`%LOCALAPPDATA%\highdive\chats\` on Windows), one plain text file a conversation, one JSON object a line. The files are **not encrypted**. On Linux your user account alone can read them; on Windows they are protected as the rest of your app data is. Highdive sends them nowhere. They take at most 50 MB: the oldest are deleted to make room.

**What is in them:**

- your requests and corrections, typed, or as text where speech was turned into text;
- what the AI wrote or said, including what a live model says between steps;
- each thing it did with its details, and the result, which can quote your screen, files and apps;
- the size of each picture sent to the AI and the names of the controls sent with it, never the picture;
- questions Highdive asked you and your yes or no, and how each task ended;
- the provider, the model and its thinking level, Highdive's version, your kind of system and the time.

**Never:** pictures, sound, API keys, clipboard text read or copied by Highdive, or your custom instructions and the list of memories sent with a conversation. When your AI model hears you directly, the file only says that you spoke.

**Passwords:** what Highdive types into a box your system marks as a password box is written as `[hidden]`. So is what it types where it cannot tell what the box is, and text with a Tab in it. This does not catch everything:

- **A password you write or say in a request yourself is in the file.**
- So is one typed into a box that is not marked as hidden, such as one in an app without accessibility support or a password prompt in a terminal that reports itself as an ordinary terminal.
- So is one the AI reads on the screen or in a file, or writes in its own words or code before typing it.

**Who else can read them:** any program running as you. The AI can too if a task reads them: a [script](SAFETY.md#scripts) asks you first, as for any hidden folder, unless approvals are off, and what it reads goes to your AI company. No script can change or delete them.

**Delete them:** **Settings → Delete all chats**, or delete the files in the folder. Switching off **Save chats** stops the writing at once and keeps what is there. Uninstalling on Windows removes them if you say yes to removing your settings.

## Debug log

Off unless you turn on **Settings → Record problems** (`debug_log` in the config file, or `highdive debug log on`). Highdive then writes one file a day, `debug-YYYY-MM-DD.jsonl`, to `~/.local/state/highdive/` (`%LOCALAPPDATA%\highdive\` on Windows). Your user account alone can read it, a day's file stops at 5 MB, and files older than a week are removed when a new one starts. Highdive sends it nowhere.

It holds:

- the time, the Highdive version, system and processor type;
- when Highdive started and ended normally, and when its bar was shown, hidden, minimized or closed by you;
- where in its own code it failed, or the code Windows gave when it crashed;
- the provider and model ID, when tasks and their steps started and ended and how long they took, and token counts;
- the kind of each action (click, type, open) and whether it worked, and errors as a category and status code;
- that you were asked something and what you answered (yes or no);
- the steps of a live conversation and, when one fails, the company's error code, the status or close code and the kind of message sent last;
- why a picture of the screen could not be taken, that an opened app did not take focus, and whether the conversation was kept;
- the names of settings you changed;
- when a voice turn started, how long it was and why it ended.

Reasons and errors are fixed words, never the message.

It never holds what you said or typed, replies, screen content, window titles, control names, file names or paths, addresses, clipboard text, pictures, audio or keys. A model ID that looks like a path, address or key is written as `other`.

To delete it, turn it off and delete the `debug-*.jsonl` files. Turning it off alone keeps them.

## What stays on your computer

- Custom instructions are plain text in the config file. Memories are in `memory.json` in the state folder, readable by your user account alone. **Neither is encrypted.** Turning memory off keeps the file but stops sending it; delete memories in **Settings → Memory** or with `highdive memory clear`. What a provider already received stays under its retention terms.
- API keys saved in Settings are in the system keyring (Secret Service; Credential Manager on Windows), never in the config file.
- Screen images and audio are not written to disk, with one exception. Antigravity keeps what it is sent, pictures too, in a folder Highdive makes for each conversation and deletes after it. On Linux that folder is in memory. **On Windows it is on your disk**, in `%LOCALAPPDATA%\highdive`; if Highdive is killed, it goes at the next start.
- Words are written to disk only as [saved chats](#saved-chats). The spending record holds daily cost and counts, and `highdive timing` lists steps and times, not what you asked.
- `highdive ask` prints what a task reads from your screen or files in your terminal, and `HIGHDIVE_BENCH_TRACE` can save screenshots to a folder. Treat both outputs as sensitive.

The other settings and files are listed in [Configuration](CONFIGURATION.md).
