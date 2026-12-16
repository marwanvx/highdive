# Design

## Context

Research ranked local commands as the top latency technique (Opensky 266 ms, Freefall 876 ms vs 3,057 ms model task). Opensky issues show "open X" failures without browser fallback (freefall #832, opensky #103/#162).

## Goals / Non-Goals

**Goals:** fast grammar match EN/AR, safe direct actions, app resolution.
**Non-Goals:** user-defined macros (later); shell access (never in v1).

## Decisions

- **Grammar first.** Handle stop, cancel, numbers and explicit commands deterministically with whole-utterance checks. Reject negated, quoted or background commands. Extract and validate arguments separately. Repeat and adjust must recheck scope and policy.
- **Compare before choosing.** Use identical recordings, transcripts, permitted context and scripted effect checks for static multilingual embeddings, Moonshine intent and a planner-only baseline. Use consented fixtures. Split by speaker before tuning thresholds and margins. Freeze thresholds on development data and evaluate once on unseen speakers. Use the winning eligible matcher only for reversible paraphrases with validated slots and sufficient confidence and margin. Keep grammar and optional planner fallback if neither matcher meets predeclared risk limits. Run the planner baseline in the evaluation harness before enabling semantic routing.
- **Score per language and risk class.** Report sample sizes, false executions per 1,000 inputs (wrong action, argument or unauthorized effect), coverage of valid commands, exact argument accuracy among attempted commands, abstention rate over all inputs, latency and cost. Bootstrap 95% confidence intervals by speaker. Flag sparse strata.
- **Aliases.** Off by default. Allow an authored phrase template with empty slots, approved for one app ID and action. Never copy a planner result, transcript or screen label. List and delete locally. Recheck arguments and policy on every use.
- **Direct actions via desktop APIs:** `.desktop` entries (XDG) for apps, `xdg-open` for URLs/files, PipeWire/wpctl or MPRIS D-Bus for volume/media, portal or keyboard for windows.
- **Same functions exposed as planner tools,** so the model can call "open_url" instead of clicking the address bar.

## Risks / Trade-offs

- Ambiguous requests need clarification. Route complex tasks only to an enabled planner with consent. Never treat refusal as permission to try a different path.
