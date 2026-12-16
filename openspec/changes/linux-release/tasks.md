# Tasks

## 1. Artifacts

- [ ] 1.1 Release workflow building AppImage + tarball (no-AVX2) with SHA256SUMS and minisign signatures; verify a tag build produces all files and the qemu SandyBridge smoke test passes on the AppImage
- [ ] 1.2 Install script with checksum + signature verification; verify a test where a modified file is refused

## 2. First run

- [ ] 2.1 Wizard: microphone, screen access, "Sign in with ChatGPT" via Codex (or another engine, skippable), language; verify a scripted run reaches "ready" without an engine and instant commands work
- [ ] 2.2 Resumable, verified model downloads with progress; verify an interrupted download resumes (simulated drop)

## 3. Updates

- [ ] 3.1 Signed self-update that asks before download and restart; verify tests for valid and invalid signatures
- [ ] 3.2 Clean-VM release check on Ubuntu 26.04 GNOME and Kubuntu; verify install → wizard → "scroll down" works on both (manual, recorded)
