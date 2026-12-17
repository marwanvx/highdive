# Spec Delta

## Purpose

Lets the assistant answer out loud in the user's language, for users who want a hands-free conversation.

## ADDED Requirements

### Requirement: Optional spoken replies
Spoken replies SHALL be enabled by default with a text-only setting and, when the local voice is installed and enabled, SHALL be spoken in the language of the user's request.

#### Scenario: Arabic reply
- **WHEN** spoken replies are on and the user asked in Arabic
- **THEN** the reply is spoken in Arabic

### Requirement: Interruptible speech
The user SHALL be able to stop a spoken reply instantly by speaking or pressing the stop hotkey.

#### Scenario: Barge-in
- **WHEN** the user starts speaking while a reply is being spoken
- **THEN** the reply stops within 200 ms
