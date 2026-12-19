# Local workflow templates design

## Context

**Post-beta design, not shipped.** Current plans display progress and current element/window handles refer to a specific observation or request. Neither is a durable selector; don't serialize a live handle and treat it as authority for a later task.

## Goals / Non-Goals

Repeat an approved workflow locally when each step can be re-resolved and verified. No cross-user sharing, persistent transcripts, learning from failure, or parameterization beyond simple slots.

## Decisions

- **Save:** learning defaults off. Offer a preview only after the full task verified. Save a private local JSON file only after approval; list, rename and delete it and its index consistently. A replacement requires its own approval.
- **Contents:** keep app ID, action type, stable non-content control identifier/role, empty slots and expected effect. Never store pixels, live labels, transcripts, filled arguments, recipients or previous approvals. If no stable selector exists, decline to save.
- **Match:** normalize the English request and match within the approved app/action scope. Keep user-provided Unicode slot values in memory, not the template. Ask if more than one template could apply.
- **Replay:** resolve the current target and check the effect at each step through action-safety. Reapply ordinary approval rules and manual handoff. Stop on mismatch, without silently editing the template. Offer local clarification or a new, consented agent request.
- **Measure:** compare first-run and replay times on five owner workflows only after correctness and storage-privacy checks pass. The agent benchmark does not measure this feature.

## Risks / Trade-offs

Labels can change, and two controls can look alike. Prefer declining a match over replaying against an uncertain target. The [task ledger](tasks.md) lists the evidence required before claiming support.
