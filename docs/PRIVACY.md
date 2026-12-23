# What an engine receives

Speech recognition starts off on new installs. Saved choices, including Medium written by previous versions, are preserved. Moonshine and Whisper transcribe locally.

Highdive has no sharing switch. **Choosing a provider is the consent** to send it requests, and choosing Deepgram Flux with a saved key is the consent to send it speech. A new install has no provider, so nothing is sent. An older settings file that had not agreed to sharing reads as having no provider (or no speech model for Flux).

**Cloud speech** requires selecting Deepgram Flux, saving a Deepgram key in the desktop keyring and starting push-to-talk. After local speech detection, Highdive streams audio from the hold to Deepgram, including a short lead-in, pauses, background voices and spoken controls. Deepgram can charge even when no agent request follows. The agent spending cap does not cover speech. Highdive opts out of [Deepgram’s Model Improvement Program](https://developers.deepgram.com/trust-security/your-data) for each stream. Deepgram processes the audio and transcript and keeps usage metadata. Check your Deepgram account for usage and charges. WAV replay cannot use Flux.

Turn the microphone off to end an active stream. New holds read the key again. To switch, choose Off or a local model; a running microphone restarts itself. To delete the saved key, use Remove key under Flux before switching.

**The agent provider** is a separate choice. An agent request can send the recognized or typed text, conversation history, tool results, filtered focused-window images, control labels, text read from the screen, the model's own notes of facts it found (memory only, kept with the conversation), clipboard text if a read is authorized, and whatever a `script` prints (which can be names or contents of your files, see [scripts](SAFETY.md#scripts)). A window search can return other running apps’ names. The agent engines receive **no microphone audio**. Starting voice, choosing a provider and authorizing a desktop action are separate decisions.

## Before sharing

Choose a destination in [Settings](WORKFLOW.md#start-with-a-controlled-task). Codex uses the local signed-in app server; the other routes use the selected provider or compatible endpoint. Model listings contact that destination too. Switching providers clears the saved model. A download you click (a speech model, the whisper.cpp program) contacts its download host separately; desktop actions such as opening a URL can also make network requests.

Changing the provider, model or endpoint stops a running task before anything more is sent to the old one. It cannot retract a request already sent, undo a desktop action or delete provider logs. An already-sent keyed request can finish reporting usage after a stop. Frames are filtered, not guaranteed free of secrets: native X11 uses geometry, not GNOME’s accessibility-based password masks. Even on GNOME, missing accessibility information or sensitive text in ordinary controls can leave private content visible. Use a disposable window for your first task.

The menus and drop-downs the focused application opened are part of its picture, matched by process ID; another application's pop-ups are blacked out.

## Retention

Highdive does not define a universal retention period for another service. Check the terms for **your** destination and account before sharing.

| Destination | What to check |
|---|---|
| [ChatGPT plan](https://developers.openai.com/siwc/token-sharing-open-source) via Codex | Check your account and workspace data controls. |
| [OpenAI API](https://developers.openai.com/api/docs/guides/your-data) | Highdive sets `store=false` in the Responses API request. This does not govern all provider logs; check your project's data controls. |
| [Claude API](https://privacy.claude.com/en/articles/7996866-how-long-do-you-store-my-organization-s-data) | Check the API retention terms and any agreement for your organization. |
| [Gemini API](https://ai.google.dev/gemini-api/terms) | Check the data-use terms for your account tier and region. |
| OpenAI-compatible endpoint | Check the operator's retention policy. “Compatible” describes a protocol, not a privacy policy. |

Warm tasks can retain conversation context. The spending ledger holds daily totals; the timing view uses event names rather than prompts. The terminal `ask` client can show raw tool results, and opt-in benchmark traces can write screenshots to disk. Treat those outputs as sensitive. API keys saved in Settings go to the system Secret Service, not the config file.

A live-microphone provider and a first-run wizard are [planned work](../openspec/ROADMAP.md), not existing privacy controls. For current behavior see the [engine selection paths](../crates/agent/src/live.rs), [frame filtering](ARCHITECTURE.md#frames-for-models) and [clipboard approval policy](SAFETY.md).
