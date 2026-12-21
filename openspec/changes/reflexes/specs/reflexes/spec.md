# Spec Delta

## Purpose

A few fixed controls work instantly and offline in English without asking the agent.

Coverage: the voice CLI routes exact local controls without a model. Desktop-action reflexes wait for a complete final transcript. The CLI can halt on an exact partial; this conflicts with the whole-utterance requirement below when the speaker goes on to say more. The 50 ms and 200 ms acceptance budgets still need end-to-end measurements ([tasks](../../tasks.md)).

## ADDED Requirements

### Requirement: Instant execution
An authorized request that exactly matches a reflex SHALL execute without a remote call and SHALL start within 50 ms after the final transcript.

#### Scenario: Scroll
- **WHEN** the final transcript is "scroll down"
- **THEN** the focused window scrolls down and no model request is made

### Requirement: Fixed reflex list
The reflex set SHALL be limited to stop, cancel, pause and optionally scroll up/down, volume up/down/mute and play/pause, using complete commands in English and in the voice language.

#### Scenario: Volume up
- **WHEN** the final transcript is "turn the volume up" and volume reflexes are enabled
- **THEN** the system volume increases by one step

#### Scenario: Not a reflex
- **WHEN** the final transcript is "open youtube" or "click send"
- **THEN** the request goes to the agent and no reflex fires

### Requirement: Whole-utterance matching
A reflex SHALL fire only when the full normalized transcript equals a listed phrase.

#### Scenario: Quoted instruction
- **WHEN** a speaker says “she said scroll down”
- **THEN** no reflex fires and the request goes to the agent

### Requirement: Stop while busy
Stop, cancel and pause SHALL take effect while the agent is planning or acting and SHALL not wait for a model reply.

#### Scenario: Stop mid-task
- **WHEN** the user says "stop" while the agent waits for the model
- **THEN** pending and late actions are invalidated and no further tool call runs

### Requirement: One policy and no shell
Every reflex SHALL pass the shared action-safety executor and SHALL NOT run shell commands.

#### Scenario: Policy denial
- **WHEN** policy denies a reflex action in the current context
- **THEN** nothing is sent to the desktop

### Requirement: Stop controls
The user SHALL be able to stop the assistant by the visible stop button, by pressing Escape twice quickly, by pressing the same shortcut that starts the assistant while it is acting, by the stop hotkey, or by saying a stop reflex. Each SHALL go to the independent supervisor, work offline and not wait for a model. The Escape presses SHALL still reach the focused app.

#### Scenario: Escape twice
- **WHEN** the user presses Escape twice within the configured interval while the agent is acting
- **THEN** the task ends within 200 ms and the app also received both Escape presses

#### Scenario: Single Escape
- **WHEN** the user presses Escape once, for example to close a menu
- **THEN** the task continues

#### Scenario: Start shortcut again
- **WHEN** the agent is acting and the user presses the shortcut that starts listening
- **THEN** the task stops and no new listening starts

#### Scenario: Escape not observable
- **WHEN** the backend cannot observe physical key events
- **THEN** the double Escape stop is reported unavailable and the stop button and hotkey remain
