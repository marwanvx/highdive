# Spec Delta

## Purpose

Requirements for the turn-based desktop agent, and a separate post-beta live mode. These are acceptance criteria, not a list of shipped features; see the [task ledger](../../tasks.md) for tested configurations and open gates. Agent replies and task-suite requests are English; quoted user data retains its original Unicode.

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
The agent SHALL be given exactly these tool groups with fixed schemas: see (screenshot, zoom, elements), pointer (move, click left/right/double, drag), keyboard (type text, key chords), scroll, open (app, URL, file, folder), window list, exact focus, window switch, clipboard read and write, volume and media, wait for change, read text, display (annotate, set subtitle style), display a short plan, a script, ask the user and done. No tool SHALL accept free-form shell input.

#### Scenario: Unknown or shell call
- **WHEN** the engine calls a tool outside the catalogue or passes a command line
- **THEN** the call is rejected and nothing runs

#### Scenario: Inherited tools
- **WHEN** the engine session offers its own shell, MCP or file-write tools
- **THEN** they are disabled and only the catalogue is registered

### Requirement: One executor for every tool
Every tool that performs a desktop or direct system effect SHALL pass the action-safety executor before dispatch. Planning and dialogue SHALL NOT grant authority. Screen, element and clipboard content SHALL be treated as untrusted.

#### Scenario: Hostile page text
- **WHEN** a page tells the agent to run a terminal command
- **THEN** no tool call carries it out

### Requirement: Clipboard privacy
A clipboard read discloses content and SHALL require a fresh approval by default. Under Full access, the executor SHALL announce it before reading instead of prompting; the same restrictions apply. Reads SHALL refuse content marked sensitive and SHALL NOT persist clipboard content. Sensitive text SHALL NOT be written through the clipboard. An ordinary explicit clipboard write replaces the clipboard.

#### Scenario: Requested read
- **WHEN** the user asks a task to read the clipboard with default approval settings
- **THEN** the request alone does not disclose the clipboard; the executor first asks for approval

#### Scenario: Password manager copy
- **WHEN** the clipboard holds an entry marked sensitive by a password manager
- **THEN** `clipboard_read` refuses and tells the agent why

### Requirement: Read text
`read_text` SHALL return the accessibility value of an element and SHALL fall back to OCR of the cropped region when none exists.

#### Scenario: Typed field
- **WHEN** the agent reads back a field after typing and the app exposes no value
- **THEN** OCR of that field's region supplies the text

### Requirement: Optional plan access
The assistant SHALL, use the user's installed and signed-in Codex through its app-server when the user chooses it, or Sign in with ChatGPT where available. Choosing a provider is the consent to send to it, and no provider is preselected. It SHALL never read or copy credentials and SHALL never give the model its own shell, MCP or file-write capabilities.

#### Scenario: Existing CLI login
- **WHEN** a signed-in Codex user has not chosen a provider
- **THEN** reflexes work and no plan request is made

#### Scenario: Authorized Codex session
- **WHEN** the user chooses Codex and makes a request
- **THEN** Codex uses its existing login without exposing credentials to Highdive and the model receives only Highdive's catalogue tools

### Requirement: Pluggable engines
The user SHALL be able to switch to another engine (OpenAI API, Claude, Gemini, or any OpenAI-compatible endpoint) by supplying its key. Live mode (see below) adds OpenAI Realtime and Gemini Live.

#### Scenario: Switch engine
- **WHEN** the user selects Claude and enters a key
- **THEN** the next request uses Claude without restarting

### Requirement: Share only after routing
In turn-based mode the assistant SHALL send context only after a final request is routed to the engine the user chose. It SHALL say on the provider page what is sent, document provider retention, keep a persistent sharing indicator throughout transmission and remote work, and SHALL filter everything to the focused window.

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
The next picture SHALL be the evidence of an action: after each input the assistant SHALL wait until the window holds still, at most 500 ms, and SHALL give the model a current view. A text that reads back differently SHALL be stated as a fact on a successful result. A text reply SHALL end the request as a finished answer.

#### Scenario: Input that changes nothing
- **WHEN** a click leaves the window as it was
- **THEN** the call succeeds within 500 ms and the model gets the view

#### Scenario: App reformats typed text
- **WHEN** typing "48271*90317" shows as "48271×90317"
- **THEN** the typing is not reported as a failure

### Requirement: Failed actions
A call SHALL report failure only when its input was not sent or was refused (policy, approval, Stop, focus identity, unknown element, adapter or launch error), when Stop or pause arrives while it settles, or when a selection or number set on an element reads back wrong.

#### Scenario: Refused input
- **WHEN** the focused window changed since the view the model saw
- **THEN** nothing is sent, the call fails with that reason and the reply carries a view of the focused window

### Requirement: Limited by progress
A request SHALL continue while the screen, the focused window or the results change, and SHALL pause, keeping its context, after a run of model turns that change nothing or repeat the same action with no effect. A high ceiling on actions and model turns and the spend cap SHALL still apply. A model that stays silent SHALL be asked once more, then the request SHALL end with a clear message.

#### Scenario: Long task
- **WHEN** a task needs more than 40 actions and each turn changes something
- **THEN** it runs on without pausing

#### Scenario: Stuck task
- **WHEN** the same action is repeated with no effect
- **THEN** the assistant pauses, says nothing changed and how to continue, and a "continue" request carries on

