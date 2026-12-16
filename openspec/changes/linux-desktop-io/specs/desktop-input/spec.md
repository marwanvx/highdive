# Spec Delta

## Purpose

Lets the assistant move the pointer, click, type and scroll on the user's desktop as if the user did it, on the supported Linux desktops.

## ADDED Requirements

### Requirement: Pointer, keyboard and scroll actions
The assistant SHALL move the pointer to a screen position, click (left, right, double), press key combinations, type Unicode text and scroll on GNOME Wayland, KDE Wayland and X11.

#### Scenario: Click on GNOME Wayland
- **WHEN** the agent clicks at a position on a GNOME Wayland session with access granted
- **THEN** the application under that position receives the click at that position

#### Scenario: Arabic text
- **WHEN** the agent types an Arabic sentence into a text field
- **THEN** the field contains exactly that sentence

### Requirement: Correct position under scaling
Actions SHALL land on the intended position on displays with fractional scaling and on multi-monitor layouts including negative coordinates.

#### Scenario: 150% scaling
- **WHEN** the display scale is 150% and the agent clicks a button centre
- **THEN** the click lands within 3 logical pixels of the centre

### Requirement: Own input is distinguishable
The assistant SHALL distinguish its own synthetic input from input made by the user.

#### Scenario: Assistant presses Enter
- **WHEN** the assistant itself presses Enter
- **THEN** takeover detection does not treat it as the user taking control
