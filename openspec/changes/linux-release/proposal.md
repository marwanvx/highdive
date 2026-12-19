# Proposal

## Why

A checkout that runs on the developer's desktop is not yet an installer. A Linux user on an older CPU or an unreliable connection needs a verified download, an account-free starting point, and a way back after a failed update.

## What changes

- Publish a no-AVX2 AppImage and tarball, an installer that verifies checksums and signatures, and a tested signed update/rollback path.
- Build an accessible first-run flow around the existing local model downloader, consent settings and permission setup. Enable local English voice and reflexes even when all engines are skipped.
- Publish a scoped Linux compatibility matrix and allow preview/cancel/local export of a redacted crash summary. No automatic telemetry.

## Capabilities and impact

`distribution` covers packaged install, setup and updates. The CLI already verifies and resumes pinned downloads. Release CI, signing, end-user installation, first-run acceptance, updater and packaged compatibility evidence remain [open](tasks.md). They affect packaging, release operations and the Qt setup flow; current source installation is described in the [README](../../../README.md).
