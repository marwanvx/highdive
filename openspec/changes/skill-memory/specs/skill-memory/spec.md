# Spec Delta

## Purpose

Acceptance criteria for a post-beta feature, not a description of current behavior. The [five tasks](../../tasks.md) cover learning, storing and replaying local workflow templates; none is implemented.

## ADDED Requirements

### Requirement: Learn verified tasks
The assistant SHALL save only explicitly approved, fully verified local templates with learning enabled and app/action scope. It SHALL exclude screen content, transcripts and filled arguments.

#### Scenario: Successful task
- **WHEN** "open my GitHub notifications" completes without explicit save approval
- **THEN** no skill is saved

### Requirement: Local replay
A request matching a saved skill SHALL be replayed without a model call only while action-safety authorizes each step and every step's target and expected check still match the screen.

#### Scenario: Repeat request
- **WHEN** the user repeats "open my GitHub notifications" the next day
- **THEN** while targets still match and each effect is authorized, the steps replay locally and verify each effect; saved templates never carry forward an approval

### Requirement: Fallback on mismatch
When a replayed step's target is missing or its check fails, the assistant SHALL pause and require fresh routing and consent before the agent continues.

#### Scenario: Page changed
- **WHEN** the saved control cannot be resolved
- **THEN** no further action runs and the template stays unchanged

### Requirement: User control of skills
The user SHALL be able to list, rename and delete skills, and skills SHALL never leave the computer.

#### Scenario: Delete
- **WHEN** the user deletes a skill
- **THEN** the deleted workflow cannot replay
