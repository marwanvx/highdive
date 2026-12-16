# Design

## Context

Owner's internet is slow and drops downloads (observed: pip 6.6/20 MB failure, Electron and Whisper downloads); model files must resume. CPU without AVX2.

## Goals / Non-Goals

**Goals:** AppImage + tarball, signed manifests, wizard, resumable downloads, self-update.
**Non-Goals:** Flatpak/Snap (portal behaviour differs; later), Windows/macOS installers (v2).

## Decisions

- **AppImage bundling Qt and the GNOME extension;** the wizard installs/enables the extension with user consent.
- **minisign signatures** for manifests and artifacts; public key embedded in the binary.
- **self_update** crate with our signed manifest; ask before download and restart.
- **Downloads:** HTTP range resume + SHA-256 per file; mirrors list for models.

## Risks / Trade-offs

- [AppImage FUSE missing on some distros] → tarball alternative and `--appimage-extract-and-run` hint in doctor.
- [Signing key loss] → key stored offline by owner; rotation documented privately.
