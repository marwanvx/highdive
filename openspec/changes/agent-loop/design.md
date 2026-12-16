# Design

## Context

Local speech and built-ins work without an account. The wizard recommends ChatGPT only as an optional planner.

## Goals / Non-Goals

**Goals:** engine trait, streamed tool calls, batches ≤8, verification, shared execution policy, spend cap.
**Non-Goals:** local VLM planning on CPU (too slow on the i7-2600); shell tool.

## Decisions

- **Plan access.** Use the [official open-source flow](https://developers.openai.com/siwc/token-sharing-open-source) with Highdive’s own client ID. Persist a stable opaque per-host `ext_agent_host_id` before first sign-in. Obtain explicit plan consent, keep tokens separate in the OS secret store and revoke access on sign-out. Use Responses directly with image input and custom tools. Never read the Codex CLI login, inherit shell/MCP tools, pool subscriptions or run background tasks without separate consent. Keep plan integration free and user-controlled.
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
