# Design

## Context

Owner has a ChatGPT subscription and no Gemini Live access. Opensky (installed locally) already drives ChatGPT through `codex app-server` (JSON-RPC over stdio: `model/list`, threads with dynamic tools, `item/tool/call`), so the path is proven. Engines (research 2026-12-16): Gemini Live = only API with audio + video streaming, JPEG ≤1 fps, Arabic listed, 2-min A+V session cap; Skydive has no API; Claude Sonnet 5.5/Fable 5.2 top vendor OSWorld scores; OpenAI computer use is a screenshot loop. Opensky lessons: 0.3% pixel threshold caused constant "target changed"; 5 px pointer threshold and idle-monitor typing caused false takeovers.

## Goals / Non-Goals

**Goals:** engine trait, streamed tool calls, batches ≤8, verification, tolerant guard, spend cap.
**Non-Goals:** local VLM planning on CPU (too slow on the i7-2600); shell tool.

## Decisions

- **Engine trait** with two shapes: turn-based (screenshot + text in, tool calls out) and realtime (Gemini Live: audio + frames in, tool calls out).
- **Default = ChatGPT via `codex app-server`:** spawn the user's signed-in Codex CLI, keep one warm thread, register our desktop tools as dynamic tools, read-only sandbox, no shell tool. Text comes from local Moonshine, screenshots go with each turn. Alternatives: OpenAI API key (extra cost the owner doesn't have), Gemini Live (owner has no access; stays optional).
- **Speculative start for turn-based engines:** at voice onset ensure the Codex thread is warm and pre-encode the latest frame; send the request on the final transcript (provisional partials only for realtime engines).
- **Tools:** desktop actions (click/type/press/scroll/drag with normalised coordinates), instant-command tools (open_url, open_app, volume…), zoom (crop) for small targets. Resolution 1280x720 baseline, zoom on demand.
- **Speculative start (realtime engines):** VAD onset → open/resume the session and push the latest frame; stable partials (unchanged for 300 ms) → provisional text; final transcript → commit or cancel. Hides Gemini Live setup (~0.8 s per Opensky).
- **Task suite (30 tasks, EN + AR):** web (search, forms, mail draft), files, settings, media, messaging drafts; each with a scripted success check. Runs against every engine via `highdive bench --tasks`; results choose the default. This replaces trusting vendor OSWorld numbers.
- **Streamed execution:** parse tool-call arguments incrementally; execute each complete action; end each batch with a fresh frame.
- **Verification:** per-action expected-change check (frame diff in the target region + settle wait ≤100 ms); typing read-back via accessibility value when available, else OCR of the field region.
- **Guard:** takeover = user input not matching own-input ring buffer, or pointer moved >20 px from where the assistant put it; stale check uses region similarity with 25% tolerance plus window-identity check.
- **Irreversible-action detection:** classifier on action + target text (send, buy, pay, delete, publish, password fields) → confirmation card.
- **Spend:** per-provider price table, token/minute accounting, daily cap in config.

## Risks / Trade-offs

- [Gemini 1 fps frames can be stale] → burst a fresh frame before each action and after.
- [Gemini Live 2-min A+V cap] → session resumption; measure reconnect gap.
- [OCR read-back on CPU is slow] → only for typed fields, cropped region.
