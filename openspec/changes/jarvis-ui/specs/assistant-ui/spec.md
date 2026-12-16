# Spec Delta

## Purpose

Gives the user a polished, always-available interface that shows what the assistant hears, plans and does, in English or Arabic.

## ADDED Requirements

### Requirement: Accessible operation
Setup, status, settings and confirmations SHALL support keyboard-only use, configurable shortcuts, screen reader labels, scalable text, high contrast, reduced motion, non-audio feedback and mixed-direction text before visual polish.

#### Scenario: Arabic confirmation
- **WHEN** a keyboard user reviews an English address in Arabic with sound and animation disabled
- **THEN** the complete address is readable in order and a screen reader announces the effect and labelled choices

### Requirement: Floating bar
The bar SHALL stay above other windows on GNOME, KDE, wlroots and X11, SHALL stay visible while the user speaks and while the assistant works, and SHALL never be captured in frames sent to models.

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

### Requirement: Right-to-left Arabic
When the interface language is Arabic, all layouts SHALL mirror to right-to-left and Arabic text SHALL render with correct shaping.

#### Scenario: Arabic settings
- **WHEN** the user switches the interface to Arabic
- **THEN** the settings window mirrors and all labels show in Arabic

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
