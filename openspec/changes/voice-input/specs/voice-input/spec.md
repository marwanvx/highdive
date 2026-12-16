# Spec Delta

## Purpose

Turns what the user says in English or Arabic into text requests on the user's own computer, quickly enough that simple commands feel instant.

## ADDED Requirements

### Requirement: Local transcription
Speech SHALL be transcribed on the user's computer; audio SHALL NOT leave the computer unless the user selects a cloud voice engine.

#### Scenario: Default engine
- **WHEN** the user speaks a request with default settings
- **THEN** no audio is sent over the network

### Requirement: English and Arabic
The assistant SHALL recognise requests in English and in Arabic, including Egyptian dialect command phrases from the built-in phrase list, and SHALL let the user choose English, Arabic or automatic.

#### Scenario: Arabic command
- **WHEN** the user says "افتح يوتيوب"
- **THEN** the request text is "افتح يوتيوب"

### Requirement: Fast end of request
For a spoken command up to 4 seconds long, the final text SHALL be ready within 300 ms after the user stops speaking on an Intel i7-2600.

#### Scenario: Short command on old CPU
- **WHEN** the user says "scroll down" on the reference i7-2600 machine
- **THEN** the final transcript is available within 300 ms after the end of speech

### Requirement: Silence is not sent
The assistant SHALL NOT start a model request or send anything while only silence or background noise is detected.

#### Scenario: Thinking pause
- **WHEN** the microphone is open and the user is silent for 60 seconds
- **THEN** no request is made and no paid usage is consumed

### Requirement: Mishearing is recoverable
When a transcript matches no built-in command and confidence is low, the assistant SHALL show what it heard and SHALL NOT act until the user confirms or repeats.

#### Scenario: Low confidence
- **WHEN** the transcript confidence is below the threshold
- **THEN** the bar shows the heard text with a retry hint and no action runs
