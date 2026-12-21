# Proposal

## Why

Highdive is open-source software for people on many systems and in many languages, but recognition, OCR, reflexes and the reply voice were English only, and every model file was pinned from one machine's copies. A speaker of Spanish, Arabic or Japanese could not use the voice features at all, and a user with another cache directory got two cache trees.

## What Changes

- One `voice_language` setting. Empty means automatic: the system locale, or English when no local speech model exists for it.
- Moonshine models are chosen per language from the vendor's published list, with the nearest published size when the chosen one does not exist, and a clear error when the language has none.
- Whisper receives the language; Deepgram Flux stays English only and says so.
- OCR uses the language and English, from pinned data or Tesseract's own installed data.
- Reflex and yes/no phrases are data files per language; English is always active.
- Spoken replies use a Piper voice for the language and stay silent when there is none or the text is in a script the voice cannot read.
- Pins are per published file and cover every language. Moonshine's library comes from the vendor's wheel for the CPU. Every cache honours `XDG_CACHE_HOME` and `XDG_DATA_HOME`.
- Settings shows the choice and what exists and is installed for it; `highdive setup voice languages` prints the same.

## Capabilities

### New Capabilities
- `voice-languages`: the language setting and what it drives.

### Modified Capabilities

## Impact

`crates/core` (`language.rs`, `languages.tsv`, `reflexes/`, `commands.rs`, `config.rs`), `crates/voice` (`models.rs`, `library.rs`, `speech.rs`, the manifests), `crates/agent/src/ocr.rs`, `crates/cli` (`setup.rs`, `router.rs`), `crates/ui` (`VoiceSettings.qml`). [Voice languages](../../../docs/COMPATIBILITY.md#voice-languages) lists what exists per language and the genuine gaps.
