# Spec Delta

## Purpose

A few fixed controls work instantly and offline in English and Arabic without asking the agent.

## ADDED Requirements

### Requirement: Instant execution
An authorized request that exactly matches a reflex SHALL execute without a remote call and SHALL start within 50 ms after the final transcript.

#### Scenario: Scroll
- **WHEN** the final transcript is "scroll down"
- **THEN** the focused window scrolls down and no model request is made

### Requirement: Fixed reflex list
The reflex set SHALL be limited to stop, cancel, pause and optionally scroll up/down, volume up/down/mute and play/pause, each in English and Arabic including common Egyptian variants.

#### Scenario: Arabic volume
- **WHEN** the final transcript is "علي الصوت" and volume reflexes are enabled
- **THEN** the system volume increases by one step

#### Scenario: Not a reflex
- **WHEN** the final transcript is "open youtube" or "click send"
- **THEN** the request goes to the agent and no reflex fires

### Requirement: Whole-utterance matching
A reflex SHALL fire only when the full normalised transcript equals a listed phrase.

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
