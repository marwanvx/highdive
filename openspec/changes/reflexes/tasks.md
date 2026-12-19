# Tasks

## 1. Reflex grammar

- [x] 1.1 Match complete normalized English stop, cancel and pause commands. `crates/core/src/commands.rs` tests longer, negated and reported commands as non-matches. Punctuation alone is removed: “she said stop” is not a halt, but quotation marks around just “stop” do not prevent it. This is a final-grammar test, not verification of the live partial-halt behavior in task 2.1.
- [x] 1.2 Add the fixed local scroll, volume, mute and play/pause commands. `crates/core/src/commands.rs` tests the aliases and the “open youtube” non-match. `crates/cli/src/commands.rs::run` routes recognized speech through authorized scroll/control operations, not a model request. There is no separate per-reflex settings toggle.

## 1b. Stop controls

- [ ] 1.3 Verify button, double Escape and start-shortcut stop each end a hung task within 200 ms, a single Escape does not, and the foreground app still receives Escape. All three have dispatch paths; `crates/desktop/src/keys.rs` and `crates/core/src/start_key.rs` test the key decisions. Individual event tests or daemon socket timing do not establish end-to-end input, propagation and latency for all three.
- [x] 1.4 Invalidate requests queued before stop with a stop token; `crates/agent/src/serve/tests.rs::a_stop_also_cancels_the_request_queued_behind_the_running_one` exercises a waiting request behind the active request.
- [x] 1.5 Observe fresh Escape presses on GNOME without consuming keys, and notify only the daemon. The handler in the v4 extension is exercised with fake events (`gnome-extension/test.js`); `crates/desktop/src/capture/filter/gnome.rs::each_escape_the_extension_reports_arrives_and_an_old_extension_is_refused` tests the bus boundary with a fake extension. These are the scoped checks, not a live foreground-app propagation/timing run.
- [x] 1.6 Wire talk-key edges through `crates/cli/src/main.rs::talk_keys` and `crates/core/src/start_key.rs`. Its guard tests show that a press during an active task requests stop and swallows the release; an idle press reaches the recognizer. No physical portal bind is implied.

## 2. Integration

- [ ] 2.1 Exercise each reflex through the running voice client and action-safety path with no network or engine, verify stop during a pending model request, and measure **successful** authorized scroll within 50 ms of final text on the i7-2600. `crates/cli/src/router.rs` and `commands.rs` establish the branches; neither mocked dispatch nor a first-action timestamp alone proves a physical effect or its latency. Include an utterance whose partial matches “stop” but whose final is a longer sentence: the current early halt conflicts with the whole-utterance requirement.
