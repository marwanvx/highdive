## Why

A source checkout is not an installer. A user needs a verified download, a start that works without an account, and a way back after a failed update.

## What Changes

- Signed AppImage and tarball, verifying installer, signed updates with rollback.
- First-run flow around the existing downloader, consent settings and permission setup.
- Release gates, published Linux matrix, local redacted crash summary. No telemetry.

## Capabilities

### New Capabilities

- `distribution`: packaged install, first run, updates and release evidence.

### Modified Capabilities
