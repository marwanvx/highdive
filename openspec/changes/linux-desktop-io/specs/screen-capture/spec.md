# Spec Delta

## Purpose

Gives the assistant fresh, accurate images of the user's screen while keeping its own overlay and excluded content out of them.

## ADDED Requirements

### Requirement: Ask for screen access once
The assistant SHALL request screen and input access through the desktop's official permission flow at most once, and SHALL reuse the granted permission on later sessions until the user revokes it.

#### Scenario: Second session
- **WHEN** the user granted access with "remember" and starts a new session
- **THEN** capture starts without a permission dialog

#### Scenario: Revoked
- **WHEN** the user revokes access in system settings
- **THEN** the next request shows the permission dialog again and doctor reports access as missing until granted

### Requirement: Fresh frame on demand
The assistant SHALL provide a frame no older than 100 ms when an action or model request asks for one.

#### Scenario: Action start
- **WHEN** the planner requests the screen right before a click
- **THEN** the frame returned was captured within the last 100 ms

### Requirement: Own overlay excluded
Frames sent to any model SHALL NOT contain the assistant's own bar or overlay.

#### Scenario: Bar visible
- **WHEN** the assistant bar is on screen while a frame is captured for the model
- **THEN** the area of the bar is masked or excluded in the frame the model receives

### Requirement: Capability report
The assistant SHALL report which capture and input features the current desktop supports and SHALL explain unsupported ones in doctor.

#### Scenario: Unsupported compositor
- **WHEN** the assistant runs on Sway in v1
- **THEN** doctor states that Sway support is planned, names what works (nothing is silently disabled) and the assistant does not crash
