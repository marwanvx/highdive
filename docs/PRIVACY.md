# What an engine receives

The microphone feeds local English speech recognition. Local reflexes such as “stop” need no model. When you enable sharing, an agent request can send the recognized or typed text, conversation history, tool results, filtered focused-window images, control labels, text read from the screen, and clipboard text if a read is authorized. A window search can return other running apps’ names. The current engines receive **no microphone audio**. Starting voice, sharing with a provider and authorizing a desktop action are separate decisions.

## Before sharing

Choose a destination in [Settings](WORKFLOW.md#start-with-a-controlled-task). Codex uses the local signed-in app server; the other routes use the selected provider or compatible endpoint. Model listings contact that destination and also need consent. The Settings UI clears prior consent when switching providers or changing the endpoint address. An explicit asset download (for example, a speech model) contacts its download host separately; desktop actions such as opening a URL can also make network requests.

Stopping sharing blocks new model sends once revocation is observed. It cannot retract a request already sent, undo a desktop action or delete provider logs. An already-sent keyed request can finish reporting usage after a stop. Frames are filtered, not guaranteed free of secrets: native X11 uses geometry, not GNOME’s accessibility-based password masks. Even on GNOME, missing accessibility information or sensitive text in ordinary controls can leave private content visible. Use a disposable window for your first task.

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

A live-microphone provider and a first-run consent wizard are [planned work](../openspec/ROADMAP.md), not existing privacy controls. For current behavior see the [engine and consent paths](../crates/agent/src/live.rs), [frame filtering](ARCHITECTURE.md#frames-for-models) and [clipboard approval policy](SAFETY.md).
