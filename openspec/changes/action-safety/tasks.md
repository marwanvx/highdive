# Action safety tasks

A policy rule, a passing fake-desktop test and a measured physical takeover are different kinds of evidence. Keep a gate open when it calls for more than the available evidence.

## 1. Authorization

- [x] 1.1 Define the action policy and assign integration gates. The [capability requirements](specs/action-safety/spec.md), [roadmap](../../ROADMAP.md) and [policy table](../../../docs/SAFETY.md) identify the requirements, owners and stop conditions.
- [ ] 1.2 Complete the same allow/deny fixture matrix across reflexes and every applicable agent tool. The paths use the core executor (`crates/core/src/action.rs`); `crates/core/src/action/tests.rs` covers normalized effects and reflexes, and `crates/agent/src/run/tests.rs` checks individual tool outcomes. These aren't an identical matrix across callers.
- [x] 1.2a Classify focused input by effect and target. `crates/core/src/risk/tests.rs` and `crates/core/src/action/tests.rs` cover attended reversible input, commits, missing window identity, shortcuts and manual password/card handoff; the agent has matching field tests.
- [ ] 1.3 Verify that untrusted page/element content, navigation and keyboard actions cannot enlarge the user's authorized task. Closed tool schemas, effect checks and target checks exist; a cross-component task-scope suite covering all four cases, including destination and disclosure, remains open.
- [ ] 1.4 Finish stale-target and handoff scenarios. Core tests reject changed context or reused approval, agent tests refuse changed focus and protected fields. Still need the complete dialog/hover, recipient/attachment changes and manual-handoff lifecycle through the live control path.
- [x] 1.5 Show the action, target, Allow and Don't allow; bind one answer to one prompt ID and default to no after 60 seconds. `crates/agent/src/serve/tests.rs` verifies single-use and timeout; router and Xvfb UI fixtures cover English typed answers and bar buttons separately.
- [ ] 1.5a Make a spoken push-to-talk answer work end to end without losing the start-shortcut Stop behavior. Today pressing that shortcut during an open approval stops the task. Hands-free affirmative speech must remain ignored.
- [x] 1.6 Audit the tool catalogue and normalized effects; document ordinary, approval-required and prohibited targets. See [the policy table](../../../docs/SAFETY.md), core classification tests and agent registry/executor fixtures. The [clipboard read decision](https://github.com/marwanvx/highdive/pull/57) requires approval by default.
- [x] 1.7 Implement and test default and full-access preferences. `serve/tests.rs` covers the announcement, timeline attempt and Stop; `run/tests.rs` retains hard limits. [PR #52](https://github.com/marwanvx/highdive/pull/52) records the settings control under Xvfb.

## 2. Supervision

- [ ] 2.1 Record per-desktop physical takeover within 100 ms alongside injected events, with hardware provenance. Keep unattended work refused on missing or inconclusive evidence. Synthetic supervision tests are not measurements from physical hardware.
- [ ] 2.2 Finish the 200 ms stop/release and recovery tests: missing global binding, UI death, held input, late tool replies and explicit resume. Core supervision and daemon fixtures already cover an unresponsive agent, queued work and stale replies; those runs don't establish recovery or timings on each desktop.
- [ ] 2.3 Time each stop control (button, global hotkey, double Escape and start shortcut) during a hung task, and verify the visible delete review precedes any effect. `serve/tests.rs` exercises stop and double Escape with a hung fake engine; these aren't four end-to-end control measurements.
