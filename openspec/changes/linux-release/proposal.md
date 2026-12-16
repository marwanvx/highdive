# Proposal

## Why

Installation and first-run problems are the most reported pain across clones (freefall #920/#925/#883, opensky #110/#157). Version 1 must install in one step on Linux and guide the user through permissions and models.

## What Changes

- AppImage and tarball for x86-64 (no-AVX2 safe), plus an install script that verifies checksums.
- Accessible wizard with resumable models and an engine choice (the user's Codex by default, or BYOK). Nothing is shared before consent.
- Signed updates with rollback, key rotation and downgrade protection.
- Previewable local crash reports, zero automatic telemetry and a published Linux test matrix.

## Capabilities

### New Capabilities
- `distribution`: how users install, set up and update the assistant on Linux.

### Modified Capabilities

## Impact

Release CI workflow, signing key (owner secret), install script, wizard screens in `crates/ui`.
