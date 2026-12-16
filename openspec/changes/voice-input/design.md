# Design

## Context

Measured 2026-12-16 on the i7-2600 (Google-TTS clips, clean audio, optimistic): Moonshine EN medium-streaming 6/6, residual ~10 ms (two outliers 256/417 ms), load 0.48 s; AR tiny-streaming 4/6 exact (misses: Egyptian phrases), 0.11-0.2 s. Wheel ran without SIGILL.

## Goals / Non-Goals

**Goals:** local EN/AR streaming STT, VAD gate, keyterms, optional TTS.
**Non-Goals:** speaker identification, wake word (later), languages beyond EN/AR in v1.

## Decisions

- **Moonshine via its C API** (MIT, streaming, Arabic). Whisper kept as an optional engine only. Alternatives: whisper.cpp (2.7 s, weak Arabic here), cloud STT (cost, privacy).
- **Every model works, the user picks:** all Moonshine models (tiny, small, medium; English and Arabic) and Whisper are selectable in settings, no auto-pick. The pipeline adapts to model speed: when decoding falls behind real time it skips partial updates and decodes only what the final needs, so a slower model costs accuracy-for-time trade-offs the user chose, never a growing backlog.
- **VAD: earshot** (pure Rust); xruns are non-fatal (DeskDive #1).
- **Speculative final:** request the final transcript during the end-of-speech pause; discard if speech resumes.
- **Dialect adapter (conditional):** Moonshine ships LoRA/fine-tune tooling; train a small Egyptian adapter only if keyterms leave Arabic WER above 15% on the owner set. Measure before building.
- **Keyterms:** feed Moonshine keyterms from installed app names and the instant-command phrase list (EN + Egyptian/MSA Arabic).
- **Language auto mode:** run the language picked last; switch when the other model's partial is clearly better (measure; may stay manual in v1).
- **TTS: Moonshine TTS** (EN/AR) behind a trait; cloud voice when Gemini Live is the engine.

## Risks / Trade-offs

- [Real microphone audio worse than test clips] → build a 40-phrase recorded test set (owner's voice, EN + Egyptian Arabic) and track WER in CI-free local bench.
- [Arabic dialect errors] → keyterms first; fine-tune later if WER stays high.
