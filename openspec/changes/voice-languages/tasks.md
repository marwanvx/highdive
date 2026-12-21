# Tasks

## 1. Language setting

- [x] 1.1 Add `voice_language` (empty or a catalog code), the locale detection and the fallback to English when the chosen `voice_model` has no model for the system language. `core/src/language.rs` tests the locale variables and each fallback.
- [x] 1.2 Settings → Voice shows the language, what exists for it and the command that fetches the rest. `crates/ui/tests/settings-readiness.test.cjs` exercises the text; a live Qt run on this change was not made.

## 2. What the language drives

- [x] 2.1 Per-language Moonshine manifests, size fallback and a clear error. `voice/src/models.rs` tests the manifest, the fallback and the refusal.
- [x] 2.2 Whisper `-l`, an English-only model refused for another language. `voice/src/whisper.rs` tests both.
- [x] 2.3 OCR with the language and English, pinned or system data. `voice/src/models.rs` tests the plan; real recognition in another language is not exercised here.
- [x] 2.4 Reflex phrases per language as data. `core/src/commands.rs` and `cli/src/router/tests.rs` test the tables and routing. The tables have had no native-speaker review.
- [x] 2.5 A Piper voice per language, the sample rate from the voice, silence for a script it cannot read. `voice/src/speech.rs` tests the choice.
- [x] 2.6 The reply language follows the request: the shared instructions ask the engine to answer in the language of the request.

## 3. Assets

- [x] 3.1 Pins per published file for every language, checked against the vendors' own listings. `cli/tests/languages.rs` keeps the catalog and the manifests equal.
- [x] 3.2 `highdive setup library` fetches the Moonshine wheel for x86-64 or aarch64. `voice/src/library.rs` unpacks a synthetic wheel; no real wheel was installed in the test.
- [x] 3.3 Every cache and data path follows XDG.
- [ ] 3.4 Pin Moonshine Small for German, Spanish, Japanese and English (about 120 MB each) and a second Piper voice for languages with several.
- [ ] 3.5 Native-speaker review of the reflex tables; recognition accuracy measurements per language.
