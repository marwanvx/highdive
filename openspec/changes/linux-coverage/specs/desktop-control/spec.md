## ADDED Requirements

### Requirement: KDE Wayland
Highdive SHALL run tasks on KDE Wayland, using KWin for window positions and focus.

#### Scenario: Task on KDE
- **WHEN** a task starts on KDE Wayland
- **THEN** it acts on the focused window

### Requirement: X11 parity
On X11 the assistant SHALL run spoken scroll, mask password fields, draw element numbers under the masks and clear or move drawings when their window moves.

#### Scenario: Password field
- **WHEN** a password field is in the focused window
- **THEN** the model frame does not show it
