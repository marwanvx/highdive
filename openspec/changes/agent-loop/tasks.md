# Tasks

## 1. Engines

- [ ] 1.1 Define engine trait (realtime + turn-based) and tool schema; verify with a scripted fake engine test
- [ ] 1.2 Implement the ChatGPT engine via `codex app-server` (sign-in check, model list, warm thread, dynamic desktop tools, no shell); verify a live smoke test on the owner's ChatGPT plan (manual, recorded) and a recorded-response unit test
- [ ] 1.3 Implement key-based engines (OpenAI API, Claude, Gemini, OpenAI-compatible); verify recorded-response tests for each
- [ ] 1.3b Implement Gemini Live as an optional realtime engine; verify recorded-response tests (live test only when a key is available)

## 1b. Speculative start and engine choice

- [ ] 1.4 Warm the Codex thread and pre-encode the frame at voice onset; verify the timeline shows the engine ready before end of speech on a 4 s clip
- [ ] 1.5 Build the 30-task suite (EN + AR) with scripted success checks in `highdive bench --tasks`; verify it runs against the fake engine
- [ ] 1.6 Run the suite against the ChatGPT models (and key-based engines when keys exist) on the owner's machine; verify results are recorded and the default ChatGPT model is set from them

## 2. Loop

- [ ] 2.1 Implement streamed tool-call parsing and immediate execution; verify the fake engine test shows action 1 starting before action 3 arrives
- [ ] 2.2 Implement batches ≤8 ending with a fresh frame, and the round limit (default 40); verify tests for batch cut and "Paused after 40 steps"
- [ ] 2.3 Implement post-action verification and typing read-back; verify a test where dropped characters are detected and never reported as success

## 3. Safety

- [ ] 3.1 Implement takeover guard using own-input ring buffer + 20 px drift; verify tests: own Enter no pause, user key pause <100 ms
- [ ] 3.2 Implement stale-target check (25% region tolerance + window identity); verify tests: hover change proceeds, new dialog re-plans
- [ ] 3.3 Implement irreversible-action confirmation; verify a test where Send in a mail fixture triggers confirmation and waits
- [ ] 3.4 Implement stop hotkey path (≤200 ms, releases capture); verify with a timing test

## 4. Spend

- [ ] 4.1 Implement price table, usage accounting and daily cap; verify tests that requests stop at the cap and instant commands still run
