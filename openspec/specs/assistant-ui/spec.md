# assistant-ui

## Purpose

The bar, subtitles, on-screen drawings and Settings.

## Requirements

### Requirement: Floating bar
On GNOME and X11 the bar SHALL stay above other windows without taking focus, show live partial transcripts, task progress and approval prompts, and offer Allow, Deny and Stop. It SHALL be masked from model frames.

#### Scenario: Speaking
- **WHEN** the user is speaking
- **THEN** the bar shows what is being heard

### Requirement: Stop button
The bar SHALL show Stop while the assistant is hearing a request, working, speaking or waiting on the user, and Stop SHALL reach the daemon directly.

#### Scenario: Click Stop
- **WHEN** the user clicks Stop during a task
- **THEN** the task ends

### Requirement: Type or talk
The user SHALL be able to type or speak in the same conversation, and open the text box with a shortcut whether or not the microphone is on. Typed text during a task SHALL correct that task with an API-key provider and queue behind it with Codex; speech queues. Stop, pause and yes or no behave the same typed or spoken, except that only a typed yes approves.

#### Scenario: Typed stop
- **WHEN** the user types "stop" while the agent works
- **THEN** the task stops

### Requirement: Status shape
The bar SHALL show distinct states for idle, listening (following voice level), thinking, acting, paused, done and error, and respect reduced motion.

#### Scenario: Thinking
- **WHEN** a model request is in flight
- **THEN** the thinking state shows

### Requirement: Target marks and drawings
An action through accessibility SHALL ring its element. The agent SHALL be able to draw a circle, arrow, highlight or short label without sending input. Drawings SHALL let clicks through, be excluded from model frames, and go away after a time limit, before the next action, on stop or failure.

#### Scenario: Point at a button
- **WHEN** the agent draws an arrow on Save
- **THEN** no input is sent and the next model frame does not show the arrow

### Requirement: Subtitles
Text replies SHALL appear on the screen, apart from the bar, in a colour, background and size the user can change in Settings or by asking, within size (14 to 48 px) and contrast (4.5:1) limits. The user SHALL be able to drag a reply; later replies appear at that place.

#### Scenario: Move a reply
- **WHEN** the user drags a reply and another one follows
- **THEN** the next one appears where the first was left

#### Scenario: Unreadable style
- **WHEN** the requested colours have too little contrast
- **THEN** the change is rejected with the limits

### Requirement: Settings
Settings SHALL offer provider, key, model, speed and daily cap; voice; approvals, Teach me, pointer speed and shortcuts; subtitle appearance; and storage and privacy information. It SHALL work by keyboard, with accessible labels, and follow the desktop's text scale, high contrast and reduced motion.

#### Scenario: Keyboard use
- **WHEN** the user tabs through Settings
- **THEN** every control is reachable and named
