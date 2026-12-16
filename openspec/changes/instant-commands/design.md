# Design

## Context

Research ranked local commands as the top latency technique (Opensky 266 ms, Freefall 876 ms vs 3,057 ms model task). Opensky issues show "open X" failures without browser fallback (freefall #832, opensky #103/#162).

## Goals / Non-Goals

**Goals:** fast grammar match EN/AR, safe direct actions, app resolution.
**Non-Goals:** user-defined macros (later); shell access (never in v1).

## Decisions

- **Grammar = normalised phrase table + slot patterns** (number, app name, URL), Arabic normalisation (alef/ya/ta-marbuta variants, diacritics stripped). Alternative: small intent model (Moonshine has intent recognition) — keep as fallback experiment, table first for determinism.
- **Direct actions via desktop APIs:** `.desktop` entries (XDG) for apps, `xdg-open` for URLs/files, PipeWire/wpctl or MPRIS D-Bus for volume/media, portal or keyboard for windows.
- **Same functions exposed as planner tools,** so the model can call "open_url" instead of clicking the address bar.

## Risks / Trade-offs

- [False matches act wrongly] → require full-phrase match with slots; ambiguous → planner.
- [Arabic dialect coverage] → phrase list grown from the owner's 40-phrase test set and issue reports.
