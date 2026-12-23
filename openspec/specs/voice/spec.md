# voice

## Purpose

Turns speech into requests locally, runs a few controls instantly, and can speak replies.

## Requirements

### Requirement: Local transcription by default
Speech SHALL be transcribed on the user's computer unless the user chooses Deepgram Flux (push-to-talk, own key, English only); choosing it is the consent. Local listening SHALL use no plan or API usage.

#### Scenario: Default engine
- **WHEN** the user speaks with a local model
- **THEN** no audio is sent over the network

### Requirement: Listening modes
The microphone SHALL be off until started. Hands-free SHALL be the default mode, with push-to-talk as an option. Silence and quiet noise SHALL NOT start a request. Push-to-talk SHALL NOT send without a key release, and an over-long utterance is not sent.

#### Scenario: Thinking pause
- **WHEN** the microphone is open and the user is silent
- **THEN** no request is made

### Requirement: Doubtful audio never acts
An utterance with lost or doubtful audio SHALL NOT be acted on; the bar shows what was heard and asks to repeat.

#### Scenario: Lost frame
- **WHEN** a frame drops while the user says "do not send"
- **THEN** nothing is dispatched

### Requirement: Choice of model
The user SHALL be able to use any installed speech model. `highdive setup voice` SHALL measure installed models, including the end-of-speech wait, and recommend one without overriding the choice.

#### Scenario: Recommendation
- **WHEN** the user runs voice setup
- **THEN** a model is suggested and the setting is left alone

### Requirement: One language setting
`voice_language` SHALL govern recognition, OCR, spoken controls and replies. It SHALL be empty or a listed code; empty means the system language when a local model exists for it, else English.

#### Scenario: No model for the system language
- **WHEN** the system language is Korean and none is chosen
- **THEN** English is in effect and Settings says why

#### Scenario: Cloud speech in another language
- **WHEN** Flux is selected and the language is not English
- **THEN** the microphone refuses to start and says why

### Requirement: Recognition per language
A model SHALL be loaded only from files pinned for the language. An unpinned size SHALL give way to the nearest pinned one.

#### Scenario: Medium Arabic
- **WHEN** Arabic and Medium are selected
- **THEN** Tiny is loaded and the substitution reported

### Requirement: Verified resumable downloads
Model, voice and OCR downloads SHALL resume after interruption and match a pinned SHA-256 before use, and caches SHALL follow XDG.

#### Scenario: Damaged download
- **WHEN** a file does not match its pin
- **THEN** the partial file is deleted and not installed

### Requirement: Local controls
Stop, cancel, pause, scroll up and down, volume up, down and mute, and play or pause SHALL run without a model or network, in English and the voice language, through the shared policy and with no shell. Spoken scroll currently needs the Wayland grant.

#### Scenario: Scroll
- **WHEN** the final transcript is "scroll down" on GNOME
- **THEN** the window scrolls and no model request is made

#### Scenario: Spanish stop
- **WHEN** the language is Spanish and the transcript is "detente"
- **THEN** the task stops

### Requirement: Whole-utterance match
A local control SHALL fire only when the whole normalised utterance is a listed phrase. Stop, cancel and pause also act on a matching partial transcript, before the sentence ends.

#### Scenario: Quoted instruction
- **WHEN** the user says "she said scroll down"
- **THEN** the sentence goes to the agent

#### Scenario: Early halt
- **WHEN** a partial transcript reads exactly "stop"
- **THEN** the task stops even if more words follow

### Requirement: Spoken replies
Replies SHALL be spoken by default when a local voice that can read their script is installed, with a text-only setting. A new utterance, the talk key, stop or a new request SHALL end playback.

#### Scenario: No usable voice
- **WHEN** the language has no local voice for the script
- **THEN** the reply stays on screen only

#### Scenario: Barge-in
- **WHEN** the user starts speaking during a reply
- **THEN** playback stops
