# Highdive

Highdive is a Linux desktop assistant. Type a request or speak it, and it can inspect the focused window and use the mouse and keyboard on your behalf. Highdive handles controls such as “scroll down” and “pause” locally after transcription. Other requests go to the provider you choose; nothing is sent until you choose one. The interface is English. Speech recognition, reading text on screen, spoken controls and spoken replies follow one `voice_language` setting (the system language by default); [voice languages](docs/COMPATIBILITY.md#voice-languages) lists what exists for each language and where it falls back to English. Ordinary text and filenames can contain any Unicode.

## Run the desktop app

From a Linux checkout, run `./run` to build and start the CLI and Qt bar. There is no published installer. Check the [desktop requirements](docs/COMPATIBILITY.md) and [build dependencies](docs/ARCHITECTURE.md#linux-voice-status-bar) first. Native X11 and GNOME Wayland have different requirements.

1. In Settings, choose a provider. Choosing it is the permission to send it your requests and a screenshot of the focused window; there is no second sharing switch. Codex uses a signed-in local Codex installation. OpenAI, Claude and Gemini use your API key. For an OpenAI-compatible endpoint, enter its base URL and an image- and tool-capable model ID; supply a key if the endpoint requires one.
2. For a key-based provider, check the daily spend cap ($5 on a new install). The UI shows dollars; the configuration stores cents. A model without a known price is metered at that provider's highest known price, so its cost is an estimate. An endpoint on this computer is not capped. The cap checks recorded spend, not pending charges.
3. Focus a disposable window, open the bar’s keyboard button and type “Describe this window without changing it.” Press Enter or click the arrow. Typing needs no voice model. The microphone stays off until you start it; see [voice setup](docs/ARCHITECTURE.md#voice-debugging) if you want hands-free or push-to-talk input.
4. For a first action, try “Type hello in this empty document and check the text. Leave it unsaved.” Expand the progress row if the model supplies a plan. Use the square Stop button or `highdive stop` to interrupt a task. Turn the microphone off separately to end listening.

![Example of an expanded task plan on the bar](docs/screenshots/bar/en/04-route.png)

## What to expect

- The agent can inspect, click, type, scroll, switch windows, open apps and files, read text and adjust media. Teach-me mode can point out a control instead of clicking it. A tool result describes what Highdive observed; it is not proof that the overall goal was achieved.
- By default, actions recognized as risky and clipboard reads ask for approval. Stop prevents further work; it cannot undo an action already taken. Ordinary mouse or keyboard input is not a reliable takeover mechanism. Risky actions are recognised from the control's structure and from word tables for 12 languages, and an unsupported language asks more instead of less. See [approval rules and their limits](docs/SAFETY.md).
- Speech recognition starts off. In **Settings → Voice**, choose a local Moonshine size or Whisper and press Download, or point Whisper at your own ggml file, or select **Deepgram Flux 1.5** for cloud push-to-talk. Choosing Flux and saving a Deepgram key in the system keyring sends your push-to-talk speech to Deepgram. A running microphone picks up the change; with push-to-talk, hold the configured shortcut to speak and release to submit.
- Deepgram can charge for audio independently of the agent spending cap, including spoken controls. Agent engines receive text, tool results and still images. Window results may include other app names. Read [what each service receives](docs/PRIVACY.md) before using private material.

[Task walkthrough and troubleshooting](docs/WORKFLOW.md) · [Architecture](docs/ARCHITECTURE.md) · [Release plan and outstanding work](openspec/ROADMAP.md)
