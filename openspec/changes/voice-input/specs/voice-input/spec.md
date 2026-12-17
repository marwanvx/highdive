# Spec Delta

## Purpose

Turns what the user says in English or Arabic into text requests for the agent on the user's own computer, quickly enough that reflexes feel instant.

## ADDED Requirements

### Requirement: Local transcription
Speech SHALL be transcribed on the user's computer; audio SHALL NOT leave the computer unless the user turns on live mode (see agent-planning) and gives separate audio consent.

#### Scenario: Default engine
- **WHEN** the user speaks a request with default settings
- **THEN** no audio is sent over the network

### Requirement: English and Arabic
The assistant SHALL recognise requests in English and in Arabic, including Egyptian dialect phrases from the reflex list, and SHALL let the user choose English, Arabic or automatic.

#### Scenario: Arabic command
- **WHEN** the user says "افتح يوتيوب"
- **THEN** the request text is "افتح يوتيوب"

### Requirement: Silence is not sent
The assistant SHALL NOT start a model request or send anything while only silence or background noise is detected.

#### Scenario: Thinking pause
- **WHEN** the microphone is open and the user is silent for 60 seconds
- **THEN** no request is made and no paid usage is consumed

### Requirement: Mishearing is recoverable
When transcript confidence is low, the assistant SHALL show what it heard and SHALL NOT act until the user confirms or repeats.

#### Scenario: Low confidence
- **WHEN** the transcript confidence is below the threshold
- **THEN** the bar shows the heard text with a retry hint and no action runs

### Requirement: Complete intentional speech
Hands-free SHALL be the default with optional push-to-talk. Playback and background voices SHALL NOT authorize actions, so a spoken yes SHALL NOT allow an action in hands-free: only the Allow button or push-to-talk does. Any dropped frames SHALL invalidate the utterance.

#### Scenario: Lost negation
- **WHEN** a microphone frame drops during “do not send”
- **THEN** no partial or final request is dispatched and the assistant asks for repetition

### Requirement: Measured model recommendation
First run SHALL recommend a model from paced measurements while allowing any supported model. Benchmarks SHALL include the full silence gate, backlog and final decode.

#### Scenario: Reference gate
- **WHEN** the decoder finishes during 21 quiet frames of 16 ms
- **THEN** reported speech-end latency includes at least 336 ms

### Requirement: Speaker diversity
Release evaluation SHALL use held-out speakers across English accents, Egyptian, Levantine, Gulf and MSA Arabic and code-switching.

#### Scenario: Noisy microphone
- **WHEN** the set is run with noise, inexpensive and Bluetooth mics
- **THEN** published results include recognition accuracy and paced p50/p95 by model, language and hardware

### Requirement: Listening uses no AI usage
In turn-based mode, listening, voice activity detection and transcription SHALL run locally and SHALL NOT consume any plan, API or spend-cap usage. Only the final text request that reaches an engine does.

#### Scenario: Long conversation of silence and speech
- **WHEN** the microphone is open for an hour with a few short requests
- **THEN** usage is counted only for the requests that reached an engine, not for the listening time

#### Scenario: Live mode
- **WHEN** the user turns on live mode with their own key
- **THEN** the streamed audio is counted as usage on that key and in the spend meter, and the bar says so
