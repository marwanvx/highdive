# Proposal

## Why

Voice is the main way users talk to the assistant, and Arabic is a gap no clone covers. Measured on the owner's i7-2600: Moonshine was 6/6 on English commands with about 10 ms left after speech ends (streaming), and 4/6 exact on Arabic in 0.1-0.2 s; Whisper base took about 2.7 s and got 0/6 Arabic exact.

## What Changes

- Microphone capture with voice activity detection that never sends silence anywhere.
- Local streaming speech-to-text for English and Arabic, starting during the end-of-speech pause.
- Command keyterms (app names, built-in phrases) to cut dialect and name errors.
- Optional spoken replies in English and Arabic, off by default.

## Capabilities

### New Capabilities
- `voice-input`: turning the user's speech into text requests, locally and quickly.
- `spoken-replies`: speaking the assistant's short replies aloud.

### Modified Capabilities

## Impact

New crate `crates/voice` (cpal, earshot VAD, Moonshine C API); model download on first run (~40 MB Arabic tiny, ~260 MB English medium or smaller variant).
