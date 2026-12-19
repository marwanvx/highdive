# Spec Delta

## Purpose

Makes the assistant's speed and accuracy measurable, reproducible and published, so every change can be checked against real numbers instead of claims.

Ordinary replay times only stages the request entered and uses a simulated desktop. A model-free run does not measure speech accuracy. The paced live-action and packaged-inference release gates below remain separate. See the [task ledger](../../tasks.md).

## ADDED Requirements

### Requirement: Request timeline
Every request SHALL record and show the timing of each stage it enters: end of speech, transcript final, route decision, capture, first model token, first action and verification, as applicable. A request that never uses a model SHALL NOT report a fictional first-token duration.

#### Scenario: Show timing
- **WHEN** the user asks for the timing of the last request
- **THEN** the assistant shows each recorded stage with its duration in milliseconds

### Requirement: Reproducible benchmark
A bench command SHALL replay a versioned set of recorded audio clips and screen tasks through the real pipeline and report median and 90th-percentile latency per stage and accuracy per task set.

#### Scenario: Run bench
- **WHEN** the user runs the bench command on the reference machine
- **THEN** it prints per-stage latency and accuracy for the English speech fixtures with the machine description

### Requirement: Latency budget guard
Continuous integration SHALL fail a change that makes the reflex path more than 20% slower than its budget on the replay set.

#### Scenario: Regression
- **WHEN** a change raises the replayed "scroll down" path to 140% of its configured budget
- **THEN** the CI check fails and names the slower stage

### Requirement: Product release tests
Release CI SHALL run paced real models through the same action path as live voice, verify actual desktop effects under a headless compositor where supported and exercise native inference on SandyBridge.

#### Scenario: Missing model
- **WHEN** release replay can only use recorded finals
- **THEN** the job fails

#### Scenario: Wrong target
- **WHEN** a portal acknowledges input but only the background window scrolls
- **THEN** the job fails despite successful injection
