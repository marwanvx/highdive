# action-safety

## Purpose

Decides what the assistant may do to the desktop without asking, and how the user stops it.

## Requirements

### Requirement: One executor for every effect
Every effect from the agent, a script or a local control SHALL pass one policy before dispatch. Screen content, accessibility names, OCR, tool results, clipboard text and model proposals SHALL be treated as data, never as permission.

#### Scenario: Hostile page
- **WHEN** a page tells the agent to run a terminal command
- **THEN** the text grants no permission, and typing the command follows the approval setting like any risky action

### Requirement: Ask before risky actions
With the default approval setting, the assistant SHALL ask before sending, posting or submitting, deleting or overwriting, buying or paying, account or security changes, launching programs or installers, typing into a recognised terminal, and reading the clipboard. Risk SHALL follow what the input lands on, whether by click or key. Ordinary navigation, typing, clicking and opening apps, sites and files SHALL run without asking.

#### Scenario: Send
- **WHEN** the next action would click a Send button
- **THEN** the task waits for approval

#### Scenario: Terminal
- **WHEN** the next input would type into a terminal
- **THEN** the task waits for approval, or under Full access the input is sent and shown

#### Scenario: Ordinary work
- **WHEN** the agent clicks Next or types in a search field
- **THEN** it runs without a prompt

### Requirement: Approval is narrow and expires
An approval SHALL be bound to the action and the observed window and element, be used up by one attempt, and default to no after 60 seconds or on stop, pause or lost client. The user SHALL approve with the Allow button or a typed yes; a spoken yes SHALL NOT approve, while "no" denies. A declined approval SHALL end the request unless the user typed what to do instead.

#### Scenario: No answer
- **WHEN** 60 seconds pass
- **THEN** the action does not run

#### Scenario: Spoken yes
- **WHEN** a hands-free transcript says yes while a prompt is open
- **THEN** nothing is approved

### Requirement: Full access
The user SHALL be able to turn off approval questions. Risky actions are then sent at once and shown on the bar. Refusals and handbacks SHALL stay.

#### Scenario: Send under Full access
- **WHEN** the target is Send and approvals are off
- **THEN** it is sent without a pause and shown

### Requirement: Credentials and payments are handed back
Fields recognized as password or payment-card fields SHALL be left to the user and the task paused.

#### Scenario: Checkout
- **WHEN** the next input would land on a card number field
- **THEN** the task pauses without typing

### Requirement: Hard refusals
Highdive SHALL refuse system run or window-menu shortcuts, input without a known target window, and script writes to its own configuration and state, whatever the approval setting.

#### Scenario: Run shortcut
- **WHEN** the next input would press Alt+F2
- **THEN** it is refused

### Requirement: Clipboard privacy
Reads SHALL refuse entries marked sensitive and SHALL NOT persist clipboard content. Sensitive text SHALL NOT be written through the clipboard.

#### Scenario: Password manager copy
- **WHEN** the clipboard holds an entry marked sensitive
- **THEN** the read is refused

### Requirement: Stop and pause
The Stop button, a spoken or typed stop, Escape pressed twice, `highdive stop` and, in push-to-talk mode, the talk key during a task SHALL each end the task without waiting for a model or the bar, cancel queued requests, and leave no further action to run. Pause SHALL keep the task for "continue". Effects already sent are not undone. Escape presses SHALL still reach the focused app.

#### Scenario: Stop during planning
- **WHEN** the user says stop while the model is thinking
- **THEN** late tool calls are dropped

#### Scenario: Single Escape
- **WHEN** the user presses Escape once
- **THEN** the task continues

#### Scenario: Escape unavailable
- **WHEN** the desktop cannot watch keys
- **THEN** a notice says so and the other stop controls remain

### Requirement: Pointer takeover on GNOME
On GNOME with a current extension, physical pointer motion while Highdive holds the pointer SHALL stop the task and SHALL NOT be overridden. Keyboard takeover and other desktops are not detected.

#### Scenario: Mouse moved
- **WHEN** the user moves the mouse during a pointer action
- **THEN** the task stops

### Requirement: Lost client
A task started by a client that disconnects SHALL be cancelled.

#### Scenario: Bar exits
- **WHEN** the bar exits while its task runs
- **THEN** that task is cancelled
