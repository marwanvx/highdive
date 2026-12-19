# Spec Delta

## Purpose

Lets the assistant answer out loud in English, for users who want a hands-free conversation.

The local path uses Piper with an explicitly installed English voice and a playback device. The child-cancellation test does not measure when sound stops at the speaker; see [task 3.2](../../tasks.md).

## ADDED Requirements

### Requirement: Optional spoken replies
Spoken replies SHALL be enabled by default with a text-only setting and, when the local voice is installed and enabled, SHALL be spoken in English.

#### Scenario: Spoken reply
- **WHEN** spoken replies are on, the local voice is installed and the assistant answers a request
- **THEN** the reply is spoken in English

### Requirement: Interruptible speech
The user SHALL be able to stop a spoken reply instantly by speaking or pressing the stop hotkey.

#### Scenario: Barge-in
- **WHEN** the user starts speaking while a reply is being spoken
- **THEN** the reply stops within 200 ms
