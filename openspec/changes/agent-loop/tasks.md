# Tasks

## 1. Engines

- [ ] 1.1 Define turn-based engines and fixed tools. Reject inherited shell, MCP and unknown calls in fake-engine tests
- [ ] 1.2 Implement the Codex app-server route (consent, warm thread, shell/MCP/file-write/web disabled, only desktop tools); verify a test that a thread cannot run a shell command and a consented live smoke on the owner's Codex
- [ ] 1.2a Later, owner step: request a client ID for Sign in with ChatGPT; then implement Responses plan access for users without Codex (per-host identity, denied consent, revocation, isolated credentials)
- [ ] 1.3 Implement key-based engines (OpenAI API, Claude, Gemini, OpenAI-compatible); verify recorded-response tests for each

## 1b. Sharing and engine choice

- [ ] 1.4 Inspect outbound payloads for all adapters. Test zero upload during speech and local routing, redaction after consent, indicator lifetime and provider-specific retention disclosures
- [ ] 1.5 Build the 30-task suite (EN + AR) with scripted success checks in `highdive bench --tasks`; verify it runs against the fake engine
- [ ] 1.6 Run the suite against the ChatGPT models (and key-based engines when keys exist) on the owner's machine; verify results are recorded and the default ChatGPT model is set from them

## 2. Loop

- [ ] 2.1 Implement streamed tool-call parsing and policy dispatch; verify the fake engine test shows action 1 starting before action 3 arrives
- [ ] 2.2 Implement batches ≤8 ending with a fresh frame, and the round limit (default 40); verify tests for batch cut and "Paused after 40 steps"
- [ ] 2.3 Implement post-action verification and typing read-back; verify a test where dropped characters are detected and never reported as success

## 3. Policy integration

- [ ] 3.1 Run the hostile-page, confirmation, UI loss and takeover suite through streamed tools and verify a blocked step cancels its batch

## 4. Spend

- [ ] 4.1 Implement price table, usage accounting and daily cap; verify tests that requests stop at the cap and instant commands still run

## 5. After beta

- [ ] 5.1 Add realtime engines including Gemini Live. Test reconnect, audio consent and zero pre-route frame transmission
