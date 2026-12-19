# Design

## Context

Measured 2026-12-16 on the i7-2600 (Google-TTS clips, clean audio, optimistic): Moonshine EN medium-streaming 6/6, residual ~10 ms (two outliers 256/417 ms), load 0.48 s. Wheel ran without SIGILL.

## Goals / Non-Goals

**Goals:** local English streaming STT, VAD gate, keyterms, optional TTS.
**Non-Goals:** speaker identification, wake word (later), language selection or automatic language detection.

## Decisions

- **Moonshine via its C API** (MIT, streaming). Whisper kept as an optional engine only. Alternatives: whisper.cpp (2.7 s in the reference run), cloud STT (cost, privacy).
- **Model choice.** Run the explicit `highdive setup voice` benchmark on installed models at microphone pace. Recommend using measured accuracy and tail latency. Let users choose any supported model including Whisper. Skip partial updates under load, never audio.
- **Capture.** Hands-free is the default. It can pick up playback or background speech; the hands-free router refuses affirmative spoken approvals. Use the Allow button or a typed affirmative on an open prompt. In push-to-talk mode a held utterance may reach the approval router, but pressing the talk key while an active task awaits approval normally stops that task before capture. Do not rely on a new press to approve it. In push-to-talk mode, only a held key admits audio to the gate. Earshot uses 21 quiet frames of 16 ms. Count the 336 ms gate, queue and final decode from the scheduled last voiced frame. Mark any gap, overflow, xrun or device switch mid-command incomplete, discard partials and ask for repetition.
- **Cost.** Capture, VAD and decoding are local, so turn-based listening costs no tokens or plan usage. The live-mode requirement is future work. There is no released provider-audio streaming path here; separate consent, concurrent local reflexes and audio accounting must be verified before offering it.
- **Finalization.** The recognizer finishes after the silence gate (or the end of a push-to-talk hold). Issuing a speculative final during the pause and discarding it if speech resumes is a possible optimization, not the current decoder path.
- **Keyterms:** feed Moonshine keyterms from installed app names and common English commands; hints do not authorize actions.
- **TTS.** Local Piper uses the pinned English voice behind the synthesis trait. Missing Piper, voice files or playback tools leave the text reply available. The opt-in PCM test and physical barge-in measurement have separate entries in [tasks.md](tasks.md); a checksum is not evidence of audible playback.

## Risks / Trade-offs

- Synthetic clips are smoke fixtures. Use consented, speaker-disjoint recordings across English accents and speech impairments, using inexpensive and Bluetooth microphones in quiet and noisy rooms. Publish WER, command accuracy, paced p50/p95 by hardware and model, and coverage limits. Keep training outside v1.
