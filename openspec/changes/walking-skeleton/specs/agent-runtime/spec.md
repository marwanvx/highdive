# Spec Delta

## Purpose

Defines how the assistant runs as a background process, loads its configuration, reports its own health and accepts commands from local clients.

The CLI daemon, same-user socket, config and core/desktop doctor checks exist. A second daemon refuses to start; a normal desktop launch asks the existing bar to open. Full dependency diagnosis and packaged CPU verification remain release requirements. See the [task ledger](../../tasks.md).

## ADDED Requirements

### Requirement: Single running instance
The assistant SHALL run as one background process per user session and SHALL refuse to start a second instance.

#### Scenario: Second daemon start
- **WHEN** the user starts a second daemon for the same session
- **THEN** it exits with a message saying the daemon is already running

#### Scenario: Desktop launch while running
- **WHEN** the user opens the normal desktop launcher while the existing bar is running
- **THEN** the launcher asks the existing bar to open its input page rather than starting a second daemon

### Requirement: Validated configuration
The assistant SHALL load settings from one user config file, fill missing values with documented defaults, and reject invalid values with the field name and the allowed range.

#### Scenario: Missing file
- **WHEN** no config file exists
- **THEN** the assistant starts with defaults and writes the file with those defaults

#### Scenario: Invalid value
- **WHEN** the config sets the spend cap to a negative number
- **THEN** startup fails with an error naming the field and the allowed range

### Requirement: Health check
The assistant SHALL provide a doctor command that checks each runtime dependency and prints, for every failed check, what is wrong and the exact action that fixes it.

#### Scenario: Missing desktop permission
- **WHEN** the desktop control permission has never been granted
- **THEN** doctor reports the check as failed and names the settings step that grants it

### Requirement: Local control interface
The assistant SHALL accept commands only from local clients owned by the same user and SHALL reject connections from other users.

#### Scenario: Other user
- **WHEN** a process owned by a different user connects to the control interface
- **THEN** the connection is refused and nothing is executed

### Requirement: Runs on CPUs without AVX2
Release builds SHALL run on x86-64 CPUs that support AVX but not AVX2.

#### Scenario: Old CPU
- **WHEN** the release build starts on an Intel i7-2600
- **THEN** it starts and passes doctor without an illegal-instruction crash

### Requirement: No content logs by default
The assistant SHALL NOT write screen images, audio or transcripts to disk unless the user turns on diagnostic logging.

#### Scenario: Default run
- **WHEN** the assistant runs with default settings and handles a voice request
- **THEN** no image, audio or transcript file is created on disk

### Requirement: Diagnostic coverage
Doctor SHALL check microphone, portal, accessibility, models, GPU and engine and distinguish disabled optional features from errors.

#### Scenario: Local install
- **WHEN** no engine is enabled and the microphone is missing
- **THEN** doctor reports the engine as disabled and provides a microphone fix
