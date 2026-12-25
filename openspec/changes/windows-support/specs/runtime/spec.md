## ADDED Requirements

### Requirement: Private files and keys on Windows
On Windows, configuration, state and the control channel SHALL be usable only by the same user and not over the network, and API keys SHALL be kept in Credential Manager.

#### Scenario: Another account
- **WHEN** another user's process tries to connect to the daemon
- **THEN** it is refused and nothing runs

#### Scenario: Stored key
- **WHEN** the user saves an API key
- **THEN** it is in Credential Manager and in no file

### Requirement: Nothing left running
On Windows, processes started by Highdive for its own work SHALL end when it ends, also after a crash. Apps it opened for the user SHALL stay open.

#### Scenario: Daemon killed
- **WHEN** the daemon is killed during a task
- **THEN** its helper processes end and the user's apps stay
