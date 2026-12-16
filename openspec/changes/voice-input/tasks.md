# Tasks

## 1. Audio and VAD

- [ ] 1.1 Test push-to-talk defaults and optional hands-free against playback and background speech. Inject drops, xruns, queue overflow and mic changes during negation. Verify repeat prompt, zero actions and recovery
- [ ] 1.2 Expose VAD onset/end events for local decoding; verify unit tests on recorded speech and that 60 s silence produces no request

## 2. Speech-to-text

- [x] 2.1 Extend the walking-skeleton Moonshine wrapper to Arabic and language selection; verify the 12-clip benchmark reproduces 6/6 EN and ≥4/6 AR on the i7-2600
- [x] 2.2 Model setting (tiny/small/medium EN, tiny AR, Whisper) + backlog-adaptive decoding (skip partial updates when behind); verify under a CPU-load test that no model builds a backlog and finals stay ≤ pause + one decode of the tail. Tested installed models only. Small absent, measured scheduling and gate overhead up to 1.99 ms with keyterms beyond the literal bound (see docs/ARCHITECTURE.md).
- [x] 2.3 Add keyterms from app names + command phrases; verify the two Egyptian misses ("انزل لتحت", "اقفل التاب ده") now transcribe correctly
- [ ] 2.4 Add model download with resume + checksum and first-run paced benchmark. Verify resume, recommendation and manual override
- [ ] 2.5 Add low-confidence "heard: …" path; verify a test where a garbled clip produces no action
- [ ] 2.6 Build the diverse speaker and microphone matrix in the design. Publish WER, command accuracy, supported limits and paced p50/p95 including the full gate

- [ ] 2.7 Verify turn-based listening makes no network call and adds no usage for an hour of open microphone with silence and short requests, and that only live mode counts audio

## 3. Spoken replies

- [ ] 3.1 Implement TTS trait with Moonshine TTS (EN/AR), off by default; verify an Arabic reply is produced as audio
- [ ] 3.2 Implement barge-in stop within 200 ms; verify a test that starts speech during playback and measures stop time
