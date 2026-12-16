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

### Requirement: Works in every application
Navigation SHALL be verified by observable movement in the intended view across native Wayland and XWayland Chromium/Electron, Firefox, GTK, Qt, terminals and office suites.

#### Scenario: Chrome
- **WHEN** the agent scrolls down over a page in Google Chrome
- **THEN** the intended scrollable region advances and unrelated views stay put

### Requirement: Correct position under scaling
Actions SHALL land on the intended position on displays with fractional scaling and on multi-monitor layouts including negative coordinates.

#### Scenario: 150% scaling
- **WHEN** the display scale is 150% and the agent clicks a button centre
- **THEN** the click lands within 3 logical pixels of the centre

### Requirement: Own input is distinguishable
The backend SHALL report whether it can reliably distinguish physical and synthetic input.

#### Scenario: Assistant presses Enter
- **WHEN** the assistant itself presses Enter on a proven backend
- **THEN** takeover detection does not treat it as the user taking control

### Requirement: Consistent coordinates
Input and capture SHALL share invertible per-stream transforms for mixed scales, signed origins, rotation, cropping, XWayland and multiple monitors. Geometry changes SHALL invalidate targets.

#### Scenario: Monitor unplugged
- **WHEN** hotplug changes the layout between marking and clicking
- **THEN** the old click is refused and positions are rebuilt

### Requirement: Layout-aware input
Shortcuts and text SHALL be tested separately on AZERTY, QWERTZ, Arabic, dead keys and IME. Sensitive text SHALL never use clipboard fallback.

#### Scenario: Layout changes
- **WHEN** sensitive characters cannot be entered under the new layout
- **THEN** input pauses without touching the clipboard

#### Scenario: Concurrent copy
- **WHEN** a user copies during ordinary paste fallback
- **THEN** the new clipboard value survives
