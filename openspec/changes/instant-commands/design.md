# Design

## Context

Research ranked local commands as the top latency technique (Opensky 266 ms, Freefall 876 ms vs 3,057 ms model task). Opensky issues show "open X" failures without browser fallback (freefall #832, opensky #103/#162).

## Goals / Non-Goals

**Goals:** fast grammar match EN/AR, safe direct actions, app resolution.
**Non-Goals:** user-defined macros (later); shell access (never in v1).

## Decisions

- **Route by meaning, three tiers.** (1) Local meaning matcher: multilingual static sentence embeddings (Model2Vec-style, pure Rust, no AVX2 needed, ~1 ms per request) compare the request to example phrasings of each built-in action; slots (numbers, app/site names) extracted after the match. (2) Confidence threshold + margin over the second-best action; below it, (3) the AI planner gets the request with the same actions as tools, so any phrasing works either way. Fixed phrase lists alone were rejected: users don't speak in fixed commands.
- **Learning:** a planner result that is exactly one built-in action adds the request text as a local example for that action (user-removable). The matcher gets faster to "instant" for each user's own words.
- **Thresholds set from data:** a paraphrase set (≥300 EN + ≥300 AR incl. Egyptian, plus negative requests that must go to the planner) measures matcher precision; precision ≥99% at the chosen threshold, since a wrong instant action is worse than a 1-2 s planner call.
- **Direct actions via desktop APIs:** `.desktop` entries (XDG) for apps, `xdg-open` for URLs/files, PipeWire/wpctl or MPRIS D-Bus for volume/media, portal or keyboard for windows.
- **Same functions exposed as planner tools,** so the model can call "open_url" instead of clicking the address bar.

## Risks / Trade-offs

- [False matches act wrongly] → high-precision threshold measured on the paraphrase set, negatives included; ambiguous → planner.
- [Arabic dialect coverage] → phrase list grown from the owner's 40-phrase test set and issue reports.
