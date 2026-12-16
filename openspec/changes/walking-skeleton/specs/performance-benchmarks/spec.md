# Spec Delta

## Purpose

Makes the assistant's speed and accuracy measurable, reproducible and published, so every change can be checked against real numbers instead of claims.

## ADDED Requirements

### Requirement: Request timeline
Every request SHALL record the duration of each stage (end of speech, transcript final, route decision, capture, first model token, first action, verification) and SHALL show it on demand.

#### Scenario: Show timing
- **WHEN** the user asks for the timing of the last request
- **THEN** the assistant shows each stage with its duration in milliseconds

### Requirement: Reproducible benchmark
A bench command SHALL replay a versioned set of recorded audio clips and screen tasks through the real pipeline and report median and 90th-percentile latency per stage and accuracy per task set.

#### Scenario: Run bench
- **WHEN** the user runs the bench command on the reference machine
- **THEN** it prints per-stage latency and accuracy for English and Arabic sets with the machine description

### Requirement: Latency budget guard
Continuous integration SHALL fail a change that makes the instant-command path more than 20% slower than its budget on the replay set.

#### Scenario: Regression
- **WHEN** a change raises the replayed "scroll down" path from 300 ms to 420 ms
- **THEN** the CI check fails and names the slower stage
