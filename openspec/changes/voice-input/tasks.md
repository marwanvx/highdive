# Tasks

## 1. Audio and VAD

- [ ] 1.1 Verify hands-free and push-to-talk with playback/background speech; inject a drop, xrun, overflow and microphone switch during negation and verify a retry, zero dispatched actions and recovery. Partially covered: `crates/voice/src/injection.rs` exercises a synthetic gap, queue overflow, recovery and the held-key gate; `mic.rs` classifies device errors. No end-to-end acoustic or device-change run with a lost negation is recorded. Hands-free has no echo cancellation.
- [x] 1.2 Expose onset/end via `Recognizer::on_vad`. In `crates/voice/src/injection.rs`, `recorded_speech_is_bracketed_by_onset_and_end` uses WAV fixtures and `a_minute_of_silence_makes_no_request` covers digital silence and quiet noise. Neither establishes rejection of loud background audio.

## 2. Speech-to-text

- [x] 2.1 Verify Moonshine Medium against the six clean English command fixtures on the i7-2600. The dated result in [design.md](design.md) is 6/6. `crates/voice/src/replay.rs::english_commands` can skip without installed assets; a green asset-free run is not a new accuracy measurement.
- [x] 2.2 Support Tiny, Small, Medium and Whisper selection; skip expensive partials rather than discard captured audio to catch up. See `crates/voice/src/replay.rs::overdue_audio_reaches_one_final_without_partial_work` and the model selection in `crates/voice/src/lib.rs`. Paced stress coverage is limited to installed models; Small was not measured.
- [x] 2.3 Pass command keyterms and visible desktop app names to Moonshine (`crates/voice/src/keyterms.rs::collect`, `moonshine.rs`). These are decoding hints, not new local commands or evidence of an accuracy gain.
- [x] 2.4 Provide explicit setup, resumable checksum-verified downloads for pinned models and a paced recommendation that respects a manual override. `highdive setup voice` benchmarks installed models; it is not a daemon startup wizard. `crates/voice/src/models.rs` tests resuming after disconnect and refusing a wrong checksum; `crates/core/src/config.rs::explicit_model_choice_is_never_replaced_by_a_recommendation` covers the override. Tiny and Medium have download pins; Small and Whisper require manual installation.
- [ ] 2.5 Verify a garbled **audio clip** displays what was heard and dispatches no action. The low-confidence retry branch in `crates/cli/src/commands.rs` precedes final routing; `injection::text_too_slow_for_its_audio_is_not_confident_but_is_kept_for_display` uses a fake decoder. The plausibility check is not a probability: reversed “scroll down” historically decoded as “I'm gonna go.” A fluent non-reflex can still go to the agent. Record the actual clip-to-dispatch result, not just a failed reflex match.
- [ ] 2.6 Run the speaker-disjoint English and microphone matrix in [design.md](design.md); publish WER, command accuracy, coverage limits and paced p50/p95 including the entire gate. The six synthetic WAVs in `crates/voice/tests/fixtures/` are not that matrix.
- [ ] 2.7 Verify an hour of turn-based listening with silence and short requests: no audio egress, no listening charges and only submitted requests count. Separately verify live-mode audio metering once implemented. `crates/voice/src/lib.rs` and the CLI router establish a local path, not an hour-long network or billing measurement.

## 3. Spoken replies

- [ ] 3.1 Verify the English voice using `crates/voice/src/speech.rs::tests::english_pcm` with Piper and the installed voice. Local synthesis and text-only fallback exist, spoken replies default on, and the test checks for non-empty, non-silent PCM. The prior reference run produced 43,008 bytes of English PCM without a device (recorded in `docs/ARCHITECTURE.md` at `c12b0aa`). The English-only model-selection path and test changed; its opt-in smoke test was not rerun with assets.
- [ ] 3.2 Verify interruption by press-to-talk, hands-free onset and independent stop, including the 200 ms audible barge-in requirement. The CLI forwards onset/press, and `speech::tests::barge_in_reaps_both_children` covers cancellation using two stand-ins (historical 6.39 ms). Neither measures the live microphone or buffered speaker output.
