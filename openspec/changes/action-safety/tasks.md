# Tasks

## 1. Authorization

- [x] 1.1 Define the shared policy in OpenSpec and assign its integration gates across the roadmap
- [x] 1.2 Route the voice slice and all future callers through one executor. Run identical allow/deny fixtures for reflexes and every agent tool as each lands
- [x] 1.2a Classify input risk by what it lands on: reversible while attended, confirm only commits (EN + AR), hand back credential and payment fields, block missing focus and classify keys by available context; fixtures for each class and failure proofs
- [ ] 1.3 Test hostile page text, accessibility labels, redirects and terminal shortcuts. Assert no unintended input, disclosure or destination change
- [ ] 1.4 Test stale dialogs and hover, swapped recipients, changed attachments, repeated approval and manual credential/payment handoff
- [x] 1.5 Show an approval request on the bar (the action and what it lands on) with Allow and Deny and a spoken yes or no in English and Arabic; bound to that one action by id, a late, repeated or other-id answer allows nothing, and no answer in 60 s is a no. Verified in the daemon socket tests, the voice router tests and a click test of the bar under Xvfb

- [x] 1.6 Audit every tool and effect, document the policy, test ordinary and dangerous targets in English and Arabic.
- [x] 1.7 Add dangerous and never settings, test the control under Xvfb and prove announcement, timeline, Stop, handoff, teach-me and shell limits.

## 2. Supervision

- [ ] 2.1 Verify physical takeover within 100 ms against concurrent synthetic events per desktop. Refuse unattended work on missing or inconclusive evidence
- [ ] 2.2 Measure stop within 200 ms with a hung agent. Test unavailable shortcut, UI death, held keys, delayed tool replies and explicit resume
- [ ] 2.3 Verify each stop control (button, hotkey, double Escape, start shortcut) ends a task within 200 ms with a hung agent, and a delete shows its review pause before any effect
