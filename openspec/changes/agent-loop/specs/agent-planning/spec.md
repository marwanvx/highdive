# Spec Delta

## Purpose

Carries out requests that need to look at the screen by asking a model for actions, executing them quickly and checking the result.

## ADDED Requirements

### Requirement: Optional plan access
The assistant SHALL default to local-only and, with the user's consent, SHALL use the user's installed and signed-in Codex through its app-server, or Sign in with ChatGPT where available. It SHALL never read or copy credentials and SHALL never give the model shell, MCP or file-write capabilities.

#### Scenario: Existing CLI login
- **WHEN** a signed-in Codex user skips planner setup
- **THEN** voice and built-ins work locally and no plan request is made

#### Scenario: Authorized plan
- **WHEN** the user grants Highdive plan access and requests a scoped model task
- **THEN** only Highdive credentials and fixed tools are used

### Requirement: Pluggable engines
The user SHALL be able to switch to another engine (OpenAI API, Claude, Gemini including Gemini Live after beta, or any OpenAI-compatible endpoint) by supplying its key.

#### Scenario: Switch engine
- **WHEN** the user selects Claude and enters a key
- **THEN** the next authorized planner request uses Claude without restarting

### Requirement: Share only after routing
The assistant SHALL send context only after a final request needs a planner and the user consents. It SHALL show provider retention before consent and a persistent sharing indicator throughout transmission and remote work.

#### Scenario: Local final
- **WHEN** a long partial resolves to a local command
- **THEN** no screen, transcript or audio leaves the device

#### Scenario: Sharing interrupted
- **WHEN** the indicator disappears or permission is withdrawn
- **THEN** sharing ends immediately and pending uploads are discarded

### Requirement: Measured model choice
The default model within the ChatGPT subscription SHALL be the one with the best combined success rate and latency on the project's published task suite, re-measured at least once per release.

#### Scenario: Release
- **WHEN** a release is prepared
- **THEN** task-suite results for ChatGPT models and each available key-based engine, with missing credentials flagged as untested, are published with the release notes and the default ChatGPT model matches the best result

### Requirement: Streamed execution
Each complete action SHALL pass action-safety individually before execution, even during streaming.

#### Scenario: Multi-action reply
- **WHEN** the model streams three authorized reversible actions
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
