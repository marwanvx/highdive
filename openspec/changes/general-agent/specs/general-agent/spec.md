# Spec Delta

## Purpose

The agent operates any application through generic tools, and its progress is measured across many applications.

## ADDED Requirements

### Requirement: App-independent behavior
The agent SHALL NOT contain behavior, tools or instructions that apply to a single task, application or dialog.

#### Scenario: Saving a file
- **WHEN** the user asks to save text as a file in an app
- **THEN** the agent saves through that app's own interface with the generic tools, and no tool writes the file directly

### Requirement: Windows opened by the agent
A window that appears and takes focus because of the agent's own input SHALL become the input target only after a fresh view of it, whatever application or dialog it is.

#### Scenario: A dialog opens
- **WHEN** the agent presses a shortcut and a dialog takes focus
- **THEN** the next input waits for a fresh view of the dialog and then goes to it

### Requirement: Measured progress
Engine and default changes SHALL be justified by the pass rate of the multi-app task suite.

#### Scenario: Choosing an engine
- **WHEN** two engines are compared
- **THEN** both run the same suite and the higher pass rate decides
