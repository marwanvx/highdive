# Design

## Context

Depends on element maps (names, roles) and per-step verification. Prior art: workflow replay in browser automation; Opensky "workflows" (local file `app/workflows.js`) resolve names as the desktop changes.

## Goals / Non-Goals

**Goals:** save verified tasks, deterministic replay by stable control ID, model fallback, local management.
**Non-Goals:** sharing skills between users; parameterised skills beyond simple slots (later); learning from failed tasks.

## Decisions

- **Store only approved templates.** Learning starts off. Preview each fully verified workflow with app IDs, action types, stable non-content control IDs, roles, empty slots and expected effects. Require explicit approval for each save or replacement. Keep one private local JSON file per skill. Delete it and any index entries together.
- **Match** an authored alias in the approved app and action scope. Resolve live names in memory only. Never persist transcripts, element names, pixels, recipients, filled arguments or approvals. Refuse to save if a stable selector is unavailable.
- **Replay** through action-safety step by step. Reconfirm irreversible effects and hand credentials and payments back. Stop on mismatch. Offer clarification or route again with consent and fresh context.

## Risks / Trade-offs

Duplicate templates can resolve ambiguously. Ask which one to use and never silently overwrite.
