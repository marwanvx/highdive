# Tasks

## 1. Audio and VAD

- [ ] 1.1 Harden the walking-skeleton mic capture: non-fatal xruns and device switching; verify a test that injects an xrun and capture continues
- [ ] 1.2 Expose VAD onset/end events to the agent (for speculative start); verify unit tests on recorded speech and that 60 s silence produces no request

## 2. Speech-to-text

- [ ] 2.1 Extend the walking-skeleton Moonshine wrapper to Arabic and language selection; verify the 12-clip benchmark reproduces 6/6 EN and ≥4/6 AR on the i7-2600
- [ ] 2.2 Model setting (tiny/small/medium EN, tiny AR, Whisper) + backlog-adaptive decoding (skip partial updates when behind); verify under a CPU-load test that no model builds a backlog and finals stay ≤ pause + one decode of the tail
- [ ] 2.3 Add keyterms from app names + command phrases; verify the two Egyptian misses ("انزل لتحت", "اقفل التاب ده") now transcribe correctly
- [ ] 2.4 Add model download with resume + checksum and first-run model-size benchmark; verify an interrupted download resumes
- [ ] 2.5 Add low-confidence "heard: …" path; verify a test where a garbled clip produces no action
- [ ] 2.6 Record the 40-phrase owner test set (EN + Egyptian Arabic) into the bench; verify `highdive bench` prints WER and latency per language
- [ ] 2.7 Train an Egyptian-Arabic LoRA adapter on owner recordings with Moonshine's LoRA tooling only if Arabic WER on the owner set stays above 15% after keyterms; verify WER before/after on a held-out half

## 3. Spoken replies

- [ ] 3.1 Implement TTS trait with Moonshine TTS (EN/AR), off by default; verify an Arabic reply is produced as audio
- [ ] 3.2 Implement barge-in stop within 200 ms; verify a test that starts speech during playback and measures stop time
