# Design

## Context

The agent is the brain; Highdive is its hands and eyes. Quality comes from the tools: fast, precise, verified and safe. Speech, reflexes and the UI feed it text and show what it does.

## Goals / Non-Goals

**Goals:** engine trait, tool catalogue with fixed schemas, streamed tool calls, batches ≤8, verification, shared execution policy, spend cap.
**Non-Goals:** local VLM planning on CPU (too slow on the i7-2600); shell tool; a hard-coded phrase table that decides meaning before the agent.

## Decisions

- **The agent decides.** Every final request except a reflex (stop, pause and a few offline controls, see reflexes) goes to the agent. New capability means a new tool with a schema and a policy entry, never a new phrase.
- **Plan access, two routes.** (1) Default when present: drive the user's own installed, signed-in Codex through `codex app-server` (OpenAI's documented integration point; the same route Opensky uses): Highdive never reads or copies credentials, starts threads with shell, MCP, file-write and web tools disabled and only Highdive's tools registered, and asks before first use. (2) Later, for users without Codex: the [official open-source Sign in with ChatGPT flow](https://developers.openai.com/siwc/token-sharing-open-source) with Highdive's own client ID, a stable per-host `ext_agent_host_id`, explicit plan consent and Responses with image input and custom tools. Neither route pools subscriptions or runs background tasks without consent.
- **BYOK.** Separate credentials and endpoints for OpenAI API, Claude, Gemini and OpenAI-compatible services. No silent provider fallback. Use ephemeral per-task context and disable provider storage where supported. Show [retention terms](../../../docs/PRIVACY.md) before enabling each provider.
- **Routing.** Prepare locally during speech. Only a complete request can start sharing, after the provider is shown and the user consents. Show the provider and sharing indicator before first transmission through session end. Apply focused-window filtering to frames, crops, element metadata, clipboard text and read text. Stop on focus or consent loss. Post-beta realtime adapters including Gemini Live obey the same boundary and require separate audio consent.
- **Tool catalogue.** Every tool goes through the one action-safety executor; screen, element and clipboard content is untrusted data. Coordinates are normalised to the focused-window frame (1280x720 baseline, zoom on demand); an element id from the current map replaces coordinates wherever one exists.

| Group | Tools | Notes |
|---|---|---|
| See | `screenshot` (focused-window frame, optional zoom), `zoom` (crop of a region), `elements` (named elements with role and position) | Frame at most 100 ms old, filtered, own overlay excluded. `elements` comes from screen-understanding |
| Pointer | `move`, `click` (left, right, double; by element id or point), `drag` | Element id preferred; stale ids are rejected |
| Keyboard | `type_text`, `press_keys` (chords) | Sensitive text never goes through the clipboard; credentials and payments are handed back |
| Scroll | `scroll` (direction, amount, optional target) | Focused window by default |
| Open | `open_app`, `open_url`, `open_file`, `open_folder` | Apps from installed desktop entries; `xdg-open` for the rest; a site name with no app opens as a website; no shell |
| Windows | `switch_window` (by app or title) | Geometry from the Shell extension, KWin or X11 |
| Clipboard | `clipboard_read`, `clipboard_write` | Read shares content with the engine, so it needs the user's request or confirmation, refuses entries marked sensitive by password managers and never persists. Write is text only and restores the previous owner when it is still ours |
| Sound | `volume` (up, down, mute, set), `media` (play/pause, next, previous) | PipeWire/wpctl and MPRIS |
| Wait | `wait_for_change` (region, timeout) | Replaces fixed sleeps |
| Read | `read_text` (element or region) | Accessibility value first, OCR of the cropped region as fallback |
| Dialogue | `ask_user`, `done` | `ask_user` for ambiguity or confirmation, `done` with a short result and success flag |

- **Task suite (30 tasks, EN + AR):** web (search, forms, mail draft), files, settings, media, messaging drafts; each with a scripted success check. Runs against every engine via `highdive bench --tasks`; results rank engines. This replaces trusting vendor OSWorld numbers.
- **Streamed execution:** parse tool-call arguments incrementally; submit each complete call to action-safety; end each batch with a fresh frame.
- **Verification:** per-action expected-change check (frame diff in the target region + settle wait ≤100 ms); typing read-back through `read_text`.
- **Authorization.** Check each step independently. Drop remaining calls on pause, target change or verification failure.
- **Spend:** per-provider price table, token/minute accounting, daily cap in config.
- **Later, opt-in:** reuse of successful tool sequences as a speed-up (see skill-memory).

## Risks / Trade-offs

- Realtime reconnects require fresh scope and consent checks.
- [Every request pays a model round trip on a slow link] → warm thread, streamed calls, direct-API tools instead of clicking, reflexes for stop and a few controls.
- [OCR read-back on CPU is slow] → only for typed fields, cropped region.
