# Agent planning and execution design

## Context

Local speech recognition produces a final English request. Local reflexes handle immediate controls even without an engine. The agent handles other final requests, or the UI tells the user that no engine is enabled. Reply copy is English; quoted user text, names and paths retain their original Unicode.

## Goals / Non-Goals

Translate requests into bounded, verifiable actions with a fixed tool catalogue. Keep authorization, cancellation and spend admission outside the model. A general shell, local CPU vision-language planner, and a growing command phrase table are not goals.

## Decisions

### Engine, consent and data

- **Codex:** drive the user's installed, signed-in app-server when the user chooses it. Codex manages its credentials; register Highdive's catalogue rather than native shell, web, MCP or file-write tools. Reuse the restricted thread only while valid. Standalone Sign in with ChatGPT is a different route, not implemented; it needs a client ID, per-host identity and independent authorization.
- **Key-based:** OpenAI API, Claude, Gemini and OpenAI-compatible endpoints use the selected provider, model, key and destination. No silent fallback. Mock request/response fixtures cover streaming, usage and filtered provider payload shapes. Their success does not imply live credentials or provider retention guarantees. See [provider disclosures](../../../docs/PRIVACY.md).
- **Turn-based sharing:** don't submit a partial utterance or local reflex. Start a remote round only for a final request to the chosen provider; recheck that the provider, model and endpoint are unchanged. The design requires an indicator throughout remote work, focused-window filtering for frames/crops/text/metadata and a fail-closed stop when the provider changes. The fixtures prove parts, not the whole lifecycle; see [tasks 1.4 and 1.4a](tasks.md).
- **After beta:** OpenAI Realtime and Gemini Live require separate audio consent, a visible indicator from first transmission, fresh scope/consent on reconnect, local stop and audio billing. Turn-based streaming does not provide this mode.

### Tool contract

`crates/agent/src/tools.rs` is the catalogue. Reject unknown names and calls that do not match the schema. Screens, tool results and clipboard text are data, not instructions. Desktop and direct-API effects require the executor; reporting a plan or ending a turn does not authorize an effect.

| Group | Tools | Contract |
|---|---|---|
| Observe | `screenshot`, `zoom`, `elements`, `read_text` | Use the latest focused-window image's pixel coordinates or a current element ID. Zoom crops the last image. Read accessibility values first, then optional English OCR of the cropped field. |
| Input | `move`, `click`, `drag`, `type_text`, `press_keys`, `scroll` | Click supports left, right and double. Recheck targets. Hand back credential/payment input, never send sensitive text through the clipboard. |
| Open | `open_app`, `open_url`, `open_file`, `open_folder` | Resolve installed entries for app requests and explicit addresses for URL requests; classify the resolved target, reject prohibited addresses and never invoke a shell. |
| Windows | `list_windows`, `focus_window`, `switch_window` | Listing gives bounded app labels and opaque handles valid for this request and latest listing. Exact focus rechecks the selected candidate and verifies focus; legacy switch accepts app/title. |
| Clipboard | `clipboard_read`, `clipboard_write` | Reads require default approval or a full-access announcement; refuse entries advertised as sensitive. Explicit plain-text writes replace clipboard content; sensitive writes are forbidden. Do not persist clipboard contents. |
| System | `volume`, `media` | Use PipeWire/wpctl and MPRIS rather than simulating an app UI. |
| Wait | `wait_for_change` | Compare unmarked pixels, return a stamped frame on change and no image when idle. Deduplication and timestamps for ordinary screenshots/results remain a separate target. |
| Display | `annotate`, `set_subtitle_style` | Non-input effects. Bound positions/contrast; mask Highdive's overlay out of model frames. |
| Task | `plan`, `ask_user`, `done` | Show short milestones for multi-stage work, ask when blocked, and finish with an observed result. Dialogue is not a trusted approval. |

**Teach-me:** keep the same registry; enforce the restriction at the executor. Permit observation, display and separately gated clipboard reads; deny desktop input, opens, control and writes. The model's choice of tool never grants permission.

**Pointer motion:** Instant, Fast, Normal and Slow control travel time (0, 200, 600 and 1,500 ms), not authorization or success checks. A first move with no previous position and the last segment of a drag still jump.

### Turns, verification and limits

- Parse complete calls as they arrive. For streamed engines, end a batch at eight calls with a fresh observation; Codex delivers tool callbacks individually, so groups of actions go through the `act` tool on both routes: each step is an ordinary call, checked between steps for focus and view changes, with one observation at the end. Cancel remaining work on a failed step or loss of target. Pause when turns stop changing anything (8 with nothing new, or the same calls 4 times with no effect), with a ceiling of 200 actions and model turns. A new request must still go to the current provider under supervision.
- The next picture is the proof. Settle after an input (at most 500 ms; 1.5 s for a new window), report failure only for input that was not sent or was refused and for a wrong number or selection read back from the element, and add no verification verdict to a result or a reply. An external outcome is only as sure as the model's reading of the view.
- `wait_for_change` defaults to 1.5 s and caps at 3 s. Applying change suppression and previous-frame timing to *all* model frames/results is an outstanding requirement, not a property of every screenshot today.
- The Faster default maps to low Codex effort; Smarter raises the effort. Key-based engines use the explicitly chosen model, not speed tiers. The English 30-task fake-engine harness tests pass/fail reporting; a live comparison is required before calling any model the measured default.
- The spend ledger counts settled UTC-day usage. New paid rounds stop at the cap; already admitted or concurrent rounds can still add charges. Local reflexes do not use the provider.

## Risks / Trade-offs

A model result, a visual change and a verified external outcome are distinct. Likewise, fake providers, real clients in Xvfb and a user's live GNOME/Wayland session answer different questions. The [task ledger](tasks.md) states which evidence exists. Reuse of approved workflows is a separate, [post-beta proposal](../skill-memory/proposal.md).
