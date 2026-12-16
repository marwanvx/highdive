# Proposal

## Why

Highdive is an AI agent with powerful, safe tools to control the computer. The model is the brain for every request; the code gives it excellent tools and executes them fast and safely. No hard-coded command table decides what the user meant, so "open youtube", "click send" and "tidy my downloads" all take the same path.

## What Changes

- The agent loop: the agent turns the user's final text into streamed tool calls, runs each through the action-safety executor, checks the result and repeats until `done` or `ask_user`.
- One tool catalogue (see design): see the screen, element map, pointer, keyboard, scroll, open app/URL/file/folder, window switch, clipboard, volume and media, wait for change, read text, annotate, subtitle style, ask the user, done. Fixed schemas, no shell.
- Default engine: the user's own Codex through its app-server with shell, MCP and file-write disabled. BYOK engines for OpenAI API, Claude, Gemini and OpenAI-compatible endpoints.
- Nothing is shared before the request is routed to an enabled engine and the user consents, with a persistent indicator and focused-window filtering.
- An `annotate` tool and a teach-me mode: the agent draws circles, arrows, highlights and short text on the overlay and shows where to click instead of acting.
- Time-aware turn-based loop: change-gated fresh frames, timestamps and `wait_for_change`; an optional live mode on OpenAI Realtime or Gemini Live with the user's own key.
- Pointer speed and a faster or smarter tier per engine.
- Streamed execution in batches of up to eight, then a fresh frame; post-action verification instead of trusting API results.
- A task suite of 30 real desktop tasks (English and Arabic) runs against each engine; results drive the recommended model and the advice for key-based engines.
- Spend meter and daily cap.

## Capabilities

### New Capabilities
- `agent-planning`: the agent, its engines and its tool catalogue.

### Modified Capabilities

## Impact

New crate `crates/agent` (engines, loop, tool registry, action-safety client); tools use desktop-input, screen-capture and voice-input text; `screen-understanding` adds the element-map tools; network access to the selected engine only after consent.
