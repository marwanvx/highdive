# Spec Delta

## Purpose

Carries out requests that need to look at the screen by asking a model for actions, executing them quickly and checking the result.

## ADDED Requirements

### Requirement: ChatGPT subscription by default
When the user is signed in to ChatGPT through the Codex CLI, the assistant SHALL use that subscription as the default engine without any API key.

#### Scenario: Signed in with ChatGPT
- **WHEN** the Codex CLI is signed in with a ChatGPT plan and no engine is configured
- **THEN** requests are planned by a ChatGPT vision model through that sign-in and no API key is asked for

#### Scenario: Not signed in
- **WHEN** the Codex CLI is missing or signed out
- **THEN** the wizard offers to sign in with ChatGPT or to choose another engine, and instant commands keep working

### Requirement: Pluggable engines
The user SHALL be able to switch to another engine (OpenAI API, Claude, Gemini including Gemini Live, or any OpenAI-compatible endpoint) by supplying its key.

#### Scenario: Switch engine
- **WHEN** the user selects Claude and enters a key
- **THEN** the next request is planned by Claude without restarting

### Requirement: Start before speech ends
The assistant SHALL open the engine connection when voice starts and SHALL begin planning on a stable partial transcript, discarding that work if the final transcript differs in meaning.

#### Scenario: Long request
- **WHEN** the user says a 4-second request that needs the model
- **THEN** the engine connection is ready and the current screen has been sent before the user finishes speaking

### Requirement: Measured model choice
The default model within the ChatGPT subscription SHALL be the one with the best combined success rate and latency on the project's published task suite, re-measured at least once per release.

#### Scenario: Release
- **WHEN** a release is prepared
- **THEN** task-suite results for the ChatGPT models and every key-based engine are published with the release notes and the default ChatGPT model matches the best result

### Requirement: Streamed execution
Each action SHALL start as soon as the model has finished describing it, before the rest of the response arrives.

#### Scenario: Multi-action reply
- **WHEN** the model replies with three actions
- **THEN** the first action starts before the third has been received

### Requirement: Verified actions
After each state-changing action the assistant SHALL check the screen for the expected change, and after typing SHALL confirm the field contains the typed text; it SHALL report failure instead of success when the check fails.

#### Scenario: Dropped characters
- **WHEN** typing "hello world" leaves "hlo world" in the field
- **THEN** the assistant reports the mismatch and retries once or asks, and never reports success

### Requirement: Bounded rounds
A request SHALL stop after a configurable number of model rounds (default 40) and say it paused and how to continue.

#### Scenario: Long task
- **WHEN** a task reaches the round limit
- **THEN** the assistant pauses with "Paused after 40 steps. Say continue." and keeps its context

### Requirement: Spend control
The assistant SHALL show usage cost for the current day and SHALL stop making paid requests when the user's daily cap is reached.

#### Scenario: Cap reached
- **WHEN** the day's estimated spend reaches the cap
- **THEN** new model requests are refused with a message and instant commands still work
