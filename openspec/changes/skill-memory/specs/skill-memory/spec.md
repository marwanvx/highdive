## ADDED Requirements

### Requirement: Learn verified tasks
With learning enabled, the assistant SHALL save only explicitly approved, fully verified templates, without screen content, transcripts or filled arguments.

#### Scenario: No approval
- **WHEN** a task succeeds and the user does not approve saving
- **THEN** nothing is saved

### Requirement: Local replay
A matching request SHALL replay without a model only while each step is authorized and its target and expected effect match. Approvals SHALL NOT carry over.

#### Scenario: Repeat request
- **WHEN** the user repeats a saved task and targets match
- **THEN** the steps run locally and each effect is verified

### Requirement: Fallback on mismatch
When a target is missing or a check fails, the assistant SHALL pause and leave the template unchanged.

#### Scenario: Page changed
- **WHEN** a saved control cannot be found
- **THEN** no further step runs

### Requirement: User control
The user SHALL be able to list, rename and delete templates, which never leave the computer.

#### Scenario: Delete
- **WHEN** the user deletes a template
- **THEN** it cannot replay
