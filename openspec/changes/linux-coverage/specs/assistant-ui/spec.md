## ADDED Requirements

### Requirement: Keyboard and screen reader access
Approval and Stop controls SHALL be reachable by keyboard and announced by a screen reader.

#### Scenario: Keyboard approval
- **WHEN** a keyboard user gets a prompt
- **THEN** the effect and labelled choices are announced and selectable

### Requirement: Visible sharing
The bar SHALL name the provider for as long as context is being sent or worked on.

#### Scenario: Remote planning
- **WHEN** a task is being planned
- **THEN** the provider is shown

### Requirement: Bar outside GNOME and X11
On KDE and wlroots the bar and drawings SHALL stay above other windows.

#### Scenario: KDE
- **WHEN** a task runs on KDE
- **THEN** the bar is on top and drawings pass clicks through

### Requirement: Sound cues
The assistant SHALL play local "heard you" and "done" cues with an off switch.

#### Scenario: Switched off
- **WHEN** cues are off
- **THEN** no cue plays

### Requirement: Today's spend
The assistant SHALL show the estimated spend of the current day.

#### Scenario: After a paid task
- **WHEN** the user opens Settings
- **THEN** today's estimate is shown
