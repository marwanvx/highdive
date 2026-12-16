# Tasks

## 1. Engines

- [ ] 1.1 Define turn-based engines and the tool registry with fixed schemas. Reject inherited shell, MCP, free-form command and unknown calls in fake-engine tests
- [ ] 1.2 Implement the Codex app-server route (consent, warm thread, shell/MCP/file-write/web disabled, only catalogue tools); verify a test that a thread cannot run a shell command and a consented live smoke on the owner's Codex
- [ ] 1.2a Later, owner step: request a client ID for Sign in with ChatGPT; then implement Responses plan access for users without Codex (per-host identity, denied consent, revocation, isolated credentials)
- [ ] 1.3 Implement key-based engines (OpenAI API, Claude, Gemini, OpenAI-compatible); verify recorded-response tests for each

## 1b. Sharing and engine choice

- [ ] 1.4 Inspect outbound payloads for all adapters. Test zero upload during speech and for reflexes, redaction after consent, indicator lifetime and provider-specific retention disclosures
- [ ] 1.5 Build the 30-task suite (EN + AR) with scripted success checks in `highdive bench --tasks`; verify it runs against the fake engine
- [ ] 1.6 Run the suite against the ChatGPT models (and key-based engines when keys exist) on the owner's machine; verify results are recorded and the default ChatGPT model is set from them

## 2. Tools

- [ ] 2.1 See, pointer, keyboard and scroll tools on the executor (normalised coordinates, fresh frame, zoom); verify each against the fake desktop and one real click and type through the live path
- [ ] 2.2 Open tools: app resolution from desktop entries with website fallback, URL, file and folder; verify a .desktop fixture, "youtube" opening a URL and that no tool accepts free-form shell input
- [ ] 2.3 Window switch, volume and media (MPRIS/PipeWire), wait for change; verify on the owner's GNOME session (manual, recorded) and with a mocked D-Bus in CI
- [ ] 2.4 Clipboard read and write with the privacy rules; verify sensitive entries are refused, nothing is persisted and sensitive text never uses the clipboard
- [ ] 2.5 `read_text` with accessibility value and cropped-region OCR fallback; verify both paths on a test field

## 3. Loop

- [ ] 3.1 Implement streamed tool-call parsing and policy dispatch; verify the fake engine test shows action 1 starting before action 3 arrives
- [ ] 3.2 Implement batches ≤8 ending with a fresh frame, `ask_user`, `done` and the round limit (default 40); verify tests for batch cut and "Paused after 40 steps"
- [ ] 3.3 Implement post-action verification and typing read-back; verify a test where dropped characters are detected and never reported as success

## 4. Policy integration

- [ ] 4.1 Run the hostile-page, confirmation, UI loss and takeover suite through streamed tools and verify a blocked step cancels its batch

## 5. Spend

- [ ] 5.1 Implement price table, usage accounting and daily cap; verify tests that requests stop at the cap and reflexes still run

## 6. After beta

- [ ] 6.1 Add realtime engines including Gemini Live. Test reconnect, audio consent and zero pre-route frame transmission
