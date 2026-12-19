# Proposal

## Why

Speech must work across speakers and recording conditions. Missing even one word can reverse an instruction.

## What Changes

- Hands-free by default, optional push-to-talk and repeat on incomplete audio.
- Local English streaming with a first-run recommendation, free model choice and speaker-independent paced benchmarks.
- Command keyterms (app names, reflex phrases) to help recognition of commands and names.
- Optional spoken replies in English, on by default when installed.

## Capabilities

### New Capabilities
- `voice-input`: turning the user's speech into text requests, locally and quickly.
- `spoken-replies`: speaking the assistant's short replies aloud.

### Modified Capabilities

## Impact

Extends `crates/voice` (cpal, earshot VAD, Moonshine C API); model downloads are explicit; first-run setup recommends an installed model based on paced English replay.
