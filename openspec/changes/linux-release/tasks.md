# Tasks

## 1. Artifacts

- [ ] 1.1 Release workflow building AppImage + tarball (no-AVX2) with SHA256SUMS and minisign signatures; verify a tag build produces all files and the qemu SandyBridge smoke test passes on the AppImage
- [ ] 1.2 Install script with checksum + signature verification; verify a test where a modified file is refused

## 2. First run

- [ ] 2.1 Verify account-free local voice and commands after skipping ChatGPT and BYOK. Test push-to-talk, model override, plan consent and retention notices
- [ ] 2.2 Resumable, verified model downloads with progress; verify an interrupted download resumes (simulated drop)

## 3. Updates

- [ ] 3.1 Signed self-update that asks before download and restart; verify tests for valid and invalid signatures
- [ ] 3.2 Test key rotation, revoked signatures, older signed manifests and failed health checks. Verify rollback preserves downgrade protection
- [ ] 3.3 Publish clean install, wizard, real scroll and recovery results on the full design matrix including real X11 and sandboxed target apps
- [ ] 3.4 Seed secrets and user content in failures. Verify redacted local preview, cancel and export with zero outbound telemetry
