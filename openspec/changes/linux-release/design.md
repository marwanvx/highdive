# Design

Highdive currently starts from a source checkout. A checked model download can resume after a network drop; the same claim does **not** apply to application releases. [Tasks](tasks.md) separates the implemented downloader from the unbuilt distribution path.

## Artifacts and updates

Target x86-64 Linux with AVX but no AVX2. Produce an AppImage bundling Qt and the GNOME extension, and a tarball for systems without FUSE. The proposed installer verifies the manifest and artifact before installing. The wizard must ask before enabling the extension. Document the tarball and `--appimage-extract-and-run` fallback for a missing FUSE runtime. Flatpak/Snap and Windows/macOS installers are outside this change.

Use minisign-signed artifacts/manifests with an embedded public trust root. Keep the offline root for signed key rotation and revocation. The proposed updater (original design: `self_update`) must ask before download and again before restart. Reject retired keys and stale manifests. Stage verified updates atomically and keep the last verified working build. If the health check fails, restore only that local copy; never lower the saved highest release counter. These are acceptance requirements, not facilities supplied by the checkout launcher.

## First run and downloads

- The first run must work in English without an engine account. Guide the user through microphone and screen permissions, allow skipping engines, and leave local reflexes available. Explain each provider's retention and request separate sharing consent. Nothing shared and learning off are release defaults. Match the current activation policy: hands-free is the default mode **when listening is explicitly started**; offer push-to-talk as an alternative. Test start, stop and push-to-talk in the packaged wizard rather than treating either mode as an always-on microphone.
- Recommend an installed local Codex session if available, or offer BYOK. Direct ChatGPT sign-in without an installed Codex is a separate future integration, not an available fallback. Allow a measured local speech-model recommendation and an explicit override.
- Model setup saves partial files, resumes using HTTP Range, restarts when the server ignores Range and verifies pinned size and SHA-256 before install. Progress names each file. A selectable mirror list and graphical first-run progress have not been established. See `crates/voice/src/models.rs`.

## Evidence required for beta

1. Publish clean install, first run, real scroll and recovery on Ubuntu GNOME, Fedora, Debian stable, Arch and Kubuntu. Include GNOME/KDE Wayland, real X11 and sandboxed apps. Report distro, desktop, portal, driver, scale and app backend; measure capture and UI separately on Intel, NVIDIA proprietary, AMD, hybrid and software paths. Record failures and missing combinations, not just successes.
2. Offer on-request local crash summaries from allowlisted error codes and versions. Strip personal paths, identifiers, credentials and user content. Support preview, cancel and optional local export without any automatic telemetry.
