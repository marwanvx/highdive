# Design

## Context

Measured 2026-12-16 on the i7-2600 (Google-TTS clips, clean audio, optimistic): Moonshine EN medium-streaming 6/6, residual ~10 ms (two outliers 256/417 ms), load 0.48 s. Wheel ran without SIGILL.

## Goals / Non-Goals

**Goals:** local English streaming STT, VAD gate, keyterms, optional TTS.
**Non-Goals:** speaker identification, wake word (later), language selection or automatic language detection.

## Decisions

- **Moonshine via its C API** (MIT, streaming). Whisper kept as an optional engine only. Alternatives: whisper.cpp (2.7 s in the reference run), cloud STT (cost, privacy).
- **Model choice.** Benchmark available models at microphone pace on first run. Recommend using measured accuracy and tail latency. Let users choose any supported model including Whisper. Skip partial updates under load, never audio.
- **Capture.** Hands-free is the default. It can pick up playback or background speech, so spoken approval requires push-to-talk; the Allow button also works. In push-to-talk mode, only a held key admits audio to the gate. Earshot uses 21 quiet frames of 16 ms. Count the 336 ms gate, queue and final decode from the scheduled last voiced frame. Mark any gap, overflow, xrun or device switch mid-command incomplete, discard partials and ask for repetition.
- **Cost.** Capture, VAD and decoding are local, so turn-based listening costs no tokens or plan usage. Live mode is the only path that streams audio to a provider; local speech-to-text keeps running beside it for spoken reflexes.
- **Speculative final:** request the final transcript during the end-of-speech pause; discard if speech resumes.
- **Keyterms:** feed Moonshine keyterms from installed app names and common English commands; hints do not authorize actions.
- **TTS: local Piper with a verified English voice** behind a trait; cloud voice only after beta with separate consent.

## Risks / Trade-offs

- Synthetic clips are smoke fixtures. Use consented, speaker-disjoint recordings across English accents and speech impairments, using inexpensive and Bluetooth microphones in quiet and noisy rooms. Publish WER, command accuracy, paced p50/p95 by hardware and model, and coverage limits. Keep training outside v1.
