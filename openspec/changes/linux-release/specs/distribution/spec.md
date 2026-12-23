## ADDED Requirements

### Requirement: Verified install
Every release artifact SHALL be published with checksums and a signature, and the installer SHALL install nothing that fails verification.

#### Scenario: Tampered download
- **WHEN** the artifact does not match
- **THEN** the installer stops

### Requirement: First-run setup
First start SHALL guide microphone and screen permission, speech model choice and provider choice with retention notices, allow skipping the provider, and share nothing by default.

#### Scenario: No account
- **WHEN** the user skips the provider
- **THEN** voice and local controls work and other requests explain how to enable one

### Requirement: Safe updates
Updates SHALL ask before download and before restart and apply only verified signatures.

#### Scenario: Unsigned update
- **WHEN** the signature does not verify
- **THEN** the update is refused and the user told

### Requirement: Update recovery
Updates SHALL honour key rotation and revocation, reject downgrades and restore the last working build after a failed launch.

#### Scenario: Replay after rollback
- **WHEN** an older signed release is offered
- **THEN** it is not installed

### Requirement: Packaged CPU support
Release builds SHALL run on x86-64 with AVX and without AVX2, including native inference.

#### Scenario: Incompatible library
- **WHEN** a native dependency needs AVX2
- **THEN** the release check fails

### Requirement: Release voice test
Release CI SHALL run paced real models through the live voice action path and check the desktop effect.

#### Scenario: Wrong target
- **WHEN** input is acknowledged but only a background window moves
- **THEN** the job fails

### Requirement: Local crash support
The assistant SHALL offer a redacted crash summary with preview before local export, and send nothing.

#### Scenario: Seeded secrets
- **WHEN** the user previews a summary
- **THEN** no secret, content or personal path appears

### Requirement: Published compatibility
Releases SHALL publish tested distributions, desktops and GPU paths with their limits, and published task-suite results for the default model.

#### Scenario: Partial support
- **WHEN** a combination fails a test
- **THEN** the release notes name it
