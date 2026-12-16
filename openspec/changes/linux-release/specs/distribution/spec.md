# Spec Delta

## Purpose

Lets a Linux user install, set up and keep the assistant updated in a few clicks, with every download verified.

## ADDED Requirements

### Requirement: Verified install
Every release artifact SHALL be published with checksums and a signature, and the install script SHALL refuse to install a file that fails verification.

#### Scenario: Tampered download
- **WHEN** the downloaded AppImage does not match the published checksum
- **THEN** the install script stops and installs nothing

### Requirement: First-run setup
On first start the assistant SHALL guide the user through microphone, screen access, engine choice (defaulting to signing in with ChatGPT through Codex) and language, and SHALL be usable for instant commands before any engine is set up.

#### Scenario: No key yet
- **WHEN** the user skips the engine key
- **THEN** voice and instant commands work and model requests explain how to add a key

### Requirement: Resumable model downloads
Model downloads SHALL resume after interruption and SHALL be verified before use.

#### Scenario: Connection drops
- **WHEN** the connection drops at 60% of a model download
- **THEN** the next attempt continues from 60% and the model is used only after its checksum matches

### Requirement: Safe updates
The assistant SHALL ask before downloading an update and before restarting, and SHALL only apply updates whose signature verifies.

#### Scenario: Unsigned update
- **WHEN** an update manifest signature does not verify
- **THEN** the update is refused and the user is told
