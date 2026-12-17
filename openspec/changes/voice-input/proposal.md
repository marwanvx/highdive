# Proposal

## Why

Speech must work across speakers and recording conditions. Missing even one word can reverse an instruction.

## What Changes

- Hands-free by default, optional push-to-talk and repeat on incomplete audio.
- Local EN/AR streaming with a first-run recommendation, free model choice and speaker-independent paced benchmarks.
- Command keyterms (app names, reflex phrases) to cut dialect and name errors.
- Optional spoken replies in English and Arabic, off by default and enabled only by user choice.

## Capabilities

### New Capabilities
- `voice-input`: turning the user's speech into text requests, locally and quickly.
- `spoken-replies`: speaking the assistant's short replies aloud.

### Modified Capabilities

## Impact

Extends `crates/voice` (cpal, earshot VAD, Moonshine C API); model download on first run (~40 MB Arabic tiny, ~260 MB English medium or smaller variant).
