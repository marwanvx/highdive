## Context

Nothing is packaged yet: `./run` starts a checkout. Model downloads already resume and verify.

## Goals / Non-Goals

Target x86-64 with AVX and without AVX2. Flatpak, Snap, Windows and macOS installers are out of scope.

## Decisions

- AppImage bundling Qt and the GNOME extension, plus a tarball (and `--appimage-extract-and-run`) for systems without FUSE. The wizard asks before enabling the extension.
- minisign signatures with an embedded trust root; the root key stays offline for rotation and revocation.
- Updates ask before download and again before restart, stage atomically and keep the last working build. A failed health check restores it without lowering the highest accepted release counter, so an old signed release cannot be replayed.
- First run works without an account: local voice and controls, nothing shared until a provider is chosen.
- Crash summaries are made on request from allow-listed codes and versions, with preview and local export.
