# Tasks

## 1. Artifacts

- [ ] 1.1 Produce a tagged, no-AVX2 x86-64 AppImage and tarball, SHA256SUMS and minisign signatures; run the **AppImage** on QEMU SandyBridge. `.github/workflows/ci.yml` smoke-tests a release-mode CLI, not a bundle. `packaging/` contains a start script and desktop entry, not release artifacts.
- [ ] 1.2 Implement the end-user installer. Verify the checksum and signature **before** installing; the functional acceptance test must refuse a modified artifact. The source-checkout launcher is not this installer.

## 2. First run

- [ ] 2.1 Deliver and exercise the packaged first-run flow: skip all engines, run local English voice and a reflex without an account, try push-to-talk and a model override, then verify provider retention notices and separate plan/sharing consent. Current pieces include Settings, `setup screen`, `setup voice` and opt-in engine config (`crates/core/src/config.rs`). A fresh config uses hands-free activation; launching Highdive does not itself turn on the mic. These pieces do not constitute a tested wizard.
- [x] 2.2 Resume and verify model downloads with progress. `highdive setup voice download tiny|medium` reports each file; `crates/voice/src/models.rs` uses a partial file and HTTP Range, restarts cleanly if Range is unsupported and checks size and pinned SHA-256 before install. Same-module tests `resumes_with_a_range_request_after_a_dropped_connection`, `server_without_range_support_restarts_cleanly` and `wrong_checksum_never_installs_the_file` cover interrupted downloads and invalid bytes. This is CLI file-level progress, not a graphical progress bar.

## 3. Updates and release evidence

- [ ] 3.1 Add signed self-update, asking separately **before download and before restart**. Test acceptance of a valid signature and refusal of an invalid one. Model-file checksums in 2.2 are not updater verification.
- [ ] 3.2 Exercise signed key rotation/revocation, an older signed manifest, and a failed post-update health check. Verify rollback restores the last verified local build without lowering the highest accepted release counter.
- [ ] 3.3 Publish clean install, wizard, real scroll and recovery results for every combination required by the [design](design.md), including real X11 and sandboxed apps. [Compatibility](../../../docs/COMPATIBILITY.md) records current source-build and isolated tests, not a packaged release matrix.
- [ ] 3.4 Test local crash summary preview, cancel and export with seeded private values; verify redaction and zero automatic transmissions. `crates/core/tests/content.rs` and `egress.rs` cover opt-in diagnostics and network boundaries, not a user-facing crash export flow.
