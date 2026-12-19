# Spec Delta

## Purpose

Lets a Linux user install, set up and keep the assistant updated in a few clicks, with every download verified.

These are packaged-release requirements, not source-install instructions. The implemented CLI model downloader resumes and verifies files; the signed installer, updater, packaged first run and release matrix are still open. See the [task ledger](../../tasks.md).

## ADDED Requirements

### Requirement: Verified install
Every release artifact SHALL be published with checksums and a signature, and the install script SHALL refuse to install a file that fails verification.

#### Scenario: Tampered download
- **WHEN** the downloaded AppImage does not match the published checksum
- **THEN** the install script stops and installs nothing

### Requirement: First-run setup
On first start the assistant SHALL guide the user through microphone, screen access, local model recommendation with override and engine choice (the user's Codex recommended, or BYOK) with nothing shared by default, and SHALL run reflexes before any engine is set up.

#### Scenario: No key yet
- **WHEN** the user skips engine setup without an account
- **THEN** voice and reflexes work and any other request explains how to enable an engine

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

### Requirement: Update recovery
Updates SHALL enforce signed key rotation, reject revoked keys and downgrades and roll back failed launches to the last verified local build.

#### Scenario: Replay after rollback
- **WHEN** an older signed release is offered after recovery
- **THEN** the saved high-water mark prevents installation

### Requirement: Local crash support
The assistant SHALL provide a redacted local crash report with preview before export and zero automatic telemetry.

#### Scenario: Crash with secrets
- **WHEN** the user opens the report
- **THEN** no secrets, content or personal paths appear and nothing is sent

### Requirement: Published compatibility
Releases SHALL publish tested combinations and limits across Ubuntu, Fedora, Debian stable, Arch, GNOME and KDE Wayland, real X11 and the capture and rendering GPU matrix.

#### Scenario: Partial support
- **WHEN** one driver fails a capture test
- **THEN** release notes identify the affected combination and limitation
