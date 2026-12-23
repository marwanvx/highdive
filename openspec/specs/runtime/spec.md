# runtime

## Purpose

The background daemon, its configuration and local interface, diagnostics and measurement.

## Requirements

### Requirement: One daemon
One daemon SHALL run per runtime directory. A second SHALL refuse to start, and launching again while the bar runs SHALL ask that bar to open.

#### Scenario: Second start
- **WHEN** a second daemon is started
- **THEN** it exits saying one is already running

### Requirement: Same-user control only
The control socket SHALL accept only clients of the same user.

#### Scenario: Other user
- **WHEN** another user's process connects
- **THEN** it is refused and nothing runs

### Requirement: Validated configuration
Settings SHALL load from one config file, fill defaults, write the file when missing, and reject invalid values naming the field and allowed values. A change SHALL be validated as a whole, keep comments and be published atomically. API keys SHALL be kept in the keyring.

#### Scenario: Invalid value
- **WHEN** the spend cap is negative
- **THEN** loading fails naming the field

### Requirement: No content on disk
Screen images, audio and transcripts SHALL NOT be written to disk.

#### Scenario: Voice request
- **WHEN** a spoken request is handled
- **THEN** no image, audio or transcript file is created

### Requirement: Doctor
`highdive doctor` SHALL check the desktop session, grant and core dependencies and state how to fix each failure.

#### Scenario: No desktop grant
- **WHEN** access was never granted
- **THEN** the check fails and says to authorise again

### Requirement: Timing
The user SHALL be able to see stage timings of the latest request and the latest agent task, without content. Stages that did not happen SHALL NOT be reported.

#### Scenario: Local control
- **WHEN** the last request used no model
- **THEN** no model timing is shown

### Requirement: Replay benchmark
A bench command SHALL replay versioned fixtures and report per-stage latency with the machine description, and CI SHALL fail when the reflex path exceeds its budget by more than 20%.

#### Scenario: Regression
- **WHEN** the scroll path takes 140% of its budget
- **THEN** the check fails and names the stage

### Requirement: Measured progress
Agent quality SHALL be measured by the pass rate of a multi-app task suite, and engine or default changes justified by it.

#### Scenario: Compare engines
- **WHEN** two engines are compared
- **THEN** both run the same suite

### Requirement: No AVX2 requirement
Builds SHALL NOT require AVX2 or be tuned to the build machine.

#### Scenario: Older CPU
- **WHEN** the release-mode CLI runs on an emulated SandyBridge
- **THEN** it runs without an illegal instruction
