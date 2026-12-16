# Design

## Context

Local speech and built-ins work without an account. The wizard recommends ChatGPT only as an optional planner.

## Goals / Non-Goals

**Goals:** engine trait, streamed tool calls, batches ≤8, verification, shared execution policy, spend cap.
**Non-Goals:** local VLM planning on CPU (too slow on the i7-2600); shell tool.

## Decisions

- **Plan access, two routes.** (1) Default when present: drive the user's own installed, signed-in Codex through `codex app-server` (OpenAI's documented integration point; the same route Opensky uses): Highdive never reads or copies credentials, starts threads with shell, MCP, file-write and web tools disabled and only Highdive's desktop tools registered, and asks before first use. (2) Later, for users without Codex: the [official open-source Sign in with ChatGPT flow](https://developers.openai.com/siwc/token-sharing-open-source) with Highdive's own client ID, a stable per-host `ext_agent_host_id`, explicit plan consent and Responses with image input and custom tools. Neither route pools subscriptions or runs background tasks without consent.
- **BYOK.** Separate credentials and endpoints for OpenAI API, Claude, Gemini and OpenAI-compatible services. No silent provider fallback. Use ephemeral per-task context and disable provider storage where supported. Show [retention terms](../../../docs/PRIVACY.md) before enabling each provider.
- **Routing.** Prepare locally during speech. Only a complete request routed to an enabled planner can start sharing. Show the provider and sharing indicator before first transmission through session end. Apply focused-window filtering to frames, crops and element metadata. Stop on focus or consent loss. Post-beta realtime adapters including Gemini Live obey the same boundary and require separate audio consent.
- **Tools:** desktop actions (click/type/press/scroll/drag with normalised coordinates), instant-command tools (open_url, open_app, volume…), zoom (crop) for small targets. Resolution 1280x720 baseline, zoom on demand.
- **Task suite (30 tasks, EN + AR):** web (search, forms, mail draft), files, settings, media, messaging drafts; each with a scripted success check. Runs against every engine via `highdive bench --tasks`; results rank optional models. This replaces trusting vendor OSWorld numbers.
- **Streamed execution:** parse tool-call arguments incrementally; submit each complete action to action-safety; end each batch with a fresh frame.
- **Verification:** per-action expected-change check (frame diff in the target region + settle wait ≤100 ms); typing read-back via accessibility value when available, else OCR of the field region.
- **Authorization.** Check each step independently. Drop remaining calls on pause, target change or verification failure.
- **Spend:** per-provider price table, token/minute accounting, daily cap in config.

## Risks / Trade-offs

- Realtime reconnects require fresh scope and consent checks.
- [OCR read-back on CPU is slow] → only for typed fields, cropped region.
