# Spec Delta

## Purpose

Gives the user a polished, always-available interface that shows what the assistant hears, plans and does, in English.

These are acceptance requirements, not a list of supported desktops. The current Qt bar uses xcb; GNOME has a separate Shell overlay for target marks and annotations. Native layer-shell, the sharing-on-UI-loss interlock, live audio, and the full accessibility/GPU checks are tracked in [tasks.md](../../tasks.md).

## ADDED Requirements

### Requirement: Accessible operation
Setup, status, settings and confirmations SHALL support keyboard-only use, configurable shortcuts, screen reader labels, scalable text, high contrast, reduced motion, non-audio feedback and mixed-direction text before visual polish.

#### Scenario: Readable confirmation
- **WHEN** a keyboard user reviews a recipient with a mixed-direction display name and an email address with sound and animation disabled
- **THEN** the complete address is readable in order and a screen reader announces the effect and labelled choices

### Requirement: Floating bar
The bar SHALL stay above other windows on GNOME, KDE, wlroots and X11, SHALL stay visible while the user speaks and while the assistant works, SHALL have a visible stop button while the assistant works and SHALL never be captured in frames sent to models.

#### Scenario: Speaking
- **WHEN** the user is speaking a request
- **THEN** the bar stays visible and shows live subtitles of what is being heard

### Requirement: Voice orb states
After beta, when motion is enabled, the bar SHALL show distinct animated states for idle, listening (reacting to voice level), thinking, acting and paused.

#### Scenario: Thinking
- **WHEN** animation is enabled and a model request is in flight
- **THEN** the orb shows the thinking animation until the first action starts

### Requirement: Target preview
Before each click the assistant SHALL mark the target on screen and keep the mark until the click happens.

#### Scenario: Click preview
- **WHEN** the assistant is about to click a button
- **THEN** a highlight appears on that button before the click

### Requirement: Smooth on old hardware
Animations SHALL run at 60 fps on the owner's reference machine (i7-2600 with old AMD GPU) or fall back to a simpler style automatically.

#### Scenario: Slow GPU
- **WHEN** the frame rate drops below 40 fps for 2 seconds
- **THEN** the interface switches to the reduced-effects style

### Requirement: Visible sharing
The bar SHALL identify the provider throughout sharing and the core SHALL pause on UI loss.

#### Scenario: UI crash
- **WHEN** the bar disappears during remote planning
- **THEN** sharing and input stop and no action resumes automatically

### Requirement: Annotation overlay
The overlay SHALL render the agent's annotations (circle, arrow, highlight, short text) above all windows without taking input focus, with a GNOME Shell extension on GNOME and a Qt layer-shell or X11 override-redirect window elsewhere. Annotations SHALL never appear in frames sent to models. When a target moves, the overlay SHALL reposition its annotation on the target or clear it.

#### Scenario: Circle on GNOME
- **WHEN** the agent annotates a button on GNOME
- **THEN** the extension draws the circle over the button, the click passes through to the app and the next model frame does not contain it

#### Scenario: Window moved
- **WHEN** the user drags the annotated window
- **THEN** the annotation follows the target or is cleared, and never points at empty space

### Requirement: Subtitles
The bar SHALL show the assistant's text replies as on-screen subtitles whose colour, background and size the user can change by asking the agent or in settings, with contrast and size limits.

#### Scenario: Ask for a style
- **WHEN** the user says "make the text bigger and yellow on black"
- **THEN** the next subtitle appears bigger, yellow on black and the choice is kept

#### Scenario: Reduced motion
- **WHEN** reduced motion is on
- **THEN** subtitles appear and disappear without animation

### Requirement: Type or talk
The bar SHALL contain a text box so the user can type requests as well as speak them, and SHALL let the user switch between typing and talking at any time in the same session and conversation. A typed request SHALL take the same path as a final transcript.

#### Scenario: Switch mid-task
- **WHEN** the user has been talking and then types "now do it again for the next row"
- **THEN** the request continues the same session with the same context and no new consent or restart

#### Scenario: Typed stop
- **WHEN** the user types "stop" while the agent works
- **THEN** it is treated exactly like the spoken reflex

### Requirement: Stop button
A visible stop button SHALL be on the bar whenever the assistant works or listens, reachable by keyboard and screen reader, and SHALL stop through the independent supervisor, not through the UI process alone.

#### Scenario: Click stop
- **WHEN** the user presses the stop button during a task
- **THEN** the task ends within 200 ms

### Requirement: Speed and tier settings
Settings SHALL include pointer speed (slow enough to watch to instant), the speed tier of each engine (faster or smarter) and live mode with its separate audio consent.

#### Scenario: Change pointer speed
- **WHEN** the user moves the pointer speed to instant
- **THEN** the next click jumps to its target without a glide and the value persists
