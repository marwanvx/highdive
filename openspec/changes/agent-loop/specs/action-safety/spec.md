# Spec Delta

## Purpose

Keeps the user in control: the assistant stops when the user really takes over or asks it to, and asks before irreversible actions, without needless pauses.

## ADDED Requirements

### Requirement: Real takeover only
The assistant SHALL pause when the user moves the mouse deliberately or types, and SHALL NOT pause because of its own synthetic input, small pointer drift under 20 logical pixels, or the user clicking its own bar.

#### Scenario: Own Enter key
- **WHEN** the assistant presses Enter to submit a form
- **THEN** it does not pause

#### Scenario: User types
- **WHEN** the user types a letter while the assistant works
- **THEN** the assistant pauses within 100 ms and shows "You took control"

### Requirement: Instant stop
A global stop hotkey SHALL end the current task and release screen access within 200 ms, from any application.

#### Scenario: Stop
- **WHEN** the user presses the stop hotkey during a task
- **THEN** no further action runs and screen sharing ends

### Requirement: Confirm irreversible actions
Before sending messages, purchasing, deleting, publishing or entering credentials, the assistant SHALL describe the exact effect and wait for explicit confirmation that stays visible until answered.

#### Scenario: Send email
- **WHEN** the next action would click Send in an email
- **THEN** the assistant shows what will be sent to whom and waits for confirmation

### Requirement: Stale target check tolerant of animation
Before clicking, the assistant SHALL re-check the target; it SHALL proceed when only hover effects or animation changed and SHALL re-plan when the target is gone or a different window is in front.

#### Scenario: Hover highlight
- **WHEN** the button turns highlighted because the pointer moved over it
- **THEN** the click proceeds

#### Scenario: Dialog appeared
- **WHEN** a new dialog covers the target before the click
- **THEN** the click is not sent and the assistant re-plans from a fresh frame
