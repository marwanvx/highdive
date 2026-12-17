# Tasks

## 1. Audio and VAD

- [x] 1.1 Test push-to-talk defaults and optional hands-free against playback and background speech. Inject drops, xruns, queue overflow and mic changes during negation. Verify repeat prompt, zero actions and recovery. Verified by fake-decoder injection tests and a fake Hotkey adapter. The live GlobalShortcuts bind was not exercised (it would open a new permission dialog). Hands-free does not reject playback (no echo reference).
- [x] 1.2 Expose VAD onset/end events for local decoding; verify unit tests on recorded speech and that 60 s silence produces no request. Events: `Recognizer::on_vad`. Silence is digital zero or white noise near -48 dBFS; louder broadband noise can open the gate.

## 2. Speech-to-text

- [x] 2.1 Extend the walking-skeleton Moonshine wrapper to Arabic and language selection; verify the 12-clip benchmark reproduces 6/6 EN and ≥4/6 AR on the i7-2600
- [x] 2.2 Model setting (tiny/small/medium EN, tiny AR, Whisper) + backlog-adaptive decoding (skip partial updates when behind); verify under a CPU-load test that no model builds a backlog and finals stay ≤ pause + one decode of the tail. Tested installed models only. Small absent, measured scheduling and gate overhead up to 1.99 ms with keyterms beyond the literal bound (see docs/ARCHITECTURE.md).
- [x] 2.3 Add keyterms from app names + command phrases; verify the two Egyptian misses ("انزل لتحت", "اقفل التاب ده") now transcribe correctly
- [x] 2.4 Add model download with resume + checksum and first-run paced benchmark. Verify resume, recommendation and manual override. Resume tested against a local server that drops the connection; no real model was downloaded and the server URL layout is unverified. Only tiny, medium and Arabic have pinned checksums. First run is the explicit `highdive setup voice` command; the daemon does not start it.
- [x] 2.5 Add low-confidence "heard: …" path; verify a test where a garbled clip produces no action. Moonshine exposes no probabilities, so confidence is a plausibility proxy (speech length, letters per second, loops, symbols). It does not catch a fluent hallucination: reversed `scroll down` decoded as "I'm gonna go." and was stopped only because it is not an exact command.
- [ ] 2.6 Build the diverse speaker and microphone matrix in the design. Publish WER, command accuracy, supported limits and paced p50/p95 including the full gate

- [ ] 2.7 Verify turn-based listening makes no network call and adds no usage for an hour of open microphone with silence and short requests, and that only live mode counts audio

## 3. Spoken replies

- [x] 3.1 Implement the TTS trait with local Piper (EN/AR), off by default with a spoken-reply opt-in setting. Verify both voices with the bilingual_pcm smoke test.
- [x] 3.2 Interrupt speech on push-to-talk, hands-free onset or stop. Verified push and stop cancellation in core and a 6.39 ms simulated interruption through child termination. Live mic onset and device buffering remain unmeasured.
