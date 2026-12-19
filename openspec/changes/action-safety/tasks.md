# Tasks

## 1. Authorization

- [x] 1.1 Define the shared policy in OpenSpec and assign its integration gates across the roadmap
- [x] 1.2 Route the voice slice and all future callers through one executor. Run identical allow/deny fixtures for reflexes and every agent tool as each lands
- [x] 1.2a Classify input risk by what it lands on: reversible while attended, confirm only commits (EN + AR), hand back credential and payment fields, block missing focus and classify keys by available context; fixtures for each class and failure proofs
- [ ] 1.3 Test hostile page text, accessibility labels, redirects and terminal shortcuts. Assert no unintended input, disclosure or destination change
- [ ] 1.4 Test stale dialogs and hover, swapped recipients, changed attachments, repeated approval and manual credential/payment handoff
- [x] 1.5 Show the action and its target on the bar with Allow and Deny. The daemon binds one answer to one prompt id and defaults to no after 60 s. The daemon socket, voice router and Xvfb bar tests cover their individual parts. Users can click a button or type an English or Arabic answer.
- [ ] 1.5a Complete and verify an end-to-end spoken answer path in push-to-talk mode that preserves the start-shortcut Stop behavior. Today pressing that shortcut while an approval is open stops the task. Hands-free affirmative speech must remain ignored.

- [x] 1.6 Audit every tool and effect, document the policy, test ordinary and dangerous targets in English and Arabic.
- [x] 1.7 Add dangerous and never settings, test the control under Xvfb and prove announcement, timeline, Stop, handoff, teach-me and shell limits.

## 2. Supervision

- [ ] 2.1 Verify physical takeover within 100 ms against concurrent synthetic events per desktop. Refuse unattended work on missing or inconclusive evidence
- [ ] 2.2 Measure stop within 200 ms with a hung agent. Test unavailable shortcut, UI death, held keys, delayed tool replies and explicit resume
- [ ] 2.3 Verify each stop control (button, hotkey, double Escape, start shortcut) ends a task within 200 ms with a hung agent, and a delete shows its review pause before any effect
