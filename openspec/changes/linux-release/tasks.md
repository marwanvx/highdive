## 1. Artifacts

- [ ] 1.1 Tagged AppImage and tarball with SHA256SUMS and minisign signatures; run the AppImage on QEMU SandyBridge, and show that an incompatible native build fails.
- [ ] 1.2 Installer that verifies before installing; a modified artifact is refused.

## 2. First run

- [ ] 2.1 Packaged first-run flow: skip the provider, run local voice and a control, try push-to-talk and a model override; nothing sent before a provider is chosen.

## 3. Release gates

- [ ] 3.1 Release CI with paced real models from the microphone boundary to the action; fail on missing models, recorded finals or no action.
- [ ] 3.2 In a headless compositor where possible, the release voice path moves the focused view and leaves a decoy unchanged; publish hardware evidence for the rest.
- [ ] 3.3 Publish clean install, first run, scroll and recovery on Ubuntu GNOME, Fedora, Debian stable, Arch and Kubuntu, including GNOME and KDE Wayland, real X11 and sandboxed apps (distro, desktop, portal, driver, scale, backend, GPU, failures).

## 4. Updates and support

- [ ] 4.1 Signed self-update, asking before download and before restart.
- [ ] 4.2 Key rotation and revocation, an older signed manifest, and rollback after a failed health check.
- [ ] 4.3 Crash summary preview, cancel and export with seeded private values; no automatic transmission.