### Requirement: Grouped actions
The model SHALL be able to send up to 20 ordered actions in one call, each passing the same checks as a single call, and SHALL receive one view after the last step that ran. The group SHALL end early at a failure, refused approval, unexpected window, private field or Stop, release held input and report what ran and what did not.

#### Scenario: A step fails
- **WHEN** the second of three steps fails
- **THEN** the third does not run and the result names what ran, what failed and what was skipped

#### Scenario: The view moved
- **WHEN** an earlier step changes the view and a later step is aimed by position or element number
- **THEN** that step does not run

#### Scenario: Unchanged view
- **WHEN** the view after a group is identical to the last one a persistent thread holds
- **THEN** no picture is sent and the result says the screen is unchanged

### Requirement: Spend control
The assistant SHALL show usage cost for the current day and SHALL stop making paid requests when the user's daily cap is reached.

#### Scenario: Cap reached
- **WHEN** the day's estimated spend reaches the cap
- **THEN** new model requests are refused with a message and reflexes still work

### Requirement: Annotate tool
The `annotate` tool SHALL draw on the overlay without any pointer or keyboard input: a circle, arrow or highlight on an element id or a region, or a short on-screen text. It SHALL go through the executor as a non-input, reversible effect, SHALL clear when the task ends, is stopped or the user takes over, and SHALL be excluded from every frame sent to a model.

#### Scenario: Point at a button
- **WHEN** the agent calls `annotate` with an arrow on the Save button and the text "Click here"
- **THEN** the arrow and text appear over the button, no click or key is sent and the next model frame does not contain the drawing

#### Scenario: Stale target
- **WHEN** the element id is no longer in the current element map
- **THEN** the call is rejected and nothing is drawn

### Requirement: Teach-me mode
In teach-me mode the agent SHALL show the user where to click and what to type with `annotate` and SHALL NOT act. The executor SHALL refuse every pointer, keyboard, scroll, open, window switch and clipboard write call while the mode is on.

#### Scenario: Teach a setting
- **WHEN** the user says "teach me how to turn on dark mode" in teach-me mode
- **THEN** the agent circles the next control to use, waits for the screen to change and moves to the next step

#### Scenario: Click in teach-me mode
- **WHEN** the engine calls `click` while teach-me mode is on
- **THEN** the call is rejected and no input is sent

### Requirement: Subtitle style by request
A `set_subtitle_style` tool SHALL change the colour, background and size of on-screen text replies within fixed bounds, so the user can ask for "bigger yellow text on black".

#### Scenario: Larger text
- **WHEN** the user asks for bigger subtitles
- **THEN** the agent calls `set_subtitle_style` and the next reply is shown larger

#### Scenario: Unreadable style
- **WHEN** the requested colour and background have too little contrast or the size is out of range
- **THEN** the call is rejected with the allowed bounds

### Requirement: Time-aware turn-based loop
The default turn-based engines (the user's ChatGPT plan through the Codex app-server, and key-based engines) SHALL send a fresh frame only when the focused window changed since the last frame the model saw, SHALL stamp every frame and tool result with elapsed time since the task started and since the previous frame, and SHALL give the agent `wait_for_change` instead of fixed sleeps.

#### Scenario: Unchanged screen
- **WHEN** the agent asks for a screenshot and the window has not changed since its last frame
- **THEN** the result says the screen is unchanged for the elapsed seconds and carries no new image

#### Scenario: Loading page
- **WHEN** the agent calls `wait_for_change` with a 5 s timeout and the page changes after 2 s
- **THEN** the call returns at about 2 s with a fresh frame stamped with that elapsed time

### Requirement: Live mode
The user SHALL be able to choose live mode with their own key on OpenAI Realtime (audio and images) or Gemini Live (audio and video frames). In live mode the agent SHALL start working while the user is still speaking. Audio streaming SHALL require separate consent, SHALL show the provider and sharing indicator from the first transmitted frame and SHALL end on stop, focus loss or consent withdrawal. Frames SHALL be filtered to the focused window and every tool call SHALL pass the same executor.

#### Scenario: Start while speaking
- **WHEN** the user says "open the settings and turn on dark mode" in live mode and the model already knows what to do before the sentence ends
- **THEN** the first tool call is executed before the user stops speaking

#### Scenario: No consent
- **WHEN** live mode is selected but audio streaming consent was not given
- **THEN** no audio or frame is transmitted and the assistant asks for consent

#### Scenario: Reconnect
- **WHEN** the realtime session drops and reconnects
- **THEN** scope and consent are checked again before any frame or audio is sent

### Requirement: Pointer speed
A setting SHALL let the user choose how fast the pointer moves, from slow enough to watch to instant. Every pointer tool SHALL honour it, and verification and safety checks SHALL not depend on it.

#### Scenario: Slow
- **WHEN** pointer speed is set to slow and the agent clicks a button
- **THEN** the pointer glides visibly to the target before the click

#### Scenario: Instant
- **WHEN** pointer speed is set to instant
- **THEN** the pointer jumps to the target and clicks without an animation delay

### Requirement: Speed tier
Each engine SHALL have a speed tier setting, faster or smarter, that selects a lighter or a stronger model (and reasoning effort where the engine has one). The release default SHALL be selected using the measured-model requirement, not assumed from a tier name.

#### Scenario: Faster
- **WHEN** the user switches the Codex engine to faster
- **THEN** the next request uses the lighter model and the selected tier is shown in the bar

#### Scenario: Engine without tiers
- **WHEN** an OpenAI-compatible endpoint has one model configured
- **THEN** the tier setting is unavailable for it and the configured model is used
