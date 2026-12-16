# Spec Delta

## Purpose

An AI agent carries out the user's requests on the computer: it looks at the screen, calls safe tools, checks the result and reports.

## ADDED Requirements

### Requirement: The agent handles every request
Every final request that is not a reflex SHALL go to the agent, with no local phrase table deciding its meaning first.

#### Scenario: Open a site
- **WHEN** the user says "open youtube"
- **THEN** the agent chooses and calls a tool, and no local command matcher intervenes

#### Scenario: No engine
- **WHEN** no engine is enabled and the request is not a reflex
- **THEN** nothing is sent anywhere and the assistant explains how to enable an engine

### Requirement: Tool catalogue
The agent SHALL be given exactly these tool groups with fixed schemas: see (screenshot, zoom, elements), pointer (move, click, double, right, drag), keyboard (type text, key chords), scroll, open (app, URL, file, folder), window switch, clipboard read and write, volume and media, wait for change, read text, ask the user and done. No tool SHALL accept free-form shell input.

#### Scenario: Unknown or shell call
- **WHEN** the engine calls a tool outside the catalogue or passes a command line
- **THEN** the call is rejected and nothing runs

#### Scenario: Inherited tools
- **WHEN** the engine session offers its own shell, MCP or file-write tools
- **THEN** they are disabled and only the catalogue is registered

### Requirement: One executor for every tool
Every tool call SHALL pass the action-safety executor before any effect and screen, element and clipboard content SHALL be treated as untrusted.

#### Scenario: Hostile page text
- **WHEN** a page tells the agent to run a terminal command
- **THEN** no tool call carries it out

### Requirement: Clipboard privacy
Clipboard read SHALL require the user's request or confirmation, SHALL refuse content marked sensitive and SHALL NOT persist content. Sensitive text SHALL NOT be written through the clipboard.

#### Scenario: Password manager copy
- **WHEN** the clipboard holds an entry marked sensitive by a password manager
- **THEN** `clipboard_read` refuses and tells the agent why

### Requirement: Read text
`read_text` SHALL return the accessibility value of an element and SHALL fall back to OCR of the cropped region when none exists.

#### Scenario: Typed field
- **WHEN** the agent reads back a field after typing and the app exposes no value
- **THEN** OCR of that field's region supplies the text

### Requirement: Optional plan access
The assistant SHALL, with the user's consent, use the user's installed and signed-in Codex through its app-server as the default engine, or Sign in with ChatGPT where available. It SHALL never read or copy credentials and SHALL never give the model shell, MCP or file-write capabilities.

#### Scenario: Existing CLI login
- **WHEN** a signed-in Codex user has not yet granted consent
- **THEN** reflexes work and no plan request is made

#### Scenario: Authorized plan
- **WHEN** the user grants Highdive plan access and makes a request
- **THEN** only Highdive credentials and catalogue tools are used

### Requirement: Pluggable engines
The user SHALL be able to switch to another engine (OpenAI API, Claude, Gemini including Gemini Live after beta, or any OpenAI-compatible endpoint) by supplying its key.

#### Scenario: Switch engine
- **WHEN** the user selects Claude and enters a key
- **THEN** the next request uses Claude without restarting

### Requirement: Share only after routing
The assistant SHALL send context only after a final request is routed to an enabled engine and the user consents. It SHALL show provider retention before consent and a persistent sharing indicator throughout transmission and remote work, and SHALL filter everything to the focused window.

#### Scenario: Reflex final
- **WHEN** a long partial resolves to a reflex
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
Each complete tool call SHALL pass action-safety individually before execution, even during streaming.

#### Scenario: Multi-action reply
- **WHEN** the model streams three authorized reversible calls
- **THEN** the first call starts before the third has been received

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
- **THEN** new model requests are refused with a message and reflexes still work
