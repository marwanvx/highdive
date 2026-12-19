
# highdive

highdive is an AI agent with powerful, safe tools to control your computer. Say what you want in English or Arabic (hands-free or push-to-talk, local speech-to-text) and the agent looks at the focused window and does it with the real mouse and keyboard: click, type, scroll, open apps, URLs, files and folders, switch windows, read text, set volume. The model is the brain for every request; highdive supplies the tools and runs each action through one safety policy with verification and explicit Stop controls.

## Run the desktop app

Highdive is in early development. There is no published installer or release package yet. From this checkout on Linux, run `./run` to build and start the CLI and Qt bar together. See [desktop compatibility](docs/COMPATIBILITY.md), [build dependencies](docs/ARCHITECTURE.md#linux-voice-status-bar), and the [workflow guide](docs/WORKFLOW.md).

1. Choose an engine in Settings. For Codex, use a signed-in local Codex installation. For a compatible endpoint, enter its base URL and a model ID with image and tool support. Use the key field if your provider requires a key.
2. Review Sharing for that destination. Until you opt in, model requests and model listings are disabled. The API routes also require a positive daily spending cap, even for a local endpoint. The UI shows dollars. The config stores cents.
3. Close Settings. Focus a non-sensitive test window, click the bar and type “What is in this window? Don't take any action.” Press Enter or click the arrow. Use the microphone button for local recognition once the voice dependencies and model are installed.
4. For a first action, try “In this empty document, type hello and check the text. Leave it unsaved.” Open the progress row to inspect a plan when the model provides one. Click the square to stop a task. Toggle the microphone off separately to end listening.

![A task with its plan expanded](docs/screenshots/bar/en/04-route.png)

## Capabilities

- Engine: your own Codex through its app-server (shell, MCP and file-write disabled), or your own key for OpenAI, Claude, Gemini or an OpenAI-compatible endpoint, with a daily spend cap. The pointer can move slowly enough to follow or jump directly to a control.
- Show, don't click: the agent can circle, point at and label things on an overlay that is never in the model's frames, and teach-me mode shows where to click instead of acting. Replies appear as subtitles you can restyle by asking, and the bar has a text box (type or talk, switch anytime) and a stop button.
- Live mode (later): your own OpenAI Realtime or Gemini Live key lets the agent start working while you are still speaking.
- Sharing covers the request, model conversation, tool results and focused-window images. Window lists can include other app names. Review [the limits](docs/WORKFLOW.md#limits) before using personal data.
- Stop, cancel and pause run locally without a model. Use the square Stop button or `highdive stop`; double Escape and the start shortcut depend on the desktop and setup. Ordinary mouse and keyboard activity is not a reliable way to stop a task. Sending or deleting can pause for your review under the default approval policy. Local controls such as spoken scrolling also need the appropriate desktop permissions.
- The current voice path transcribes speech on the device. Resulting agent requests use the configured provider and can incur charges.

Rust core, Qt Quick UI, Linux first. Plan: [openspec/ROADMAP.md](openspec/ROADMAP.md).
