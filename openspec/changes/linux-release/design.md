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
- Keep an offline trust root for signed, versioned key rotation and revocation. Reject retired keys and stale manifests. Persist the highest accepted release counter separately from the active build. Stage verified updates atomically and retain the last verified working build. A failed health check restores only that local copy without lowering the counter.

## Beta gates

- Wizard defaults to nothing shared, push-to-talk and learning off. Offer the measured speech model with override. Recommend the user's installed Codex (ChatGPT plan) when found, else Sign in with ChatGPT or BYOK with provider retention and separate sharing consent. Skipping the engine step leaves reflexes working and everything else asks for an engine.
- Run clean installs on Ubuntu GNOME, Fedora, Debian stable, Arch and Kubuntu. Include GNOME and KDE Wayland and real X11. Cross-check capture and UI independently on Intel, NVIDIA proprietary, AMD, hybrid and software rendering. Publish actual distro, desktop, portal, driver, scale and app backend combinations, failures and gaps.
- Generate crash summaries locally on request from allowlisted error codes and versions. Strip paths, identifiers, credentials and content. Preview before optional local export. Never send telemetry.
