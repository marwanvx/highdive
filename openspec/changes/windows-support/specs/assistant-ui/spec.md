## ADDED Requirements

### Requirement: Bar on Windows
On Windows the bar SHALL behave as on GNOME and X11: above other windows, without taking focus when shown or clicked, and absent from model frames. Opening its text box SHALL take the keyboard, and closing it SHALL return the keyboard to the window that had it.

#### Scenario: Type a request
- **WHEN** the user types a request in the bar while an app is open and sends it
- **THEN** that app has the keyboard again and is the one the task acts on

#### Scenario: No graphics card
- **WHEN** transparency is unavailable
- **THEN** the bar is opaque and every control still works
