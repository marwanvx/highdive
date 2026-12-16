# Spec Delta

## Purpose

Runs everyday requests like scrolling, opening apps or changing volume locally and instantly, in English or Arabic, without asking a model.

## ADDED Requirements

### Requirement: Instant execution
A request that matches a built-in command SHALL execute without a model call and SHALL start within 50 ms after the final transcript.

#### Scenario: Scroll
- **WHEN** the final transcript is "scroll down"
- **THEN** the focused window scrolls down and no model request is made

### Requirement: Bilingual phrases
Every built-in command SHALL have English and Arabic phrasings, including common Egyptian variants.

#### Scenario: Arabic volume
- **WHEN** the final transcript is "علي الصوت"
- **THEN** the system volume increases by one step

### Requirement: Safe action list only
Direct system actions SHALL be limited to a fixed list (open app, open URL, open file or folder, volume, media play/pause/next, switch window) and SHALL NOT run arbitrary shell commands.

#### Scenario: Shell request
- **WHEN** a request asks to run "rm -rf ~"
- **THEN** no direct action matches and the request goes to the planner, which has no shell tool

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
