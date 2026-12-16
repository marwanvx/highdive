# Design

## Context

Depends on element maps (names, roles) and per-step verification. Prior art: workflow replay in browser automation; Opensky "workflows" (local file `app/workflows.js`) resolve names as the desktop changes.

## Goals / Non-Goals

**Goals:** save verified tasks, deterministic replay by element name, model fallback, local management.
**Non-Goals:** sharing skills between users; parameterised skills beyond simple slots (later); learning from failed tasks.

## Decisions

- **Steps reference elements by (window app id, role, name, ordinal)** plus the pre-step check (element present) and post-step check (expected change). Pixel coordinates only when the original step was vision-mode, and then replay always asks the model.
- **Matching:** normalised request text + slots from the instant-command grammar; exact or slot match only (no fuzzy guessing in v1).
- **Irreversible steps** inside a skill still require confirmation at replay time.
- **Storage:** one JSON file per skill in `$XDG_DATA_HOME/highdive/skills/`, no screen content.

## Risks / Trade-offs

- [Replay clicks the wrong thing after a UI change] → every step re-resolves by name and checks before acting; mismatch → model.
- [Too many near-duplicate skills] → same request pattern overwrites the previous skill.
