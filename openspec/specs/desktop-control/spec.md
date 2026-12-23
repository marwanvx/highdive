# desktop-control

## Purpose

Sees the focused window and sends input to it on GNOME Wayland and X11.

## Requirements

### Requirement: Supported sessions
Highdive SHALL run tasks on GNOME Wayland and X11 and SHALL refuse other compositors by name, saying what is missing.

#### Scenario: KDE Wayland
- **WHEN** a task starts on KDE Wayland
- **THEN** it is refused with the reason

### Requirement: Saved screen and input grant
On Wayland the user's RemoteDesktop grant SHALL be saved and restored without a new dialog; a partial or non-persistent grant SHALL be refused, and `highdive setup screen` SHALL request a new one.

#### Scenario: Second session
- **WHEN** a valid saved grant exists
- **THEN** capture and input start without a dialog

#### Scenario: Grant revoked
- **WHEN** restoring fails
- **THEN** the user is told to run setup again

### Requirement: Fresh frames
A frame for an action or a model SHALL be recent (100 ms, longer on slow machines) or refused. A black frame is valid. A failed DMA-BUF path SHALL fall back to shared memory.

#### Scenario: Silent stream
- **WHEN** the stream delivers no frame
- **THEN** it is restarted and no stale frame is used

### Requirement: Only the focused window is shared
Model frames SHALL show only the focused window, with windows above it and Highdive's own drawings blacked out. On GNOME, notifications and password fields that accessibility reports SHALL be masked too. X11 does not mask password fields. A point under a mask or another window SHALL be refused.

#### Scenario: Bar over the window
- **WHEN** the bar covers part of the window
- **THEN** that area is blacked out in the model frame

### Requirement: Pointer, keyboard and scroll
The assistant SHALL click (left, right, middle, double), hover, drag along a path, press and hold keys, type Unicode text and scroll in the focused window.

#### Scenario: Click
- **WHEN** the agent clicks a point
- **THEN** the app under that point receives it

### Requirement: Accessibility before pointer
Actions aimed at an element SHALL use accessibility where the app supports it, under the same approvals, and fall back to the pointer. A set value or selection SHALL be read back.

#### Scenario: Element click
- **WHEN** the agent clicks a numbered button that exposes an action
- **THEN** the pointer does not move

### Requirement: Layout-aware typing
Text and shortcuts SHALL follow the active keyboard layout. Text that the layout cannot produce SHALL be refused, never approximated or pasted.

#### Scenario: Missing character
- **WHEN** a character cannot be typed under the layout
- **THEN** the text is refused and the clipboard is untouched

### Requirement: Coordinates
Input and capture SHALL share one transform across scales, signed origins, rotation and several monitors. A layout change SHALL invalidate targets.

#### Scenario: Monitor unplugged
- **WHEN** the layout changes between seeing and clicking
- **THEN** the click is refused

### Requirement: Element map
For apps with accessibility, the assistant SHALL list visible controls with role and name, placed correctly against the window, bounded in time and count, with a cut-off list marked partial. Password fields SHALL NOT be listed. Without a reliable window match there SHALL be no map.

#### Scenario: Slow app
- **WHEN** the walk exceeds its time budget
- **THEN** what was found is returned, marked partial

### Requirement: Element numbers
The model SHALL be able to act by element number. A number names the element last shown; it SHALL be found again at each use and refused as stale when the window changed or the element cannot be told apart. On Wayland the numbers are drawn on the model's frame.

#### Scenario: Rebuilt list
- **WHEN** the app rebuilds and two controls now share the name
- **THEN** the number is refused

### Requirement: Vision without elements
When a window exposes no elements the model SHALL aim at points of the screenshot.

#### Scenario: Game window
- **WHEN** the focused window has no accessible controls
- **THEN** the request proceeds with points

### Requirement: Pointer speed
A setting SHALL choose pointer travel from instant to slow. It SHALL NOT affect authorization or success. Element actions do not move the pointer, and a drag takes a short minimum time.

#### Scenario: Slow
- **WHEN** speed is slow and the agent clicks a point
- **THEN** the pointer glides to it
