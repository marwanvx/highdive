# Spec Delta

## Purpose

Lets the assistant learn tasks it completed successfully and repeat them locally and quickly, falling back to the model when the screen differs.

## ADDED Requirements

### Requirement: Learn verified tasks
After a task completes with every step verified, the assistant SHALL save it as a local skill, and SHALL NOT save tasks that failed, were stopped, or included irreversible actions without the user's approval to save.

#### Scenario: Successful task
- **WHEN** "open my GitHub notifications" completes with all steps verified
- **THEN** a skill for that request is saved locally

### Requirement: Local replay
A request matching a saved skill SHALL be replayed without a model call while every step's target and expected check still match the screen.

#### Scenario: Repeat request
- **WHEN** the user repeats "open my GitHub notifications" the next day
- **THEN** the steps replay without a model request and finish faster than the first run

### Requirement: Fallback on mismatch
When a replayed step's target is missing or its check fails, the assistant SHALL stop the replay and continue with the model from the current screen.

#### Scenario: Page changed
- **WHEN** the site renamed the "Notifications" link
- **THEN** replay stops at that step and the model completes the task, and the skill is updated after success

### Requirement: User control of skills
The user SHALL be able to list, rename and delete skills, and skills SHALL never leave the computer.

#### Scenario: Delete
- **WHEN** the user deletes a skill
- **THEN** the next matching request uses the model
