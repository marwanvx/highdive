# Tasks

## 1. Audio and VAD

- [x] 1.1 Test default hands-free and optional push-to-talk behavior with playback and background speech. Inject drops, xruns, queue overflow and mic changes during negation. Verify repeat prompt, zero actions and recovery. Verified by fake-decoder injection tests and a fake Hotkey adapter. The live GlobalShortcuts bind was not exercised (it would open a new permission dialog). Hands-free does not reject playback (no echo reference).
- [x] 1.2 Expose VAD onset/end events for local decoding; verify unit tests on recorded speech and that 60 s silence produces no request. Events: `Recognizer::on_vad`. Silence is digital zero or white noise near -48 dBFS; louder broadband noise can open the gate.

## 2. Speech-to-text

- [x] 2.1 Verify the local Moonshine wrapper against the six English commands on the i7-2600 (Medium: 6/6 on the clean synthetic clips).
- [x] 2.2 Support model choice (Tiny, Small, Medium or Whisper) and skip partial updates under load rather than dropping audio. Paced stress tests cover installed models only; Small was absent. Scheduling and gate overhead are not zero (see docs/ARCHITECTURE.md).
- [x] 2.3 Feed visible app names and command keyterms to Moonshine. The English fixture check compares the whole transcript; model hints do not extend the reflex list.
- [x] 2.4 Add model download with resume + checksum and first-run paced benchmark. Verify resume, recommendation and manual override. Resume tested against a local server that drops the connection; no real model was downloaded and the server URL layout is unverified. Only tiny and medium have pinned checksums. First run is the explicit `highdive setup voice` command; the daemon does not start it.
- [x] 2.5 Add low-confidence "heard: …" path; verify a test where a garbled clip produces no action. Moonshine exposes no probabilities, so confidence is a plausibility proxy (speech length, letters per second, loops, symbols). It does not catch a fluent hallucination: reversed `scroll down` decoded as "I'm gonna go." and was stopped only because it is not an exact command.
- [ ] 2.6 Build the English speaker and microphone matrix in the design. Publish WER, command accuracy, supported limits and paced p50/p95 including the full gate

- [ ] 2.7 Verify turn-based listening makes no network call and adds no usage for an hour of open microphone with silence and short requests, and that only live mode counts audio

## 3. Spoken replies

- [x] 3.1 Implement the TTS trait with local Piper, on by default with a text-only setting. Verify the English voice with the `english_pcm` smoke test.
- [x] 3.2 Interrupt speech on push-to-talk, hands-free onset or stop. Verified push and stop cancellation in core and a 6.39 ms simulated interruption through child termination. Live mic onset and device buffering remain unmeasured.
