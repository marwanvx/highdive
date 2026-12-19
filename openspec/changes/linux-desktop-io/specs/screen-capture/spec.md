# Spec Delta

## Purpose

Gives the assistant fresh, accurate images of the user's screen while keeping its own overlay and excluded content out of them.

The requirements include target hardware and sessions. Fake-portal and isolated image tests are not a live combined grant, a physical GPU test or KDE geometry support. See the [task ledger](../../tasks.md).

## ADDED Requirements

### Requirement: Capability-based access
The assistant SHALL probe RemoteDesktop v2 persistence on Wayland and offer re-authorization when restoration fails or sources change.

#### Scenario: Second session
- **WHEN** the user starts a new session with a valid remembered grant and successful restore
- **THEN** capture starts without a permission dialog

#### Scenario: Revoked
- **WHEN** the user revokes access in system settings
- **THEN** the next request shows the permission dialog again and doctor reports access as missing until granted

### Requirement: Fresh frame on demand
The assistant SHALL provide a frame no older than 100 ms or refuse when an action or model request asks for one.

#### Scenario: Action start
- **WHEN** the agent requests the screen right before a click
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

### Requirement: Scoped capture
Sharing SHALL default to the focused window and exclude detectable sensitive fields and notifications from images and metadata.

#### Scenario: Notification over password field
- **WHEN** a filtered frame and element map are prepared
- **THEN** neither contains either private value

### Requirement: GPU fallback
Capture SHALL fall back from DMA-BUF to SHM on negotiation or import failure and reject black or frozen captures across Intel, NVIDIA proprietary, AMD, hybrid and software configurations.

#### Scenario: Frozen fallback
- **WHEN** a controlled change remains invisible after fallback
- **THEN** capture reports failure and supplies no target
