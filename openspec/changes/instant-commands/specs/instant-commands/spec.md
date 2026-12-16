# Spec Delta

## Purpose

Runs everyday requests like scrolling, opening apps or changing volume locally and instantly, in English or Arabic, without asking a model.

## ADDED Requirements

### Requirement: Instant execution
An authorized, unambiguous request that matches a built-in command SHALL execute without a remote call and SHALL start within 50 ms after the final transcript.

#### Scenario: Scroll
- **WHEN** the final transcript is "scroll down"
- **THEN** the focused window scrolls down and no model request is made

### Requirement: Bilingual phrases
Every built-in command SHALL understand English and Arabic, including common Egyptian variants.

#### Scenario: Arabic volume
- **WHEN** the final transcript is "علي الصوت"
- **THEN** the system volume increases by one step

### Requirement: Safe action list only
Direct system actions SHALL be limited to a fixed list (open app, open URL, open file or folder, volume, media play/pause/next, switch window) and SHALL NOT run arbitrary shell commands.

#### Scenario: Shell request
- **WHEN** a request asks to run "rm -rf ~"
- **THEN** the request is refused across all routes

### Requirement: App resolution with fallback
"Open X" SHALL resolve X against installed applications by name and keywords, and SHALL open X as a website when no app matches and X looks like a site name.

#### Scenario: Website fallback
- **WHEN** the user says "open youtube" and no YouTube app is installed
- **THEN** youtube.com opens in the default browser

### Requirement: Repeat and adjust
The assistant SHALL support "again", "more" and "a little more" after scroll, zoom and volume commands.

#### Scenario: More
- **WHEN** the user says "a little more" right after "scroll down"
- **THEN** the window scrolls down by a smaller step

### Requirement: Hybrid routing
The router SHALL use deterministic grammar for stop, cancel, numbers and explicit commands. It SHALL abstain on ambiguous intent and require action-safety for every effect. Only eligible complex tasks may reach an enabled planner.

#### Scenario: Quoted instruction
- **WHEN** a speaker says “she said scroll down”
- **THEN** no scroll occurs

#### Scenario: Missing argument
- **WHEN** the intended app is unclear
- **THEN** the assistant asks which app without acting

### Requirement: Evidence before selection
Selection SHALL compare static embeddings, Moonshine intent and planner-only on the same speaker-independent set including negations, quotes and background speech.

#### Scenario: Candidate evaluation
- **WHEN** a semantic route is proposed
- **THEN** results show false executions per 1,000, coverage, argument accuracy and abstention with confidence intervals by language and risk class

### Requirement: Approved aliases
Aliases SHALL require opt-in and explicit approval per app and action, remain local and deletable, and never be inferred automatically.

#### Scenario: Planner success
- **WHEN** a planner completes a single built-in action
- **THEN** no example is saved

#### Scenario: Scope mismatch
- **WHEN** the approved phrase is used in another app or after deletion
- **THEN** the alias does not fire
