# What an engine receives

The microphone feeds local English speech recognition. Local reflexes such as “stop” need no model. When you enable sharing, an agent request can send the recognized or typed text, conversation history, tool results, filtered focused-window images, control labels, text read from the screen, and clipboard text if a read is authorized. A window search can return other running apps’ names. The current engines receive **no microphone audio**. Starting voice, sharing with a provider and authorizing a desktop action are separate decisions.

## Before sharing

Choose a destination in [Settings](WORKFLOW.md#start-with-a-controlled-task). Codex uses the local signed-in app server; the other routes use the selected provider or compatible endpoint. Model listings contact that destination and also need consent. The Settings UI clears prior consent when switching providers or changing the endpoint address. An explicit asset download (for example, a speech model) contacts its download host separately; desktop actions such as opening a URL can also make network requests.

Stopping sharing blocks new model sends once revocation is observed. It cannot retract a request already sent, undo a desktop action or delete provider logs. An already-sent keyed request can finish reporting usage after a stop. Frames are filtered, not guaranteed free of secrets: native X11 uses geometry, not GNOME’s accessibility-based password masks. Even on GNOME, missing accessibility information or sensitive text in ordinary controls can leave private content visible. Use a disposable window for your first task.

## Retention

Highdive does not define a universal retention period for another service. Check the terms for **your** destination and account: [Codex using a ChatGPT plan](https://developers.openai.com/siwc/token-sharing-open-source), [OpenAI API data controls](https://developers.openai.com/api/docs/guides/your-data), [Claude API retention](https://privacy.claude.com/en/articles/7996866-how-long-do-you-store-my-organization-s-data) or [Gemini API terms](https://ai.google.dev/gemini-api/terms). For a compatible endpoint, check with its operator; “compatible” describes a protocol, not a privacy policy. The OpenAI adapter requests `store: false`; this is not a promise about all provider logs.

Warm tasks can retain conversation context. The spending ledger holds daily totals; the timing view uses event names rather than prompts. The terminal `ask` client can show raw tool results, and opt-in benchmark traces can write screenshots to disk. Treat those outputs as sensitive. API keys saved in Settings go to the system Secret Service, not the config file.

A live-microphone provider and a first-run consent wizard are [planned work](../openspec/ROADMAP.md), not existing privacy controls. For current behavior see the [engine and consent paths](../crates/agent/src/live.rs), [frame filtering](ARCHITECTURE.md#frames-for-models) and [clipboard approval policy](SAFETY.md).
