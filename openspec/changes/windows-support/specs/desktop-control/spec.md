## MODIFIED Requirements

### Requirement: Supported sessions
Highdive SHALL run tasks on GNOME Wayland, X11 and Windows (Windows 10 version 2004 or newer, x86-64) and SHALL refuse other compositors and older Windows versions by name, saying what is missing.

#### Scenario: KDE Wayland
- **WHEN** a task starts on KDE Wayland
- **THEN** it is refused with the reason

#### Scenario: Old Windows
- **WHEN** a task starts on a Windows version older than 2004
- **THEN** it is refused, naming the version needed

### Requirement: Only the focused window is shared
Model frames SHALL show only the focused window, with windows above it and Highdive's own drawings blacked out. On GNOME, notifications and password fields that accessibility reports SHALL be masked too; on Windows, password fields that accessibility reports SHALL be masked. X11 does not mask password fields. A point under a mask or another window SHALL be refused.

#### Scenario: Bar over the window
- **WHEN** the bar covers part of the window
- **THEN** that area is blacked out in the model frame

#### Scenario: Password field on Windows
- **WHEN** the focused Windows app reports a password field
- **THEN** the model frame does not show its content

### Requirement: Layout-aware typing
Shortcuts SHALL follow the active keyboard layout, on Windows that of the window receiving them. Text SHALL follow the layout too, except on Windows, where any Unicode text can be sent directly. Text that cannot be produced SHALL be refused, never approximated or pasted.

#### Scenario: Missing character
- **WHEN** a character cannot be typed under the layout
- **THEN** the text is refused and the clipboard is untouched

#### Scenario: Other script on Windows
- **WHEN** the agent types Arabic text while a US layout is active on Windows
- **THEN** the field receives exactly that text

## ADDED Requirements

### Requirement: Windows hidden from capture
When the focused window excludes itself from screen capture, Highdive SHALL share no frame of that area and SHALL say that the window cannot be seen.

#### Scenario: Protected app
- **WHEN** the focused Windows app hides itself from capture
- **THEN** the model gets the reason and never a picture of what lies behind it

### Requirement: Input is checked, not assumed
On Windows, input SHALL be sent only if the target window is still in front, unmoved and untouched by the user since the model saw it. When nothing shows that an input arrived, the result SHALL say it is not confirmed, and the input SHALL NOT be repeated automatically.

#### Scenario: User clicked meanwhile
- **WHEN** the user clicks in the window after the last frame
- **THEN** the next input is held back until the model has a new view

#### Scenario: Characters lost
- **WHEN** the field shows less text than was typed
- **THEN** the result reports the difference and nothing is typed again by itself

### Requirement: Unresponsive apps
An app that does not answer SHALL NOT block the assistant. Reading its controls SHALL end at a time limit, and Stop SHALL keep working meanwhile.

#### Scenario: Frozen app
- **WHEN** the focused app is frozen
- **THEN** the step ends within its limit, says the app does not answer, and Stop still works
