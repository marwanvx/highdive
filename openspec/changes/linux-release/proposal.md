# Proposal

## Why

Installation and first-run problems are the most reported pain across clones (freefall #920/#925/#883, opensky #110/#157). Version 1 must install in one step on Linux and guide the user through permissions and models.

## What Changes

- AppImage and tarball for x86-64 (no-AVX2 safe), plus an install script that verifies checksums.
- First-run wizard: microphone, screen access, engine and key, language, model download with resume.
- In-app updates from signed release manifests.

## Capabilities

### New Capabilities
- `distribution`: how users install, set up and update the assistant on Linux.

### Modified Capabilities

## Impact

Release CI workflow, signing key (owner secret), install script, wizard screens in `crates/ui`.
