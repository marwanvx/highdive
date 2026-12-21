# Spec Delta

## Purpose

Speech recognition, OCR, spoken controls and the reply voice follow one language setting, and every limit of a language is stated.

## ADDED Requirements

### Requirement: One language setting
`voice_language` SHALL be empty or the code of a language Highdive lists. Empty SHALL mean the system language when a local speech model exists for it, else English.

#### Scenario: A system language without a model
- **WHEN** the system language is Korean, no language is chosen and a Moonshine size is selected
- **THEN** English is in effect and Settings says the system language has no local speech model

#### Scenario: A choice is kept
- **WHEN** the user chooses Spanish
- **THEN** Spanish is in effect whatever the system language is

### Requirement: Recognition per language
A Moonshine model SHALL be loaded only from files pinned for the language. A size that is not published for the language SHALL give way to the nearest published one, and a language with no model SHALL be refused with the languages that have one.

#### Scenario: Medium Arabic
- **WHEN** the language is Arabic and Medium is selected
- **THEN** Tiny, the only published size, is loaded and the substitution is reported

#### Scenario: Cloud speech
- **WHEN** Deepgram Flux is selected and the language is not English
- **THEN** the microphone refuses to start and says Flux listens in English only

### Requirement: Reflexes in the language
The spoken controls of the language SHALL work beside the English ones, by whole-utterance match, and the physical Stop controls SHALL not depend on the language.

#### Scenario: Spanish stop
- **WHEN** the language is Spanish and the transcript is "detente"
- **THEN** the task stops and the text is not sent to an engine

### Requirement: Pinned files
Every downloaded model file SHALL match a SHA-256 pinned for that published file, and every cache SHALL live under the XDG cache or data directory.

#### Scenario: A damaged download
- **WHEN** a downloaded file does not match its pin
- **THEN** the partial file is deleted and the file is not installed

### Requirement: Replies in a readable script
A reply SHALL be spoken only by a voice that can read its script.

#### Scenario: No voice
- **WHEN** the language has no local voice
- **THEN** the reply stays on screen and nothing is spoken
