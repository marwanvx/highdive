# Spec Delta

## Purpose

Runs everyday requests like scrolling, opening apps or changing volume locally and instantly, in English or Arabic, without asking a model.

## ADDED Requirements

### Requirement: Instant execution
A request that matches a built-in command SHALL execute without a model call and SHALL start within 50 ms after the final transcript.

#### Scenario: Scroll
- **WHEN** the final transcript is "scroll down"
- **THEN** the focused window scrolls down and no model request is made

### Requirement: Any phrasing
Requests SHALL be understood by meaning, not exact wording: a request that means a built-in action SHALL run it locally when the matcher is confident, and SHALL go to the AI planner otherwise, so no phrasing is ever rejected for using different words.

#### Scenario: Unusual phrasing
- **WHEN** the user says "move the page a bit lower"
- **THEN** the focused window scrolls down without a model request

#### Scenario: Not sure
- **WHEN** a request's meaning is not clearly one built-in action
- **THEN** it goes to the AI planner, which can still use the built-in action as a tool

### Requirement: Learns the user's words
When the planner resolves a request to exactly one built-in action, the assistant SHALL remember that phrasing locally so the same request runs instantly next time.

#### Scenario: Second time
- **WHEN** the user repeats a phrasing that previously went to the planner and became "volume up"
- **THEN** it runs locally without a model request

### Requirement: Bilingual phrases
Every built-in command SHALL understand English and Arabic, including common Egyptian variants.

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
