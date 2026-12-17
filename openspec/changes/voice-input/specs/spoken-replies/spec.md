# Spec Delta

## Purpose

Lets the assistant answer out loud in the user's language, for users who want a hands-free conversation.

## ADDED Requirements

### Requirement: Optional spoken replies
Spoken replies SHALL be disabled by default. The user MAY enable local spoken
replies in settings; when enabled and the local voice is installed, replies
SHALL be spoken in the language of the user's request while remaining available
as text.

#### Scenario: Default reply stays on screen
- **WHEN** the assistant replies with default settings, even if a local voice is installed
- **THEN** the reply is shown as text and no audio is played

#### Scenario: Opt-in Arabic reply
- **WHEN** spoken replies are enabled, the local voice is installed and the user asked in Arabic
- **THEN** the reply is spoken in Arabic and remains available as text

#### Scenario: Voice input remains enabled
- **WHEN** the user speaks a request while spoken replies are off
- **THEN** the request is transcribed and handled as usual, and the assistant's reply stays on screen

### Requirement: Interruptible speech
The user SHALL be able to stop a spoken reply instantly by speaking or pressing the stop hotkey.

#### Scenario: Barge-in
- **WHEN** the user starts speaking while a reply is being spoken
- **THEN** the reply stops within 200 ms
